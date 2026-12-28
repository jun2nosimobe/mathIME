//! 予測変換。打った読み (や英字) で始まる、もっと長い語や句を出す。いまは数学のモードの Tab だけが使う (session.rs)。
//! 日本語は、辞書の句の木だけから出す。句の木は数学の語彙で、数学の文章に出る名詞と名詞の並び (共変関手、線型汎関数)、
//! 数学の語 (terms.tsv)、Mozc に無い数学の辞書の名詞からなる (tools/phrases.py、mk build-dict)。自分の語・名前・英単語も出す。
//! Wikipedia から数えた句は、ライセンスが違うので別の辞書 (Engine::extra) にあり、ここで合わせる。
//!
//! 辞書の木は幅優先の順に並んでいるので、ある節の同じ深さの子孫は続いた範囲になる。読みの節から 1 段ずつ下りて、
//! その段の語を範囲ごと見る。最後が打ちかけのローマ字 (kyouhenk の k) なら、それで始まりうるかなの節から下りる。

use crate::accents;
use crate::clause::{self, Candidate};
use crate::dict::{Dict, Lang, Trie};
use crate::engine::{Context, Engine, Kind};
use crate::pos::NOUN;
use crate::typed::{cased_like, is_spelling, reads_as_kana, Listed, Source, Typed};
use crate::{kana, romaji};
use std::collections::HashSet;

/// 読みに足すかなの数の上限。
const EXTRA_KANA: usize = 10;
const EXTRA_LETTERS: usize = 14;
/// 足すかな 1 つ・英字 1 つごとのコスト。短く済む語を先にする。
const PER_KANA: i32 = 300;
const PER_LETTER: i32 = 150;
/// 名前 (names.rs) は長いものが多く、長さで決まるものでもないので、軽くする。
const PER_NAME_KANA: i32 = 100;
const PER_NAME_LETTER: i32 = 50;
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

/// 予測した語。
#[derive(Clone, Debug, PartialEq)]
pub struct Guess {
    pub candidate: Candidate,
    /// 日本語なら、語の全体の読み。英語なら空。
    pub reading: Vec<u8>,
}

impl Guess {
    pub(crate) fn japanese(text: String, id: u32, reading: Vec<u8>) -> Guess {
        Guess { candidate: Candidate { text, lid: NOUN, rid: NOUN, kind: Kind::Japanese, id }, reading }
    }

    pub(crate) fn english(text: String) -> Guess {
        Guess { candidate: Candidate { text, lid: NOUN, rid: NOUN, kind: Kind::English, id: 0 }, reading: Vec::new() }
    }
}

impl Engine {
    /// typed から guess の全体を打ったことにした打鍵 (kohomo → kohomoroji-)。打ったつづりは残す。
    pub(crate) fn complete(&self, typed: &[u8], guess: &Guess) -> Vec<u8> {
        let text = &guess.candidate.text;
        if guess.candidate.kind == Kind::English {
            // 修飾の付いた形 (Poincaré) は、付けずに打ったことにする
            return accents::unaccented(text).filter(|t| t.bytes().all(|c| c.is_ascii_graphic())).map_or_else(|| typed.to_vec(), String::into_bytes);
        }
        let write = |kana: &[u8]| romaji::keys_for(&kana::hiragana(kana), &self.habits).map(String::into_bytes);
        let continued = || {
            let read = Typed::new(typed)?;
            let rest = write(guess.reading.strip_prefix(read.reading.as_slice())?)?;
            let keys = [&typed[..typed.len() - read.pending.len()], &rest].concat();
            // ん の n 1 つの後に母音が続くと、読みが変わる
            (clause::reading(&keys)? == guess.reading).then_some(keys)
        };
        continued().or_else(|| write(&guess.reading)).unwrap_or_else(|| typed.to_vec())
    }

    /// keys[start..] で始まり、それより長い語。安い順に count 個まで。読みそのものの語は、ふつうの変換の候補にあるので出さない。
    pub fn predict(&self, keys: &[u8], start: usize, context: Context, count: usize) -> Vec<Guess> {
        let typed = &keys[start..];
        let mut found: Vec<(i32, Guess)> = Vec::new();
        self.predict_japanese(typed, context, count, &mut found);
        self.predict_english(typed, context, &mut found);
        // 英単語の頭としても、ローマ字としても読めなければ、つづりの間違いとして直した形を出す
        if found.is_empty() || self.misspelled(typed) {
            found.extend(self.predict_spelled(typed));
        }
        for (_, g) in found.iter_mut().filter(|f| f.1.candidate.kind == Kind::English) {
            g.candidate.text = self.dressed(&g.candidate.text);
        }
        found.sort_by_key(|f| f.0);
        let mut seen = HashSet::new();
        found.into_iter().filter(|(_, g)| seen.insert(g.candidate.text.clone())).take(count).map(|f| f.1).collect()
    }

    /// 選ばなくても修飾を付ける語なら、付けた形 (Poincare → Poincaré)。
    pub(crate) fn dressed(&self, text: &str) -> String {
        self.accents().instant(text).unwrap_or_else(|| text.to_string())
    }

    /// 日本語としては読める打鍵で、つづりを直した英単語しか予測に出ないか (nokak → nowak)。
    pub(crate) fn only_respelled(&self, typed: &[u8]) -> bool {
        let mut found = Vec::new();
        self.predict_japanese(typed, Context::default(), 1, &mut found);
        self.predict_english(typed, Context::default(), &mut found);
        found.is_empty() && !self.misspelled(typed)
    }

    /// 前の語から、この品詞の語へつなぐコスト。
    pub(crate) fn connection(&self, context: Context, lid: u16) -> i32 {
        self.dict.connections(lid).cost(context.rid)
    }

    fn predict_japanese(&self, typed: &[u8], context: Context, count: usize, found: &mut Vec<(i32, Guess)>) {
        let Some(typed) = Typed::new(typed).filter(|t| t.len() >= MIN_KANA) else { return };
        let join = self.connection(context, NOUN);
        for w in self.listed_japanese(&typed).filter(|w| w.more > 0) {
            let score = listed_cost(&w, PER_NAME_KANA, PER_KANA) + join;
            found.push((score, Guess::japanese(w.text.to_string(), 0, w.reading.into_owned())));
        }
        // ほかは、辞書の句の木 (数学の語と名詞の並び) からだけ出す。辞書の語の木には、回転寿司・補助金 のような
        // 日常の語が多く、数学の語より前に出てしまう。句は名詞として前につなぐ。表記を作るのは、残ったものだけ
        let dicts: Vec<(&Dict, Trie)> = std::iter::once(&self.dict).chain(&self.extra).map(|d| (d, d.trie(Lang::Phrase))).collect();
        let mut scored: Vec<(i32, usize, u32)> = Vec::new();
        for (n, (_, phrases)) in dicts.iter().enumerate() {
            walk(phrases, typed.roots(phrases), EXTRA_KANA, |depth, e| scored.push((phrases.entries[e as usize].cost as i32 + PER_KANA * depth as i32 + join, n, e)));
        }
        scored.sort_unstable();
        let phrase = |(score, n, e): (i32, usize, u32)| {
            let (dict, phrases) = &dicts[n];
            let x = &phrases.entries[e as usize];
            // 語の番号は辞書ごとのもの。別の辞書の句は、番号の無い語にする
            let id = if n == 0 { x.id() } else { 0 };
            Phrase { score, cost: x.cost as i32, guess: Guess::japanese(dict.text(x).to_string(), id, phrases.reading(e)) }
        };
        let list: Vec<Phrase> = scored.into_iter().take(count * 2).map(phrase).collect();
        found.extend(list.iter().filter(|x| !list.iter().any(|longer| x.is_fragment_of(longer))).map(|x| (x.score, x.guess.clone())));
    }

    /// 英字だけの打鍵で、ローマ字 (打ちかけを含む) としても、英語の辞書の語の頭としても読めないか。
    pub(crate) fn misspelled(&self, typed: &[u8]) -> bool {
        let trie = self.dict.trie(Lang::English);
        typed.iter().all(u8::is_ascii_alphabetic) && Typed::new(typed).is_none() && trie.find(Trie::ROOT, typed.to_ascii_lowercase()).is_none()
    }

    /// つづりを直した形。打った全体に近い語が先、途中まで打った語が後 (grothendik・grotend → Grothendieck)。
    pub(crate) fn predict_spelled(&self, typed: &[u8]) -> Vec<(i32, Guess)> {
        let Some(text) = std::str::from_utf8(typed).ok().filter(|t| t.bytes().all(|c| c.is_ascii_alphabetic())) else { return Vec::new() };
        let whole = self.spellings(text, 3).into_iter().enumerate().map(|(i, t)| (i32::MIN + i as i32, t));
        let ahead = self.spelled_ahead(&text.to_ascii_lowercase()).into_iter();
        whole.chain(ahead.map(|(cost, t)| (cost, cased_like(typed, &t)))).map(|(cost, text)| (cost, Guess::english(text))).collect()
    }

    fn predict_english(&self, typed: &[u8], context: Context, found: &mut Vec<(i32, Guess)>) {
        if typed.len() < MIN_LETTERS || !is_spelling(typed) {
            return;
        }
        let lower = typed.to_ascii_lowercase();
        let join = self.connection(context, NOUN);
        let mut push = |text: &str, score: i32| found.push((score + join, Guess::english(cased_like(typed, text))));
        // かなに読めるつづり (tate・sato) は、全体を打っても日本語になるので、名前そのものも出す
        let hidden = reads_as_kana(&lower);
        for w in self.listed_english(&lower).filter(|w| w.more > 0 || (hidden && w.source != Source::Own)) {
            push(w.text, listed_cost(&w, PER_NAME_LETTER, PER_LETTER));
        }
        let trie = self.dict.trie(Lang::English);
        let root = trie.find(Trie::ROOT, lower).map(|node| (node, 0));
        walk(&trie, root, EXTRA_LETTERS, |depth, e| {
            let x = &trie.entries[e as usize];
            push(self.dict.text(x), x.cost as i32 + PER_LETTER * depth as i32);
        });
    }
}

/// 句の木の 1 語。
struct Phrase {
    score: i32,
    /// 語だけのコスト。
    cost: i32,
    guess: Guess,
}

impl Phrase {
    /// 長い語 longer の一部だけの切れ端か (FRAGMENT の説明)。
    fn is_fragment_of(&self, longer: &Phrase) -> bool {
        let (text, long) = (&self.guess.candidate.text, &longer.guess.candidate.text);
        let cheaper = (self.cost >= RARE && longer.cost + FRAGMENT <= self.cost) || (longer.cost - self.cost).abs() <= SAME_COUNT;
        cheaper && long.len() > text.len() && long.starts_with(text)
    }
}

/// 一覧の語のコスト。足す文字 1 つごとの分は、1 人の名前なら軽い。
fn listed_cost(w: &Listed, per_name: i32, per: i32) -> i32 {
    w.cost + (if w.source == Source::Name { per_name } else { per }) * w.more as i32
}

/// 節 roots (と、そこまでに足した文字の数) の下の語を、足す文字の少ない順に、limit 文字まで visit (足す文字の数, 語の番号) に渡す。
/// 読みそのものの語は渡さない。
fn walk(trie: &Trie, roots: impl IntoIterator<Item = (u32, usize)>, limit: usize, mut visit: impl FnMut(usize, u32)) {
    let mut scanned = 0;
    for (root, mut depth) in roots {
        let mut nodes = root..root + 1;
        while !nodes.is_empty() && depth <= limit && scanned < SCAN {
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
