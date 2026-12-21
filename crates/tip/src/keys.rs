//! Windows のキーに名前を付ける。働きは決めない (exe の側の keys.tsv にある)。ここを変えると、DLL の入れ直しが要る。

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub struct Press {
    /// 文字のキーは打てる文字 ("a")。ほかは "Space" "Ctrl+Shift+M" など。
    pub name: String,
    pub typed: bool,
    /// 割り当てが無ければ、確定もせずにアプリに渡すキー (CapsLock、音量など)。
    pub quiet: bool,
}

#[rustfmt::skip]
const MODIFIERS: &[VIRTUAL_KEY] = &[
    VK_SHIFT, VK_CONTROL, VK_MENU, VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN, VK_PROCESSKEY,
];

#[rustfmt::skip]
const NAMES: &[(VIRTUAL_KEY, &str)] = &[
    (VK_SPACE, "Space"), (VK_RETURN, "Enter"), (VK_BACK, "Backspace"), (VK_ESCAPE, "Esc"), (VK_TAB, "Tab"),
    (VK_LEFT, "Left"), (VK_RIGHT, "Right"), (VK_UP, "Up"), (VK_DOWN, "Down"),
    (VK_HOME, "Home"), (VK_END, "End"), (VK_PRIOR, "PageUp"), (VK_NEXT, "PageDown"), (VK_INSERT, "Insert"), (VK_DELETE, "Delete"),
    (VK_CONVERT, "変換"), (VK_NONCONVERT, "無変換"),
];

/// 修飾キーを付けても名前を変えないもの。割り当てが無ければ、何もせずにアプリに渡す。
#[rustfmt::skip]
const QUIET: &[(VIRTUAL_KEY, &str)] = &[
    (VK_KANJI, "半角/全角"), (VK_DBE_SBCSCHAR, "半角/全角"), (VK_DBE_DBCSCHAR, "半角/全角"), (VK_IME_ON, "ImeOn"), (VK_IME_OFF, "ImeOff"),
    (VK_DBE_HIRAGANA, "かな"), (VK_DBE_KATAKANA, "かな"), (VK_DBE_ROMAN, "ローマ字"), (VK_DBE_NOROMAN, "ローマ字"),
    (VK_DBE_ALPHANUMERIC, "英数"), (VK_CAPITAL, "CapsLock"), (VK_NUMLOCK, "NumLock"), (VK_SCROLL, "ScrollLock"),
];

pub fn read(w: WPARAM, l: LPARAM) -> Option<Press> {
    let code = VIRTUAL_KEY(w.0 as u16);
    if MODIFIERS.contains(&code) {
        return None;
    }
    let find = |list: &[(VIRTUAL_KEY, &str)]| list.iter().find(|n| n.0 == code).map(|n| n.1.to_string());
    if let Some(name) = find(QUIET) {
        return Some(Press { name, typed: false, quiet: true });
    }
    let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0 as i32) } < 0;
    let command = [VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(down);
    let name = find(NAMES);
    // VK_PACKET は、ほかのプログラムが送った文字 (自動入力など)。変換せずに、そのまま入れてもらう
    if let Some(c) = character(code, l).filter(|_| !command && name.is_none() && code != VK_PACKET) {
        return Some(Press { name: (c as char).into(), typed: true, quiet: false });
    }
    let name = name.unwrap_or_else(|| match code.0 {
        0x30..=0x39 | 0x41..=0x5A => (code.0 as u8 as char).into(),
        0x70..=0x87 => format!("F{}", code.0 - 0x6F),
        _ => format!("0x{:02X}", code.0),
    });
    let held = [(VK_CONTROL, "Ctrl+"), (VK_MENU, "Alt+"), (VK_SHIFT, "Shift+"), (VK_LWIN, "Win+"), (VK_RWIN, "Win+")];
    let mut full: String = held.into_iter().filter(|h| down(h.0)).map(|h| h.1).collect();
    full += &name;
    // 音量・再生など
    let quiet = (VK_BROWSER_BACK.0..=VK_LAUNCH_APP2.0).contains(&code.0);
    Some(Press { name: full, typed: false, quiet })
}

/// 今のキー配列で打てる文字。空白でない ASCII だけ。
fn character(code: VIRTUAL_KEY, l: LPARAM) -> Option<u8> {
    let mut state = [0; 256];
    let mut text = [0; 4];
    // 4: 配列の状態 (デッドキー) を変えない
    let count = unsafe {
        GetKeyboardState(&mut state).ok()?;
        ToUnicode(code.0 as u32, (l.0 >> 16) as u32 & 0xff, Some(&state), &mut text, 4)
    };
    let c = u8::try_from(text[0]).ok()?;
    (count == 1 && c.is_ascii_graphic()).then_some(c)
}
