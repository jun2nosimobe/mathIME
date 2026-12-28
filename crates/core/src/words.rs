//! 打鍵の各位置から始まる語を、日本語・英語・数式・記号のどれも区別せずに並べる。
//! 数学のモードだけの語 (TeX、数としてつなぐ英字、式の文字、修飾付きの語) は math.rs が決める。

use crate::dict::{extra_id, Dict, Lang, Trie};
use crate::engine::{Engine, Fixed, Kind};
use crate::pos::{NOUN, NUMBER};
use crate::symbols::{symbol, symbol_id};
use crate::weights::Weights;
use crate::{kana, letters, math, near, romaji};
use std::collections::BTreeMap;

/// 語の出どころ。内訳を見せるときに使う。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    Dictionary,
    /// words.tsv の、自分の語。
    Own,
    /// 辞書に無いかな。
    Kana,
    English,
    /// 英単語をつなげた語。
    Compound,
    /// 辞書に無い英字の列。
    Unknown,
    /// 記号の隣の、1 字だけの母音。
    Variable,
    /// 母音の前の n 1 つを ん と読んだ語。次は英単語に限る (平面or)。
    OpenN,
    /// 修飾付きの語を、付けずに打ったもの。
    Accented,
    Math,
    /// 数を表す式。
    Count,
    Number,
    Symbol,
    Space,
    Pending,
    Fixed,
}

#[derive(Clone, Copy)]
pub(crate) enum Surface {
    System(u32),
    /// 足す辞書 (Engine::extra) の語。
    Extra(u32),
    User(u32),
    /// 打ったとおり。
    Raw,
    /// 辞書に無いかな (打鍵 1 つ分。余りは 0)。
    Kana([u8; 2]),
    Symbol,
    Fixed(u32),
}

#[derive(Clone, Copy)]
pub(crate) struct Arc {
    pub end: u32,
    pub cost: i32,
    pub lid: u16,
    pub rid: u16,
    pub kind: Kind,
    pub surface: Surface,
    pub id: u32,
    pub note: Note,
}

impl Arc {
    /// 母音の前の n を ん と読んだ語 (Note::OpenN) の後に来られるか。辞書にある 2 字以上の英単語だけ。
    #[inline]
    pub fn follows_open_n(&self, start: usize) -> bool {
        self.kind == Kind::English && matches!(self.note, Note::English | Note::Compound) && self.end as usize >= start + 2
    }
}

/// 日本語の語の木をたどっている場所。その先に語が無くなった木は None。
#[derive(Clone, Copy)]
struct At {
    /// 辞書と、足す辞書 (Engine::word_dicts の順)。
    dicts: [Option<u32>; 2],
    user: Option<u32>,
}

impl Engine {
    /// 日本語の語を引く辞書。
    fn word_dicts(&self) -> [Option<&Dict>; 2] {
        [Some(&self.dict), self.extra.as_ref()]
    }

    /// 辞書の節で終わる語 (コスト・品詞・表記の出どころ・番号)。
    fn words_at(&self, dicts: [Option<u32>; 2], mut found: impl FnMut(i32, u16, u16, Surface, u32)) {
        for (n, dict) in self.word_dicts().into_iter().enumerate() {
            let (Some(dict), Some(node)) = (dict, dicts[n]) else { continue };
            let trie = dict.trie(Lang::Japanese);
            for e in trie.entries_at(node) {
                let x = &trie.entries[e as usize];
                let (surface, id) = if n == 0 { (Surface::System(e), x.id()) } else { (Surface::Extra(e), extra_id(x)) };
                found(x.cost as i32, x.lid, x.rid, surface, id);
            }
        }
    }

    pub(crate) fn surface(&self, arc: &Arc, keys: &[u8], start: usize, fixed: &[Fixed]) -> String {
        let raw = || String::from_utf8_lossy(&keys[start..arc.end as usize]).into_owned();
        match arc.surface {
            Surface::System(e) => self.dict.japanese_text(e).into_owned(),
            Surface::Extra(e) => self.extra.as_ref().map_or_else(raw, |d| d.japanese_text(e).into_owned()),
            Surface::User(w) => self.user.words[w as usize].text.clone(),
            Surface::Raw if matches!(arc.note, Note::English | Note::Accented | Note::Compound | Note::Unknown) => {
                let raw = raw();
                let cased = || matches!(arc.note, Note::English | Note::Accented).then(|| self.cased(&raw)).flatten();
                // TeX で修飾を付けている (\'etale) なら、二重に付けない
                let marked = start >= 2 && keys[start - 2] == b'\\' && keys[start - 1].is_ascii_punctuation();
                let accented = if marked { None } else { self.accents().instant(&raw) };
                accented.or_else(cased).unwrap_or(raw)
            }
            Surface::Raw => raw(),
            Surface::Kana(c) => kana::hiragana(if c[1] == 0 { &c[..1] } else { &c }),
            Surface::Symbol => symbol(keys[start], &self.half_width).to_string(),
            Surface::Fixed(f) => fixed[f as usize].text.clone(),
        }
    }

    /// 小文字だけで打った 3 字以上の英単語を、辞書の形にする (iwasawa → Iwasawa)。大文字を混ぜて打ったら、打ったとおり。
    /// 修飾付きの語 (Künneth) は、頭だけ大文字にする (kunneth → Kunneth)。修飾を付けた形は候補に出る。
    fn cased(&self, typed: &str) -> Option<String> {
        if typed.len() < 3 || !typed.bytes().all(|c| c.is_ascii_lowercase()) {
            return None;
        }
        let trie = self.dict.trie(Lang::English);
        let node = trie.find(Trie::ROOT, typed.bytes());
        let texts: Vec<&str> = node.map(|x| trie.entries_at(x).map(|e| self.dict.text(&trie.entries[e as usize])).collect()).unwrap_or_default();
        if let Some(&text) = texts.first() {
            // 打ったとおりの小文字の語もあり、違いが頭の 1 字だけでなければ、別の語 (lvert と lVert)
            let other = texts.contains(&typed) && text[1..] != typed[1..];
            if text != typed && text.eq_ignore_ascii_case(typed) && !other {
                return Some(text.to_string());
            }
        }
        let forms = self.accents().forms(typed);
        forms.iter().any(|w| w.starts_with(char::is_uppercase)).then(|| typed[..1].to_ascii_uppercase() + &typed[1..])
    }

    /// 英語の辞書にある語か (大文字小文字は見ない)。
    pub(crate) fn is_english_word(&self, text: &str) -> bool {
        let trie = self.dict.trie(Lang::English);
        trie.find(Trie::ROOT, text.to_ascii_lowercase().into_bytes()).is_some_and(|x| trie.entries_at(x).next().is_some())
    }

    /// 位置 i から始まる語をすべて並べる。limit を越える語は出さない。
    pub(crate) fn arcs(&self, keys: &[u8], i: usize, limit: usize, fin: bool, out: &mut Vec<Arc>) {
        self.literals(keys, i, limit, out);
        self.japanese(keys, i, limit, fin, out);
        if !fin && limit == keys.len() && romaji::is_pending(&keys[i..]) {
            let (end, cost) = (limit as u32, self.weights.pending);
            out.push(Arc { end, cost, lid: NOUN, rid: NOUN, kind: Kind::Pending, surface: Surface::Raw, id: 0, note: Note::Pending });
        }
    }

    fn japanese(&self, keys: &[u8], i: usize, limit: usize, fin: bool, out: &mut Vec<Arc>) {
        let tries = self.word_dicts().map(|d| d.map(|d| d.trie(Lang::Japanese)));
        let mut stack = vec![(At { dicts: tries.map(|t| t.map(|_| Trie::ROOT)), user: Some(0) }, i, 0i32)];
        while let Some((at, p, extra)) = stack.pop() {
            if p >= limit {
                continue;
            }
            if p > i {
                self.open_n(keys, p, limit, at, extra, out);
            }
            romaji::steps(keys, p, fin, self.weights.single_n, &self.habits, |step| {
                if step.end > limit {
                    return;
                }
                let mut dicts = at.dicts;
                for (node, trie) in dicts.iter_mut().zip(&tries) {
                    *node = node.zip(*trie).and_then(|(s, trie)| step.kana.iter().try_fold(s, |s, &k| trie.child(s, k)));
                }
                let user = at.user.and_then(|u| step.kana.iter().try_fold(u, |u, &k| self.user.child(u, k)));
                let (end, extra) = (step.end as u32, extra + step.cost);
                let mut push = |cost: i32, lid, rid, surface, id, note| out.push(Arc { end, cost: cost + extra, lid, rid, kind: Kind::Japanese, surface, id, note });
                let mut known = false;
                self.words_at(dicts, |cost, lid, rid, surface, id| {
                    known = true;
                    push(cost, lid, rid, surface, id, Note::Dictionary);
                });
                for &w in user.map(|u| self.user.words_at(u)).into_iter().flatten() {
                    push(self.user.words[w as usize].cost, NOUN, NOUN, Surface::User(w), 0, Note::Own);
                }
                known |= user.is_some_and(|u| !self.user.words_at(u).is_empty());
                if p == i && (!known || step.kana == [kana::LONG]) {
                    let k = [step.kana[0], step.kana.get(1).copied().unwrap_or(0)];
                    push(self.weights.unknown_kana * step.kana.len() as i32, NOUN, NOUN, Surface::Kana(k), 0, Note::Kana);
                }
                if dicts != [None; 2] || user.is_some() {
                    stack.push((At { dicts, user }, step.end, extra));
                }
            });
        }
    }

    /// 母音の前の n 1 つを ん と読んで、ここで終わる語 (heimenor の 平面)。ふつうは なにぬねの と読むので、
    /// 次が英単語のときだけ使えるようにする (Context::open_n)。かに を 缶+i と読まないように、英単語は 2 字以上。
    fn open_n(&self, keys: &[u8], p: usize, limit: usize, at: At, extra: i32, out: &mut Vec<Arc>) {
        let vowel = |k: Option<&u8>| k.is_some_and(|c| b"aiueo".contains(c));
        if keys[p] != b'n' || !vowel(keys.get(p + 1)) || !keys.get(p + 2).is_some_and(u8::is_ascii_lowercase) || p + 3 > limit {
            return;
        }
        let end = p as u32 + 1;
        let cost = extra + self.weights.open_n;
        let mut dicts = at.dicts;
        for (node, dict) in dicts.iter_mut().zip(self.word_dicts()) {
            *node = node.zip(dict).and_then(|(s, dict)| dict.trie(Lang::Japanese).child(s, kana::N));
        }
        self.words_at(dicts, |word, lid, rid, surface, id| out.push(Arc { end, cost: word + cost, lid, rid, kind: Kind::Japanese, surface, id, note: Note::OpenN }));
        if let Some(u) = at.user.and_then(|u| self.user.child(u, kana::N)) {
            for &w in self.user.words_at(u) {
                out.push(Arc { end, cost: self.user.words[w as usize].cost + cost, lid: NOUN, rid: NOUN, kind: Kind::Japanese, surface: Surface::User(w), id: 0, note: Note::OpenN });
            }
        }
    }

    fn literals(&self, keys: &[u8], i: usize, limit: usize, out: &mut Vec<Arc>) {
        let c = keys[i];
        if self.math.as_ref().is_some_and(|m| self.tex(m, keys, i, limit, out)) {
            return;
        }
        let mut push = |end: usize, cost: i32, id: u16, kind: Kind, surface: Surface, note: Note| {
            if end <= limit {
                // 数としてつなぐ 1 字 (p進)。前は、ほかの英字と同じ
                let rid = if note == Note::Count { NUMBER } else { id };
                out.push(Arc { end: end as u32, cost, lid: id, rid, kind, surface, id: 0, note });
            }
        };
        match c {
            b'0'..=b'9' => push(number_end(keys, i), 0, NUMBER, Kind::Number, Surface::Raw, Note::Number),
            b' ' => push(i + 1, 0, 0, Kind::Space, Surface::Raw, Note::Space),
            _ if !c.is_ascii_alphabetic() => {
                let (id, cost) = symbol_id(c);
                push(i + 1, cost, id, Kind::Symbol, Surface::Symbol, Note::Symbol);
            }
            _ => self.english(keys, i, &mut |end, cost, note| push(end, cost, NOUN, Kind::English, Surface::Raw, note)),
        }
    }

    /// 英字 1 つから始まる語を、すべて push (終わり, コスト, 出どころ) に渡す。
    fn english(&self, keys: &[u8], i: usize, push: &mut impl FnMut(usize, i32, Note)) {
        if let Some(m) = self.math.as_ref().filter(|_| math::variable(keys, i)) {
            push(i + 1, m.weights.variable, Note::Variable);
        }
        let capital = if keys[i].is_ascii_uppercase() { self.weights.capital } else { 0 };
        self.dictionary_english(keys, i, capital, push);
        self.listed_words(keys, i, capital, push);
        self.unknown_english(keys, i, capital, push);
    }

    /// 位置 from から読める英語の辞書の語。その終わりと、いちばん安いコスト。短いものから。
    fn english_ends<'a>(&'a self, keys: &'a [u8], from: usize) -> impl Iterator<Item = (usize, i32)> + 'a {
        let trie = self.dict.trie(Lang::English);
        let mut node = Trie::ROOT;
        let nodes = keys[from..].iter().map_while(move |c| {
            node = trie.child(node, c.to_ascii_lowercase())?;
            Some(node)
        });
        nodes.enumerate().filter_map(move |(n, node)| Some((from + n + 1, trie.entries[trie.entries_at(node).next()? as usize].cost as i32)))
    }

    /// 辞書の英単語と、それをつないだ語 (well-defined、welldefined)。
    fn dictionary_english(&self, keys: &[u8], i: usize, capital: i32, push: &mut impl FnMut(usize, i32, Note)) {
        let w = &self.weights;
        // (次の部分の始まり, ハイフンなしでつないだか) ごとの、そこまでのいちばん安いコスト。
        // 前から順に 1 度ずつ見る。分け方をすべて試すと、長くつないだ語で計算が終わらなくなる
        let mut parts = BTreeMap::from([((i, false), w.english + capital)]);
        while let Some(((start, bare), before)) = parts.pop_first() {
            let mut part = |at: (usize, bool), cost: i32| {
                let best = parts.entry(at).or_insert(cost);
                *best = cost.min(*best);
            };
            for (j, word) in self.english_ends(keys, start) {
                let long = j - start >= 4;
                if bare && !long {
                    continue;
                }
                let cost = before + word;
                push(j, cost + self.favour(keys, i, j), if start == i { Note::English } else { Note::Compound });
                if keys.get(j) == Some(&b'-') && keys.get(j + 1).is_some_and(u8::is_ascii_alphabetic) {
                    part((j + 1, false), cost);
                } else if long {
                    part((j, true), cost + w.compound);
                }
            }
        }
    }

    /// 自分の英単語と、修飾を付けずに打った修飾付きの語 (kunneth)。
    fn listed_words(&self, keys: &[u8], i: usize, capital: i32, push: &mut impl FnMut(usize, i32, Note)) {
        let own = self.user.english.iter().map(|(word, cost)| (word, *cost, Note::Own));
        let accented = self.math.iter().flat_map(|m| m.accents.words.iter().map(|word| (word, m.weights.accented, Note::Accented)));
        for (word, cost, note) in own.chain(accented) {
            let j = i + word.len();
            if keys.get(i..j).is_some_and(|k| k.eq_ignore_ascii_case(word.as_bytes())) {
                push(j, self.weights.english + cost + capital + self.favour(keys, i, j), note);
            }
        }
    }

    /// 辞書に無い英字の列 (LoRA)。どの長さでも読めるが、切り方のおかしいものは高くする。
    fn unknown_english(&self, keys: &[u8], i: usize, capital: i32, push: &mut impl FnMut(usize, i32, Note)) {
        let w = &self.weights;
        let odd = OddEnds::new(self, keys, i);
        let mut j = i;
        let (mut letters, mut before) = (0, letters::START);
        while let Some(&c) = keys.get(j) {
            let inside = matches!(c, b'-' | b'\'') && j > i && keys.get(j + 1).is_some_and(|c| c.is_ascii_alphabetic());
            if !c.is_ascii_alphanumeric() && !inside {
                break;
            }
            j += 1;
            let (cost, next) = self.letters.next(before, c);
            (letters, before) = (letters + cost, next);
            let cost = w.unknown + letters + self.letters.end(before) + capital * 2 + self.favour(keys, i, j) + odd.cost(w, keys, j);
            push(j, cost, Note::Unknown);
            if let Some(m) = self.math.as_ref().filter(|_| j == i + 1 && c.is_ascii_lowercase()) {
                push(j, cost + m.weights.letter, Note::Count);
            }
        }
    }

    /// 英字のつもりで打ったと見て、安くする分。
    fn favour(&self, keys: &[u8], i: usize, j: usize) -> i32 {
        if self.favoured(keys, i, j) { self.weights.delimited } else { 0 }
    }

    /// 隣の打鍵から、英字のつもりで打ったと見るか。
    pub(crate) fn favoured(&self, keys: &[u8], i: usize, j: usize) -> bool {
        let math = self.math.as_ref();
        (near::delimited(keys, i, j) || math.is_some_and(|m| m.favours(keys, i, j))) && !math.is_some_and(|m| m.disfavours(keys, i, j))
    }
}

/// 辞書に無い英字 1 語と見るには、切り方がおかしい終わりの位置。辞書の英単語との重なり方で決める。
struct OddEnds {
    /// 始まりから読める、いちばん長い辞書の英単語の終わり。残りが助詞なら、助詞まで含めている (LoRAto)。
    known: Option<usize>,
    /// 助詞の後に、4 字以上の辞書の英単語が続く所 (gasection)。
    after_particle: Vec<usize>,
    /// 前から始まる辞書の英単語が終わる所。その後ろ半分の切れ端になる (notes の tes)。
    fragment: Vec<usize>,
}

impl OddEnds {
    fn new(engine: &Engine, keys: &[u8], i: usize) -> OddEnds {
        let ends = |from: usize, least: usize| engine.english_ends(keys, from).map(|e| e.0).filter(move |&j| j >= least);
        let particles = [i + 2, i + 4].into_iter().filter(|&p| keys.get(i..p).is_some_and(particles));
        // 前へは 12 字まで見る
        let heads = (i.saturating_sub(12)..i).filter(|&h| keys[h..i].iter().all(u8::is_ascii_alphabetic));
        OddEnds {
            known: ends(i, i + 2).last(),
            after_particle: particles.flat_map(|p| ends(p, p + 4)).collect(),
            fragment: heads.flat_map(|h| ends(h, i + 1)).collect(),
        }
    }

    /// j で終わる英字の列に足すコスト。
    fn cost(&self, w: &Weights, keys: &[u8], j: usize) -> i32 {
        let with_particle = self.known.is_some_and(|k| k < j && particles(&keys[k..j])) || self.after_particle.contains(&j);
        (if with_particle { w.particle_tail } else { 0 }) + (if self.fragment.contains(&j) { w.fragment } else { 0 })
    }
}

fn number_end(keys: &[u8], i: usize) -> usize {
    let digit = |j: usize| keys.get(j).is_some_and(u8::is_ascii_digit);
    let mut j = i;
    while digit(j) || (keys.get(j) == Some(&b'.') && digit(j + 1)) {
        j += 1;
    }
    j
}

/// 助詞 1 つか 2 つの打鍵 (to・toha・deha・nimo …)。
fn particles(keys: &[u8]) -> bool {
    const ONE: [&[u8]; 10] = [b"to", b"ha", b"de", b"ga", b"no", b"ni", b"wo", b"mo", b"ka", b"ya"];
    match keys.len() {
        2 => ONE.contains(&keys),
        4 => ONE.contains(&&keys[..2]) && ONE.contains(&&keys[2..]),
        _ => false,
    }
}
