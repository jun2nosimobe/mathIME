//! タスクトレイのアイコンと、単語を追加する窓。

use crate::shared::Shared;
use mk_core::{romaji, Mode};
use mk_data::add::{add, Added};
use std::cell::RefCell;
use std::sync::Arc;
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateFontW, DeleteObject, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, COLOR_BTNFACE, DEFAULT_CHARSET, HBRUSH, HFONT, OUT_DEFAULT_PRECIS};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemServices::SS_NOPREFIX;
use windows::Win32::UI::Controls::InitCommonControls;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::Ime::{ImmAssociateContext, HIMC};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows::Win32::UI::Shell::{ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW};
use windows::Win32::UI::WindowsAndMessaging::*;

const TRAY: u32 = WM_APP + 1;
/// 辞書か設定が変わった。
pub const CHANGED: u32 = WM_APP + 2;

const ADD: usize = 1;
const LIST: usize = 2;
const FOLDER: usize = 3;
const SETTINGS: usize = 4;
const MODE: usize = 5;
const AHEAD: usize = 6;

// 窓の中の部品の番号。IDOK (1) は「足す」、IDCANCEL (2) は「閉じる」
const TEXT: i32 = 10;
const READING: i32 = 11;
const KANA: i32 = 12;
const RESULT: i32 = 13;
const FORCE: i32 = 14;
const TEXT_LABEL: i32 = 15;
const READING_LABEL: i32 = 16;

struct State {
    shared: Arc<Shared>,
    tray: HWND,
    dialog: Option<HWND>,
    settings: Option<HWND>,
    font: HFONT,
    /// 「それでも足す」で使うコスト。読みか表記を書き換えたら、無かったことにする。
    forced: Option<i32>,
    restart: u32,
    /// 設定の窓だけを出している (--settings)。閉じたら終わる。
    alone: bool,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with_borrow_mut(|s| f(s.as_mut().unwrap()))
}

/// 別のスレッドで動かす。足すのに時間がかかっても、入力は止まらない。
pub fn start(shared: Arc<Shared>) {
    std::thread::spawn(move || unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if let Err(error) = run(shared, false) {
            crate::popup::complain(&format!("トレイを作れませんでした: {error}"));
        }
    });
}

/// 設定の窓だけを出し、閉じるまで待つ。
pub fn settings_alone(shared: Arc<Shared>) {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if let Err(error) = run(shared, true) {
            crate::popup::complain(&format!("設定の窓を作れませんでした: {error}"));
        }
    }
}

unsafe fn run(shared: Arc<Shared>, alone: bool) -> Result<()> {
    InitCommonControls();
    let instance = GetModuleHandleW(None)?;
    let class = |name: PCWSTR, proc: WNDPROC| WNDCLASSW {
        lpfnWndProc: proc,
        hInstance: instance.into(),
        lpszClassName: name,
        hbrBackground: HBRUSH((COLOR_BTNFACE.0 as isize + 1) as _),
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        ..Default::default()
    };
    RegisterClassW(&class(w!("mathime.tray"), Some(on_tray)));
    RegisterClassW(&class(w!("mathime.add"), Some(on_dialog)));
    RegisterClassW(&class(crate::settings::CLASS, Some(crate::settings::on_window)));
    let tray = CreateWindowExW(WINDOW_EX_STYLE(0), w!("mathime.tray"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance.into()), None)?;
    let restart = RegisterWindowMessageW(w!("TaskbarCreated"));
    if !alone {
        shared.notify(tray, CHANGED);
    }
    STATE.set(Some(State { shared, tray, dialog: None, settings: None, font: HFONT::default(), forced: None, restart, alone }));
    if alone {
        command(SETTINGS);
        if state(|s| s.settings.is_none()) {
            return Ok(());
        }
    } else {
        icon(tray, NIM_ADD);
    }
    let mut message = MSG::default();
    while GetMessageW(&mut message, None, 0, 0).as_bool() {
        let windows = state(|s| [s.dialog, s.settings]);
        if windows.into_iter().flatten().any(|d| IsDialogMessageW(d, &message).as_bool()) {
            continue;
        }
        let _ = TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    if !alone {
        icon(tray, NIM_DELETE);
    }
    Ok(())
}

unsafe fn icon(tray: HWND, what: windows::Win32::UI::Shell::NOTIFY_ICON_MESSAGE) {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: tray,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TRAY,
        hIcon: mk_icon::glyph(state(|s| mark(s.shared.mode()))).unwrap_or_default(),
        ..Default::default()
    };
    let tip = state(|s| match s.shared.error() {
        Some(error) => format!("mathIME: {error}"),
        None => format!("mathIME {}のモード (自分の語 {})", s.shared.mode().name(), s.shared.words()),
    });
    // 最後の 1 文字は、終わりの印のために空けておく
    for (to, from) in data.szTip.iter_mut().take(127).zip(tip.encode_utf16()) {
        *to = from;
    }
    let _ = Shell_NotifyIconW(what, &data);
    let _ = DestroyIcon(data.hIcon);
}

/// トレイのアイコンの字。
fn mark(mode: Mode) -> &'static str {
    match mode {
        Mode::Math => "数",
        Mode::Daily => "日",
    }
}

unsafe extern "system" fn on_tray(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        TRAY if [WM_LBUTTONUP, WM_RBUTTONUP].contains(&(l.0 as u32)) => menu(window),
        WM_COMMAND => command(w.0 & 0xFFFF),
        CHANGED => icon(window, NIM_MODIFY),
        // 明るい色・暗い色が切り替わった
        WM_SETTINGCHANGE => icon(window, NIM_MODIFY),
        // エクスプローラーが起動し直すと、アイコンは消えている
        _ if STATE.with_borrow(|s| s.as_ref().is_some_and(|s| s.restart == message)) => icon(window, NIM_ADD),
        _ => return DefWindowProcW(window, message, w, l),
    }
    LRESULT(0)
}

unsafe fn menu(window: HWND) {
    let Ok(menu) = CreatePopupMenu() else { return };
    let daily = state(|s| s.shared.mode()) == Mode::Daily;
    let _ = AppendMenuW(menu, MF_STRING | if daily { MF_CHECKED } else { MF_UNCHECKED }, MODE, w!("日常のモード(&D)"));
    let ahead = state(|s| s.shared.ahead());
    let _ = AppendMenuW(menu, MF_STRING | if ahead { MF_CHECKED } else { MF_UNCHECKED }, AHEAD, w!("打っている間に予測を見せる(&P)"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    for (id, text) in [(ADD, w!("単語を追加(&A)...")), (LIST, w!("自分の単語を開く(&W)")), (SETTINGS, w!("設定(&S)...")), (FOLDER, w!("辞書と設定のフォルダを開く(&F)"))] {
        let _ = AppendMenuW(menu, MF_STRING, id, text);
    }
    let mut at = POINT::default();
    let _ = GetCursorPos(&mut at);
    // 前に出ておかないと、外を押してもメニューが消えない
    let _ = SetForegroundWindow(window);
    let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, None, window, None);
    let _ = DestroyMenu(menu);
    command(chosen.0 as usize);
}

unsafe fn command(id: usize) {
    let root = state(|s| s.shared.root().to_path_buf());
    match id {
        MODE => state(|s| s.shared.set_mode(s.shared.mode().other())),
        AHEAD => state(|s| s.shared.set_ahead(!s.shared.ahead())),
        ADD => open(),
        LIST => {
            let path = mk_data::words_path(&root);
            if !path.exists() {
                let _ = std::fs::write(&path, "# 読み<TAB>表記<TAB>コスト (小さいほど出やすい)。保存すると、すぐ効く\n");
            }
            // .tsv は表計算ソフトが開くことがあるので、メモ帳を名指しする
            let path = HSTRING::from(format!("\"{}\"", path.display()));
            ShellExecuteW(None, w!("open"), w!("notepad.exe"), &path, None, SW_SHOWNORMAL);
        }
        FOLDER => {
            ShellExecuteW(None, w!("open"), &HSTRING::from(root.as_os_str()), None, None, SW_SHOWNORMAL);
        }
        SETTINGS => {
            let (old, tray) = state(|s| (s.settings, s.tray));
            match old {
                Some(window) => {
                    let _ = SetForegroundWindow(window);
                }
                None => {
                    let window = crate::settings::open(tray, root, from_settings);
                    state(|s| s.settings = window);
                    if let Some(window) = window {
                        let _ = SetForegroundWindow(window);
                    }
                }
            }
        }
        _ => {}
    }
}

/// 設定の窓の そのほか のボタン。
fn from_settings(id: i32) {
    use crate::settings::{OTHER_ACCENTS, OTHER_ADD, OTHER_FOLDER, OTHER_WORDS};
    unsafe {
        match id {
            OTHER_ADD => open(),
            OTHER_WORDS => command(LIST),
            OTHER_FOLDER => command(FOLDER),
            OTHER_ACCENTS => {
                let path = state(|s| mk_data::accents_path(s.shared.root()));
                let path = HSTRING::from(format!("\"{}\"", path.display()));
                ShellExecuteW(None, w!("open"), w!("notepad.exe"), &path, None, SW_SHOWNORMAL);
            }
            _ => {}
        }
    }
}

/// 設定の窓が閉じた。
pub fn closed(window: HWND) {
    state(|s| {
        if s.settings == Some(window) {
            s.settings = None;
            if s.alone && s.dialog.is_none() {
                unsafe { PostQuitMessage(0) };
            }
        }
    });
}

/// 単語を追加する窓を出す。もう出ていれば、前に出す。
unsafe fn open() {
    let (old, tray) = state(|s| (s.dialog, s.tray));
    if let Some(dialog) = old {
        let _ = SetForegroundWindow(dialog);
        return;
    }
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
    let Ok(dialog) = CreateWindowExW(WS_EX_TOPMOST, w!("mathime.add"), w!("単語を追加"), style, CW_USEDEFAULT, CW_USEDEFAULT, 10, 10, Some(tray), None, None, None) else { return };
    state(|s| s.dialog = Some(dialog));
    let edit = WS_BORDER | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
    let button = WS_TABSTOP;
    for (class, text, style, id) in [
        (w!("STATIC"), w!("表記"), WINDOW_STYLE(0), TEXT_LABEL),
        (w!("EDIT"), w!(""), edit, TEXT),
        (w!("STATIC"), w!("読み"), WINDOW_STYLE(0), READING_LABEL),
        (w!("EDIT"), w!(""), edit, READING),
        (w!("STATIC"), w!(""), WINDOW_STYLE(SS_NOPREFIX.0), KANA),
        (w!("BUTTON"), w!("足す"), button | WINDOW_STYLE(BS_DEFPUSHBUTTON as u32), IDOK.0),
        (w!("BUTTON"), w!("それでも足す"), button | WS_DISABLED, FORCE),
        (w!("BUTTON"), w!("閉じる"), button, IDCANCEL.0),
        (w!("STATIC"), w!(""), WINDOW_STYLE(SS_NOPREFIX.0), RESULT),
    ] {
        let _ = CreateWindowExW(WINDOW_EX_STYLE(0), class, text, WS_CHILD | WS_VISIBLE | style, 0, 0, 0, 0, Some(dialog), Some(HMENU(id as isize as _)), None, None);
    }
    // 読みは、ローマ字をそのまま打ってもらう
    if let Ok(reading) = GetDlgItem(Some(dialog), READING) {
        ImmAssociateContext(reading, HIMC::default());
    }
    layout(dialog);
    changed(dialog);
    let _ = ShowWindow(dialog, SW_SHOW);
    let _ = SetForegroundWindow(dialog);
    if let Ok(text) = GetDlgItem(Some(dialog), TEXT) {
        let _ = SetFocus(Some(text));
    }
}

/// 今の画面の拡大率に合わせて、部品を並べる。
unsafe fn layout(dialog: HWND) {
    let dpi = GetDpiForWindow(dialog);
    let px = |n: i32| n * dpi as i32 / 96;
    let font = CreateFontW(-px(15), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Yu Gothic UI"));
    for (id, x, y, w, h) in [
        (TEXT_LABEL, 16, 20, 44, 24),
        (TEXT, 64, 16, 360, 28),
        (READING_LABEL, 16, 56, 44, 24),
        (READING, 64, 52, 360, 28),
        (KANA, 64, 84, 360, 24),
        (IDOK.0, 64, 114, 100, 30),
        (FORCE, 172, 114, 120, 30),
        (IDCANCEL.0, 324, 114, 100, 30),
        (RESULT, 16, 156, 408, 250),
    ] {
        if let Ok(part) = GetDlgItem(Some(dialog), id) {
            let _ = MoveWindow(part, px(x), px(y), px(w), px(h), true);
            SendMessageW(part, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        }
    }
    let old = state(|s| std::mem::replace(&mut s.font, font));
    let _ = DeleteObject(old.into());
    let mut size = windows::Win32::Foundation::RECT { right: px(440), bottom: px(416), ..Default::default() };
    let _ = AdjustWindowRectExForDpi(&mut size, WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU, false, WS_EX_TOPMOST, dpi);
    let _ = SetWindowPos(dialog, None, 0, 0, size.right - size.left, size.bottom - size.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
}

unsafe fn read(dialog: HWND, id: i32) -> String {
    let mut text = [0; 400];
    let len = GetDlgItemTextW(dialog, id, &mut text) as usize;
    String::from_utf16_lossy(&text[..len]).trim().to_string()
}

unsafe fn write(dialog: HWND, id: i32, text: &str) {
    let _ = SetDlgItemTextW(dialog, id, &HSTRING::from(text));
}

/// 表記と読み。英単語は読みが要らない。
unsafe fn input(dialog: HWND) -> std::result::Result<(String, String), &'static str> {
    let (text, typed) = (read(dialog, TEXT), read(dialog, READING));
    if text.is_empty() {
        return Err("表記を書いてください。英単語は、読みを空けておきます。");
    }
    if typed.is_empty() {
        let word = text.len() >= 2 && text.bytes().all(|c| c.is_ascii_alphabetic() || c == b'-');
        return if word { Ok((text.clone(), text)) } else { Err("読みを、ローマ字かひらがなで書いてください。") };
    }
    match romaji::reading(&typed) {
        Some(reading) => Ok((reading, text)),
        None => Err("読みを、ローマ字かひらがなで書いてください。"),
    }
}

/// 書き換えられた。読みがどう読めるかを見せる。
unsafe fn changed(dialog: HWND) {
    state(|s| s.forced = None);
    enable(dialog, FORCE, false);
    write(dialog, RESULT, "");
    match input(dialog) {
        Ok((reading, text)) if reading == text => write(dialog, KANA, "英単語として足します"),
        Ok((reading, _)) => write(dialog, KANA, &reading),
        Err(hint) => write(dialog, KANA, hint),
    }
}

unsafe fn enable(dialog: HWND, id: i32, on: bool) {
    if let Ok(part) = GetDlgItem(Some(dialog), id) {
        let _ = EnableWindow(part, on);
    }
}

unsafe fn submit(dialog: HWND, cost: Option<i32>) {
    let (reading, text) = match input(dialog) {
        Ok(input) => input,
        Err(hint) => return write(dialog, RESULT, hint),
    };
    let shared = state(|s| s.shared.clone());
    write(dialog, RESULT, "確かめています…");
    let _ = windows::Win32::Graphics::Gdi::UpdateWindow(GetDlgItem(Some(dialog), RESULT).unwrap_or_default());
    // 使っているものは触らず、新しく読んだものに足す。うまくいけば、見張りが入れ替える
    let result = mk_data::load(shared.root(), Mode::Math).map_err(Into::into).and_then(|(mut engine, _)| add(&mut engine, &reading, &text, cost));
    let lines = |head: String, changes: &[String]| changes.iter().fold(head, |all, c| all + "\n" + c);
    let (message, forced) = match result {
        Ok(Added::Needless) => (format!("「{reading}」は、足さなくても「{text}」になります。"), None),
        Ok(Added::Done { before, changes, .. }) => {
            shared.reload();
            let head = format!("足しました: {reading} → {text} (前は {before})");
            (if changes.is_empty() { head } else { lines(head + "\n\nほかに変わるもの:", &changes) }, None)
        }
        Ok(Added::Breaks { cost, changes }) => (lines("まだ足していません。足すと、次が変わります:".into(), &changes), Some(cost)),
        Err(error) => (error.to_string(), None),
    };
    write(dialog, RESULT, &message);
    state(|s| s.forced = forced);
    enable(dialog, FORCE, forced.is_some());
}

unsafe extern "system" fn on_dialog(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_COMMAND => {
            let (id, code) = ((w.0 & 0xFFFF) as i32, (w.0 >> 16) as u32);
            match id {
                TEXT | READING if code == EN_CHANGE => changed(window),
                _ if id == IDOK.0 => submit(window, None),
                FORCE => {
                    let cost = state(|s| s.forced);
                    if cost.is_some() {
                        submit(window, cost);
                    }
                }
                _ if id == IDCANCEL.0 => {
                    let _ = DestroyWindow(window);
                }
                _ => {}
            }
        }
        WM_DPICHANGED => layout(window),
        WM_CLOSE => {
            let _ = DestroyWindow(window);
        }
        WM_DESTROY => state(|s| {
            s.dialog = None;
            if s.alone && s.settings.is_none() {
                PostQuitMessage(0);
            }
        }),
        _ => return DefWindowProcW(window, message, w, l),
    }
    LRESULT(0)
}
