//! つづり間違いの推測。辞書に無い英字の語に近い、英語の辞書の語 (用語と人名)・修飾付きの語・自分の英単語を出す
//! (grothendik → Grothendieck、isomorfism → isomorphism)。勝手には変えず、候補 (clause.rs) と Tab の予測 (predict.rs) に出す。
//!
//! 近さは、直すのに要る手数の重み付きの和。日本語の話し手がよく迷う違い (l と r、b と v)、同じ音のつづり (c と k、f と ph)、
//! 重ね字の抜け、h の抜けを軽くする。英語の辞書の木をたどりながら、打った語との距離の表を 1 段ずつ作り、遠くなった枝は捨てる。

use crate::dict::{Lang, Trie};
use crate::engine::Engine;
use crate::romaji;

/// 1 文字の違いの重さ。
const EDIT: i32 = 100;
/// これより短い語は直さない (近い語が多すぎて当たらない)。
const MIN: usize = 5;
/// 重さ 1 (EDIT の 100 分の 1) を、語のコストに直す倍率。珍しくても近い語を先にする。
const PER_DISTANCE: i32 = 40;
/// これよりコストの高い語は直した形として出さない (要旨に出ない TeX の命令の名前 Rrightarrow など)。
const RARE: i32 = 9000;
/// 辞書にある語でも、コストがこれ以上で、COMMONER より安い語が CLOSE より近くにあれば、間違いかもしれないと見る。
const UNCOMMON: i32 = 5500;
const COMMONER: i32 = 1000;
const CLOSE: i32 = 100;
/// 修飾付きの語のコスト。
const ACCENTED: i32 = 5600;
/// 途中まで打った語に足す文字の数の上限と、1 文字ごとのコスト (predict.rs の英単語と同じ)。
const AHEAD: i32 = 14;
const PER_AHEAD: i32 = 150;

/// 打った長さごとの、許す違いの重さの和。
fn limit(len: usize) -> i32 {
    match len {
        ..=6 => 120,
        7..=8 => 180,
        9..=11 => 230,
        _ => 280,
    }
}

fn vowel(c: u8) -> bool {
    b"aeiouy".contains(&c)
}

/// a を b と打った違いの重さ。
fn swap(a: u8, b: u8) -> i32 {
    if a == b {
        return 0;
    }
    let pair = |x: &[u8; 2]| (x[0] == a && x[1] == b) || (x[1] == a && x[0] == b);
    if [b"lr", b"bv", b"ck", b"cs", b"sz", b"iy", b"vw", b"fv", b"kq", b"gj", b"fp", b"mn"].into_iter().any(pair) {
        60
    } else if vowel(a) && vowel(b) {
        70
    } else {
        EDIT
    }
}

/// 語の中の c (前後の文字は before・after、無ければ 0) が抜けた、または余った違いの重さ。
fn gap(c: u8, before: u8, after: u8) -> i32 {
    if c == before || c == after {
        40
    } else if c == b'h' || (c == b'e' && after == 0) || (c == b'c' && after == b'k') || (c == b't' && after == b'c') {
        50
    } else if vowel(c) {
        80
    } else {
        EDIT
    }
}

fn at(word: &[u8], i: usize) -> u8 {
    word.get(i).copied().unwrap_or(0)
}

/// 打った語 typed の頭 i 文字と、語 word の頭との違いの表。word を 1 文字ずつ伸ばす。
struct Table<'a> {
    typed: &'a [u8],
    word: Vec<u8>,
    /// word の長さごとに、typed.len() + 1 個ずつ。
    cells: Vec<i32>,
    limit: i32,
}

impl<'a> Table<'a> {
    fn new(typed: &'a [u8], limit: i32) -> Table<'a> {
        let mut cells = vec![0];
        for i in 0..typed.len() {
            cells.push(cells[i] + gap(typed[i], at(typed, i.wrapping_sub(1)), at(typed, i + 1)));
        }
        Table { typed, word: Vec::new(), cells, limit }
    }

    /// 頭の depth 文字を残し、c を足す。もう近くならなければ false。
    fn push(&mut self, depth: usize, c: u8) -> bool {
        let (t, width) = (self.typed, self.typed.len() + 1);
        self.word.truncate(depth);
        self.cells.truncate((depth + 1) * width);
        let last = at(&self.word, depth.wrapping_sub(1));
        // 頭の文字は間違えにくいので、違えば重くする
        let head = if depth == 0 && Some(&c) != t.first() { 50 } else { 0 };
        // 後ろの文字はまだ分からない (1 としておく)。後ろで決まる分は、次の字を足すときに直す
        let missing = gap(c, last, 1) + head;
        let (above, older) = (depth * width, depth.wrapping_sub(1).wrapping_mul(width));
        self.cells.push(self.cells[above] + missing);
        let mut least = self.cells[above];
        for i in 0..t.len() {
            let mut best = self.cells[above + i] + swap(t[i], c) + head;
            best = best.min(self.cells[above + i + 1] + missing);
            best = best.min(self.cells[above + width + i] + gap(t[i], at(t, i.wrapping_sub(1)), at(t, i + 1)));
            if depth > 0 {
                // 隣との入れ替わり
                if i > 0 && t[i] == last && t[i - 1] == c && c != last {
                    best = best.min(self.cells[older + i - 1] + 80);
                }
                // 1 字で打った ck・ph (dieck を diek、morphism を morfism)
                if matches!((last, c, t[i]), (b'c', b'k', b'k') | (b'p', b'h', b'f')) {
                    best = best.min(self.cells[older + i] + 50);
                }
            }
            self.cells.push(best);
            least = least.min(best).min(self.cells[above + i + 1]);
        }
        self.word.push(c);
        least <= self.limit
    }

    /// 打った語の全体と、word との違い。
    fn distance(&self) -> i32 {
        let (n, width) = (self.word.len(), self.typed.len() + 1);
        let whole = |n: usize| self.cells[n * width + width - 1];
        // 語の終わりの e の打ち抜け
        if self.word.last() == Some(&b'e') { whole(n).min(whole(n - 1) + 50) } else { whole(n) }
    }
}

impl Engine {
    /// 打った英字の語のつづりを直した形。近い順に count 個まで。
    /// ハイフンでつないだ語は、辞書に無い部分だけを、いちばん近い語に直す。
    pub fn spellings(&self, typed: &str, count: usize) -> Vec<String> {
        if typed.len() < MIN || !typed.bytes().all(|c| c.is_ascii_alphabetic() || c == b'-') {
            return Vec::new();
        }
        if !typed.contains('-') {
            return self.spell(typed, count);
        }
        let parts: Vec<String> = typed.split('-').map(|p| self.spell(p, 1).pop().unwrap_or_else(|| p.into())).collect();
        let joined = parts.join("-");
        if joined == typed || romaji::reading(typed).is_some() { Vec::new() } else { vec![joined] }
    }

    fn spell(&self, typed: &str, count: usize) -> Vec<String> {
        let lower = typed.to_ascii_lowercase();
        let own = || self.user.english.iter().any(|w| w.0.eq_ignore_ascii_case(typed));
        if typed.len() < MIN || !self.accents().forms(typed).is_empty() || own() {
            return Vec::new();
        }
        let trie = self.dict.trie(Lang::English);
        let first = |node: u32| trie.entries_at(node).next().map(|e| &trie.entries[e as usize]);
        // 辞書にある語 (要旨の書き間違い reimann も入っている) は、珍しい語で、ずっとよく使う語がすぐ近くにあるときだけ
        let known = lower.bytes().try_fold(Trie::ROOT, |n, c| trie.child(n, c)).and_then(first).map(|x| x.cost as i32);
        if known.is_some_and(|cost| cost < UNCOMMON) {
            return Vec::new();
        }
        let limit = if known.is_some() { CLOSE } else { limit(typed.len()) };
        let mut found: Vec<(i32, String)> = Vec::new();
        let mut table = Table::new(lower.as_bytes(), limit);
        near(&trie, Trie::ROOT, &mut table, &mut |node, table| {
            if let Some(x) = first(node).filter(|x| (x.cost as i32) < known.map_or(RARE, |k| k - COMMONER)) {
                if table.distance() <= limit {
                    found.push((table.distance() * PER_DISTANCE + x.cost as i32, self.dict.text(x).to_string()));
                }
            }
        });
        // 修飾付きの語と、自分の英単語
        let mut other = |word: &str, texts: Vec<String>, cost: i32| {
            let near = word.bytes().enumerate().all(|(i, c)| table.push(i, c.to_ascii_lowercase()));
            if near && table.distance() <= limit {
                found.extend(texts.into_iter().map(|t| (table.distance() * PER_DISTANCE + cost, t)));
            }
        };
        for key in self.accents().keys() {
            other(key, self.accents().forms(key), ACCENTED);
        }
        for (word, cost) in &self.user.english {
            other(word, vec![word.clone()], *cost);
        }
        finish(found, typed, count)
    }

    /// 途中まで打った語の、つづりを直して補った形 (grotend → Grothendieck)。予測 (Tab) が使う。コストと語。
    pub(crate) fn spelled_ahead(&self, typed: &str) -> Vec<(i32, String)> {
        if typed.len() < MIN {
            return Vec::new();
        }
        let trie = self.dict.trie(Lang::English);
        let mut table = Table::new(typed.as_bytes(), CLOSE);
        // 近い節ごとに、いちばん小さい違い。その下の語は、違いが同じまま長くなる
        let mut heads: Vec<(u32, i32)> = Vec::new();
        near(&trie, Trie::ROOT, &mut table, &mut |node, table| {
            if table.distance() <= CLOSE {
                heads.push((node, table.distance()));
            }
        });
        let mut found = Vec::new();
        for (node, distance) in heads {
            let mut nodes = trie.children(node..node + 1);
            for depth in 1..=AHEAD {
                for x in trie.entries_in(nodes.clone()).map(|e| &trie.entries[e as usize]).filter(|x| (x.cost as i32) < RARE) {
                    found.push((x.cost as i32 + distance * PER_DISTANCE + PER_AHEAD * depth, self.dict.text(x).to_string()));
                }
                nodes = trie.children(nodes);
            }
        }
        found
    }
}

/// 打った語が大文字で始まれば大文字にして、近い順に count 個まで。
fn finish(mut found: Vec<(i32, String)>, typed: &str, count: usize) -> Vec<String> {
    found.sort();
    let mut out: Vec<String> = Vec::new();
    for (_, text) in found {
        let mut rest = text.chars();
        let capital = typed.starts_with(|c: char| c.is_ascii_uppercase());
        let text = if capital { rest.next().map_or(String::new(), |c| c.to_uppercase().chain(rest).collect()) } else { text };
        if out.len() < count && text != typed && !out.contains(&text) {
            out.push(text);
        }
    }
    out
}

/// node の下の節のうち、打った語と近くなりうるものをすべて見る。
fn near(trie: &Trie, node: u32, table: &mut Table, visit: &mut impl FnMut(u32, &Table)) {
    let depth = table.word.len();
    for child in trie.children(node..node + 1) {
        if table.push(depth, trie.label(child)) {
            visit(child, table);
            near(trie, child, table, visit);
        }
    }
    table.word.truncate(depth);
    table.cells.truncate((depth + 1) * (table.typed.len() + 1));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn distance(typed: &str, word: &str) -> i32 {
        let mut table = Table::new(typed.as_bytes(), 1000);
        word.bytes().enumerate().for_each(|(i, c)| assert!(table.push(i, c)));
        table.distance()
    }

    #[test]
    fn likely_mistakes_are_close() {
        for (typed, word, want) in [
            ("homology", "homology", 0),
            ("grothendiek", "grothendieck", 50),
            ("isomorfism", "isomorphism", 50),
            ("comutative", "commutative", 40),
            ("hilbelt", "hilbert", 60),
            ("lebesgu", "lebesgue", 50),
            ("shaef", "sheaf", 80),
            ("fiber", "tiber", 150),
        ] {
            assert_eq!(distance(typed, word), want, "{typed}");
        }
    }
}
