//! 打鍵の列を、最小コストの語の並びにする (格子の探索)。
//!
//! 打鍵の位置ごとに、次の 3 つを繰り返す。
//! 1. その位置まで来た道のうち、先へ伸ばすものを選ぶ (`Lattice::open`)。
//! 2. その位置から始まる語を並べる (`arcs_at`。語そのものは words.rs が並べる)。
//! 3. 語ごとに、前の道につないで、語の終わりの位置に道を置く (`extend`。つなぐコストは link.rs が決める)。
//!
//! 最後に、終わりまで来た道のうち、いちばん安いものをさかのぼる (`best_path`)。

use crate::engine::{Context, Engine, Kind, Request, Word};
use crate::link::{Last, Step, Tail};
use crate::pos::NOUN;
use crate::weights::Weights;
use crate::words::{Arc, Note, Surface};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// put_first で安くする分。どの語とつなぎのコストの差よりも大きい。
const FIRST: i32 = 100_000;

/// 道の 1 歩。arc の語を足して、ここに着いた。
struct Node {
    cost: i32,
    prev: u32,
    start: u32,
    /// ここまでの道の右端。
    after: Context,
    arc: Option<Arc>,
}

#[derive(Default)]
struct IdHasher(u64);

impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, _: &[u8]) {
        unreachable!()
    }
    fn write_u64(&mut self, x: u64) {
        let x = x.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = x ^ (x >> 32);
    }
}

/// 道の右端 (Context) ごとの、いちばん安い道。
type StateMap = HashMap<u64, u32, BuildHasherDefault<IdHasher>>;

fn state_key(c: &Context) -> u64 {
    (c.last as u64) << 32 | (c.rid as u64 * 16 + c.english as u64 * 8 + c.open_n as u64 * 4 + c.word as u64 * 2 + c.spaced as u64)
}

/// かなの語の前につなぐ道。直前の語ごとに 1 つ (右端, コスト, 道)。
type Through = Vec<(Context, i32, u32)>;

/// 探索の途中の道。位置ごとに、右端の違う道を 1 つずつ持つ。
struct Lattice {
    nodes: Vec<Node>,
    at: Vec<StateMap>,
    /// 今の位置から先へ伸ばす道。安い順。
    states: Vec<u32>,
    /// 次の語の品詞ごとの、最も安い前の道 (位置の印, コスト, 道)。1 つの位置の中で使い回す。
    memo: Vec<(u32, i32, u32)>,
    /// 直前の語を飛ばす語 (かなの語) の、次の語の品詞ごとの前の道。1 つの位置の中で使い回す。
    through: Vec<(u16, Through)>,
    /// 今の位置の印 (位置 + 1)。memo がこの位置で作ったものか見分ける。
    stamp: u32,
}

impl Lattice {
    fn new(n: usize, context: Context, ids: usize) -> Lattice {
        let mut at: Vec<StateMap> = (0..=n).map(|_| StateMap::default()).collect();
        at[0].insert(state_key(&context), 0);
        let nodes = vec![Node { cost: 0, prev: u32::MAX, start: 0, after: context, arc: None }];
        Lattice { nodes, at, states: Vec::new(), memo: vec![(0, 0, 0); ids * 8], through: Vec::new(), stamp: 0 }
    }

    /// 位置 i まで来た道のうち、先へ伸ばすものを選ぶ。安い順に beam 個まで、いちばん安い道から slack 以内。道が無ければ false。
    fn open(&mut self, i: usize, w: &Weights) -> bool {
        if self.at[i].is_empty() {
            return false;
        }
        let nodes = &self.nodes;
        self.states.clear();
        self.states.extend(self.at[i].values().copied());
        // 同じコストのときに結果が揺れないように、節の番号 (作った順) でも並べる
        self.states.sort_unstable_by_key(|&s| (nodes[s as usize].cost, s));
        self.states.truncate(w.beam);
        let best = nodes[self.states[0] as usize].cost;
        self.states.retain(|&s| nodes[s as usize].cost <= best + w.slack);
        self.stamp = i as u32 + 1;
        self.through.clear();
        true
    }

    /// 道 prev の後ろに、位置 start から arc の語を足した道を置く。同じ右端の道より安いときだけ。
    fn push(&mut self, arc: &Arc, start: usize, cost: i32, after: Context, prev: u32) {
        let slot = self.at[arc.end as usize].entry(state_key(&after)).or_insert(u32::MAX);
        let node = Node { cost, prev, start: start as u32, after, arc: Some(*arc) };
        if *slot == u32::MAX {
            *slot = self.nodes.len() as u32;
            self.nodes.push(node);
        } else if cost < self.nodes[*slot as usize].cost {
            // 前の節を指す番号は変わらないので、上書きしてよい (語の終わりは今の位置より先なので、まだ誰も指していない)
            self.nodes[*slot as usize] = node;
        }
    }

    /// 道 s の後ろに、この語を足すコスト (道のコストを含む) と、足した後の右端。
    fn join(&self, step: &Step, w: &Weights, s: u32, tail: Tail) -> (i32, Context) {
        let (cost, after) = step.join(w, &self.nodes[s as usize].after, tail);
        (self.nodes[s as usize].cost + cost.total(), after)
    }
}

impl Engine {
    /// いちばん安い語の並び。かな 1 文字だけなら、ひらがなを先にする (lone.rs)。
    pub fn search(&self, r: &Request) -> Vec<Word> {
        let lone = if r.fixed.is_empty() { self.lone_kana(r.keys, r.context) } else { None };
        self.cheapest(r, lone)
    }

    /// いちばん安い語の並び。lone は、ほかの語より必ず先にするかな (kana.rs の番号)。
    pub(crate) fn cheapest(&self, r: &Request, lone: Option<u8>) -> Vec<Word> {
        let (n, fixed, shown) = (r.keys.len(), r.fixed, r.keep);
        let mut lattice = Lattice::new(n, r.context, self.dict.ids);
        let mut arcs = Vec::new();
        let (mut next_fixed, mut next_shown) = (0, 0);
        for i in 0..n {
            while next_fixed < fixed.len() && fixed[next_fixed].start < i {
                next_fixed += 1;
            }
            while next_shown < shown.len() && shown[next_shown].start < i {
                next_shown += 1;
            }
            if !lattice.open(i, &self.weights) {
                continue;
            }
            arcs.clear();
            self.arcs_at(r, i, next_fixed, &mut arcs);
            if let Some(w) = shown.get(next_shown).filter(|w| w.start == i) {
                self.keep_shown(r, &mut arcs, w, i);
            }
            if let Some(kana) = lone.filter(|_| i == 0) {
                self.put_first(&mut arcs, r.keys, kana);
            }
            for arc in &arcs {
                self.extend(&mut lattice, r, arc, i);
            }
        }
        self.best_path(&lattice, r)
    }

    /// 位置 i から始まる語。手で選んだ範囲 (next_fixed 番目) の始まりなら、その語だけ。
    fn arcs_at(&self, r: &Request, i: usize, next_fixed: usize, arcs: &mut Vec<Arc>) {
        let limit = r.fixed.get(next_fixed).map_or(r.keys.len(), |f| f.start);
        if limit == i {
            let f = &r.fixed[next_fixed];
            let surface = Surface::Fixed(next_fixed as u32);
            arcs.push(Arc { end: f.end as u32, cost: 0, lid: f.lid, rid: f.rid, kind: f.kind, surface, id: f.id, note: Note::Fixed });
            return;
        }
        self.arcs(r.keys, i, limit, r.fin, arcs);
        if r.japanese_only {
            arcs.iter_mut().filter(|a| a.kind == Kind::English).for_each(|a| a.cost += self.weights.avoid * (a.end as i32 - i as i32));
        }
    }

    /// かな 1 文字だけの打鍵 keys から始まる語のうち、ひらがなのものを、ほかのどれよりも安くする。無ければ (む・び) 足す。
    pub(crate) fn put_first(&self, arcs: &mut Vec<Arc>, keys: &[u8], kana: u8) {
        let text = crate::kana::hiragana(&[kana]);
        let found = arcs.iter_mut().filter(|a| a.kind == Kind::Japanese && self.surface(a, keys, 0, &[]) == text);
        if found.map(|a| a.cost -= FIRST).count() == 0 {
            arcs.push(Arc { end: keys.len() as u32, cost: -FIRST, lid: NOUN, rid: NOUN, kind: Kind::Japanese, surface: Surface::Kana([kana, 0]), id: 0, note: Note::Kana });
        }
    }

    /// 1 打鍵前に見えていた語 w と同じ語を、少し安くする (見え方を揺らさない)。
    /// w に続きの付いた長い語 (発見 → 発見者) も、見えていた字は変わらないので、同じだけ安くする。
    fn keep_shown(&self, r: &Request, arcs: &mut [Arc], w: &Word, i: usize) {
        let whole = w.kind == Kind::Japanese && w.text.chars().nth(1).is_some_and(|c| matches!(c, '\u{4E00}'..='\u{9FFF}'));
        for arc in arcs {
            let end = arc.end as usize;
            let same = end == w.end && arc.lid == w.lid && arc.rid == w.rid;
            let longer = whole && end > w.end && arc.kind == Kind::Japanese;
            if !same && !longer {
                continue;
            }
            let text = self.surface(arc, r.keys, i, r.fixed);
            if if same { text == w.text } else { text.starts_with(&w.text) } {
                arc.cost -= self.weights.keep;
            }
        }
    }

    /// 位置 i から始まる語 arc を、選んだ道のそれぞれにつなぐ。
    /// つなぎのコストは Step::join だけが決める。語の種類で分けているのは、前の道をすべて試さずに済ませる工夫。
    fn extend(&self, lattice: &mut Lattice, r: &Request, arc: &Arc, i: usize) {
        let step = self.step(arc, i, r.keys, r.fixed);
        if arc.kind == Kind::Space || step.mark.is_some() {
            self.extend_each(lattice, r, arc, &step, i);
        } else if step.last == Last::Keep && arc.note != Note::OpenN {
            // OpenN の語は、つないだ後の右端 (open_n) が品詞だけでは決まらないので、使い回さない
            self.extend_through(lattice, arc, &step, i);
        } else {
            self.extend_best(lattice, arc, &step, i);
        }
    }

    /// 空白と `-`: 足した後の右端が前の道ごとに違いうるので、前の道をすべて試す。
    fn extend_each(&self, lattice: &mut Lattice, r: &Request, arc: &Arc, step: &Step, i: usize) {
        for k in 0..lattice.states.len() {
            let s = lattice.states[k];
            let p = &lattice.nodes[s as usize];
            let tail = p.arc.filter(|_| step.mark.is_some()).map_or(Tail::Other, |a| Tail::of(a.kind, &self.surface(&a, r.keys, p.start as usize, r.fixed)));
            let (cost, after) = lattice.join(step, &self.weights, s, tail);
            lattice.push(arc, i, cost, after, s);
        }
    }

    /// かなの語 (直前の語を飛ばして見る語): 直前の語ごとに、いちばん安い前の道だけを残す。同じ品詞の語では使い回す。
    fn extend_through(&self, lattice: &mut Lattice, arc: &Arc, step: &Step, i: usize) {
        let k = match lattice.through.iter().position(|(lid, _)| *lid == arc.lid) {
            Some(k) => k,
            None => {
                let mut best: Through = Vec::new();
                for &s in &lattice.states {
                    let (cost, after) = lattice.join(step, &self.weights, s, Tail::Other);
                    let cost = cost - arc.cost;
                    match best.iter_mut().find(|b| b.0.last == after.last) {
                        Some(b) if cost < b.1 => *b = (after, cost, s),
                        Some(_) => {}
                        None => best.push((after, cost, s)),
                    }
                }
                lattice.through.push((arc.lid, best));
                lattice.through.len() - 1
            }
        };
        for j in 0..lattice.through[k].1.len() {
            let (after, cost, s) = lattice.through[k].1[j];
            lattice.push(arc, i, cost + arc.cost, Context { rid: arc.rid, ..after }, s);
        }
    }

    /// ほかの語: いちばん安い前の道 1 つにつなぐ。語の組が無ければ、それは品詞だけで決まるので、品詞ごとに使い回す。
    fn extend_best(&self, lattice: &mut Lattice, arc: &Arc, step: &Step, i: usize) {
        let w = &self.weights;
        let costs = || lattice.states.iter().map(|&s| (lattice.join(step, w, s, Tail::Other).0 - arc.cost, s));
        // 品詞のほかに、英語か・ん の後に来られるか・4 文字以上か (英単語と空白の後) でも、つなぎのコストが変わる
        let long = arc.end as usize >= i + 4;
        let slot = arc.lid as usize * 8 + (arc.kind == Kind::English) as usize * 4 + arc.follows_open_n(i) as usize * 2 + long as usize;
        let (cost, s) = if step.pairs.is_empty() && step.after_math == 0 {
            let m = lattice.memo[slot];
            if m.0 == lattice.stamp {
                (m.1, m.2)
            } else {
                let (cost, s) = costs().min_by_key(|c| c.0).unwrap();
                lattice.memo[slot] = (lattice.stamp, cost, s);
                (cost, s)
            }
        } else {
            costs().min().unwrap()
        };
        let (_, after) = lattice.join(step, w, s, Tail::Other);
        lattice.push(arc, i, cost + arc.cost, after, s);
    }

    /// 終わりまで来た道のうち、いちばん安いものを、語の並びにする。
    fn best_path(&self, lattice: &Lattice, r: &Request) -> Vec<Word> {
        let n = r.keys.len();
        let nodes = &lattice.nodes;
        let Some(&last) = lattice.at[n].values().min_by_key(|&&s| (nodes[s as usize].cost, s)) else {
            // どの語でも届かないことは無いはずだが、打った文字は失わない
            let text = String::from_utf8_lossy(r.keys).into_owned();
            return vec![Word { start: 0, end: n, text, kind: Kind::English, lid: NOUN, rid: NOUN, id: 0 }];
        };
        let mut out = Vec::new();
        let mut s = last;
        while let Some(arc) = nodes[s as usize].arc {
            let node = &nodes[s as usize];
            let (start, end) = (node.start as usize, arc.end as usize);
            let text = self.surface(&arc, r.keys, start, r.fixed);
            out.push(Word { start, end, text, kind: arc.kind, lid: arc.lid, rid: node.after.rid, id: arc.id });
            s = node.prev;
        }
        out.reverse();
        out
    }
}
