//! 語と語のつなぎ。全体の変換 (decode.rs)・文節の候補 (clause.rs)・内訳の表示 (explain.rs) のどれも、ここでコストを決める。

use crate::dict::{has, Connections, Dict, Lang};
use crate::engine::{Context, Engine, Fixed, Kind, Pairs, Word};
use crate::lone::Edge;
use crate::near;
use crate::pos::{NOUN, NUMBER};
use crate::weights::Weights;
use crate::words::{Arc, Note, Surface};

/// 通れないつなぎのコスト。足しても i32 があふれない大きさ。
const CLOSED: i32 = 1_000_000;

/// 1 語を足すコストの内訳。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cost {
    /// 語そのもの。
    pub word: i32,
    /// 品詞のつながり。
    pub link: i32,
    /// 語の並びの規則 (区切りなしの英字・伸ばし棒・ハイフン)。
    pub rule: i32,
    /// 語の組 (関数 の 値)。
    pub pair: i32,
}

impl Cost {
    #[inline]
    pub fn total(&self) -> i32 {
        self.word + self.link + self.rule + self.pair
    }
}

/// `-` の読み方。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Mark {
    /// 伸ばし棒。
    Long,
    /// ハイフン。
    Dash,
}

/// 前の語の終わり。`-` の読み方を決めるときだけ見る。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Tail {
    /// 日本語の語ではない。
    Other,
    Japanese,
    /// 日本語の語で、後ろに伸ばし棒を付けられる。
    Stretches,
}

impl Tail {
    /// 伸ばし棒を付けられるのは、かなで終わる語。ん 1 字は、英字の n のことが多いので除く。
    pub fn of(kind: Kind, text: &str) -> Tail {
        match kind {
            Kind::Japanese if !matches!(text, "ん" | "ン") && text.ends_with(|c| matches!(c, 'ぁ'..='ん' | 'ァ'..='ヶ' | 'ー')) => Tail::Stretches,
            Kind::Japanese => Tail::Japanese,
            _ => Tail::Other,
        }
    }
}

/// 次の語から見た、直前の語の番号。
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Last {
    /// ひらがなだけの語と空白は飛ばして、その前の語を見る (関数 の 値)。
    Keep,
    Set(u32),
}

/// 次に足す語と、つなぎのコストに要るもの。前に来る道ごとに使い回す。
pub(crate) struct Step<'a> {
    arc: &'a Arc,
    pub mark: Option<Mark>,
    pub last: Last,
    /// 前の語の品詞ごとの、つながりのコスト。
    row: Connections<'a>,
    /// この語を安くする、前の語。
    pub pairs: Pairs<'a>,
    /// 式のすぐ後ろに置くときに足すコスト (math.rs)。ほとんどの語では 0。
    pub after_math: i32,
    /// 式の語の番号。
    tex: u32,
    /// この語の始まり (打鍵の位置)。
    start: usize,
}

impl Step<'_> {
    /// before の後ろにこの語を足すコストと、足した後の右端。
    #[inline]
    pub fn join(&self, w: &Weights, before: &Context, tail: Tail) -> (Cost, Context) {
        let arc = self.arc;
        let last = if let Last::Set(id) = self.last { id } else { before.last };
        if before.open_n && !arc.follows_open_n(self.start) {
            // ん と読んだ n の後は、英単語しか来ない
            return (Cost { rule: CLOSED, ..Cost::default() }, Context { rid: arc.rid, english: false, last, open_n: false, word: false, spaced: false, edge: Edge::Start });
        }
        if arc.kind == Kind::Space {
            // 空白は素通し: 前の語の品詞をそのまま次へ渡す。英単語の後の空白は、次も英単語になりやすい
            let spaced = before.word || before.spaced;
            return (Cost { word: arc.cost, ..Cost::default() }, Context { rid: before.rid, english: false, last, open_n: false, word: false, spaced, edge: Edge::Start });
        }
        if self.mark == Some(Mark::Long) && tail == Tail::Stretches {
            // 前の語の一部なので、前の語の品詞のまま次へ渡す
            return (Cost { rule: w.long, ..Cost::default() }, Context { rid: before.rid, english: false, last, open_n: false, word: false, spaced: false, edge: Edge::Start });
        }
        let english = arc.kind == Kind::English;
        let glued = if english && before.english { w.glued } else { 0 };
        let dash = if self.mark == Some(Mark::Dash) && tail != Tail::Other { w.dash } else { 0 };
        // 短い語 (nef とは の to) は、日本語の打鍵と重なりやすいので安くしない
        let spaced = if english && before.spaced && arc.end as usize >= self.start + 4 { w.spaced_english } else { 0 };
        let pair = -self.pairs.bonus(before.last);
        // かなの語は last を変えないので、品詞でも式のすぐ後ろか確かめる
        let on_math = if self.after_math != 0 && before.last == self.tex && matches!(before.rid, NOUN | NUMBER) { self.after_math } else { 0 };
        let word = english && arc.end as usize >= self.start + 3;
        let after = Context { rid: arc.rid, english, last, open_n: arc.note == Note::OpenN, word, spaced: false, edge: Edge::Start };
        (Cost { word: arc.cost, link: self.row.cost(before.rid), rule: glued + dash - spaced + on_math, pair }, after)
    }
}

impl Engine {
    /// 位置 start から arc の語を足す準備。
    pub(crate) fn step<'a>(&'a self, arc: &'a Arc, start: usize, keys: &[u8], fixed: &[Fixed]) -> Step<'a> {
        let plain = |dict: &Dict, e: u32| {
            let x = &dict.trie(Lang::Japanese).entries[e as usize];
            x.hiragana_only().unwrap_or_else(|| is_hiragana(dict.text(x)))
        };
        let last = match (arc.surface, &self.extra) {
            (Surface::System(e), _) => self.last_of(arc.kind, plain(&self.dict, e), arc.id, arc.rid),
            (Surface::Extra(e), Some(extra)) => self.last_of(arc.kind, plain(extra, e), arc.id, arc.rid),
            // かなだけかを見るのは、日本語の語だけ
            _ => self.last_of(arc.kind, arc.kind == Kind::Japanese && is_hiragana(&self.surface(arc, keys, start, fixed)), arc.id, arc.rid),
        };
        let pairs = match last {
            Last::Set(id) if arc.kind == Kind::Japanese => self.pairs(id),
            _ => Pairs::default(),
        };
        let after_math = self.math.as_ref().map_or(0, |m| m.after_math(arc, &keys[start..arc.end as usize], || self.surface(arc, keys, start, fixed)));
        Step { after_math, tex: self.dict.marks.tex, arc, mark: mark(arc, keys, start), last, row: self.dict.connections(arc.lid), pairs, start }
    }

    /// 語の並びを置いた後の、左側の文。
    pub fn context_after(&self, context: Context, words: &[Word]) -> Context {
        words.iter().fold(context, |c, w| {
            let last = if let Last::Set(id) = self.last_of(w.kind, is_hiragana(&w.text), w.id, w.rid) { id } else { c.last };
            let rid = if w.kind == Kind::Space { c.rid } else { w.rid };
            let spaced = w.kind == Kind::Space && (c.word || c.spaced);
            let word = w.kind == Kind::English && w.end >= w.start + 3;
            Context { rid, english: w.kind == Kind::English, last, open_n: false, word, spaced, edge: Edge::Start }
        })
    }

    fn last_of(&self, kind: Kind, hiragana: bool, id: u32, rid: u16) -> Last {
        let marks = self.dict.marks;
        match kind {
            // 数としてつなぐ 1 字 (p進) は、文章では $p$ と書かれるので式と同じ
            Kind::English if rid == NUMBER => Last::Set(marks.tex),
            Kind::Japanese if hiragana => Last::Keep,
            Kind::Japanese if id != 0 && has(self.dict.pairs(id), marks.skip) => Last::Keep,
            Kind::Japanese => Last::Set(id),
            Kind::Space => Last::Keep,
            Kind::Tex => Last::Set(marks.tex),
            Kind::Number => Last::Set(marks.number),
            Kind::English => Last::Set(marks.english),
            Kind::Symbol | Kind::Pending => Last::Set(0),
        }
    }
}

/// `-` を、前の語によって読み分けるもの。
fn mark(arc: &Arc, keys: &[u8], i: usize) -> Option<Mark> {
    if keys[i] != b'-' || arc.end as usize != i + 1 {
        return None;
    }
    match arc.surface {
        Surface::Kana(_) if !near::subtracts(keys, i) => Some(Mark::Long),
        Surface::Symbol => Some(Mark::Dash),
        _ => None,
    }
}

fn is_hiragana(text: &str) -> bool {
    text.chars().all(|c| matches!(c, 'ぁ'..='ん' | 'ー'))
}
