//! 途中まで打ったもの。予測 (predict.rs と foresee.rs) が、それで始まる語を探すのに使う。

use crate::dict::Trie;
use crate::engine::{Engine, Kind};
use crate::names::Name;
use crate::{kana, romaji};
use std::borrow::Cow;

/// 途中まで打った読み。
pub(crate) struct Typed<'a> {
    /// 読み切れるかな。
    pub reading: Vec<u8>,
    /// 最後の、打ちかけのローマ字 (kyouhenk の k)。無ければ空。
    pub pending: &'a [u8],
}

impl<'a> Typed<'a> {
    /// 途中に、かなに読めない打鍵があれば None。
    pub fn new(keys: &'a [u8]) -> Option<Typed<'a>> {
        let (mut reading, mut i) = (Vec::new(), 0);
        while i < keys.len() {
            let Some(step) = romaji::longest(keys, i) else { break };
            reading.extend_from_slice(step.kana);
            i = step.end;
        }
        let pending = &keys[i..];
        (pending.is_empty() || romaji::is_pending(pending)).then_some(Typed { reading, pending })
    }

    /// かなの数。打ちかけも 1 つと数える。
    pub fn len(&self) -> usize {
        self.reading.len() + usize::from(!self.pending.is_empty())
    }

    /// 読み key がこれで始まるなら、まだ打っていないかなの数。
    fn rest(&self, key: &[u8]) -> Option<usize> {
        let rest = key.strip_prefix(self.reading.as_slice())?;
        let fits = self.pending.is_empty() || (1..=rest.len().min(3)).any(|n| romaji::may_begin(self.pending, &rest[..n]));
        fits.then_some(rest.len())
    }

    /// 木の中で、これで始まる語を探し始める節と、そこまでに足したかなの数。
    pub fn roots(&self, trie: &Trie) -> Vec<(u32, usize)> {
        let Some(node) = trie.find(Trie::ROOT, self.reading.iter().copied()) else { return Vec::new() };
        if self.pending.is_empty() { vec![(node, 0)] } else { self.endings(trie, node) }
    }

    /// node の下で、打ちかけを打ち続けるとなりうるかなの節と、その深さ。
    pub fn endings(&self, trie: &Trie, node: u32) -> Vec<(u32, usize)> {
        let at = |kana: Vec<u8>| Some((trie.find(node, kana.iter().copied())?, kana.len()));
        romaji::endings(self.pending).into_iter().filter_map(at).collect()
    }
}

/// 打ちかけを残さず、かなに読めるか。こういうつづり (tate) は、全体を打っても日本語になる。
pub(crate) fn reads_as_kana(keys: &[u8]) -> bool {
    Typed::new(keys).is_some_and(|t| t.pending.is_empty())
}

/// 英単語のつづりか。ハイフンでつないだもの (cauchy-r) でもよい。
pub(crate) fn is_spelling(keys: &[u8]) -> bool {
    keys.first().is_some_and(u8::is_ascii_alphabetic) && keys.iter().all(|c| c.is_ascii_alphabetic() || *c == b'-')
}

/// 大文字で打ち始めていれば、英単語の頭を大文字にする。
pub(crate) fn cased_like(keys: &[u8], word: &str) -> String {
    if keys[0].is_ascii_uppercase() { word[..1].to_ascii_uppercase() + &word[1..] } else { word.to_string() }
}

/// 一覧の語の出どころ。
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Source {
    /// 自分の語 (words.tsv)。
    Own,
    /// 1 人の名前 (names.tsv)。
    Name,
    /// 2 人以上の名前 (Riemann-Roch)。並び方は、ふつうの語と同じに扱う。
    Names,
}

/// 辞書の木に入っていない、一覧の語。自分の語 (words.tsv) と名前 (names.tsv)。
pub(crate) struct Listed<'a> {
    pub kind: Kind,
    pub text: &'a str,
    pub cost: i32,
    /// 日本語なら全体の読み。英語なら空。
    pub reading: Cow<'a, [u8]>,
    /// まだ打っていないかな・英字の数。
    pub more: usize,
    pub source: Source,
}

fn named(name: &Name) -> Source {
    if name.single { Source::Name } else { Source::Names }
}

impl Engine {
    /// 打った読みで始まる一覧の語。打ち終えたもの (more が 0) も含む。
    pub(crate) fn listed_japanese<'a>(&'a self, typed: &'a Typed) -> impl Iterator<Item = Listed<'a>> {
        let kind = Kind::Japanese;
        let source = Source::Own;
        let own = self.user.words.iter().filter_map(move |w| {
            let reading = kana::encode(&w.reading)?;
            Some(Listed { kind, text: &w.text, cost: w.cost, more: typed.rest(&reading)?, reading: reading.into(), source })
        });
        let names = self.names().japanese.iter().filter_map(move |n| {
            Some(Listed { kind, text: &n.text, cost: n.cost, more: typed.rest(&n.key)?, reading: n.key.as_slice().into(), source: named(n) })
        });
        own.chain(names)
    }

    /// 英字 lower (小文字) で始まる一覧の語。打ち終えたものも含む。
    pub(crate) fn listed_english<'a>(&'a self, lower: &'a [u8]) -> impl Iterator<Item = Listed<'a>> {
        let own = self.user.english.iter().map(|(word, cost)| (word.as_bytes(), word.as_str(), *cost, Source::Own));
        let names = self.names().english.iter().map(|n| (n.key.as_slice(), n.text.as_str(), n.cost, named(n)));
        own.chain(names).filter(move |(key, ..)| key.starts_with(lower)).map(move |(key, text, cost, source)| Listed {
            kind: Kind::English,
            text,
            cost,
            reading: Cow::Borrowed(&[]),
            more: key.len() - lower.len(),
            source,
        })
    }
}
