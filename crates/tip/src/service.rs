//! アプリとのやり取り。
//!
//! COM を呼んでいる間に、こちらがまた呼ばれることがある。RefCell を借りたまま文書を触らないこと。

use crate::attribute::{Attribute, List, FOCUS, PLAIN};
use crate::button::Button;
use crate::guard;
use crate::keys;
use crate::link::Link;
use mk_proto::{Event, Piece, Rect};
use std::cell::{Cell, RefCell};
use std::mem::ManuallyDrop;
use std::rc::Rc;
use windows::core::{implement, IUnknown, Interface, Ref, Result, BOOL, GUID};
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::HiDpi::LogicalToPhysicalPointForPerMonitorDPI;
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::{GetGUIThreadInfo, GUITHREADINFO};

/// 打ち始めるときに読む、カーソルの前の文の長さ (UTF-16)。core の left.rs が読むのと同じくらい。
const BEFORE: usize = 24;

pub fn new_service() -> ITfTextInputProcessorEx {
    new_parts().0
}

/// 本体と、キーを受け取る口。登録していない TIP には Windows がキーを渡さないので、テストではキーを直接渡す。
#[doc(hidden)]
pub fn new_parts() -> (ITfTextInputProcessorEx, ITfKeyEventSink) {
    let core: Rc<Core> = Rc::default();
    (Service(core.clone()).into(), Watcher(core).into())
}

/// スレッド 1 つ分の状態。
#[derive(Default)]
pub struct Core {
    thread: RefCell<Option<ITfThreadMgr>>,
    client: Cell<u32>,
    /// 切っているか。Windows の側の入切 (OPENCLOSE) は、ほかのプログラムや Windows が勝手に変えるので、元にしない。
    off: Cell<bool>,
    /// 日常のモードか。タスクバーの字にだけ使う (変換は exe が今のモードで行う)。exe の返事と、exe が覚えているモード (HKCU) から知る。
    daily: Cell<bool>,
    cookies: RefCell<Vec<u32>>,
    link: RefCell<Link>,
    composition: RefCell<Option<(ITfComposition, ITfContext)>>,
    /// 下線付きで見せている文字。
    shown: RefCell<String>,
    /// 選んでいる文節の場所 (UTF-16 での始まりと終わり)。打っている間は全体。
    focus: Cell<(i32, i32)>,
    /// 候補の窓が出ているか。
    candidates: Cell<bool>,
    /// 左側の文が分からなくなった。次に打つ前に、向こうにも忘れさせる。
    stale: Cell<bool>,
    /// 最後に確定した文字。カーソルの左と違っていたら、カーソルが動いている。
    last: Cell<Option<u16>>,
    /// 打ち始める所の、カーソルの前の文。左側の文が分からなくなったときだけ向こうへ送り、すぐ捨てる。
    before: RefCell<String>,
    /// カーソルの前の文を読めたことがあるか。無ければ、読めないアプリかもしれない。
    reads: Cell<bool>,
    layout: RefCell<Option<(ITfSource, u32)>>,
    /// 下線の番号 (細い線、太い線)。
    atoms: Cell<Option<(u32, u32)>>,
    /// タスクバーの表示と、変わったことを知らせる先。
    button: RefCell<Option<ITfLangBarItemButton>>,
    bar: RefCell<Option<ITfLangBarItemSink>>,
}

enum Step {
    /// アプリに渡す。
    Pass,
    /// こちらで使う。
    Take(String),
    /// 見えているとおりに確定してから、アプリに渡す。
    Finish,
    Switch(bool),
    /// 数学と日常のモードを替える。
    Mode,
}

type Body = Box<dyn FnOnce(u32) -> Result<()>>;

#[implement(ITfEditSession)]
struct Edit(Cell<Option<Body>>);

impl ITfEditSession_Impl for Edit_Impl {
    fn DoEditSession(&self, ec: u32) -> Result<()> {
        guard(|| self.0.take().map_or(Ok(()), |body| body(ec)))
    }
}

/// 文書を読み書きする。今すぐできなければ、later のときだけ、後でする。
fn edit(context: &ITfContext, client: u32, write: bool, later: bool, body: impl FnOnce(u32) -> Result<()> + 'static) -> Result<()> {
    let session: ITfEditSession = Edit(Cell::new(Some(Box::new(body)))).into();
    let access = if write { TF_ES_READWRITE } else { TF_ES_READ };
    unsafe {
        match context.RequestEditSession(client, &session, TF_ES_SYNC | access) {
            Ok(result) if result == TF_E_SYNCHRONOUS && later => context.RequestEditSession(client, &session, TF_ES_ASYNCDONTCARE | access)?.ok(),
            result => result?.ok(),
        }
    }
}

fn compartment(owner: &impl Interface, id: &GUID) -> Result<ITfCompartment> {
    unsafe { owner.cast::<ITfCompartmentMgr>()?.GetCompartment(id) }
}

fn is_set(owner: &impl Interface, id: &GUID) -> bool {
    let value = || unsafe { i32::try_from(&compartment(owner, id)?.GetValue()?) };
    value().is_ok_and(|v| v != 0)
}

/// カーソルを、range の終わりに置く。
fn select(context: &ITfContext, ec: u32, range: &ITfRange) -> Result<()> {
    unsafe {
        let range = range.Clone()?;
        range.Collapse(ec, TF_ANCHOR_END)?;
        let style = TF_SELECTIONSTYLE { ase: TF_AE_NONE, fInterimChar: false.into() };
        let mut selection = [TF_SELECTION { range: ManuallyDrop::new(Some(range)), style }];
        let result = context.SetSelection(ec, &selection);
        ManuallyDrop::drop(&mut selection[0].range);
        result
    }
}

/// カーソルの場所 (選んでいる範囲)。
fn selection(context: &ITfContext, ec: u32) -> Result<ITfRange> {
    let mut selection = [TF_SELECTION::default()];
    let mut count = 0;
    unsafe { context.GetSelection(ec, TF_DEFAULT_SELECTION, &mut selection, &mut count)? };
    let [first] = selection;
    ManuallyDrop::into_inner(first.range).ok_or_else(|| E_FAIL.into())
}

/// 打ってはいけない欄 (パスワードなど) か。
fn is_secret(context: &ITfContext, ec: u32, range: &ITfRange) -> Result<bool> {
    unsafe {
        let value = context.GetAppProperty(&GUID_PROP_INPUTSCOPE)?.GetValue(ec, range)?;
        // 種類を言わない欄は、ふつうの欄
        let Ok(scope) = IUnknown::try_from(&value).and_then(|v| v.cast::<ITfInputScope>()) else { return Ok(false) };
        let (mut list, mut count) = (std::ptr::null_mut(), 0);
        scope.GetInputScopes(&mut list, &mut count)?;
        if list.is_null() {
            return Ok(false);
        }
        const SECRET: [InputScope; 5] = [IS_PASSWORD, IS_NUMERIC_PASSWORD, IS_NUMERIC_PIN, IS_ALPHANUMERIC_PIN, IS_ALPHANUMERIC_PIN_SET];
        let secret = std::slice::from_raw_parts(list, count as usize).iter().any(|s| SECRET.contains(s));
        CoTaskMemFree(Some(list.cast()));
        Ok(secret)
    }
}

impl Core {
    fn composing(&self) -> bool {
        self.composition.borrow().is_some()
    }

    fn thread(&self) -> Option<ITfThreadMgr> {
        self.thread.borrow().clone()
    }

    /// Windows の側の入切を、こちらに合わせる。
    fn tell_open(&self) -> Result<()> {
        let thread = self.thread().ok_or(E_FAIL)?;
        let on = !self.is_off();
        if is_set(&thread, &GUID_COMPARTMENT_KEYBOARD_OPENCLOSE) == on {
            return Ok(());
        }
        unsafe { compartment(&thread, &GUID_COMPARTMENT_KEYBOARD_OPENCLOSE)?.SetValue(self.client.get(), &VARIANT::from(on as i32)) }
    }

    fn judge(self: &Rc<Self>, context: &ITfContext, w: WPARAM, l: LPARAM) -> Step {
        let Some(press) = keys::read(w, l) else { return Step::Pass };
        let composing = self.composing();
        let has = |list: &[String]| list.contains(&press.name);
        let wanted = {
            let keys = &self.link.borrow().keys;
            if has(&keys.toggle) {
                return Step::Switch(self.off.get());
            } else if has(&keys.on) {
                return Step::Switch(true);
            } else if has(&keys.off) {
                return Step::Switch(false);
            } else if has(&keys.mode) && !self.is_off() {
                return Step::Mode;
            }
            press.typed || has(if composing { &keys.composing } else { &keys.idle })
        };
        if wanted && (composing || self.may_start(context)) {
            return Step::Take(press.name);
        } else if press.quiet {
            return Step::Pass;
        } else if composing {
            return Step::Finish;
        }
        self.stale.set(true);
        Step::Pass
    }

    /// ここで打ち始めてよいか。
    fn may_start(self: &Rc<Self>, context: &ITfContext) -> bool {
        // 書けない欄では、1 文字のキーがアプリの操作になっていることがある
        let read_only = unsafe { context.GetStatus() }.is_ok_and(|s| s.dwDynamicFlags & TS_SD_READONLY != 0);
        if self.is_off() || read_only || is_set(context, &GUID_COMPARTMENT_KEYBOARD_DISABLED) || is_set(context, &GUID_COMPARTMENT_EMPTYCONTEXT) {
            return false;
        }
        let seen = Rc::new(RefCell::new((true, Vec::new())));
        let (to, at) = (seen.clone(), context.clone());
        let looked = edit(context, self.client.get(), false, false, move |ec| unsafe {
            let range = selection(&at, ec)?;
            let secret = is_secret(&at, ec, &range).unwrap_or(false);
            let mut read = Vec::new();
            if !secret {
                let before = range.Clone()?;
                let (mut moved, mut len, mut text) = (0, 0, [0; BEFORE]);
                before.Collapse(ec, TF_ANCHOR_START)?;
                if before.ShiftStart(ec, -(BEFORE as i32), &mut moved, std::ptr::null()).and_then(|_| before.GetText(ec, 0, &mut text, &mut len)).is_ok() {
                    read = text[..(len as usize).min(BEFORE)].to_vec();
                }
            }
            *to.borrow_mut() = (secret, read);
            Ok(())
        });
        let (secret, text) = seen.take();
        if looked.is_err() || secret {
            return false;
        }
        // 前の文を読めていたアプリで何も無ければ、空の欄 (送った後のチャットなど)。読めないアプリでは、続きと見たままにする
        let moved = match text.last() {
            Some(&c) => Some(c) != self.last.get(),
            None => self.reads.get(),
        };
        if moved {
            self.stale.set(true);
        }
        if !text.is_empty() {
            self.reads.set(true);
        }
        *self.before.borrow_mut() = String::from_utf16_lossy(&text);
        let _ = self.tell_open();
        self.link.borrow_mut().ready()
    }

    /// キーを渡し、返ってきたとおりに書く。アプリにキーを渡さないなら true。
    fn press(self: &Rc<Self>, context: &ITfContext, event: Event) -> bool {
        let typed = if let Event::Key(name) = &event { Some(name.clone()) } else { None };
        let composing = self.composing();
        let reply = {
            let mut link = self.link.borrow_mut();
            let stale = self.stale.take();
            let before = self.before.take();
            if stale {
                link.ask(Event::Reset);
                if !before.is_empty() {
                    link.ask(Event::Before(before));
                }
            }
            // 打っている途中で向こうが入れ替わると、向こうは前の打鍵を知らない。続けると、見えている文字が消える
            let lost = composing && (stale || !link.is_connected());
            if lost { None } else { link.send(event) }
        };
        if let Some(daily) = reply.as_ref().and_then(|r| r.daily) {
            self.set_daily(daily);
        }
        let Some(reply) = reply else {
            // 相手がいなくなった。見えている文字と、いま打った文字を残す
            let mut text = self.shown.borrow().clone();
            if let Some([c]) = typed.as_ref().map(|t| t.as_bytes()) {
                text.push(*c as char);
            }
            self.stale.set(true);
            self.candidates.set(false);
            let _ = self.show(context, text, Vec::new());
            return typed.is_some();
        };
        self.candidates.set(reply.candidates);
        if (reply.handled || !reply.commit.is_empty()) && self.show(context, reply.commit, reply.preedit).is_err() {
            self.stale.set(true);
            // 打ち始められなかった。受け取ったことにすると、打った文字が消える
            return composing || self.composing();
        }
        reply.handled
    }

    fn show(self: &Rc<Self>, context: &ITfContext, commit: String, preedit: Vec<Piece>) -> Result<()> {
        let (core, at) = (self.clone(), context.clone());
        edit(context, self.client.get(), true, true, move |ec| core.write(&at, ec, &commit, &preedit))
    }

    fn write(self: &Rc<Self>, context: &ITfContext, ec: u32, commit: &str, preedit: &[Piece]) -> Result<()> {
        if !commit.is_empty() || preedit.is_empty() {
            self.finish(context, ec, commit)?;
            if preedit.is_empty() {
                return Ok(());
            }
        }
        let current = self.composition.borrow().as_ref().map(|c| c.0.clone());
        let composition = match current {
            Some(composition) => composition,
            None => self.begin(context, ec)?,
        };
        let text: String = preedit.iter().map(|p| p.text.as_str()).collect();
        self.focus.set((0, wide(&text).len() as i32));
        unsafe {
            let range = composition.GetRange()?;
            range.SetText(ec, 0, &wide(&text))?;
            self.shown.replace(text);
            let property = context.GetProperty(&GUID_PROP_ATTRIBUTE)?;
            let (plain, focus) = self.atoms()?;
            let mut at = 0;
            for piece in preedit {
                let end = at + wide(&piece.text).len() as i32;
                if piece.focus {
                    self.focus.set((at, end));
                }
                let atom = if piece.focus { focus } else { plain };
                property.SetValue(ec, &part(&range, ec, at, end)?, &VARIANT::from(atom as i32))?;
                at = end;
            }
            select(context, ec, &range)?;
        }
        self.place(context, ec);
        Ok(())
    }

    fn atoms(&self) -> Result<(u32, u32)> {
        if let Some(atoms) = self.atoms.get() {
            return Ok(atoms);
        }
        let atoms = unsafe {
            let categories: ITfCategoryMgr = CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)?;
            (categories.RegisterGUID(&PLAIN)?, categories.RegisterGUID(&FOCUS)?)
        };
        self.atoms.set(Some(atoms));
        Ok(atoms)
    }

    fn begin(self: &Rc<Self>, context: &ITfContext, ec: u32) -> Result<ITfComposition> {
        let sink: ITfCompositionSink = Watcher(self.clone()).into();
        let composition = unsafe {
            let range = context.cast::<ITfInsertAtSelection>()?.InsertTextAtSelection(ec, TF_IAS_QUERYONLY, &[])?;
            context.cast::<ITfContextComposition>()?.StartComposition(ec, &range, &sink)?
        };
        self.composition.replace(Some((composition.clone(), context.clone())));
        self.watch(Some(context));
        Ok(composition)
    }

    /// 打ちかけを text に置きかえて、終わる。
    fn finish(self: &Rc<Self>, context: &ITfContext, ec: u32, text: &str) -> Result<()> {
        let current = self.composition.take();
        self.shown.take();
        self.watch(None);
        let text = wide(text);
        if let Some(last) = text.last() {
            self.last.set(Some(*last));
        }
        unsafe {
            match current {
                Some((composition, _)) => {
                    let range = composition.GetRange()?;
                    let _ = context.GetProperty(&GUID_PROP_ATTRIBUTE).and_then(|p| p.Clear(ec, &range));
                    let written = range.SetText(ec, 0, &text).and_then(|_| select(context, ec, &range));
                    composition.EndComposition(ec)?;
                    written
                }
                None if text.is_empty() => Ok(()),
                None => {
                    let range = context.cast::<ITfInsertAtSelection>()?.InsertTextAtSelection(ec, INSERT_TEXT_AT_SELECTION_FLAGS(0), &text)?;
                    select(context, ec, &range)
                }
            }
        }
    }

    /// 候補の窓の場所を知らせる。
    fn place(&self, context: &ITfContext, ec: u32) {
        if !self.candidates.get() {
            return;
        }
        let Some(composition) = self.composition.borrow().as_ref().map(|c| c.0.clone()) else { return };
        let (start, end) = self.focus.get();
        let found = || unsafe {
            let view = context.GetActiveView()?;
            let range = part(&composition.GetRange()?, ec, start, end)?;
            let (mut rect, mut clipped) = (RECT::default(), BOOL::default());
            view.GetTextExt(ec, &range, &mut rect, &mut clipped)?;
            Ok::<_, windows::core::Error>((rect, view.GetWnd().unwrap_or_default()))
        };
        if let Some((rect, window)) = found().ok().filter(|(r, _)| r.bottom > r.top).or_else(caret) {
            let rect = physical(window, rect);
            self.link.borrow_mut().ask(Event::Caret(rect));
        }
    }

    /// 文字の場所が変わったら知らせてもらう。
    fn watch(self: &Rc<Self>, context: Option<&ITfContext>) {
        let old = self.layout.take();
        if let Some((source, cookie)) = old {
            unsafe {
                let _ = source.UnadviseSink(cookie);
            }
        }
        let advise = |context: &ITfContext| unsafe {
            let source: ITfSource = context.cast()?;
            let sink: ITfTextLayoutSink = Watcher(self.clone()).into();
            let cookie = source.AdviseSink(&ITfTextLayoutSink::IID, &sink)?;
            Ok::<_, windows::core::Error>((source, cookie))
        };
        let new = context.and_then(|c| advise(c).ok());
        self.layout.replace(new);
    }

    /// 見えている文字を残して終わる (入力欄から離れるとき)。向こうの状態も消す。
    fn leave(self: &Rc<Self>) {
        self.stale.set(true);
        let current = self.composition.take();
        let Some((composition, context)) = current else { return };
        self.forget();
        let at = context.clone();
        let _ = edit(&context, self.client.get(), true, true, move |ec| unsafe {
            let _ = composition.GetRange().and_then(|r| at.GetProperty(&GUID_PROP_ATTRIBUTE)?.Clear(ec, &r));
            composition.EndComposition(ec)
        });
    }

    fn forget(self: &Rc<Self>) {
        self.shown.take();
        self.candidates.set(false);
        self.watch(None);
        self.link.borrow_mut().ask(Event::Reset);
    }

    pub fn switch(self: &Rc<Self>, on: bool) {
        let context = self.composition.borrow().as_ref().map(|c| c.1.clone());
        if let Some(context) = context {
            self.press(&context, Event::Finish);
        }
        self.off.set(!on);
        let _ = self.tell_open();
        self.refresh_bar();
    }

    /// 数学と日常のモードを替える。打っている途中なら、見えているとおりに確定してから。
    pub fn switch_mode(self: &Rc<Self>, context: &ITfContext) {
        if self.composing() {
            self.press(context, Event::Finish);
        }
        let reply = self.link.borrow_mut().send(Event::Mode);
        if let Some(daily) = reply.and_then(|r| r.daily) {
            self.set_daily(daily);
        }
    }

    fn set_daily(&self, daily: bool) {
        if self.daily.replace(daily) != daily {
            self.refresh_bar();
        }
    }

    pub fn is_daily(&self) -> bool {
        self.daily.get()
    }

    /// タスクバーの表示を描き直してもらう。
    fn refresh_bar(&self) {
        let bar = self.bar.borrow().clone();
        if let Some(bar) = bar {
            unsafe {
                let _ = bar.OnUpdate(TF_LBI_ICON | TF_LBI_TEXT | TF_LBI_TOOLTIP);
            }
        }
    }

    /// 切か。管理者の権限で動くアプリでは、いつも切。
    pub fn is_off(&self) -> bool {
        self.off.get() || crate::link::is_elevated()
    }

    /// タスクバーの字。切なら A、入なら 数学のモードは あ、日常のモードは 日。
    pub fn mark(&self) -> &'static str {
        if self.is_off() {
            "A"
        } else if self.is_daily() {
            "日"
        } else {
            "あ"
        }
    }

    pub fn set_bar(&self, bar: Option<ITfLangBarItemSink>) {
        let old = self.bar.replace(bar);
        drop(old);
    }

    fn activate(self: &Rc<Self>, thread: &ITfThreadMgr, client: u32) -> Result<()> {
        self.thread.replace(Some(thread.clone()));
        self.client.set(client);
        self.stale.set(true);
        let watcher: ITfKeyEventSink = Watcher(self.clone()).into();
        unsafe {
            let source: ITfSource = thread.cast()?;
            for id in [ITfThreadMgrEventSink::IID, ITfThreadFocusSink::IID] {
                let cookie = source.AdviseSink(&id, &watcher)?;
                self.cookies.borrow_mut().push(cookie);
            }
        }
        let _ = self.tell_open();
        self.daily.set(crate::link::saved_daily().unwrap_or(false));
        self.link.borrow_mut().prepare();
        // 表示が出なくても、打てるようにはする
        let button: ITfLangBarItemButton = Button(self.clone()).into();
        if thread.cast::<ITfLangBarItemMgr>().and_then(|m| unsafe { m.AddItem(&button) }).is_ok() {
            self.button.replace(Some(button));
        }
        unsafe { thread.cast::<ITfKeystrokeMgr>()?.AdviseKeyEventSink(client, &watcher, true) }
    }

    fn deactivate(self: &Rc<Self>) {
        self.leave();
        let thread = self.thread.take();
        let button = self.button.take();
        if let Some(thread) = thread {
            unsafe {
                if let Some(button) = button {
                    let _ = thread.cast::<ITfLangBarItemMgr>().and_then(|m| m.RemoveItem(&button));
                }
                let _ = thread.cast::<ITfKeystrokeMgr>().and_then(|k| k.UnadviseKeyEventSink(self.client.get()));
                for cookie in self.cookies.take() {
                    let _ = thread.cast::<ITfSource>().and_then(|s| s.UnadviseSink(cookie));
                }
            }
        }
        self.set_bar(None);
        self.link.take();
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// range の中の、start から end まで (UTF-16)。
fn part(range: &ITfRange, ec: u32, start: i32, end: i32) -> Result<ITfRange> {
    unsafe {
        let part = range.Clone()?;
        let mut moved = 0;
        part.Collapse(ec, TF_ANCHOR_START)?;
        part.ShiftEnd(ec, end, &mut moved, std::ptr::null())?;
        part.ShiftStart(ec, start, &mut moved, std::ptr::null())?;
        Ok(part)
    }
}

/// 文字の場所を答えないアプリでは、Windows のカーソルの場所を使う。
fn caret() -> Option<(RECT, HWND)> {
    let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe {
        GetGUIThreadInfo(windows::Win32::System::Threading::GetCurrentThreadId(), &mut info).ok()?;
        let window = if info.hwndCaret.is_invalid() { info.hwndFocus } else { info.hwndCaret };
        let mut from = POINT { x: info.rcCaret.left, y: info.rcCaret.top };
        if window.is_invalid() || !ClientToScreen(window, &mut from).as_bool() {
            return None;
        }
        let (w, h) = (info.rcCaret.right - info.rcCaret.left, info.rcCaret.bottom - info.rcCaret.top);
        Some((RECT { left: from.x, top: from.y, right: from.x + w, bottom: from.y + h }, window))
    }
}

/// 拡大に対応していないアプリの座標を、画面の座標に直す。
fn physical(window: HWND, r: RECT) -> Rect {
    let turn = |x, y| {
        let mut p = POINT { x, y };
        unsafe {
            let _ = LogicalToPhysicalPointForPerMonitorDPI(Some(window), &mut p);
        }
        p
    };
    let (a, b) = (turn(r.left, r.top), turn(r.right, r.bottom));
    Rect { left: a.x, top: a.y, right: b.x, bottom: b.y }
}

#[implement(ITfTextInputProcessorEx, ITfDisplayAttributeProvider)]
struct Service(Rc<Core>);

impl ITfTextInputProcessor_Impl for Service_Impl {
    fn Activate(&self, thread: Ref<ITfThreadMgr>, client: u32) -> Result<()> {
        guard(|| self.0.activate(thread.ok()?, client))
    }

    fn Deactivate(&self) -> Result<()> {
        guard(|| {
            self.0.deactivate();
            Ok(())
        })
    }
}

impl ITfTextInputProcessorEx_Impl for Service_Impl {
    fn ActivateEx(&self, thread: Ref<ITfThreadMgr>, client: u32, flags: u32) -> Result<()> {
        // ログオンの画面などでは働かない
        if flags & TF_TMAE_SECUREMODE != 0 {
            return Ok(());
        }
        guard(|| self.0.activate(thread.ok()?, client))
    }
}

impl ITfDisplayAttributeProvider_Impl for Service_Impl {
    fn EnumDisplayAttributeInfo(&self) -> Result<IEnumTfDisplayAttributeInfo> {
        guard(|| Ok(List::default().into()))
    }

    fn GetDisplayAttributeInfo(&self, id: *const GUID) -> Result<ITfDisplayAttributeInfo> {
        guard(|| match unsafe { id.as_ref() } {
            Some(id) if [PLAIN, FOCUS].contains(id) => Ok(Attribute(*id).into()),
            _ => Err(E_INVALIDARG.into()),
        })
    }
}

/// Windows からの知らせを受ける。
#[implement(ITfKeyEventSink, ITfThreadMgrEventSink, ITfThreadFocusSink, ITfCompositionSink, ITfTextLayoutSink)]
struct Watcher(Rc<Core>);

impl ITfKeyEventSink_Impl for Watcher_Impl {
    fn OnSetFocus(&self, _: BOOL) -> Result<()> {
        Ok(())
    }

    fn OnTestKeyDown(&self, context: Ref<ITfContext>, w: WPARAM, l: LPARAM) -> Result<BOOL> {
        guard(|| {
            let Some(context) = context.as_ref() else { return Ok(false.into()) };
            let taken = match self.0.judge(context, w, l) {
                Step::Take(_) | Step::Switch(_) | Step::Mode => true,
                Step::Pass => false,
                // アプリに渡すキーは OnKeyDown に来ないので、ここで確定する。2 度呼ばれても、2 度目は Pass になる
                Step::Finish => self.0.press(context, Event::Finish),
            };
            Ok(taken.into())
        })
    }

    fn OnKeyDown(&self, context: Ref<ITfContext>, w: WPARAM, l: LPARAM) -> Result<BOOL> {
        guard(|| {
            let Some(context) = context.as_ref() else { return Ok(false.into()) };
            let taken = match self.0.judge(context, w, l) {
                Step::Take(name) => self.0.press(context, Event::Key(name)),
                Step::Pass => false,
                Step::Finish => self.0.press(context, Event::Finish),
                Step::Switch(on) => {
                    self.0.switch(on);
                    true
                }
                Step::Mode => {
                    self.0.switch_mode(context);
                    true
                }
            };
            Ok(taken.into())
        })
    }

    fn OnTestKeyUp(&self, _: Ref<ITfContext>, _: WPARAM, _: LPARAM) -> Result<BOOL> {
        Ok(false.into())
    }

    fn OnKeyUp(&self, _: Ref<ITfContext>, _: WPARAM, _: LPARAM) -> Result<BOOL> {
        Ok(false.into())
    }

    fn OnPreservedKey(&self, _: Ref<ITfContext>, _: *const GUID) -> Result<BOOL> {
        Ok(false.into())
    }
}

impl ITfThreadMgrEventSink_Impl for Watcher_Impl {
    fn OnInitDocumentMgr(&self, _: Ref<ITfDocumentMgr>) -> Result<()> {
        Ok(())
    }

    fn OnUninitDocumentMgr(&self, _: Ref<ITfDocumentMgr>) -> Result<()> {
        Ok(())
    }

    fn OnSetFocus(&self, to: Ref<ITfDocumentMgr>, _: Ref<ITfDocumentMgr>) -> Result<()> {
        guard(|| {
            let context = self.0.composition.borrow().as_ref().map(|c| c.1.clone());
            let here = context.and_then(|c| unsafe { c.GetDocumentMgr() }.ok());
            // 同じ欄に戻っただけなら、続ける
            if here.is_none() || here.as_ref() != to.as_ref() {
                self.0.leave();
            }
            Ok(())
        })
    }

    fn OnPushContext(&self, _: Ref<ITfContext>) -> Result<()> {
        Ok(())
    }

    fn OnPopContext(&self, _: Ref<ITfContext>) -> Result<()> {
        Ok(())
    }
}

impl ITfThreadFocusSink_Impl for Watcher_Impl {
    /// このウィンドウに戻った。ほかのアプリやトレイでモードが替わっていれば、タスクバーの字を合わせる。
    fn OnSetThreadFocus(&self) -> Result<()> {
        guard(|| {
            if let Some(daily) = crate::link::saved_daily() {
                self.0.set_daily(daily);
            }
            Ok(())
        })
    }

    /// 別のウィンドウに移った。
    fn OnKillThreadFocus(&self) -> Result<()> {
        guard(|| {
            self.0.leave();
            Ok(())
        })
    }
}

impl ITfCompositionSink_Impl for Watcher_Impl {
    /// アプリの側で打ちかけを終わらせた (クリックなど)。文字はそのまま残る。
    fn OnCompositionTerminated(&self, _: u32, ended: Ref<ITfComposition>) -> Result<()> {
        guard(|| {
            let current = self.0.composition.borrow().as_ref().map(|c| c.0.clone());
            if current.is_some() && current.as_ref() == ended.as_ref() {
                let gone = self.0.composition.take();
                drop(gone);
                self.0.stale.set(true);
                self.0.forget();
            }
            Ok(())
        })
    }
}

impl ITfTextLayoutSink_Impl for Watcher_Impl {
    fn OnLayoutChange(&self, context: Ref<ITfContext>, _: TfLayoutCode, _: Ref<ITfContextView>) -> Result<()> {
        guard(|| {
            if !self.0.candidates.get() {
                return Ok(());
            }
            let context = context.ok()?.clone();
            let (core, at) = (self.0.clone(), context.clone());
            edit(&context, self.0.client.get(), false, true, move |ec| {
                core.place(&at, ec);
                Ok(())
            })
        })
    }
}
