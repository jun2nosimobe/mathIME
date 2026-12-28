//! 入力欄 1 つ分の、入力の状態。キーを 1 つ受け取り、アプリに何をさせるかを返す (設計書の 3.5)。
//!
//! 守ること: 確定した文字は後から変えない。Enter では、見えているとおりに確定する。

use crate::clause::Candidate;
use crate::engine::{Context, Engine, Kind, Request, Word};
use crate::lone::Edge;
use crate::pos::NOUN;
use crate::{kana, romaji, tex};
use predicting::Predicting;

mod predicting;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// 文字のキー (空白を除く、打てる ASCII 文字)。
    Char(u8),
    Space,
    ShiftSpace,
    Enter,
    Backspace,
    Esc,
    Left,
    Right,
    ShiftLeft,
    ShiftRight,
    Up,
    Down,
    /// ひらがな (F6)・カタカナ (F7)・打ったままの英字 (F10) にする。
    Hiragana,
    Katakana,
    Raw,
    /// 押すたびに、ひらがな → カタカナ → 打ったままの英字 と変える (無変換)。
    Cycle,
    /// 全体を、打ったままの英字で確定する (Shift+無変換)。
    CommitRaw,
    /// 最後の語を、それで始まる長い語に予測する (Tab)。数学のモードだけで、日常のモードでは Other と同じ。
    Predict,
    /// ここに無いキー (Ctrl+S、Home など)。確定してからアプリに渡す。
    Other,
}

/// 下線付きで見せる文字の 1 区切り。
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub text: String,
    /// いま選んでいる文節。
    pub focus: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Output {
    /// false なら、キーをアプリに渡す。
    pub handled: bool,
    /// 確定してアプリに入れる文字。
    pub commit: String,
    /// 確定の後に、下線付きで見せる文字。
    pub preedit: Vec<Piece>,
    /// 候補の一覧と、選んでいる番号。
    pub candidates: Option<(Vec<String>, usize)>,
}

/// 打っている間に、窓で見せておくもの。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preview {
    /// 最後の文節の候補。先頭がいま見えている形で、↓ を押すたびに次のものになる。
    pub list: Vec<String>,
    /// 打ったままの英字。見えている形と同じなら空。
    pub raw: String,
    /// 確度の高い予測。Tab で入る。
    pub ahead: String,
    /// 上限まで打った。文字のキーは、もう受け取っても何もしない。
    pub full: bool,
}

/// 確定せずに打てる長さ (打鍵)。キーが押されたままになっても、変換が重くならないように。
const FULL: usize = 300;
/// 数式も含めた長さ。数式は長くても重くならないので、FULL には数えない。
const FULL_WITH_TEX: usize = 1000;

/// 打ち始めの、この打鍵数までは窓を出さない。1 打鍵ごとに読みが変わって、出たり消えたりするため。
const QUIET: usize = 3;

/// 無変換で回している途中。
#[derive(Clone)]
struct Round {
    /// 最後に見せた形 (FORMS の番号)。
    form: usize,
    /// 回し始める前。どの形も、ここから作る。
    words: Vec<Word>,
    fixed: Vec<Word>,
    converting: Option<Conversion>,
}

const FORMS: [Key; 3] = [Key::Hiragana, Key::Katakana, Key::Raw];

/// 変換中の文節。
#[derive(Clone)]
struct Segment {
    start: usize,
    end: usize,
    words: Vec<Word>,
    list: Vec<Candidate>,
    at: usize,
    /// 手で選んだか。続けて打っても、選んだものは変えない。
    chosen: bool,
}

impl Segment {
    fn text(&self) -> String {
        self.words.iter().map(|w| w.text.as_str()).collect()
    }
}

/// 変換中の文の、文節の列と、選んでいる文節。
#[derive(Clone)]
struct Conversion {
    segments: Vec<Segment>,
    focus: usize,
    /// Shift+Space で始めた変換。Space か ↓ で候補を進めるまでは、続けて押した Shift+Space も次の候補へ進む。
    /// 前へ戻ると、1 番目からすぐ末尾の珍しい候補へ飛んでしまう。
    shifted: bool,
    /// Space で始めた変換。ほかのキーで始めたものと違い、ひらがなで見せる語 (kana_first.rs) も、よく使う形にしてある。
    plain: bool,
}

impl Conversion {
    fn focused(&mut self) -> &mut Segment {
        &mut self.segments[self.focus]
    }

    fn into_words(self) -> Vec<Word> {
        self.segments.into_iter().flat_map(|s| s.words).collect()
    }

    /// 選んでいる文節の候補をそろえる。
    fn fill(&mut self, engine: &Engine, keys: &[u8], context: Context) {
        let (left, rest) = self.segments.split_at_mut(self.focus);
        let (s, right) = rest.split_first_mut().unwrap();
        prepare(engine, keys, context, left, s, right);
    }

    /// 選んでいる文節の候補を、by 個先にする (前へは負)。端は反対側につながる。
    fn step(&mut self, by: isize) {
        let s = self.focused();
        let n = s.list.len() as isize;
        choose(s, ((s.at as isize + by).rem_euclid(n)) as usize);
    }
}

#[derive(Default)]
pub struct Session {
    /// 左側の文 (前に確定したもの)。
    context: Context,
    keys: Vec<u8>,
    /// 今の変換のうち、見えている形。打つたびに作り直す。
    words: Vec<Word>,
    /// 今の変換。words と違うのは、ひらがなで見せている語 (kana_first.rs) だけ。
    found: Vec<Word>,
    /// 手で選んだ語。作り直しても変えない。
    fixed: Vec<Word>,
    converting: Option<Conversion>,
    /// 全体を日本語として読む (Shift+Space)。
    japanese_only: bool,
    round: Option<Round>,
    /// 確定した語と、その後ろの左側の文。カーソルが戻ってきたとき、前の文がこれと合えば使う。
    written: Vec<(String, Context)>,
    /// 変換中の最後の文節が、予測の候補 (Tab)。
    predicting: Option<Predicting>,
}

/// 覚えておく確定した語の数。
const WRITTEN: usize = 64;
/// 前の文と、確定した語がこれだけの文字数合えば、同じ所と見る (前の文の全体と合うときは短くてもよい)。
const SAME: usize = 6;

impl Session {
    pub fn is_composing(&self) -> bool {
        !self.keys.is_empty()
    }

    /// 入力欄が変わった、カーソルが動いたなど。打ちかけは捨て、左側の文も忘れる。
    pub fn reset(&mut self) {
        let written = std::mem::take(&mut self.written);
        *self = Session { written, ..Session::default() };
    }

    /// 打ち始める前に、カーソルの前の文を受け取る。打っている途中なら何もしない。
    /// 前に確定した語と合えば、そのときの左側の文を使い、合わなければ前の文から見積もる。
    pub fn read_before(&mut self, engine: &Engine, text: &str) {
        if !self.is_composing() {
            self.context = Context { edge: Edge::of(text), ..self.recall(text).unwrap_or_else(|| engine.context_of(text)) };
        }
    }

    fn recall(&self, text: &str) -> Option<Context> {
        let w = &self.written;
        (0..w.len()).rev().find_map(|k| {
            let (mut rest, mut matched) = (text, 0);
            for (piece, _) in w[..=k].iter().rev() {
                let Some(r) = rest.strip_suffix(piece.as_str()) else { break };
                (rest, matched) = (r, matched + piece.chars().count());
            }
            (matched > 0 && (matched >= SAME || rest.is_empty())).then_some(w[k].1)
        })
    }

    /// 確定した語を覚える。確定は区切りなので、英語の直後に続けて英語を打っても、1 語の途中とは見ない。
    fn remember(&mut self, engine: &Engine, words: &[Word]) {
        for w in words {
            self.context = Context { english: false, ..engine.context_after(self.context, std::slice::from_ref(w)) };
            self.written.push((w.text.clone(), self.context));
        }
        self.context.english = false;
        self.context.edge = Edge::of(&words.iter().map(|w| w.text.as_str()).collect::<String>());
        let extra = self.written.len().saturating_sub(WRITTEN);
        self.written.drain(..extra);
    }

    /// キーを 1 つ受け取る。どのキーで何をするかの表。
    pub fn press(&mut self, engine: &Engine, key: Key) -> Output {
        let key = if key == Key::Predict && engine.math.is_none() { Key::Other } else { key };
        if !self.is_composing() && !matches!(key, Key::Char(_)) {
            // 空白・改行・移動で、左側の文のつながりは分からなくなる
            self.context = Context::default();
            return Output::default();
        }
        if key != Key::Cycle {
            self.round = None;
        }
        let converting = self.converting.is_some();
        let mut commit = String::new();
        match key {
            Key::Char(c @ b'1'..=b'9') if converting => self.choose_number(engine, (c - b'1') as usize),
            Key::Char(c) => self.type_key(engine, c),
            Key::Enter => commit = self.commit(engine),
            Key::CommitRaw => commit = self.commit_raw(engine),
            Key::Other => {
                let commit = self.commit(engine);
                self.context = Context::default();
                return Output { commit, ..Output::default() };
            }
            Key::Space if self.predicting.is_some() => commit = self.commit_spaced(engine),
            Key::Predict | Key::Space if converting => self.step(1),
            Key::Predict => self.predict(engine),
            Key::Space if self.inside_tex() => self.type_key(engine, b' '),
            Key::Space if self.words.last().is_some_and(|w| w.kind == Kind::Pending) => {
                // 打ちかけのローマ字を読み切ってから、日本語で終われば変換、英字で終われば確定
                let words = self.read_out(engine);
                if words.last().is_some_and(|w| w.kind == Kind::Japanese) {
                    self.convert_again(engine);
                } else {
                    self.show(engine, words);
                    commit = self.commit_spaced(engine);
                }
            }
            Key::Space if self.words.last().is_some_and(|w| w.kind == Kind::Japanese) => self.convert_again(engine),
            Key::Space => commit = self.commit_spaced(engine),
            Key::ShiftSpace if converting => self.step_shifted(),
            Key::ShiftSpace => self.read_as_japanese(engine),
            Key::Down => self.pick_latest(engine, 1),
            Key::Up => self.pick_latest(engine, -1),
            Key::Left | Key::Right => self.move_focus(engine, key == Key::Left),
            Key::ShiftLeft | Key::ShiftRight => self.resize(engine, key == Key::ShiftRight),
            Key::Hiragana | Key::Katakana | Key::Raw => self.rewrite(engine, key),
            Key::Cycle => self.cycle(engine),
            Key::Esc => self.cancel(engine),
            Key::Backspace => self.delete_back(engine),
        }
        Output { handled: true, commit, ..self.view() }
    }

    /// 打ちかけを、見えているとおりに確定する。入力欄から離れるときにも使う。
    pub fn commit(&mut self, engine: &Engine) -> String {
        let words = match self.converting.take() {
            Some(c) => c.into_words(),
            None => std::mem::take(&mut self.words),
        };
        self.remember(engine, &words);
        self.clear();
        words.iter().map(|w| w.text.as_str()).collect()
    }

    /// 確定して空白を足す (英単語と、Tab で入れた予測の後の Space)。英単語の後なら、次の英単語を安くする。
    fn commit_spaced(&mut self, engine: &Engine) -> String {
        let last = match &self.converting {
            Some(c) => c.segments.last().and_then(|s| s.words.last()),
            None => self.words.last(),
        };
        let english = last.is_some_and(|w| w.kind == Kind::English && w.end >= w.start + 3);
        let commit = self.commit(engine) + " ";
        self.context.spaced = english;
        self.written.push((" ".into(), self.context));
        commit
    }

    pub fn view(&self) -> Output {
        let (mut preedit, mut candidates) = (Vec::new(), None);
        if let Some(c) = &self.converting {
            preedit.extend(c.segments.iter().enumerate().map(|(i, s)| Piece { text: s.text(), focus: i == c.focus }));
            let s = &c.segments[c.focus];
            candidates = Some((s.list.iter().map(|c| c.text.clone()).collect(), s.at));
        } else if self.is_composing() {
            preedit.push(Piece { text: self.words.iter().map(|w| w.text.as_str()).collect(), focus: false });
        }
        Output { handled: true, commit: String::new(), preedit, candidates }
    }

    /// 窓で見せるもの。変換中は、打ったままの英字だけ。
    pub fn preview(&self, engine: &Engine, count: usize) -> Preview {
        let raw = self.raw();
        let shown: String = self.view().preedit.iter().map(|p| p.text.as_str()).collect();
        let (mut list, mut ahead) = (Vec::new(), String::new());
        let full = self.is_full();
        // 上限の後は、押されたままのキーが来るたびに候補を作り直さない
        if self.converting.is_none() && !full {
            if self.keys.len() <= QUIET {
                return Preview::default();
            }
            if let Some(c) = self.latest(engine) {
                let s = &c.segments[c.focus];
                let n = s.list.len();
                list = (0..n.min(count)).map(|i| s.list[(s.at + i) % n].text.clone()).collect();
            }
            // もう見えているもの (riemann と打ち終えた Riemann) は出さない
            ahead = self.foresee(engine).map(|(_, f)| f.guess.candidate.text).filter(|t| !shown.ends_with(t)).unwrap_or_default();
        }
        Preview { list, ahead, raw: if raw == shown { String::new() } else { raw }, full }
    }

    // ---- キーごとの処理 ----

    /// これ以上打てないか。
    fn is_full(&self) -> bool {
        let tex: usize = self.words.iter().filter(|w| w.kind == Kind::Tex).map(|w| w.end - w.start).sum();
        self.keys.len() >= FULL_WITH_TEX || self.keys.len().saturating_sub(tex) >= FULL
    }

    /// 文字を 1 つ打つ。変換中なら、変換をやめて打つのに戻ってから。上限まで打ってあれば、何もしない。
    fn type_key(&mut self, engine: &Engine, c: u8) {
        if self.is_full() {
            return;
        }
        self.leave_conversion(engine);
        self.keys.push(c);
        self.refresh(engine);
    }

    /// 全体を、打ったままの英字で確定する (Shift+無変換)。
    fn commit_raw(&mut self, engine: &Engine) -> String {
        let text = self.raw();
        let word = Word { start: 0, end: self.keys.len(), text: text.clone(), kind: Kind::English, lid: NOUN, rid: NOUN, id: 0 };
        self.remember(engine, &[word]);
        self.clear();
        text
    }

    /// 全体を日本語として読み直して、変換を始める (Shift+Space)。
    fn read_as_japanese(&mut self, engine: &Engine) {
        self.japanese_only = true;
        self.fixed.clear();
        self.convert_again(engine);
        if let Some(c) = &mut self.converting {
            c.shifted = true;
        }
    }

    /// 変換をやり直して、候補を選び始める (Space)。ひらがなで見せていた語も、ここからはよく使う形。やり直したものが 1 位。見えていたものと変われば 1 位を見せ、
    /// 同じなら、日本語の最初の文節 (手で選んだものは除く) を 2 位にする。
    fn convert_again(&mut self, engine: &Engine) {
        let text = |words: &[Word]| words.iter().map(|w| w.text.as_str()).collect::<String>();
        let before = text(&self.words);
        self.found.clear();
        self.refresh(engine);
        let words = self.read_out(engine);
        let segments = self.segments(engine, &words);
        let japanese = |s: &Segment| s.words[0].kind == Kind::Japanese;
        let focus = segments.iter().position(|s| japanese(s) && !s.chosen).or_else(|| segments.iter().position(japanese)).unwrap_or(0);
        self.converting = Some(Conversion { segments, focus, shifted: false, plain: true });
        self.fill(engine);
        if text(&words) == before {
            self.step(1);
        }
    }

    /// 変換中の Shift+Space。前の候補へ戻る。Shift+Space で始めた変換なら、次へ進む。
    fn step_shifted(&mut self) {
        let forward = self.converting.as_ref().is_some_and(|c| c.shifted);
        self.step(if forward { 1 } else { -1 });
        if let Some(c) = &mut self.converting {
            c.shifted = forward;
        }
    }

    /// ↓・↑。打っている間に見せている、最後の文節の候補から選ぶ。
    fn pick_latest(&mut self, engine: &Engine, by: isize) {
        if self.converting.is_none() {
            match self.latest(engine) {
                Some(latest) => self.converting = Some(latest),
                None => self.convert(engine, true),
            }
        }
        self.step(by);
    }

    /// ←・→。変換中なら選ぶ文節を動かし (端は反対側につながる)、そうでなければ変換を始める (← なら最後の文節から)。
    fn move_focus(&mut self, engine: &Engine, left: bool) {
        self.settle();
        match &mut self.converting {
            Some(c) => {
                let n = c.segments.len();
                c.focus = (c.focus + if left { n - 1 } else { 1 }) % n;
                self.fill(engine);
            }
            None => self.convert(engine, left),
        }
    }

    /// Esc。変換中なら変換をやめ、そうでなければ打ちかけを捨てる。
    fn cancel(&mut self, engine: &Engine) {
        self.untype();
        if self.converting.take().is_none() {
            self.clear();
        } else if self.words.last().is_some_and(|w| w.end != self.keys.len()) {
            // 予測を選んだ後に、ほかの文節へ移っていた。打鍵は予測した語のもの
            self.refresh(engine);
        }
    }

    /// Backspace。予測中なら予測の前に戻し、変換中なら変換をやめるだけ、そうでなければ最後の 1 文字を消す。
    fn delete_back(&mut self, engine: &Engine) {
        if self.untype() {
            self.converting = None;
        } else if self.converting.is_some() {
            self.leave_conversion(engine);
        } else {
            self.backspace(engine);
        }
        self.refresh(engine);
    }

    /// 番号で選び、次の文節へ移る。番号は、見えている 9 個の中で数える。
    fn choose_number(&mut self, engine: &Engine, number: usize) {
        let Some(c) = &mut self.converting else { return };
        let s = c.focused();
        let at = s.at / 9 * 9 + number;
        if at < s.list.len() {
            choose(s, at);
            self.complete();
            self.settle();
            let Some(c) = &mut self.converting else { return };
            c.focus = (c.focus + 1).min(c.segments.len() - 1);
            self.fill(engine);
        }
    }

    /// Shift+← →。選んでいる文節を、かな 1 つ分だけ伸ばす・縮める。左は変えず、右は計算し直す。
    fn resize(&mut self, engine: &Engine, longer: bool) {
        if self.converting.is_none() {
            self.convert(engine, false);
        }
        let Some(c) = &self.converting else { return };
        let (start, end) = (c.segments[c.focus].start, c.segments[c.focus].end);
        let steps = boundaries(&self.keys, start);
        let new = if longer { steps.iter().copied().find(|&b| b > end) } else { steps.iter().copied().rev().find(|&b| b < end && b > start) };
        let Some(new) = new else { return };
        self.predicting = None;
        let mut c = self.converting.take().unwrap();
        c.segments.truncate(c.focus);
        let left: Vec<Word> = c.segments.iter().flat_map(|s| s.words.clone()).collect();
        let context = engine.context_after(self.context, &left);
        let list = engine.candidates(&self.keys, start, new, context, None);
        let mut s = Segment { start, end: new, words: Vec::new(), list, at: 0, chosen: true };
        choose(&mut s, 0);
        let fixed = [left, s.words.clone()].concat();
        let words = engine.search(&Request { fixed: &fixed, keep: &[], ..self.request(engine, true) });
        let words = if c.plain { words } else { engine.kana_first(&self.keys, &words, &fixed) };
        let right: Vec<Word> = words.into_iter().filter(|w| w.start >= new).collect();
        c.segments.push(s);
        c.segments.extend(self.segments(engine, &right));
        self.converting = Some(c);
    }

    /// F6・F7・F10。変換中なら選んでいる文節を、そうでなければ全体を書き換える。
    fn rewrite(&mut self, engine: &Engine, key: Key) {
        let whole = self.converting.is_none();
        if whole {
            self.convert(engine, false);
        }
        let Some(c) = &mut self.converting else { return };
        let is_japanese = |s: &Segment| s.words.iter().all(|w| w.kind == Kind::Japanese);
        // 日本語と英字が混ざっているときだけ、英字や数式をそのままにする
        let keep = whole && c.segments.iter().any(is_japanese);
        let range = if whole { 0..c.segments.len() } else { c.focus..c.focus + 1 };
        for s in &mut c.segments[range] {
            let raw = &self.keys[s.start..s.end];
            let (text, kind) = match (key, crate::clause::reading(raw)) {
                (Key::Raw, _) => (String::from_utf8_lossy(raw).into_owned(), Kind::English),
                (_, Some(k)) if is_japanese(s) || !keep => (if key == Key::Hiragana { kana::hiragana(&k) } else { kana::katakana(&k) }, Kind::Japanese),
                _ => continue,
            };
            let at = s.list.iter().position(|c| c.text == text).unwrap_or_else(|| {
                s.list.push(Candidate { text, lid: NOUN, rid: NOUN, kind, id: 0 });
                s.list.len() - 1
            });
            choose(s, at);
        }
        if whole {
            self.leave_conversion(engine);
        }
    }

    /// 無変換。ひらがな → カタカナ → 打ったままの英字。見えているものと同じ形は飛ばす。
    fn cycle(&mut self, engine: &Engine) {
        let shown = |s: &Session| s.view().preedit.iter().map(|p| p.text.as_str()).collect::<String>();
        let before = shown(self);
        let mut round = self.round.take().unwrap_or_else(|| Round { form: FORMS.len() - 1, words: self.words.clone(), fixed: self.fixed.clone(), converting: self.converting.clone() });
        for _ in FORMS {
            round.form = (round.form + 1) % FORMS.len();
            (self.words, self.fixed, self.converting) = (round.words.clone(), round.fixed.clone(), round.converting.clone());
            self.rewrite(engine, FORMS[round.form]);
            if shown(self) != before {
                break;
            }
        }
        self.round = Some(round);
    }

    /// 手で選んだ語の終わり。ここより後ろは、変換が決めたもの。
    fn free(&self) -> usize {
        self.fixed.iter().map(|w| w.end).max().unwrap_or(0)
    }

    // ---- 変換と、変換中の状態 ----

    /// 今の打鍵の変換の頼み。見えている語のうち、最後の文節より前はなるべく変えない。
    fn request<'a>(&'a self, engine: &Engine, fin: bool) -> Request<'a> {
        Request { keys: &self.keys, context: self.context, fixed: &self.fixed, fin, keep: engine.settled(&self.found), japanese_only: self.japanese_only }
    }

    /// 打つたびに、全体を変換し直す。
    fn refresh(&mut self, engine: &Engine) {
        if self.keys.is_empty() {
            return self.clear();
        }
        // 母音の後の n は、次を待たずに ん と見せる。見えているものと、Enter で入るものを同じにするため
        let fin = matches!(self.keys.as_slice(), [.., b'a' | b'i' | b'u' | b'e' | b'o', b'n']);
        self.found = engine.search(&self.request(engine, fin));
        // 打ちかけのローマ字 (sheaf の f) が、読み切ると辞書の英単語 (4 字以上) の終わりになるなら、そちらを見せる。
        // シェア + 打ちかけの f と見せたままだと、Space で シェアf と確定してしまう
        if let Some(pending) = self.found.last().filter(|w| w.kind == Kind::Pending) {
            let done = engine.search(&self.request(engine, true));
            let english = done.last().is_some_and(|w| {
                w.kind == Kind::English && w.start < pending.start && w.end - w.start >= 4 && engine.is_english_word(&w.text)
            });
            if english {
                self.found = done;
            }
        }
        self.show(engine, self.found.clone());
    }

    /// 変換の結果を、見せる形にする。
    fn show(&mut self, engine: &Engine, found: Vec<Word>) {
        self.words = engine.kana_first(&self.keys, &found, &self.fixed);
        self.found = found;
    }

    /// 見えている形のまま、変換を始める。last なら最後の文節を、そうでなければ最初の文節を選ぶ。
    fn convert(&mut self, engine: &Engine, last: bool) {
        let words = engine.kana_first(&self.keys, &self.read_out(engine), &self.fixed);
        let segments = self.segments(engine, &words);
        let focus = if last { segments.len() - 1 } else { 0 };
        self.converting = Some(Conversion { segments, focus, shifted: false, plain: false });
        self.fill(engine);
    }

    /// 今の変換。打ちかけのローマ字があれば、それも読めるところまで読む。
    fn read_out(&self, engine: &Engine) -> Vec<Word> {
        if self.found.iter().any(|w| w.kind == Kind::Pending) { engine.search(&self.request(engine, true)) } else { self.found.clone() }
    }

    /// 変換をやめて打つのに戻る。手で選んだ文節と、Space で漢字にした語は、そのまま動かさない。
    fn leave_conversion(&mut self, engine: &Engine) {
        self.predicting = None;
        let Some(c) = self.converting.take() else { return };
        let chosen: Vec<Word> = c.segments.iter().filter(|s| s.chosen).flat_map(|s| s.words.clone()).collect();
        self.words = c.into_words();
        let kana = engine.kana_first(&self.keys, &self.words, &chosen);
        self.fixed = self.words.iter().zip(&kana).filter(|(w, k)| w.text != k.text || chosen.contains(w)).map(|(w, _)| w.clone()).collect();
        self.found = self.words.clone();
    }

    /// 選んでいる文節の候補を用意する。
    fn fill(&mut self, engine: &Engine) {
        if let Some(c) = &mut self.converting {
            c.fill(engine, &self.keys, self.context);
        }
    }

    fn step(&mut self, by: isize) {
        if let Some(c) = &mut self.converting {
            c.shifted &= by < 0;
            c.step(by);
            self.complete();
        }
    }

    /// 語の並びを文節に分ける。手で選んだ語を含む文節は、選んだものとする。
    fn segments(&self, engine: &Engine, words: &[Word]) -> Vec<Segment> {
        let chosen = |s: &Word| self.fixed.contains(s);
        engine
            .clauses(words)
            .into_iter()
            .map(|c| {
                let words = words[c.words].to_vec();
                Segment { start: c.start, end: c.end, chosen: words.iter().any(chosen), words, list: Vec::new(), at: 0 }
            })
            .collect()
    }

    /// 最後の日本語の文節を選び、候補をそろえた形。後ろに打ちかけのローマ字や英語があっても、その前の文節を選ぶ。
    /// 次の子音を打つたびに、候補が消えたり変わったりしないように。
    fn latest(&self, engine: &Engine) -> Option<Conversion> {
        // 「関数ん」の ん は、次に母音が来れば な行 になる打ちかけ。圏 のように語の一部なら、打ちかけとは見ない
        let last = self.words.last()?;
        // 修飾付きの形がある英語 (etale) なら、それを選べるように
        let typed = String::from_utf8_lossy(&self.keys[last.start..last.end]);
        if last.kind == Kind::English && !engine.accents().forms(&typed).is_empty() {
            let segments = self.segments(engine, &self.words);
            let mut c = Conversion { focus: segments.len() - 1, segments, shifted: false, plain: false };
            let (left, s) = c.segments.split_at_mut(c.focus);
            prepare(engine, &self.keys, self.context, left, &mut s[0], &[]);
            return Some(c);
        }
        let alone = last.start + 1 == self.keys.len() && self.keys.ends_with(b"n") && self.words.len() > 1;
        let (words, rest) = self.words.split_at(self.words.len() - alone as usize);
        let mut segments = self.segments(engine, words);
        let count = segments.len();
        segments.extend(self.segments(engine, rest));
        let focus = segments[..count].iter().rposition(|s| s.words[0].kind == Kind::Japanese)?;
        let mut c = Conversion { segments, focus, shifted: false, plain: false };
        c.fill(engine, &self.keys, self.context);
        Some(c)
    }

    fn clear(&mut self) {
        self.keys.clear();
        self.words.clear();
        self.found.clear();
        self.fixed.clear();
        self.converting = None;
        self.japanese_only = false;
        self.round = None;
        self.predicting = None;
    }

    fn raw(&self) -> String {
        String::from_utf8_lossy(&self.keys).into_owned()
    }

    /// 閉じていない $ や波括弧の中か。この中の空白は、数式の一部。
    fn inside_tex(&self) -> bool {
        self.words.last().is_some_and(|w| w.kind == Kind::Tex && tex::is_open(&w.text))
    }

    /// 最後の 1 文字を消す。日本語なら かな 1 つ、英字や数式なら打鍵 1 つ。
    fn backspace(&mut self, engine: &Engine) {
        // 前の語が っ (次の子音を重ねた 1 打鍵) で終わっていれば、そこから読み直す
        let doubled = |at: usize| at > 0 && self.keys.get(at) == Some(&self.keys[at - 1]) && !b"aiueon".contains(&self.keys[at]);
        let mut word = None;
        for w in self.words.iter().rev().take_while(|w| w.kind == Kind::Japanese) {
            word = Some(w.start);
            if !doubled(w.start) {
                break;
            }
        }
        let start = word.unwrap_or(self.keys.len() - 1);
        match word.and_then(|at| crate::clause::reading(&self.keys[at..])) {
            Some(mut rest) => {
                rest.pop();
                let typed = self.keys.split_off(start);
                self.keys.extend(without_last(&typed, &rest, engine));
            }
            None => {
                self.keys.pop();
            }
        }
        self.fixed.retain(|w| w.end <= start);
    }
}

/// typed を、かな rest までに縮めた打鍵。打ったつづりをなるべく残す (kya → き は ki に直す)。
fn without_last(typed: &[u8], rest: &[u8], engine: &Engine) -> Vec<u8> {
    let cut = (0..typed.len()).rev().find(|&n| crate::clause::reading(&typed[..n]).is_some_and(|r| r == rest));
    let mut keys = match cut {
        Some(n) => typed[..n].to_vec(),
        None => romaji::keys_for(&kana::hiragana(rest), &engine.habits).unwrap_or_default().into_bytes(),
    };
    // 次に母音を打っても な行 にならないように
    if rest.last() == Some(&kana::N) && !keys.ends_with(b"nn") {
        keys.push(b'n');
    }
    keys
}

/// start から後ろの、かなの切れ目。読めない文字は 1 つずつ区切る。
fn boundaries(keys: &[u8], start: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut at = start;
    while at < keys.len() {
        at = romaji::longest(keys, at).map_or(at + 1, |s| s.end);
        out.push(at);
    }
    out
}

/// 文節の候補をそろえて、今の表記を選んだ形にする。初めてそろえるときは、今の表記を 1 位に置く。
/// 一覧の途中にあると、次へ進んだときに上位の候補を飛ばしてしまう。
fn prepare(engine: &Engine, keys: &[u8], context: Context, left: &[Segment], s: &mut Segment, right: &[Segment]) {
    let fresh = s.list.is_empty();
    if fresh {
        let next = right.first().and_then(|s| s.words.first()).filter(|w| !matches!(w.kind, Kind::Space | Kind::Pending));
        let before: Vec<Word> = left.iter().flat_map(|s| s.words.clone()).collect();
        s.list = engine.candidates(keys, s.start, s.end, engine.context_after(context, &before), next);
    }
    let text = s.text();
    s.at = s.list.iter().position(|c| c.text == text).unwrap_or_else(|| {
        let w = s.words.last().unwrap();
        s.list.insert(0, Candidate { text, lid: s.words[0].lid, rid: w.rid, kind: w.kind, id: w.id });
        0
    });
    if fresh {
        s.list[..=s.at].rotate_right(1);
        s.at = 0;
    }
}

fn choose(s: &mut Segment, at: usize) {
    let c = &s.list[at];
    s.words = vec![Word { start: s.start, end: s.end, text: c.text.clone(), kind: c.kind, lid: c.lid, rid: c.rid, id: c.id }];
    (s.at, s.chosen) = (at, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// カーソルの前の文が、確定した語の並びで終わっていれば、その語の後ろの左側の文を使う。
    #[test]
    fn recalls_what_was_written() {
        let at = |rid| Context { rid, ..Context::default() };
        let written = [("圏", 1), ("の", 2), ("定義", 3), ("が", 4), ("定義", 5)].map(|(t, r)| (t.to_string(), at(r)));
        let s = Session { written: written.to_vec(), ..Session::default() };
        assert_eq!(s.recall("圏の定義が"), Some(at(4)));
        // 消して戻った所
        assert_eq!(s.recall("圏の定義"), Some(at(3)));
        // 同じ語が 2 度出てきても、前の語まで見て選ぶ
        assert_eq!(s.recall("圏の定義が定義"), Some(at(5)));
        // 前の文の全体と合えば、短くてもよい
        assert_eq!(s.recall("圏の"), Some(at(2)));
        // 語の途中や、ほかで打った文には使わない
        assert_eq!(s.recall("圏の定"), None);
        assert_eq!(s.recall("ほかの定義"), None);
    }
}
