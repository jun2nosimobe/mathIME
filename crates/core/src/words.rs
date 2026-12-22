//! 打鍵の各位置から始まる語を、日本語・英語・数式・記号のどれも区別せずに並べる。

use crate::dict::{Lang, Trie};
use crate::engine::{Engine, Fixed, Kind};
use crate::pos::{NOUN, NUMBER, SYMBOL};
use crate::symbols::{symbol, symbol_id};
use crate::tex::{command_end, math_end};
use crate::{kana, letters, near, romaji};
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

impl Engine {
    pub(crate) fn surface(&self, arc: &Arc, keys: &[u8], start: usize, fixed: &[Fixed]) -> String {
        let raw = || String::from_utf8_lossy(&keys[start..arc.end as usize]).into_owned();
        match arc.surface {
            Surface::System(e) => self.dict.japanese_text(e).into_owned(),
            Surface::User(w) => self.user.words[w as usize].text.clone(),
            Surface::Raw if matches!(arc.note, Note::English | Note::Accented) => {
                let raw = raw();
                self.cased(&raw).unwrap_or(raw)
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
        let node = typed.bytes().try_fold(Trie::ROOT, |x, c| trie.child(x, c));
        let texts: Vec<&str> = node.map(|x| trie.entries_at(x).map(|e| self.dict.text(&trie.entries[e as usize])).collect()).unwrap_or_default();
        if let Some(&text) = texts.first() {
            // 打ったとおりの小文字の語もあり、違いが頭の 1 字だけでなければ、別の語 (lvert と lVert)
            let other = texts.contains(&typed) && text[1..] != typed[1..];
            if text != typed && text.eq_ignore_ascii_case(typed) && !other {
                return Some(text.to_string());
            }
        }
        let forms = self.accents.forms(typed);
        forms.iter().any(|w| w.starts_with(char::is_uppercase)).then(|| typed[..1].to_ascii_uppercase() + &typed[1..])
    }

    /// 英語の辞書にある語か (大文字小文字は見ない)。
    pub(crate) fn is_english_word(&self, text: &str) -> bool {
        let trie = self.dict.trie(Lang::English);
        text.bytes().try_fold(Trie::ROOT, |x, c| trie.child(x, c.to_ascii_lowercase())).is_some_and(|x| trie.entries_at(x).next().is_some())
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
        let trie = self.dict.trie(Lang::Japanese);
        let mut stack = vec![(Some(Trie::ROOT), Some(0u32), i, 0i32)];
        while let Some((system, user, p, extra)) = stack.pop() {
            if p >= limit {
                continue;
            }
            if p > i {
                self.open_n(keys, p, limit, (system, user), extra, out);
            }
            romaji::steps(keys, p, fin, self.weights.single_n, &self.habits, |step| {
                if step.end > limit {
                    return;
                }
                let system = system.and_then(|s| step.kana.iter().try_fold(s, |s, &k| trie.child(s, k)));
                let user = user.and_then(|u| step.kana.iter().try_fold(u, |u, &k| self.user.child(u, k)));
                let (end, extra) = (step.end as u32, extra + step.cost);
                let mut push = |cost: i32, lid, rid, surface, id, note| out.push(Arc { end, cost: cost + extra, lid, rid, kind: Kind::Japanese, surface, id, note });
                for e in system.map(|s| trie.entries_at(s)).into_iter().flatten() {
                    let x = &trie.entries[e as usize];
                    push(x.cost as i32, x.lid, x.rid, Surface::System(e), x.id(), Note::Dictionary);
                }
                for &w in user.map(|u| self.user.words_at(u)).into_iter().flatten() {
                    push(self.user.words[w as usize].cost, NOUN, NOUN, Surface::User(w), 0, Note::Own);
                }
                let known = system.is_some_and(|s| !trie.entries_at(s).is_empty()) || user.is_some_and(|u| !self.user.words_at(u).is_empty());
                if p == i && (!known || step.kana == [kana::LONG]) {
                    let k = [step.kana[0], step.kana.get(1).copied().unwrap_or(0)];
                    push(self.weights.unknown_kana * step.kana.len() as i32, NOUN, NOUN, Surface::Kana(k), 0, Note::Kana);
                }
                if system.is_some() || user.is_some() {
                    stack.push((system, user, step.end, extra));
                }
            });
        }
    }

    /// 母音の前の n 1 つを ん と読んで、ここで終わる語 (heimenor の 平面)。ふつうは なにぬねの と読むので、
    /// 次が英単語のときだけ使えるようにする (Context::open_n)。かに を 缶+i と読まないように、英単語は 2 字以上。
    fn open_n(&self, keys: &[u8], p: usize, limit: usize, at: (Option<u32>, Option<u32>), extra: i32, out: &mut Vec<Arc>) {
        let vowel = |k: Option<&u8>| k.is_some_and(|c| b"aiueo".contains(c));
        if keys[p] != b'n' || !vowel(keys.get(p + 1)) || !keys.get(p + 2).is_some_and(u8::is_ascii_lowercase) || p + 3 > limit {
            return;
        }
        let trie = self.dict.trie(Lang::Japanese);
        let end = p as u32 + 1;
        let cost = extra + self.weights.open_n;
        if let Some(s) = at.0.and_then(|s| trie.child(s, kana::N)) {
            for e in trie.entries_at(s) {
                let x = &trie.entries[e as usize];
                out.push(Arc { end, cost: x.cost as i32 + cost, lid: x.lid, rid: x.rid, kind: Kind::Japanese, surface: Surface::System(e), id: x.id(), note: Note::OpenN });
            }
        }
        if let Some(u) = at.1.and_then(|u| self.user.child(u, kana::N)) {
            for &w in self.user.words_at(u) {
                out.push(Arc { end, cost: self.user.words[w as usize].cost + cost, lid: NOUN, rid: NOUN, kind: Kind::Japanese, surface: Surface::User(w), id: 0, note: Note::OpenN });
            }
        }
    }

    fn literals(&self, keys: &[u8], i: usize, limit: usize, out: &mut Vec<Arc>) {
        let c = keys[i];
        if c == b'$' {
            let end = math_end(keys, i).0;
            // 数を表す式の後ろは、数の後ろと同じにもつなぐ ($1$つ目、$n$個)。前は、ほかの式と同じ
            if let Some(cost) = self.count(&keys[i..end]).filter(|_| end <= limit) {
                out.push(Arc { end: end as u32, cost, lid: NOUN, rid: NUMBER, kind: Kind::Tex, surface: Surface::Raw, id: 0, note: Note::Count });
            }
        }
        let mut counted = Vec::new();
        let mut push = |end: usize, cost: i32, id: u16, kind: Kind, surface: Surface, note: Note| {
            if end <= limit {
                out.push(Arc { end: end as u32, cost, lid: id, rid: id, kind, surface, id: 0, note });
            }
        };
        match c {
            b'$' => {
                let (end, closed) = math_end(keys, i);
                push(end, 0, NOUN, Kind::Tex, Surface::Raw, Note::Math);
                if !closed {
                    push(i + 1, self.weights.open_math, SYMBOL, Kind::Symbol, Surface::Symbol, Note::Symbol);
                }
            }
            b'\\' => push(command_end(keys, i), 0, NOUN, Kind::Tex, Surface::Raw, Note::Math),
            b'0'..=b'9' => push(number_end(keys, i), 0, NUMBER, Kind::Number, Surface::Raw, Note::Number),
            b' ' => push(i + 1, 0, 0, Kind::Space, Surface::Raw, Note::Space),
            _ if !c.is_ascii_alphabetic() => {
                let (id, cost) = symbol_id(c);
                push(i + 1, cost, id, Kind::Symbol, Surface::Symbol, Note::Symbol);
            }
            _ => self.english(keys, i, &mut |end, cost, note| {
                if note == Note::Count {
                    counted.push((end, cost));
                } else {
                    push(end, cost, NOUN, Kind::English, Surface::Raw, note)
                }
            }),
        }
        // 数としてつなぐ 1 字 (p進)。前は、ほかの英字と同じ
        for (end, cost) in counted.into_iter().filter(|&(end, _)| end <= limit) {
            out.push(Arc { end: end as u32, cost, lid: NOUN, rid: NUMBER, kind: Kind::English, surface: Surface::Raw, id: 0, note: Note::Count });
        }
    }

    /// 式を数と見るコスト。等式や関係の式は、数ではない。
    fn count(&self, math: &[u8]) -> Option<i32> {
        let inner = math.strip_prefix(b"$")?.strip_suffix(b"$").unwrap_or(&math[1..]);
        if !inner.is_empty() && inner.iter().all(|c| c.is_ascii_digit() || *c == b'.') {
            return Some(self.weights.digits);
        }
        let plain = !inner.is_empty() && inner.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"+-^_{}() ".contains(c));
        plain.then_some(self.weights.letters)
    }

    fn english(&self, keys: &[u8], i: usize, push: &mut impl FnMut(usize, i32, Note)) {
        let w = &self.weights;
        let capital = if keys[i].is_ascii_uppercase() { w.capital } else { 0 };
        let trie = self.dict.trie(Lang::English);
        // 英字のつもりで打ったと見て、安くする分
        let favour = |j: usize| if self.favoured(keys, i, j) { w.delimited } else { 0 };
        if near::variable(keys, i) {
            push(i + 1, w.variable, Note::Variable);
        }

        // (次の部分の始まり, ハイフンなしでつないだか) ごとの、そこまでのいちばん安いコスト。
        // 前から順に 1 度ずつ見る。分け方をすべて試すと、長くつないだ語で計算が終わらなくなる
        let mut parts = BTreeMap::from([((i, false), w.english + capital)]);
        while let Some(((start, bare), before)) = parts.pop_first() {
            let mut part = |at: (usize, bool), cost: i32| {
                let best = parts.entry(at).or_insert(cost);
                *best = cost.min(*best);
            };
            let mut node = Some(Trie::ROOT);
            let mut j = start;
            while let Some(&c) = keys.get(j) {
                node = node.and_then(|x| trie.child(x, c.to_ascii_lowercase()));
                let Some(x) = node else { break };
                j += 1;
                let Some(e) = trie.entries_at(x).next() else { continue };
                let long = j - start >= 4;
                if bare && !long {
                    continue;
                }
                let cost = before + trie.entries[e as usize].cost as i32;
                push(j, cost + favour(j), if start == i { Note::English } else { Note::Compound });
                if keys.get(j) == Some(&b'-') && keys.get(j + 1).is_some_and(u8::is_ascii_alphabetic) {
                    part((j + 1, false), cost);
                } else if long {
                    part((j, true), cost + w.compound);
                }
            }
        }
        let own = self.user.english.iter().map(|(word, cost)| (word, *cost, Note::Own));
        let accented = self.accents.words.iter().map(|word| (word, w.accented, Note::Accented));
        for (word, cost, note) in own.chain(accented) {
            let j = i + word.len();
            if keys.get(i..j).is_some_and(|k| k.eq_ignore_ascii_case(word.as_bytes())) {
                push(j, w.english + cost + capital + favour(j), note);
            }
        }
        // 辞書の英単語として読める、いちばん長い所 (後ろが助詞なら、辞書に無い英字 1 語とは見にくい)
        let mut known = None;
        let mut node = Some(Trie::ROOT);
        for (j, &c) in keys.iter().enumerate().skip(i) {
            node = node.and_then(|x| trie.child(x, c.to_ascii_lowercase()));
            let Some(x) = node else { break };
            if j + 1 - i >= 2 && trie.entries_at(x).next().is_some() {
                known = Some(j + 1);
            }
        }
        // i より前 (12 字まで) から始まり、i を越えて終わる辞書の英単語の終わり。そこで終わる切れ端は読みにくい (notes の tes)
        let mut whole = Vec::new();
        for h in (i.saturating_sub(12)..i).filter(|&h| keys[h..i].iter().all(u8::is_ascii_alphabetic)) {
            let mut node = Some(Trie::ROOT);
            for (j, &c) in keys.iter().enumerate().skip(h) {
                node = node.and_then(|x| trie.child(x, c.to_ascii_lowercase()));
                let Some(x) = node else { break };
                if j + 1 > i && trie.entries_at(x).next().is_some() {
                    whole.push(j + 1);
                }
            }
        }
        // 前が助詞で、残りが 4 字以上の辞書の英単語になる所 (gasection の section)。後ろが助詞のときと同じく、1 語とは見にくい
        let mut head = Vec::new();
        for p in [i + 2, i + 4].into_iter().filter(|&p| keys.get(i..p).is_some_and(particles)) {
            let mut node = Some(Trie::ROOT);
            for (j, &c) in keys.iter().enumerate().skip(p) {
                node = node.and_then(|x| trie.child(x, c.to_ascii_lowercase()));
                let Some(x) = node else { break };
                if j + 1 - p >= 4 && trie.entries_at(x).next().is_some() {
                    head.push(j + 1);
                }
            }
        }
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
            let tail = known.is_some_and(|k| k < j && particles(&keys[k..j])) || head.contains(&j);
            let cost = w.unknown + letters + self.letters.end(before) + capital * 2 + favour(j) + if tail { w.particle_tail } else { 0 }
                + if whole.contains(&j) { w.fragment } else { 0 };
            push(j, cost, Note::Unknown);
            if j == i + 1 && c.is_ascii_lowercase() {
                push(j, cost + w.letter, Note::Count);
            }
        }
    }

    /// 隣の打鍵から、英字のつもりで打ったと見るか。
    pub(crate) fn favoured(&self, keys: &[u8], i: usize, j: usize) -> bool {
        let w = &self.weights;
        (near::delimited(keys, i, j) || (w.lone_n && near::lone_n(keys, i, j))) && !(w.particles && near::particle(keys, i, j))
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
