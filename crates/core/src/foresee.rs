//! 打っている間に、候補の窓に見せる予測 (コホモ → コホモロジー)。Tab の予測 (predict.rs) と同じ句から、確度の高いときだけ 1 つ選ぶ。
//!
//! 確度は、打った読みで始まる句と語のすべてを、回数に直した重み (コストから) で比べた割合。見せる句は、それで始まる長い句の分も
//! 足す: コホモロジー群 と打つ人にも、コホモロジー は当たり。打った読みそのもので終わる語 (共変)、予測には出さない日常の語
//! (回転寿司) も競争相手に数える。

use crate::dict::{extra_id, Dict, Lang, Trie};
use crate::engine::{Context, Engine, Kind};
use crate::link::Tail;
use crate::pos::NOUN;
use crate::predict::Guess;
use crate::typed::{cased_like, is_spelling, reads_as_kana, Listed, Source, Typed};
use std::collections::BTreeMap;

/// コストがこれだけ高いと、重みが e 分の 1 になる。
const TEMPERATURE: f64 = 550.0;
/// 打ったかな・英字の数がこれより少なければ見せない。
const MIN_KANA: usize = 2;
const MIN_LETTERS: usize = 4;
/// 足す文字がこれより少なければ、見せても得にならない。
const MIN_MORE: usize = 2;
/// 始まりが同じ語がこれより多ければ、まだ決まらない。
const CROWD: usize = 6_000;
/// 前の語との組 (完全 → 系列) まで見る、安い方からの数。
const PAIRED: usize = 300;
/// 表記まで比べる、安い方からの数。残りは、重みだけを競争相手に足す。
const COMPARED: usize = 80;

/// 打っている間に見せる予測。
#[derive(Clone, Debug, PartialEq)]
pub struct Foresight {
    pub guess: Guess,
    /// 確度 (0〜1)。
    pub sure: f64,
    /// 名前 (names.rs) か。
    pub name: bool,
}

/// 英語の名前は、確度がこれだけ低くても見せる。
const NAMED: f64 = 0.2;

/// 見せるもの。確度が least 以上のうち、いちばん長いもの。ただし名前 (Riemann) があれば、それで始まる派生語 (Riemannian) や、
/// それより不確かなものより先にする。
pub fn choose(list: &[Foresight], least: f64) -> Option<&Foresight> {
    let enough = |f: &&Foresight| f.sure >= if f.guess.candidate.kind == Kind::English { least - NAMED } else { least };
    let longest = list.iter().find(|f| f.sure >= least);
    let name = list.iter().filter(|f| f.name).filter(enough).max_by(|a, b| a.sure.total_cmp(&b.sure));
    match (longest, name) {
        (Some(l), Some(n)) if n.sure < l.sure && !l.guess.candidate.text.starts_with(&n.guess.candidate.text) => Some(l),
        _ => name.or(longest),
    }
}

/// 競争する語。
struct Rival<'a> {
    cost: i32,
    from: From<'a>,
    /// 足すかな・英字の数。
    more: usize,
}

/// 競争する語の出どころ。数は、その木の何番目か。
enum From<'a> {
    /// 本体の辞書の句。
    Phrase(u32),
    /// 足す辞書 (Engine::extra) の句。
    ExtraPhrase(&'a Dict, u32),
    Word(u32),
    ExtraWord(&'a Dict, u32),
    English(u32),
    /// 自分の語と名前。
    Listed(Listed<'a>),
    /// 今の区切りのまま続く読み (行列 の …、こと が …)。
    Apart,
}

impl Rival<'_> {
    /// 1 人の名前か。
    fn is_name(&self) -> bool {
        matches!(&self.from, From::Listed(w) if w.source == Source::Name)
    }

    /// 見せてよいか。hidden は、打ったつづりがかなに読めるか (reads_as_kana)。
    fn is_offered(&self, hidden: bool) -> bool {
        let least = match &self.from {
            // 日常の語も入っている語の木のものは、競争相手に数えるだけ
            From::Word(_) | From::ExtraWord(..) | From::Apart => return false,
            // 名前は、あと 1 字でも見せる。その間だけ派生語 (Riemannian) に替わるのを避けるため。
            // かなに読めるつづり (tate) は、全体を打っても日本語になるので、打ち終えたときも見せる
            From::Listed(w) if w.source == Source::Name => usize::from(!(hidden && w.kind == Kind::English)),
            _ => MIN_MORE,
        };
        self.more >= least
    }
}

/// 同じ表記の競争相手をまとめたもの。句の木と語の木の両方にある語などを、1 つに数える。
struct Rivals<'r> {
    /// いちばん安いもののコスト。
    cost: i32,
    /// 見せるときに使うもの。どれも見せないなら None。
    offered: Option<&'r Rival<'r>>,
    name: bool,
}

/// 安い方から count 個を、前に集める。
fn cheapest_first(rivals: &mut [Rival], count: usize) {
    if rivals.len() > count {
        rivals.select_nth_unstable_by_key(count, |r| r.cost);
    }
}

impl Engine {
    /// 打った keys で始まる、見せてよい語と確度。長いものから。
    pub(crate) fn foresee(&self, keys: &[u8], context: Context) -> Vec<Foresight> {
        let (typed, lower) = (Typed::new(keys), keys.to_ascii_lowercase());
        let mut rivals = Vec::new();
        let few = typed.as_ref().is_none_or(|t| self.japanese_rivals(t, context, &mut rivals)) && self.english_rivals(keys, &lower, context, &mut rivals);
        let hidden = reads_as_kana(keys);
        if !few || !rivals.iter().any(|r| r.is_offered(hidden)) {
            return Vec::new();
        }
        if let Some(typed) = &typed {
            self.apart(keys, typed, context, &mut rivals);
        }
        cheapest_first(&mut rivals, PAIRED);
        for r in rivals.iter_mut().take(PAIRED) {
            r.cost -= self.pair_bonus(r, context);
        }
        cheapest_first(&mut rivals, COMPARED);
        let (compared, rest) = rivals.split_at(rivals.len().min(COMPARED));
        let mut texts: BTreeMap<String, Rivals> = BTreeMap::new();
        for r in compared {
            let same = texts.entry(self.rival_text(r)).or_insert(Rivals { cost: r.cost, offered: None, name: false });
            same.cost = same.cost.min(r.cost);
            same.name |= r.is_name();
            same.offered = same.offered.or(Some(r).filter(|r| r.is_offered(hidden)));
        }
        let best = rivals.iter().map(|r| r.cost).min().unwrap_or(0);
        let weight = |cost: i32| (-f64::from(cost - best) / TEMPERATURE).exp();
        let total = rest.iter().map(|r| weight(r.cost)).sum::<f64>() + texts.values().map(|t| weight(t.cost)).sum::<f64>();
        let mut out: Vec<(usize, Foresight)> = Vec::new();
        for (text, same) in &texts {
            let Some(rival) = same.offered else { continue };
            // それで始まる長い語の分も足す
            let sure = texts.iter().filter(|(t, _)| t.starts_with(text.as_str())).map(|(_, x)| weight(x.cost)).sum::<f64>() / total;
            out.push((rival.more, Foresight { guess: self.foreseen(keys, text, rival), sure, name: same.name }));
        }
        out.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.guess.candidate.text.cmp(&b.1.guess.candidate.text)));
        out.into_iter().map(|x| x.1).collect()
    }

    /// 見せる語 text を、Tab で入れられる形にする。
    fn foreseen(&self, keys: &[u8], text: &str, rival: &Rival) -> Guess {
        let phrases = |dict: &Dict, e| dict.trie(Lang::Phrase).reading(e);
        match &rival.from {
            From::English(_) | From::Listed(Listed { kind: Kind::English, .. }) => Guess::english(self.dressed(&cased_like(keys, text))),
            From::Phrase(e) => Guess::japanese(text.into(), self.dict.trie(Lang::Phrase).entries[*e as usize].id(), phrases(&self.dict, *e)),
            // 語の番号は辞書ごとのものなので、別の辞書の句は番号の無い語にする
            From::ExtraPhrase(dict, e) => Guess::japanese(text.into(), 0, phrases(dict, *e)),
            From::Listed(w) => Guess::japanese(text.into(), 0, w.reading.to_vec()),
            From::Word(_) | From::ExtraWord(..) | From::Apart => unreachable!("見せない語"),
        }
    }

    /// 前の語と続きやすい語を安くする分。
    fn pair_bonus(&self, r: &Rival, context: Context) -> i32 {
        if context.last == 0 {
            return 0;
        }
        let id = match r.from {
            From::Phrase(e) => self.dict.trie(Lang::Phrase).entries[e as usize].id(),
            From::Word(e) => self.dict.trie(Lang::Japanese).entries[e as usize].id(),
            From::ExtraWord(dict, e) => extra_id(&dict.trie(Lang::Japanese).entries[e as usize]),
            _ => 0,
        };
        self.pairs(id).bonus(context.last)
    }

    fn rival_text(&self, r: &Rival) -> String {
        let text = |d: &Dict, lang, e: u32| d.text(&d.trie(lang).entries[e as usize]).to_string();
        match &r.from {
            From::Phrase(e) => text(&self.dict, Lang::Phrase, *e),
            From::ExtraPhrase(dict, e) => text(dict, Lang::Phrase, *e),
            From::Word(e) => self.dict.japanese_text(*e).into_owned(),
            From::ExtraWord(dict, e) => dict.japanese_text(*e).into_owned(),
            From::English(e) => text(&self.dict, Lang::English, *e),
            From::Listed(w) => w.text.to_string(),
            From::Apart => String::new(),
        }
    }

    /// 読みで始まる句と語。多すぎれば false。
    fn japanese_rivals<'a>(&'a self, typed: &'a Typed, context: Context, out: &mut Vec<Rival<'a>>) -> bool {
        if typed.len() < MIN_KANA {
            return true;
        }
        let noun = self.connection(context, NOUN);
        out.extend(self.listed_japanese(typed).map(|w| Rival { cost: w.cost + noun, more: w.more, from: From::Listed(w) }));
        let mut below = |dict: &Dict, lang, from: &dyn Fn(u32) -> From<'a>| {
            let trie = dict.trie(lang);
            typed.roots(&trie).into_iter().all(|(root, depth)| {
                descend(&trie, root, depth, |more, e| {
                    let x = &trie.entries[e as usize];
                    let link = if lang == Lang::Phrase { noun } else { self.connection(context, x.lid) };
                    out.push(Rival { cost: x.cost as i32 + link, from: from(e), more });
                })
            })
        };
        below(&self.dict, Lang::Phrase, &From::Phrase)
            && below(&self.dict, Lang::Japanese, &From::Word)
            && self.extra.as_ref().is_none_or(|d| below(d, Lang::Phrase, &|e| From::ExtraPhrase(d, e)) && below(d, Lang::Japanese, &|e| From::ExtraWord(d, e)))
    }

    /// keys (読みは typed) を 2 語以上に分けて読む道のうち、いちばん安いもの。打ちかけのローマ字は、それで始まるかな 1 字の語 (g → が) と見る。
    fn apart(&self, keys: &[u8], typed: &Typed, context: Context, out: &mut Vec<Rival>) {
        let whole = keys.len() - typed.pending.len();
        let mut best: Vec<Option<(i32, Context, Tail)>> = vec![None; whole + 1];
        best[0] = Some((0, context, Tail::Other));
        let mut arcs = Vec::new();
        for i in 0..whole {
            let Some((cost, before, tail)) = best[i] else { continue };
            arcs.clear();
            self.arcs(keys, i, whole, true, &mut arcs);
            for arc in arcs.iter().filter(|a| a.end as usize - i < keys.len()) {
                let (step, after) = self.step(arc, i, keys, &[]).join(&self.weights, &before, tail);
                let slot = &mut best[arc.end as usize];
                let total = cost + step.total();
                if slot.is_none_or(|s| s.0 > total) {
                    *slot = Some((total, after, Tail::of(arc.kind, &self.surface(arc, keys, i, &[]))));
                }
            }
        }
        let Some((cost, before, _)) = best[whole] else { return };
        let trie = self.dict.trie(Lang::Japanese);
        let next = if typed.pending.is_empty() {
            Some(0)
        } else {
            let words = typed.endings(&trie, Trie::ROOT).into_iter().flat_map(|(node, _)| trie.entries_at(node)).map(|e| &trie.entries[e as usize]);
            words.map(|x| x.cost as i32 + self.connection(before, x.lid)).min()
        };
        if let Some(next) = next {
            out.push(Rival { cost: cost + next, from: From::Apart, more: 0 });
        }
    }

    /// 英字で始まる語 (lower は keys の小文字)。多すぎれば false。
    fn english_rivals<'a>(&'a self, keys: &[u8], lower: &'a [u8], context: Context, out: &mut Vec<Rival<'a>>) -> bool {
        // かなに読めないつづりなら、1 字早くから見せる
        let least = if Typed::new(keys).is_none() { MIN_LETTERS - 1 } else { MIN_LETTERS };
        if keys.len() < least || !is_spelling(keys) {
            return true;
        }
        let link = self.connection(context, NOUN) + self.weights.english;
        out.extend(self.listed_english(lower).map(|w| Rival { cost: w.cost + link, more: w.more, from: From::Listed(w) }));
        let trie = self.dict.trie(Lang::English);
        let Some(node) = trie.find(Trie::ROOT, lower.iter().copied()) else { return true };
        descend(&trie, node, 0, |more, e| out.push(Rival { cost: trie.entries[e as usize].cost as i32 + link, from: From::English(e), more }))
    }
}

/// 節 root (そこまでに足した文字は depth) から下の語を、すべて visit に渡す。読みそのものの語も渡す。多すぎれば false。
fn descend(trie: &Trie, root: u32, mut depth: usize, mut visit: impl FnMut(usize, u32)) -> bool {
    let (mut nodes, mut seen) = (root..root + 1, 0);
    while !nodes.is_empty() {
        let entries = trie.entries_in(nodes.clone());
        seen += entries.len();
        if seen > CROWD {
            return false;
        }
        entries.for_each(|e| visit(depth, e));
        nodes = trie.children(nodes);
        depth += 1;
    }
    true
}
