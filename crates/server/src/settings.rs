//! 設定の窓。ローマ字のつづり・キーの割り当て・そのほか の 3 枚。保存すると、見張りが読み直す。

use crate::keys;
use mk_data::habits::{self, Choices, GROUPS, RARE, SMALL};
use std::cell::RefCell;
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateFontW, DeleteObject, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, HFONT, OUT_DEFAULT_PRECIS};
use windows::Win32::System::SystemServices::SS_NOPREFIX;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("mathime.settings");

// 部品の番号。IDOK (1) は「保存」、IDCANCEL (2) は「閉じる」。百の位がページ (0 は全部のページに共通)
const TABS: i32 = 10;
const STATUS: i32 = 11;
const SPELL_NOTE: i32 = 100;
const SPELL_LABEL: i32 = 110;
const SPELL_CHOICE: i32 = 130;
const SPELL_SMALL: i32 = 150;
const SPELL_RARE: i32 = 151;
const KEY_LIST: i32 = 200;
const KEY_NAME: i32 = 202;
const KEY_CTRL: i32 = 203;
const KEY_ALT: i32 = 204;
const KEY_SHIFT: i32 = 205;
const KEY_WIN: i32 = 206;
const KEY_ACTION: i32 = 207;
const KEY_ADD: i32 = 208;
const KEY_REMOVE: i32 = 209;
const KEY_RESET: i32 = 210;
const KEY_NOTE: i32 = 211;
const KEY_LABEL: i32 = 212;
const KEY_ACTION_LABEL: i32 = 213;
pub const OTHER_ADD: i32 = 301;
pub const OTHER_WORDS: i32 = 302;
pub const OTHER_ACCENTS: i32 = 303;
pub const OTHER_FOLDER: i32 = 304;
const OTHER_NOTE: i32 = 305;

const MODIFIERS: [(i32, &str); 4] = [(KEY_CTRL, "Ctrl+"), (KEY_ALT, "Alt+"), (KEY_SHIFT, "Shift+"), (KEY_WIN, "Win+")];
const TAB_NAMES: [&str; 3] = ["ローマ字", "キー", "そのほか"];

struct Page {
    root: std::path::PathBuf,
    keys: Vec<(String, String)>,
    font: HFONT,
    /// そのほか のボタンを押したときに呼ぶもの (トレイの働き)。
    other: fn(i32),
}

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

fn page<T>(f: impl FnOnce(&mut Page) -> T) -> T {
    PAGE.with_borrow_mut(|p| f(p.as_mut().unwrap()))
}

fn habits_path(root: &std::path::Path) -> std::path::PathBuf {
    root.join("settings/habits.tsv")
}

/// 窓を作る。other は、そのほか のボタンの番号を受け取る。
pub unsafe fn open(owner: HWND, root: std::path::PathBuf, other: fn(i32)) -> Option<HWND> {
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
    let window = CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, w!("mathIME の設定"), style, CW_USEDEFAULT, CW_USEDEFAULT, 10, 10, Some(owner), None, None, None).ok()?;
    let keys = keys::entries(&std::fs::read_to_string(keys::path(&root)).unwrap_or_else(|_| keys::default_text().into()));
    let choices = habits::read(&std::fs::read_to_string(habits_path(&root)).unwrap_or_default());
    PAGE.set(Some(Page { root, keys, font: HFONT::default(), other }));

    let child = |class: PCWSTR, text: &str, style: WINDOW_STYLE, id: i32| {
        CreateWindowExW(WINDOW_EX_STYLE(0), class, &HSTRING::from(text), WS_CHILD | style, 0, 0, 0, 0, Some(window), Some(HMENU(id as isize as _)), None, None).unwrap_or_default()
    };
    let label = WINDOW_STYLE(SS_NOPREFIX.0);
    let combo = WS_TABSTOP | WS_VSCROLL | WINDOW_STYLE(CBS_DROPDOWNLIST as u32);
    let check = WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32);
    let button = WS_TABSTOP;

    let tabs = child(WC_TABCONTROLW, "", WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | WINDOW_STYLE(TCS_BUTTONS | TCS_FLATBUTTONS), TABS);
    for (i, name) in TAB_NAMES.iter().enumerate() {
        let mut text: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let item = TCITEMW { mask: TCIF_TEXT, pszText: PWSTR(text.as_mut_ptr()), ..Default::default() };
        SendMessageW(tabs, TCM_INSERTITEMW, Some(WPARAM(i)), Some(LPARAM(&item as *const _ as isize)));
    }
    child(w!("BUTTON"), "保存", WS_VISIBLE | button | WINDOW_STYLE(BS_DEFPUSHBUTTON as u32), IDOK.0);
    child(w!("BUTTON"), "閉じる", WS_VISIBLE | button, IDCANCEL.0);
    child(w!("STATIC"), "", WS_VISIBLE | label, STATUS);

    // ローマ字
    child(w!("STATIC"), "ふだん使わないつづりを選ぶと、そのつづりは英語として読みやすくなります (かなに読めなくはなりません)。", label, SPELL_NOTE);
    for (i, g) in GROUPS.iter().enumerate() {
        child(w!("STATIC"), g.kana, label, SPELL_LABEL + i as i32);
        let list = child(w!("COMBOBOX"), "", combo, SPELL_CHOICE + i as i32);
        add_item(list, "どれも使う");
        for (j, option) in g.options.iter().enumerate() {
            let others: Vec<&str> = g.options.iter().enumerate().filter(|(k, _)| *k != j).map(|(_, o)| o[0]).collect();
            add_item(list, &format!("{} で打つ ({} は使わない)", option[0], others.join("・")));
        }
        SendMessageW(list, CB_SETCURSEL, Some(WPARAM(choices.groups[i].map_or(0, |c| c + 1))), None);
    }
    let examples = |list: &[&str]| list.iter().take(4).copied().collect::<Vec<_>>().join("・");
    child(w!("BUTTON"), &format!("小さいかなを l・x を付けて打たない ({} など)", examples(SMALL)), check, SPELL_SMALL);
    child(w!("BUTTON"), &format!("ほとんど使わないつづりを使わない ({} など)", examples(RARE)), check, SPELL_RARE);
    set_check(window, SPELL_SMALL, choices.small);
    set_check(window, SPELL_RARE, choices.rare);
    // 画面に出ないつづりの行は、保存するときにそのまま書き戻す
    OTHER.set(choices.other);

    // キー
    let list = child(WC_LISTVIEWW, "", WS_TABSTOP | WS_BORDER | WINDOW_STYLE(LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS), KEY_LIST);
    SendMessageW(list, LVM_SETEXTENDEDLISTVIEWSTYLE, None, Some(LPARAM((LVS_EX_FULLROWSELECT | LVS_EX_GRIDLINES) as isize)));
    for (i, name) in ["キー", "働き"].iter().enumerate() {
        let mut text: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let column = LVCOLUMNW { mask: LVCF_TEXT | LVCF_WIDTH, cx: 100, pszText: PWSTR(text.as_mut_ptr()), ..Default::default() };
        SendMessageW(list, LVM_INSERTCOLUMNW, Some(WPARAM(i)), Some(LPARAM(&column as *const _ as isize)));
    }
    child(w!("STATIC"), "キー", label, KEY_LABEL);
    let names = child(w!("COMBOBOX"), "", combo, KEY_NAME);
    keys::names().iter().for_each(|n| add_item(names, n));
    SendMessageW(names, CB_SETCURSEL, Some(WPARAM(0)), None);
    for (id, name) in MODIFIERS {
        child(w!("BUTTON"), name.trim_end_matches('+'), check, id);
    }
    child(w!("STATIC"), "働き", label, KEY_ACTION_LABEL);
    let actions = child(w!("COMBOBOX"), "", combo, KEY_ACTION);
    keys::actions().for_each(|a| add_item(actions, a));
    SendMessageW(actions, CB_SETCURSEL, Some(WPARAM(0)), None);
    child(w!("BUTTON"), "足す", button, KEY_ADD);
    child(w!("BUTTON"), "選んだものを外す", button, KEY_REMOVE);
    child(w!("BUTTON"), "はじめの割り当てに戻す", button, KEY_RESET);
    child(
        w!("STATIC"),
        "同じ働きに、いくつのキーを割り当ててもかまいません。Shift を付けたキーを書かなければ、付けないときと同じ働きをします。\
         英字と数字のキーは、Ctrl・Alt・Win と組み合わせたときだけ割り当てられます。ここに無いキーは、見えているとおりに確定してからアプリに渡します。",
        label,
        KEY_NOTE,
    );
    fill_keys(window);

    // そのほか
    child(w!("BUTTON"), "単語を追加...", button, OTHER_ADD);
    child(w!("BUTTON"), "自分の単語を開く", button, OTHER_WORDS);
    child(w!("BUTTON"), "修飾付きの語 (étale・Čech) を開く", button, OTHER_ACCENTS);
    child(w!("BUTTON"), "辞書と設定のフォルダを開く", button, OTHER_FOLDER);
    child(
        w!("STATIC"),
        "自分の単語と修飾付きの語は、メモ帳で開きます。保存すると、すぐ効きます。\n辞書と設定のフォルダには、この画面の設定のファイル (keys.tsv・habits.tsv) もあります。",
        label,
        OTHER_NOTE,
    );

    layout(window);
    // --settings の後の数で、はじめに出すページを選べる
    let first = std::env::args().nth(2).and_then(|n| n.parse().ok()).filter(|n| (0..TAB_NAMES.len() as i32).contains(n)).unwrap_or(0);
    SendMessageW(tabs, TCM_SETCURSEL, Some(WPARAM(first as usize)), None);
    show_page(window, first);
    let _ = ShowWindow(window, SW_SHOW);
    let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(tabs));
    Some(window)
}

thread_local! {
    static OTHER: RefCell<Vec<(String, i32)>> = const { RefCell::new(Vec::new()) };
}

unsafe fn item(window: HWND, id: i32) -> HWND {
    GetDlgItem(Some(window), id).unwrap_or_default()
}

unsafe fn add_item(combo: HWND, text: &str) {
    let text = HSTRING::from(text);
    SendMessageW(combo, CB_ADDSTRING, None, Some(LPARAM(text.as_ptr() as isize)));
}

unsafe fn selected(window: HWND, id: i32) -> usize {
    SendMessageW(item(window, id), CB_GETCURSEL, None, None).0.max(0) as usize
}

unsafe fn combo_text(window: HWND, id: i32) -> String {
    let combo = item(window, id);
    let at = SendMessageW(combo, CB_GETCURSEL, None, None).0;
    let len = SendMessageW(combo, CB_GETLBTEXTLEN, Some(WPARAM(at.max(0) as usize)), None).0;
    if at < 0 || len <= 0 {
        return String::new();
    }
    let mut text = vec![0u16; len as usize + 1];
    SendMessageW(combo, CB_GETLBTEXT, Some(WPARAM(at as usize)), Some(LPARAM(text.as_mut_ptr() as isize)));
    String::from_utf16_lossy(&text[..len as usize])
}

unsafe fn checked(window: HWND, id: i32) -> bool {
    SendMessageW(item(window, id), BM_GETCHECK, None, None).0 == BST_CHECKED.0 as isize
}

unsafe fn set_check(window: HWND, id: i32, on: bool) {
    SendMessageW(item(window, id), BM_SETCHECK, Some(WPARAM(if on { BST_CHECKED.0 } else { BST_UNCHECKED.0 } as usize)), None);
}

unsafe fn status(window: HWND, text: &str) {
    let _ = SetDlgItemTextW(window, STATUS, &HSTRING::from(text));
}

/// キーの一覧を、今の組で描き直す。
unsafe fn fill_keys(window: HWND) {
    let list = item(window, KEY_LIST);
    SendMessageW(list, LVM_DELETEALLITEMS, None, None);
    let keys = page(|p| p.keys.clone());
    for (row, (key, action)) in keys.iter().enumerate() {
        for (column, text) in [key, action].into_iter().enumerate() {
            let mut text: Vec<u16> = text.encode_utf16().chain([0]).collect();
            let mut cell = LVITEMW { mask: LVIF_TEXT, iItem: row as i32, iSubItem: column as i32, pszText: PWSTR(text.as_mut_ptr()), ..Default::default() };
            let message = if column == 0 { LVM_INSERTITEMW } else { LVM_SETITEMTEXTW };
            SendMessageW(list, message, Some(WPARAM(row)), Some(LPARAM(&mut cell as *mut _ as isize)));
        }
    }
}

unsafe fn show_page(window: HWND, index: i32) {
    for id in (SPELL_NOTE..=OTHER_NOTE).filter(|id| item(window, *id) != HWND::default()) {
        let _ = ShowWindow(item(window, id), if id / 100 == index + 1 { SW_SHOW } else { SW_HIDE });
    }
}

/// 今の画面の拡大率に合わせて、部品を並べる。
unsafe fn layout(window: HWND) {
    let dpi = GetDpiForWindow(window);
    let px = |n: i32| n * dpi as i32 / 96;
    let font = CreateFontW(-px(15), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Yu Gothic UI"));
    let (width, height) = (600, 560);
    let mut places: Vec<(i32, i32, i32, i32, i32)> = vec![
        (TABS, 16, 10, width - 32, 32),
        (IDOK.0, width - 232, height - 46, 104, 32),
        (IDCANCEL.0, width - 120, height - 46, 104, 32),
        (STATUS, 16, height - 44, width - 260, 28),
        (SPELL_NOTE, 24, 48, width - 48, 44),
        (SPELL_SMALL, 24, 104 + GROUPS.len() as i32 * 36, width - 48, 28),
        (SPELL_RARE, 24, 136 + GROUPS.len() as i32 * 36, width - 48, 28),
        (KEY_LIST, 24, 48, width - 48, 220),
        (KEY_LABEL, 24, 284, 40, 24),
        (KEY_NAME, 68, 280, 150, 300),
        (KEY_ACTION_LABEL, 24, 320, 40, 24),
        (KEY_ACTION, 68, 316, 200, 300),
        (KEY_ADD, 280, 314, 80, 30),
        (KEY_REMOVE, 368, 314, 140, 30),
        (KEY_RESET, 24, 354, 200, 30),
        (KEY_NOTE, 24, 394, width - 48, 96),
        (OTHER_ADD, 24, 52, 300, 32),
        (OTHER_WORDS, 24, 92, 300, 32),
        (OTHER_ACCENTS, 24, 132, 300, 32),
        (OTHER_FOLDER, 24, 172, 300, 32),
        (OTHER_NOTE, 24, 220, width - 48, 80),
    ];
    for (i, (id, _)) in MODIFIERS.iter().enumerate() {
        places.push((*id, 232 + i as i32 * 68, 282, 64, 24));
    }
    for i in 0..GROUPS.len() as i32 {
        places.push((SPELL_LABEL + i, 24, 104 + i * 36, 120, 24));
        places.push((SPELL_CHOICE + i, 148, 100 + i * 36, 320, 300));
    }
    for (id, x, y, w, h) in places {
        let part = item(window, id);
        let _ = MoveWindow(part, px(x), px(y), px(w), px(h), true);
        SendMessageW(part, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
    }
    let list = item(window, KEY_LIST);
    for column in 0..2 {
        SendMessageW(list, LVM_SETCOLUMNWIDTH, Some(WPARAM(column)), Some(LPARAM(px([220, 300][column]) as isize)));
    }
    let old = page(|p| std::mem::replace(&mut p.font, font));
    let _ = DeleteObject(old.into());
    let mut size = RECT { right: px(width), bottom: px(height), ..Default::default() };
    let _ = AdjustWindowRectExForDpi(&mut size, WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU, false, WINDOW_EX_STYLE(0), dpi);
    let _ = SetWindowPos(window, None, 0, 0, size.right - size.left, size.bottom - size.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
}

unsafe fn add_key(window: HWND) {
    let modifiers: String = MODIFIERS.iter().filter(|(id, _)| checked(window, *id)).map(|(_, m)| *m).collect();
    let name = combo_text(window, KEY_NAME);
    let key = modifiers.clone() + &name;
    if name.chars().count() == 1 && !["Ctrl+", "Alt+", "Win+"].iter().any(|m| modifiers.contains(m)) {
        return status(window, "英字と数字のキーは、Ctrl・Alt・Win のどれかと組み合わせてください。");
    }
    let action = combo_text(window, KEY_ACTION);
    let taken = page(|p| p.keys.iter().find(|e| e.0 == key).map(|e| e.1.clone()));
    match taken {
        Some(old) if old == action => return status(window, "もう割り当ててあります。"),
        Some(old) => {
            page(|p| p.keys.retain(|e| e.0 != key));
            status(window, &format!("{key} を、{old} から {action} に替えました (まだ保存していません)。"));
        }
        None => status(window, &format!("{key} に {action} を割り当てました (まだ保存していません)。")),
    }
    page(|p| p.keys.push((key, action)));
    fill_keys(window);
}

unsafe fn remove_key(window: HWND) {
    let at = SendMessageW(item(window, KEY_LIST), LVM_GETNEXTITEM, Some(WPARAM(usize::MAX)), Some(LPARAM(LVNI_SELECTED as isize))).0;
    if at < 0 {
        return status(window, "外すものを、一覧から選んでください。");
    }
    page(|p| p.keys.remove(at as usize));
    fill_keys(window);
    status(window, "外しました (まだ保存していません)。");
}

unsafe fn save(window: HWND) {
    let choices = Choices {
        groups: (0..GROUPS.len()).map(|i| selected(window, SPELL_CHOICE + i as i32).checked_sub(1)).collect(),
        small: checked(window, SPELL_SMALL),
        rare: checked(window, SPELL_RARE),
        other: OTHER.with_borrow(Clone::clone),
    };
    let (root, keys) = page(|p| (p.root.clone(), p.keys.clone()));
    let keys = match keys::render(&keys) {
        Ok(text) => text,
        Err(error) => return status(window, &format!("保存していません: {error}")),
    };
    let write = |path: std::path::PathBuf, text: String| {
        // 同じなら書かない (読み直しを起こさない)
        if std::fs::read_to_string(&path).ok().as_deref() == Some(text.as_str()) {
            return Ok(());
        }
        std::fs::create_dir_all(path.parent().unwrap())?;
        mk_data::replace(&path, text.as_bytes())
    };
    match write(habits_path(&root), habits::write(&choices)).and_then(|_| write(keys::path(&root), keys)) {
        Ok(()) => status(window, "保存しました。次に打ち始めるところから効きます。"),
        Err(error) => status(window, &format!("保存できませんでした: {error}")),
    }
}

pub unsafe extern "system" fn on_window(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_COMMAND => {
            let id = (w.0 & 0xFFFF) as i32;
            match id {
                _ if id == IDOK.0 => save(window),
                _ if id == IDCANCEL.0 => {
                    let _ = DestroyWindow(window);
                }
                KEY_ADD => add_key(window),
                KEY_REMOVE => remove_key(window),
                KEY_RESET => {
                    page(|p| p.keys = keys::entries(keys::default_text()));
                    fill_keys(window);
                    status(window, "はじめの割り当てに戻しました (まだ保存していません)。");
                }
                OTHER_ADD..=OTHER_FOLDER => (page(|p| p.other))(id),
                _ => {}
            }
        }
        WM_NOTIFY => {
            let header = &*(l.0 as *const NMHDR);
            if header.idFrom == TABS as usize && header.code == TCN_SELCHANGE {
                show_page(window, SendMessageW(item(window, TABS), TCM_GETCURSEL, None, None).0 as i32);
            }
        }
        WM_DPICHANGED => layout(window),
        WM_CLOSE => {
            let _ = DestroyWindow(window);
        }
        WM_DESTROY => {
            let font = page(|p| p.font);
            let _ = DeleteObject(font.into());
            PAGE.set(None);
            crate::tray::closed(window);
        }
        _ => return DefWindowProcW(window, message, w, l),
    }
    LRESULT(0)
}
