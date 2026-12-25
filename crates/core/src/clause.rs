//! 語の並びを文節にまとめ、文節ごとの候補を出す。

use crate::engine::{Context, Engine, Kind, Word};
use crate::link::Tail;
use crate::pos::{class, NOUN, SYMBOL};
use crate::romaji;
use crate::symbols::symbol;
use crate::words::{Arc, Note};
use std::collections::HashSet;

/// 文節。中身は語の番号の範囲。
#[derive(Clone, Debug, PartialEq)]
pub struct Clause {
    pub words: std::ops::Range<usize>,
    pub start: usize,
    pub end: usize,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub text: String,
    /// この候補に決めたときに、後ろの語とつなぐ品詞。
    pub lid: u16,
    pub rid: u16,
    pub kind: Kind,
    /// 最後の語の番号。
    pub id: u32,
}

/// 候補を探すとき、1 つの位置に残す道の数。
const PATHS: usize = 60;
/// 修飾付きの形を、遅くともこの番号 (0 から) までに出す。
const SEEN: usize = 3;
/// 候補に出す、つづりを直した形の数。
const SPELLINGS: usize = 3;

/// 候補の道。表記は持たず、語をさかのぼって作る (1 打鍵ごとに何千もの道を作るので、文字列をつなぐと遅い)。
#[derive(Clone, Copy)]
struct Path {
    cost: i32,
    /// 表記のハッシュ。同じ表記をまとめるのに使う。
    hash: u64,
    prev: u32,
    /// 最後の語の表記の、Paths::pieces の中の位置。
    piece: (u32, u32),
    first: Option<u16>,
    after: Context,
    kind: Kind,
    /// 日本語の語を含むか (JAPANESE) と、ローマ字の切れ端を英字のまま残したか (CUT)。両方あれば、1 番目でない限り候補にしない (wお・s融合)
    mix: u8,
}

const JAPANESE: u8 = 1;
const CUT: u8 = 2;

/// 英字のまま残すと、ローマ字の音節を途中で切るもの (n|お・s|hi・it|chi・L|oRA)。辞書に無い英字と 3 字までの英単語は、ローマ字として読めるだけでも (no・shi)。
fn romaji_cut(keys: &[u8], i: usize, arc: &Arc) -> bool {
    let end = arc.end as usize;
    let piece = &keys[i..end];
    let loose = matches!(arc.note, Note::Unknown | Note::Count) || (matches!(arc.note, Note::English | Note::Compound) && piece.len() <= 3);
    // 大文字の後の小文字の母音も、ローマ字の音節を切っている (L|oRA)。子音なら切らない (S|ha → Sは)
    let capital = piece.last().is_some_and(u8::is_ascii_uppercase) && keys.get(end).is_some_and(|c| b"aiueo".contains(c));
    arc.kind == Kind::English
        && (capital
            || (piece.iter().all(u8::is_ascii_lowercase)
                && ((loose && reading(piece).is_some()) || romaji::longest(keys, end - 1).is_some_and(|step| step.end > end))))
}

#[derive(Default)]
struct Paths {
    all: Vec<Path>,
    pieces: String,
}

impl Paths {
    fn piece(&self, p: &Path) -> &str {
        &self.pieces[p.piece.0 as usize..p.piece.1 as usize]
    }

    fn text(&self, p: &Path) -> String {
        let mut parts = Vec::new();
        let mut p = p;
        while p.first.is_some() {
            parts.push(self.piece(p));
            p = &self.all[p.prev as usize];
        }
        parts.into_iter().rev().collect()
    }

    /// 安い順に n 個。表記と品詞が同じものは 1 つにまとめる。
    fn best(&self, paths: Vec<u32>, n: usize) -> Vec<u32> {
        // 並べ替えで道の中身を何度も見に行かないように、比べるものだけを写す
        let mut keys: Vec<(i32, u32, u64, u16)> = paths.into_iter().map(|i| (i, &self.all[i as usize])).map(|(i, p)| (p.cost, i, p.hash, p.after.rid)).collect();
        keys.sort_unstable_by_key(|k| (k.0, k.1));
        let mut out: Vec<(u32, u64, u16)> = Vec::new();
        for same in keys.chunk_by_mut(|a, b| a.0 == b.0) {
            if out.len() >= n {
                break;
            }
            // 同じコストなら表記の順 (同じ表記なら作った順)
            if same.iter().any(|k| k.2 != same[0].2) {
                same.sort_by_cached_key(|k| self.text(&self.all[k.1 as usize]));
            }
            for &(_, i, hash, rid) in same.iter() {
                if out.len() < n && !out.iter().any(|o| (o.1, o.2) == (hash, rid)) {
                    out.push((i, hash, rid));
                }
            }
        }
        out.into_iter().map(|o| o.0).collect()
    }
}

/// 続きのバイトを足したハッシュ。切り方が違っても、全体が同じなら同じになる (FNV-1a)。
fn extend(hash: u64, text: &str) -> u64 {
    text.bytes().fold(hash, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

impl Engine {
    /// 内容語の前で切る。助詞・助動詞・接尾は前に、接頭詞は後ろに付ける。日本語でない語は 1 つで 1 文節。
    pub fn clauses(&self, words: &[Word]) -> Vec<Clause> {
        let mut out: Vec<Clause> = Vec::new();
        let mut open = false;
        let mut after_prefix = false;
        for (i, w) in words.iter().enumerate() {
            let kind = if w.kind == Kind::Japanese { self.dict.class(w.lid) } else { class::SYMBOL };
            // 伸ばし棒だけの語は、前の語の一部
            let joins = open && w.kind == Kind::Japanese && (kind == class::ATTACH || after_prefix || w.text == "ー");
            if joins {
                let c = out.last_mut().unwrap();
                c.words.end = i + 1;
                c.end = w.end;
                c.text.push_str(&w.text);
            } else {
                out.push(Clause { words: i..i + 1, start: w.start, end: w.end, text: w.text.clone() });
            }
            open = w.kind == Kind::Japanese;
            after_prefix = kind == class::PREFIX;
        }
        out
    }

    /// 打鍵の範囲の候補。左右の語は決まっているものとして、よい順に並べる。後ろに、かなと打ったままの英字を必ず付ける。
    pub fn candidates(&self, keys: &[u8], start: usize, end: usize, left: Context, right: Option<&Word>) -> Vec<Candidate> {
        let mut seen = HashSet::new();
        let mut out: Vec<Candidate> = Vec::new();
        let mut push = |text: String, lid, rid, kind, id| {
            if !text.is_empty() && seen.insert(text.clone()) {
                out.push(Candidate { text, lid, rid, kind, id });
            }
        };
        for (n, (text, p)) in self.best_paths(keys, start, end, left, right).into_iter().enumerate() {
            if n > 0 && p.mix == JAPANESE | CUT {
                continue;
            }
            let kind = if p.after.english { Kind::English } else { p.kind };
            push(text, p.first.unwrap_or(NOUN), p.after.rid, kind, p.after.last);
        }
        // 探索で出なくても選べるもの: かな・カタカナ、記号の全角と半角、打ったままの英字
        if let Some(kana) = reading(&keys[start..end]) {
            push(crate::kana::hiragana(&kana), NOUN, NOUN, Kind::Japanese, 0);
            push(crate::kana::katakana(&kana), NOUN, NOUN, Kind::Japanese, 0);
        }
        if let [c] = keys[start..end] {
            if c.is_ascii_punctuation() {
                for text in [symbol(c, ""), char::from_u32(c as u32 + 0xFEE0).unwrap()] {
                    push(text.into(), SYMBOL, SYMBOL, Kind::Symbol, 0);
                }
            }
        }
        let raw = String::from_utf8_lossy(&keys[start..end]).into_owned();
        push(raw.clone(), NOUN, NOUN, Kind::English, 0);
        // 修飾付きの形は、打ったままの英字のすぐ後ろに。日本語としても読めるときは、その後ろの方に埋もれないように
        let at = out.iter().position(|c| c.text == raw).map_or(0, |i| i + 1).min(SEEN);
        for (i, text) in self.accents().forms(&raw).into_iter().enumerate() {
            out.insert((at + i).min(out.len()), Candidate { text, lid: NOUN, rid: NOUN, kind: Kind::English, id: 0 });
        }
        // つづりを間違えた英単語なら、直した形も同じ所に。ローマ字としても読めて、日本語と見たなら出さない (Tab なら出る)
        let japanese = out.first().is_none_or(|c| c.text != raw) && crate::romaji::reading(&raw).is_some();
        let spellings = if japanese { Vec::new() } else { self.spellings(&raw, SPELLINGS) };
        for (i, text) in spellings.into_iter().enumerate() {
            out.retain(|c| c.text != text);
            out.insert((at + i).min(out.len()), Candidate { text, lid: NOUN, rid: NOUN, kind: Kind::English, id: 0 });
        }
        out
    }

    /// 打鍵の範囲を語の並びに読む道を、安い順に PATHS 個 (表記と品詞が同じものは 1 つ)。全体の探索と違い、
    /// 1 つの位置に右端の違う道をいくつも残す。右の語とのつなぎも、コストに入れる。
    fn best_paths(&self, keys: &[u8], start: usize, end: usize, left: Context, right: Option<&Word>) -> Vec<(String, Path)> {
        let mut paths = Paths::default();
        paths.all.push(Path { cost: 0, hash: 0xcbf2_9ce4_8422_2325, prev: 0, piece: (0, 0), first: None, after: left, kind: Kind::Japanese, mix: 0 });
        let mut at: Vec<Vec<u32>> = vec![Vec::new(); end - start + 1];
        at[0].push(0);
        let mut arcs: Vec<Arc> = Vec::new();
        for i in start..end {
            let here = paths.best(std::mem::take(&mut at[i - start]), PATHS);
            if here.is_empty() {
                continue;
            }
            arcs.clear();
            self.arcs(keys, i, end, true, &mut arcs);
            for arc in &arcs {
                let text = self.surface(arc, keys, i, &[]);
                let step = self.step(arc, i, keys, &[]);
                let from = paths.pieces.len() as u32;
                paths.pieces += &text;
                let piece = (from, paths.pieces.len() as u32);
                let mix = if arc.kind == Kind::Japanese { JAPANESE } else if romaji_cut(keys, i, arc) { CUT } else { 0 };
                for &prev in &here {
                    let p = paths.all[prev as usize];
                    // この範囲の中で英字が続くものは、つないだ 1 語と同じ表記になる
                    if arc.kind == Kind::English && p.after.english && p.first.is_some() {
                        continue;
                    }
                    let tail = if step.mark.is_some() && p.first.is_some() { Tail::of(p.kind, paths.piece(&p)) } else { Tail::Other };
                    let (cost, after) = step.join(&self.weights, &p.after, tail);
                    at[arc.end as usize - start].push(paths.all.len() as u32);
                    paths.all.push(Path { cost: p.cost + cost.total(), hash: extend(p.hash, &text), prev, piece, first: p.first.or(Some(arc.lid)), after, kind: arc.kind, mix: p.mix | mix });
                }
            }
        }
        let last = std::mem::take(&mut at[end - start]);
        if let Some(next) = right {
            let (row, pairs) = (self.dict.connections(next.lid), self.pairs(next.id));
            for &i in &last {
                let p = &mut paths.all[i as usize];
                p.cost += row.cost(p.after.rid) - pairs.bonus(p.after.last);
            }
        }
        paths.best(last, PATHS).into_iter().map(|i| &paths.all[i as usize]).map(|p| (paths.text(p), *p)).collect()
    }

    /// 語の並びの中の文節の候補。
    pub fn clause_candidates(&self, keys: &[u8], words: &[Word], clause: &Clause, context: Context) -> Vec<Candidate> {
        let left = self.context_after(context, &words[..clause.words.start]);
        let right = words.get(clause.words.end).filter(|w| w.kind != Kind::Space);
        self.candidates(keys, clause.start, clause.end, left, right)
    }
}

/// 全部をローマ字として読んだかな。読めない所があれば None。
pub fn reading(keys: &[u8]) -> Option<Vec<u8>> {
    let (mut out, mut i) = (Vec::new(), 0);
    while i < keys.len() {
        let step = romaji::longest(keys, i)?;
        out.extend_from_slice(step.kana);
        i = step.end;
    }
    Some(out)
}
