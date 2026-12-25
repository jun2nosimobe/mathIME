//! 予測変換。打った読み (や英字) で始まる、もっと長い語や句を出す。いまは数学のモードの Tab だけが使う (session.rs)。
//! 日本語は、辞書の句の木だけから出す。句の木は数学の語彙で、数学の文章に出る名詞と名詞の並び (共変関手、線型汎関数)、
//! 数学の語 (terms.tsv)、Mozc に無い数学の辞書の名詞からなる (tools/phrases.py、mk build-dict)。自分の語と英単語も出す。
//! Wikipedia から数えた句は、ライセンスが違うので別の辞書 (Engine::extra) にあり、ここで合わせる。
//!
//! 辞書の木は幅優先の順に並んでいるので、ある節の同じ深さの子孫は続いた範囲になる。読みの節から 1 段ずつ下りて、
//! その段の語を範囲ごと見る。最後が打ちかけのローマ字 (kyouhenk の k) なら、それで始まりうるかなの節から下りる。

use crate::clause::Candidate;
use crate::dict::{Dict, Lang, Trie};
use crate::engine::{Context, Engine, Kind};
use crate::pos::NOUN;
use crate::{kana, romaji};
use std::collections::HashSet;

/// 読みに足すかなの数の上限。
const EXTRA_KANA: usize = 10;
const EXTRA_LETTERS: usize = 14;
/// 足すかな 1 つ・英字 1 つごとのコスト。短く済む語を先にする。
const PER_KANA: i32 = 300;
const PER_LETTER: i32 = 150;
/// これより短い読み・英字では予測しない (候補が多すぎて当たらない)。
const MIN_KANA: usize = 2;
const MIN_LETTERS: usize = 3;
/// 見る語の数の上限。短い読みでも、1 回が数ミリ秒で済むように。
const SCAN: usize = 300_000;
/// 句の木の、Mozc に無い辞書の語には、長い語の一部だけの切れ端 (講座現代) が残りうる。コストが RARE 以上で、それで始まる長い語が
/// FRAGMENT だけ安ければ、切れ端と見て出さない。ホモロジー と ホモロジー群 くらいの差なら、どちらも語。
/// 代数 と 代数閉体 (手で足した語) のように、ふつうの語より安い長い語もあるので、安い語は切れ端と見ない。
const RARE: i32 = 5000;
const FRAGMENT: i32 = 500;
/// コストがほぼ同じ (長い語の中でしか数えられていない) ものも切れ端。
const SAME_COUNT: i32 = 2;

impl Engine {
    /// keys[start..] で始まり、それより長い語。安い順に count 個まで。読みそのものの語は、ふつうの変換の候補にあるので出さない。
    pub fn predict(&self, keys: &[u8], start: usize, context: Context, count: usize) -> Vec<Candidate> {
        let typed = &keys[start..];
        let mut found: Vec<(i32, Candidate)> = Vec::new();
        self.predict_japanese(typed, context, count, &mut found);
        self.predict_english(typed, context, &mut found);
        // 英単語の頭としても、ローマ字としても読めなければ、つづりの間違いとして直した形を出す
        if found.is_empty() || self.misspelled(typed) {
            found.extend(self.predict_spelled(typed));
        }
        found.sort_by_key(|f| f.0);
        let mut seen = HashSet::new();
        found.into_iter().filter(|(_, c)| seen.insert(c.text.clone())).take(count).map(|f| f.1).collect()
    }

    /// 前の語から、この品詞の語へつなぐコスト。
    fn connection(&self, context: Context, lid: u16) -> i32 {
        self.dict.connections(lid).cost(context.rid)
    }

    fn predict_japanese(&self, typed: &[u8], context: Context, count: usize, found: &mut Vec<(i32, Candidate)>) {
        let Some((reading, pending)) = split(typed) else { return };
        if reading.len() + usize::from(!pending.is_empty()) < MIN_KANA {
            return;
        }
        let candidate = |text: String, lid, rid, id| Candidate { text, lid, rid, kind: Kind::Japanese, id };
        // 自分の語
        for w in &self.user.words {
            let Some(key) = kana::encode(&w.reading) else { continue };
            let Some(rest) = key.strip_prefix(reading.as_slice()).filter(|r| !r.is_empty()) else { continue };
            if pending.is_empty() || (1..=rest.len().min(3)).any(|n| romaji::may_begin(pending, &rest[..n])) {
                let score = w.cost + PER_KANA * rest.len() as i32 + self.connection(context, NOUN);
                found.push((score, candidate(w.text.clone(), NOUN, NOUN, 0)));
            }
        }
        // 日本語の予測は、辞書の句の木 (数学の語と名詞の並び) からだけ出す。辞書の語の木には、回転寿司・補助金 のような
        // 日常の語が多く、数学の語より前に出てしまう。句は名詞として前につなぐ。表記を作るのは、残ったものだけ
        let dicts: Vec<(&Dict, Trie)> = std::iter::once(&self.dict).chain(&self.extra).map(|d| (d, d.trie(Lang::Phrase))).collect();
        let join = self.connection(context, NOUN);
        let mut scored: Vec<(i32, usize, u32)> = Vec::new();
        for (n, (_, phrases)) in dicts.iter().enumerate() {
            walk(phrases, &reading, pending, |depth, e| scored.push((phrases.entries[e as usize].cost as i32 + PER_KANA * depth as i32 + join, n, e)));
        }
        scored.sort_unstable();
        let list: Vec<(i32, i32, Candidate)> = scored
            .into_iter()
            .take(count * 2)
            .map(|(score, n, e)| {
                let (dict, phrases) = &dicts[n];
                let x = &phrases.entries[e as usize];
                // 語の番号は辞書ごとのもの。別の辞書の句は、番号の無い語にする
                (score, x.cost as i32, candidate(dict.text(x).to_string(), NOUN, NOUN, if n == 0 { x.id() } else { 0 }))
            })
            .collect();
        let fragment = |(_, cost, c): &(i32, i32, Candidate)| {
            let cheaper = |longer: i32| (*cost >= RARE && longer + FRAGMENT <= *cost) || (longer - cost).abs() <= SAME_COUNT;
            list.iter().any(|(_, longer, l)| l.text.len() > c.text.len() && l.text.starts_with(&c.text) && cheaper(*longer))
        };
        found.extend(list.iter().filter(|x| !fragment(x)).map(|(score, _, c)| (*score, c.clone())));
    }

    /// 英字だけの打鍵で、ローマ字 (打ちかけを含む) としても、英語の辞書の語の頭としても読めないか。
    pub(crate) fn misspelled(&self, typed: &[u8]) -> bool {
        let trie = self.dict.trie(Lang::English);
        typed.iter().all(u8::is_ascii_alphabetic) && split(typed).is_none() && typed.iter().try_fold(Trie::ROOT, |n, c| trie.child(n, c.to_ascii_lowercase())).is_none()
    }

    /// つづりを直した形。打った全体に近い語が先、途中まで打った語が後 (grothendik・grotend → Grothendieck)。
    pub(crate) fn predict_spelled(&self, typed: &[u8]) -> Vec<(i32, Candidate)> {
        let Some(text) = std::str::from_utf8(typed).ok().filter(|t| t.bytes().all(|c| c.is_ascii_alphabetic())) else { return Vec::new() };
        let whole = self.spellings(text, 3).into_iter().enumerate().map(|(i, t)| (i32::MIN + i as i32, t));
        let ahead = self.spelled_ahead(&text.to_ascii_lowercase()).into_iter();
        let capital = |t: String| if typed[0].is_ascii_uppercase() { t[..1].to_ascii_uppercase() + &t[1..] } else { t };
        whole.chain(ahead.map(|(cost, t)| (cost, capital(t)))).map(|(cost, text)| (cost, Candidate { text, lid: NOUN, rid: NOUN, kind: Kind::English, id: 0 })).collect()
    }

    fn predict_english(&self, typed: &[u8], context: Context, found: &mut Vec<(i32, Candidate)>) {
        if typed.len() < MIN_LETTERS || !typed.iter().all(u8::is_ascii_alphabetic) {
            return;
        }
        let lower = typed.to_ascii_lowercase();
        let capital = typed[0].is_ascii_uppercase();
        let join = self.connection(context, NOUN);
        let mut push = |text: &str, score: i32| {
            let text = if capital { text[..1].to_ascii_uppercase() + &text[1..] } else { text.to_string() };
            found.push((score + join, Candidate { text, lid: NOUN, rid: NOUN, kind: Kind::English, id: 0 }));
        };
        for (word, cost) in &self.user.english {
            if word.len() > lower.len() && word.as_bytes().starts_with(&lower) {
                push(word, cost + PER_LETTER * (word.len() - lower.len()) as i32);
            }
        }
        let trie = self.dict.trie(Lang::English);
        let Some(node) = lower.iter().try_fold(Trie::ROOT, |n, &c| trie.child(n, c)) else { return };
        let mut nodes = trie.children(node..node + 1);
        for depth in 1..=EXTRA_LETTERS {
            if nodes.is_empty() {
                break;
            }
            for e in trie.entries_in(nodes.clone()) {
                let x = &trie.entries[e as usize];
                push(self.dict.text(x), x.cost as i32 + PER_LETTER * depth as i32);
            }
            nodes = trie.children(nodes);
        }
    }
}

/// 打鍵を、読み切れるかなと、最後の打ちかけのローマ字に分ける。途中に読めない打鍵があれば None。
fn split(typed: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let (mut reading, mut i) = (Vec::new(), 0);
    while i < typed.len() {
        let Some(step) = romaji::longest(typed, i) else { break };
        reading.extend_from_slice(step.kana);
        i = step.end;
    }
    let pending = &typed[i..];
    (pending.is_empty() || romaji::is_pending(pending)).then_some((reading, pending))
}

/// 読み reading (と打ちかけ pending) の節の下の語を、足すかなの少ない順に visit (足すかなの数, 語の番号) に渡す。読みそのものの語は渡さない。
fn walk(trie: &Trie, reading: &[u8], pending: &[u8], mut visit: impl FnMut(usize, u32)) {
    let Some(node) = reading.iter().try_fold(Trie::ROOT, |n, &k| trie.child(n, k)) else { return };
    let mut roots = Vec::new();
    if pending.is_empty() {
        roots.push((node, 0));
    } else {
        starts(trie, node, pending, &mut Vec::new(), &mut roots);
    }
    let mut scanned = 0;
    for (root, mut depth) in roots {
        let mut nodes = root..root + 1;
        while !nodes.is_empty() && depth <= EXTRA_KANA && scanned < SCAN {
            if depth > 0 {
                let entries = trie.entries_in(nodes.clone());
                scanned += entries.len();
                entries.for_each(|e| visit(depth, e));
            }
            nodes = trie.children(nodes);
            depth += 1;
        }
    }
}

/// node の下で、打ちかけ pending を打ち続けるとなりうるかな (3 文字まで) の節と、その深さ。
fn starts(trie: &Trie, node: u32, pending: &[u8], path: &mut Vec<u8>, out: &mut Vec<(u32, usize)>) {
    for child in trie.children(node..node + 1) {
        path.push(trie.label(child));
        if romaji::may_begin(pending, path) {
            out.push((child, path.len()));
        } else if path.len() < 3 {
            starts(trie, child, pending, path, out);
        }
        path.pop();
    }
}


