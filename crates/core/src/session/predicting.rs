//! 予測 (数学のモードの Tab と、打っている間に窓に見せるもの) と、それを選んでいる途中の状態。
//! 語を探すのは predict.rs と foresee.rs で、ここでは打鍵のどこからを予測するかを決める。

use super::{choose, Conversion, Segment, Session};
use crate::engine::{Engine, Kind, Word};
use crate::foresee::{self, Foresight};

/// 打っている間に見せる予測の、確度の下限。評価の文では、見せたもののうち 8 割強が当たる (mk foresee)。
const SURE: f64 = 0.6;

/// Tab を押したとき、始まりの切れ目を選ぶのに使う、確度の下限。
const HOPE: f64 = 0.05;

/// 予測の候補の数。
const PREDICTIONS: usize = 18;

/// 打っている間に見せる予測を始める語を、後ろからいくつまで試すか。
const FORESEEN: usize = 3;

/// 予測を選んでいる途中。
pub(super) struct Predicting {
    /// 予測の前の打鍵。Backspace と Esc で戻す。
    typed: Vec<u8>,
    /// 候補ごとの、語の全体を打ったことにした打鍵 (文節の始まりから)。打鍵を途中までのままにすると、
    /// 続けて打ったとき・1 字消したとき・カタカナにしたときに、見えている語と打鍵が食い違う。
    keys: Vec<Vec<u8>>,
}

impl Session {
    /// Tab。始まりの切れ目を順に試し、最初に予測が出たものを、候補にして選ぶ。どこからも出なければ何もしない。
    pub(super) fn predict(&mut self, engine: &Engine) {
        let prospects: Vec<_> = self.prospects(engine).collect();
        let ahead = first_sure(prospects.iter().cloned());
        for start in self.starts(engine, &prospects, ahead.as_ref().map(|a| a.0)) {
            if self.predict_from(engine, start, ahead.as_ref().filter(|a| a.0 == start).map(|a| &a.1)) {
                return;
            }
        }
        // ローマ字としても読めるつづりの間違い (gausian) は、ほかに何も出ないときだけ。探すのに時間がかかるので、先には調べない
        let misspelled = self.open_starts().find(|&s| self.is_near_english(engine, s));
        if let Some(start) = misspelled {
            self.predict_from(engine, start, None);
        }
    }

    /// 予測を始められる切れ目。手で選んだ語 (前の Tab で入れたものなど) は、置き換えない。
    fn open_starts(&self) -> impl Iterator<Item = usize> + '_ {
        let free = self.free();
        self.words.iter().map(|w| w.start).filter(move |&s| s >= free)
    }

    /// start から後ろが英字だけで、近いつづりの英単語があるか。
    fn is_near_english(&self, engine: &Engine, start: usize) -> bool {
        let rest = &self.keys[start..];
        rest.iter().all(u8::is_ascii_alphabetic) && !engine.predict_spelled(rest).is_empty()
    }

    /// Tab の予測を始める切れ目を、先に試すものから。
    fn starts(&self, engine: &Engine, prospects: &[(usize, Vec<Foresight>)], ahead: Option<usize>) -> Vec<usize> {
        let mut out = Vec::new();
        // 窓に見せているもの
        out.extend(ahead);
        // いちばん確かな予測のある切れ目。語が途中で切れていること (deriv を で|riv) がある
        out.extend(surest(prospects));
        // つづりを間違えた英単語の始まり。途中で切れていることがある
        out.extend(self.open_starts().find(|&s| engine.misspelled(&self.keys[s..]) && self.is_near_english(engine, s)));
        // 最後の文節の語。打ちかけのローマ字だけなら、その前の文節の語を先に
        let segments = self.segments(engine, &self.words);
        let pending = |s: &Segment| s.words.iter().all(|w| w.kind == Kind::Pending);
        let last = segments.len().saturating_sub(if segments.last().is_some_and(pending) { 2 } else { 1 });
        out.extend(segments[last..].iter().flat_map(|s| &s.words).map(|w| w.start).filter(|&s| s >= self.free()));
        // 日本語として読めるのに、直した英単語しか出ない切れ目は後に (nokak を nowak にしない)
        out.sort_by_key(|&s| engine.only_respelled(&self.keys[s..]));
        out
    }

    /// 切れ目 start からの予測を、候補にして選ぶ。窓に見せているもの (ahead) があれば、先頭に置く。何も出なければ false。
    fn predict_from(&mut self, engine: &Engine, start: usize, ahead: Option<&Foresight>) -> bool {
        let before: Vec<Word> = self.words.iter().filter(|w| w.end <= start).cloned().collect();
        let mut list = engine.predict(&self.keys, start, engine.context_after(self.context, &before), PREDICTIONS);
        if let Some(f) = ahead {
            list.retain(|g| g.candidate.text != f.guess.candidate.text);
            list.insert(0, f.guess.clone());
        }
        if list.is_empty() {
            return false;
        }
        let keys = list.iter().map(|g| engine.complete(&self.keys[start..], g)).collect();
        let list = list.into_iter().map(|g| g.candidate).collect();
        let mut segments = self.segments(engine, &before);
        let mut s = Segment { start, end: self.keys.len(), words: Vec::new(), list, at: 0, chosen: true };
        choose(&mut s, 0);
        segments.push(s);
        self.converting = Some(Conversion { focus: segments.len() - 1, segments, shifted: false, plain: false });
        self.predicting = Some(Predicting { typed: self.keys.clone(), keys });
        self.complete();
        true
    }

    /// 打っている間に見せる予測の、始まりの位置と中身。
    pub(super) fn foresee(&self, engine: &Engine) -> Option<(usize, Foresight)> {
        first_sure(self.prospects(engine))
    }

    /// 後ろの語 (3 つまで) の切れ目ごとの、そこから始まる見せてよい予測。前の切れ目から。
    pub fn prospects<'a>(&'a self, engine: &'a Engine) -> impl Iterator<Item = (usize, Vec<Foresight>)> + 'a {
        let on = engine.math.is_some() && self.converting.is_none();
        let free = self.free();
        let open = |w: &&Word| on && w.start >= free && matches!(w.kind, Kind::Japanese | Kind::English | Kind::Pending);
        let tail = self.words.iter().rev().take(FORESEEN).take_while(open).count();
        let (before, tail) = self.words.split_at(self.words.len() - tail);
        (0..tail.len()).map(move |i| {
            let context = engine.context_after(engine.context_after(self.context, before), &tail[..i]);
            (tail[i].start, engine.foresee(&self.keys[tail[i].start..], context))
        })
    }

    /// 予測を選んでいる途中なら、打鍵を予測の前に戻す。
    pub(super) fn untype(&mut self) -> bool {
        let before = self.predicting.take();
        let undone = before.is_some();
        self.keys = before.map_or_else(|| std::mem::take(&mut self.keys), |p| p.typed);
        undone
    }

    /// 予測を選び終える。後は、全体を打った語として扱う (候補も、その打鍵のふつうの候補になる)。
    pub(super) fn settle(&mut self) {
        if let (Some(_), Some(c)) = (self.predicting.take(), &mut self.converting) {
            c.segments.last_mut().unwrap().list.clear();
        }
    }

    /// 予測を選んでいる途中なら、打鍵を、いま選んでいる語の全体を打ったものにする。
    pub(super) fn complete(&mut self) {
        let (Some(p), Some(c)) = (&self.predicting, &mut self.converting) else { return };
        let Some(s) = c.segments.last_mut() else { return };
        // カタカナなどに変えた形は、打鍵を変えない
        let Some(keys) = p.keys.get(s.at) else { return };
        self.keys.truncate(s.start);
        self.keys.extend(keys);
        s.end = self.keys.len();
        s.words.iter_mut().for_each(|w| w.end = s.end);
    }
}

/// 見せてよいほど確かな予測のある、最初の切れ目と、見せるもの。
fn first_sure(prospects: impl IntoIterator<Item = (usize, Vec<Foresight>)>) -> Option<(usize, Foresight)> {
    prospects.into_iter().find_map(|(start, list)| Some((start, foresee::choose(&list, SURE)?.clone())))
}

/// いちばん確かな予測のある切れ目。
fn surest(prospects: &[(usize, Vec<Foresight>)]) -> Option<usize> {
    let sure = prospects.iter().map(|(start, list)| (*start, list.iter().map(|f| f.sure).fold(0.0, f64::max)));
    sure.filter(|p| p.1 >= HOPE).max_by(|a, b| a.1.total_cmp(&b.1)).map(|p| p.0)
}
