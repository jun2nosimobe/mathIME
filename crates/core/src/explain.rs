//! なぜその変換になるのかを調べる。決まった文になる道の中で、いちばん安いものと、その内訳を出す。

use crate::engine::{Context, Engine};
use crate::link::{Cost, Tail};
use crate::words::Note;
use std::collections::HashMap;

/// 道の中の 1 語。
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// 打鍵の範囲。
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub cost: Cost,
    pub note: Note,
    /// 隣の打鍵から、英字のつもりで打ったと見て安くしたか (near.rs)。
    pub favoured: bool,
}

struct Node {
    cost: i32,
    prev: usize,
    part: Option<Part>,
}

impl Engine {
    /// keys が want になる道の中で、いちばん安いもの。探索と違って、途中で道を捨てない。
    /// 作れなければ、どこまで作れたか (want のバイト数) を返す。
    pub fn explain(&self, keys: &[u8], context: Context, want: &str) -> Result<Vec<Part>, usize> {
        self.path(keys, context, want).map(|p| p.0)
    }

    /// keys を want と読んだときの、後ろの文から見た左側の文。読めなければ None。
    pub fn context_after_text(&self, keys: &[u8], context: Context, want: &str) -> Option<Context> {
        self.path(keys, context, want).ok().map(|p| p.1)
    }

    fn path(&self, keys: &[u8], context: Context, want: &str) -> Result<(Vec<Part>, Context), usize> {
        type State = (Context, Tail, usize);
        let mut nodes = vec![Node { cost: 0, prev: usize::MAX, part: None }];
        let mut at: Vec<HashMap<State, usize>> = vec![HashMap::new(); keys.len() + 1];
        at[0].insert((context, Tail::Other, 0), 0);
        let (mut arcs, mut reached) = (Vec::new(), 0);
        for i in 0..keys.len() {
            let mut states: Vec<(State, usize)> = std::mem::take(&mut at[i]).into_iter().collect();
            states.sort_by_key(|s| (nodes[s.1].cost, s.1));
            if states.is_empty() {
                continue;
            }
            arcs.clear();
            self.arcs(keys, i, keys.len(), true, &mut arcs);
            for arc in &arcs {
                let (text, end) = (self.surface(arc, keys, i, &[]), arc.end as usize);
                let step = self.step(arc, i, keys, &[]);
                for &((before, tail, done), s) in &states {
                    // 打った空白は、want に書いてなくてもよい
                    let skipped = arc.note == Note::Space && !want[done..].starts_with(' ');
                    if !skipped && !want[done..].starts_with(&text) {
                        continue;
                    }
                    let done = if skipped { done } else { done + text.len() };
                    reached = reached.max(done);
                    let (cost, after) = step.join(&self.weights, &before, tail);
                    let total = nodes[s].cost + cost.total();
                    let slot = at[end].entry((after, Tail::of(arc.kind, &text), done)).or_insert(usize::MAX);
                    if *slot != usize::MAX && nodes[*slot].cost <= total {
                        continue;
                    }
                    let favoured = matches!(arc.note, Note::English | Note::Compound | Note::Unknown | Note::Own | Note::Accented) && arc.kind == crate::Kind::English && self.favoured(keys, i, end);
                    *slot = nodes.len();
                    nodes.push(Node { cost: total, prev: s, part: Some(Part { start: i, end, text: text.clone(), cost, note: arc.note, favoured }) });
                }
            }
        }
        let goal = at[keys.len()].iter().filter(|(state, _)| state.2 == want.len()).map(|(state, &s)| (s, state.0)).min_by_key(|&(s, _)| (nodes[s].cost, s));
        let (mut s, after) = goal.ok_or(reached)?;
        let mut out = Vec::new();
        while let Some(part) = nodes[s].part.take() {
            out.push(part);
            s = nodes[s].prev;
        }
        out.reverse();
        Ok((out, after))
    }
}
