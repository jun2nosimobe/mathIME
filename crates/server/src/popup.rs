//! 候補の窓。キーは受け取らず、見せるだけ。

use mk_proto::Rect;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::cell::RefCell;
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// 1 度に見せる候補の数。
const PAGE: usize = 9;
/// 打ったままの英字を、何文字まで見せるか。
const RAW: usize = 48;
/// 文字と窓のあいだ。
const GAP: i32 = 8;
const WAKE: u32 = WM_APP + 1;

/// 窓に出すもの。
#[derive(Clone, Default, PartialEq)]
pub struct Content {
    pub list: Vec<String>,
    /// 変換中なら、選んでいる番号。打っている間は None。
    pub at: Option<usize>,
    /// 打ったままの英字。
    pub raw: String,
    /// 確度の高い予測。Tab で入る。
    pub ahead: String,
    /// 上限まで打った。
    pub full: bool,
}

enum Order {
    Show(Content),
    Place(Rect),
    Hide,
}

#[derive(Clone)]
pub struct Handle {
    orders: Sender<Order>,
    window: isize,
}

impl Handle {
    pub fn show(&self, content: Content) {
        self.send(Order::Show(content));
    }

    pub fn place(&self, rect: Rect) {
        self.send(Order::Place(rect));
    }

    pub fn hide(&self) {
        self.send(Order::Hide);
    }

    fn send(&self, order: Order) {
        let _ = self.orders.send(order);
        unsafe {
            let _ = PostMessageW(Some(HWND(self.window as _)), WAKE, WPARAM(0), LPARAM(0));
        }
    }
}

struct State {
    orders: Receiver<Order>,
    content: Content,
    /// 位置が分かるまでは出さない。
    caret: Option<Rect>,
    dpi: u32,
    /// 打っている間の窓の幅。1 打鍵ごとに伸び縮みしないように、狭くはしない。
    width: i32,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

pub fn complain(text: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("mathIME"), MB_ICONERROR | MB_OK);
    }
}

/// 窓を別のスレッドで作る。
pub fn start() -> Handle {
    let (orders, receiver) = channel();
    let (ready, window) = channel();
    std::thread::spawn(move || unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(None).unwrap();
        let class = WNDCLASSW {
            lpfnWndProc: Some(handle),
            hInstance: instance.into(),
            lpszClassName: w!("mathime.candidates"),
            style: CS_DROPSHADOW,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&class);
        let style = WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        let window = CreateWindowExW(style, class.lpszClassName, w!(""), WS_POPUP, 0, 0, 10, 10, None, None, Some(instance.into()), None).unwrap();
        STATE.set(Some(State { orders: receiver, content: Content::default(), caret: None, dpi: 96, width: 0 }));
        ready.send(window.0 as isize).unwrap();
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    });
    Handle { orders, window: window.recv().unwrap() }
}

unsafe extern "system" fn handle(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WAKE => obey(window),
        WM_PAINT => paint(window),
        WM_LBUTTONUP => click(l),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        _ => return DefWindowProcW(window, message, w, l),
    }
    LRESULT(0)
}

unsafe fn obey(window: HWND) {
    STATE.with_borrow_mut(|state| {
        let Some(s) = state else { return };
        while let Ok(order) = s.orders.try_recv() {
            match order {
                Order::Show(content) => s.content = content,
                Order::Place(rect) => s.caret = Some(rect),
                Order::Hide => {
                    s.content = Content::default();
                    (s.caret, s.width) = (None, 0);
                }
            }
        }
        let Some(caret) = s.caret.filter(|_| s.content != Content::default()) else {
            let _ = ShowWindow(window, SW_HIDE);
            return;
        };
        let monitor = MonitorFromPoint(POINT { x: caret.left, y: caret.bottom }, MONITOR_DEFAULTTONEAREST);
        let (mut dpi, mut unused) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused);
        s.dpi = dpi;
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let mut size = draw(window, s, None);
        s.width = if s.content.at.is_none() { s.width.max(size.cx) } else { 0 };
        size.cx = size.cx.max(s.width);
        let x = caret.left.min(info.rcWork.right - size.cx).max(info.rcWork.left);
        // 下に出すか上に出すかは、いちばん高い窓が入るかで決める。行の数が変わるたびに、上下に飛ばないように
        let (gap, tallest) = (px(GAP, dpi), line(dpi) * (PAGE as i32 + 2));
        let (below, above) = (info.rcWork.bottom - caret.bottom - gap, caret.top - gap - info.rcWork.top);
        let y = if below >= tallest || (above < tallest && below >= size.cy) { caret.bottom + gap } else { caret.top - gap - size.cy };
        let _ = SetWindowPos(window, Some(HWND_TOPMOST), x, y, size.cx, size.cy, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = InvalidateRect(Some(window), None, false);
    });
}

/// 窓の 1 行。
struct Row {
    text: String,
    /// 右端に薄く書くもの。
    hint: String,
    faint: bool,
    chosen: bool,
    /// 押したときに送るキー。
    keys: Vec<VIRTUAL_KEY>,
}

/// Shift+無変換。
const COMMIT_RAW: [VIRTUAL_KEY; 2] = [VK_SHIFT, VK_NONCONVERT];

fn rows(content: &Content) -> Vec<Row> {
    let mut rows = Vec::new();
    match content.at {
        Some(at) => {
            let first = at / PAGE * PAGE;
            for (i, text) in content.list.iter().skip(first).take(PAGE).enumerate() {
                rows.push(Row { text: format!("{}  {text}", i + 1), hint: width_name(text).into(), faint: false, chosen: first + i == at, keys: vec![VIRTUAL_KEY(VK_1.0 + i as u16)] });
            }
            rows.push(Row { text: String::new(), hint: format!("{} / {}", at + 1, content.list.len()), faint: true, chosen: false, keys: vec![] });
        }
        None => {
            for (i, text) in content.list.iter().enumerate() {
                let hint = [width_name(text), if i == 1 { "↓" } else { "" }].join(" ").trim().to_string();
                rows.push(Row { text: text.clone(), hint, faint: false, chosen: i == 0, keys: vec![VK_DOWN; i] });
            }
        }
    }
    if !content.raw.is_empty() {
        // 長ければ、終わりの方を見せる
        let skip = content.raw.chars().count().saturating_sub(RAW);
        let mut text: String = content.raw.chars().skip(skip).collect();
        if skip > 0 {
            text.insert(0, '…');
        }
        rows.push(Row { text, hint: "Shift+無変換".into(), faint: true, chosen: false, keys: COMMIT_RAW.to_vec() });
    }
    // 出たり消えたりしても、ほかの行が動かないように、最後に
    if !content.ahead.is_empty() {
        rows.push(Row { text: content.ahead.clone(), hint: "Tab".into(), faint: false, chosen: false, keys: vec![VK_TAB] });
    }
    if content.full {
        rows.push(Row { text: "これ以上は打てません".into(), hint: "Enter で確定".into(), faint: false, chosen: false, keys: vec![VK_RETURN] });
    }
    rows
}

/// 1 字の記号が全角か半角か。見た目では分かりにくいので、候補の右端に書く。記号でなければ空。
fn width_name(text: &str) -> &'static str {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_punctuation() => "半角",
        (Some('。' | '、' | '・' | '「' | '」' | 'ー'), None) => "全角",
        // ！ から ～ までのうち、数字と英字でないもの
        (Some(c @ '！'..='～'), None) if !c.is_alphanumeric() => "全角",
        _ => "",
    }
}

/// 押された行のキーを、打ったことにする。前に出ているのは打っている欄のままなので、そこへ届く。
unsafe fn click(l: LPARAM) {
    let y = (l.0 >> 16) as i16 as i32;
    let keys = STATE.with_borrow(|state| {
        let s = state.as_ref()?;
        Some(rows(&s.content).into_iter().nth((y / line(s.dpi)) as usize)?.keys)
    });
    let press = |key: VIRTUAL_KEY, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, wScan: MapVirtualKeyW(key.0 as u32, MAPVK_VK_TO_VSC) as u16, dwFlags: flags, ..Default::default() } },
    };
    let (down, up) = (KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP);
    let inputs: Vec<INPUT> = match keys.unwrap_or_default().as_slice() {
        // Shift は、次のキーを放すまで押しておく
        [VK_SHIFT, k] => vec![press(VK_SHIFT, down), press(*k, down), press(*k, up), press(VK_SHIFT, up)],
        keys => keys.iter().flat_map(|k| [press(*k, down), press(*k, up)]).collect(),
    };
    if !inputs.is_empty() {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

/// 拡大率に合わせた長さ。
fn px(n: i32, dpi: u32) -> i32 {
    n * dpi as i32 / 96
}

fn line(dpi: u32) -> i32 {
    px(26, dpi)
}

/// 1 打鍵ごとに描き直すので、ちらつかないように裏で描いてから写す。
unsafe fn paint(window: HWND) {
    let mut paint = PAINTSTRUCT::default();
    let dc = BeginPaint(window, &mut paint);
    let back = CreateCompatibleDC(Some(dc));
    let mut area = RECT::default();
    let _ = GetClientRect(window, &mut area);
    let bitmap = CreateCompatibleBitmap(dc, area.right, area.bottom);
    let old = SelectObject(back, bitmap.into());
    STATE.with_borrow(|state| {
        if let Some(s) = state {
            draw(window, s, Some((back, area)));
        }
    });
    let _ = BitBlt(dc, 0, 0, area.right, area.bottom, Some(back), 0, 0, SRCCOPY);
    SelectObject(back, old);
    let _ = DeleteObject(bitmap.into());
    let _ = DeleteDC(back);
    let _ = EndPaint(window, &paint);
}

/// 大きさを測る。描く先があれば描く。
unsafe fn draw(window: HWND, s: &State, to: Option<(HDC, RECT)>) -> SIZE {
    let target = to.map_or_else(|| GetDC(Some(window)), |t| t.0);
    let px = |n: i32| px(n, s.dpi);
    let font = |size: i32| CreateFontW(-px(size), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Yu Gothic UI"));
    let (large, small) = (font(16), font(12));
    let old = SelectObject(target, large.into());
    let rows = rows(&s.content);
    let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let measure = |text: &str, font: HFONT| {
        let mut size = SIZE::default();
        SelectObject(target, font.into());
        let _ = GetTextExtentPoint32W(target, &wide(text), &mut size);
        size.cx
    };
    let (line, side, gap) = (line(s.dpi), px(10), px(16));
    let width = |r: &Row| measure(&r.text, large) + if r.hint.is_empty() { 0 } else { gap + measure(&r.hint, small) };
    let size = SIZE { cx: (rows.iter().map(width).max().unwrap_or(0) + side * 2).max(px(120)), cy: line * rows.len() as i32 };
    if let Some((_, area)) = to {
        let fill = |rect: RECT, color: u32| {
            let brush = CreateSolidBrush(COLORREF(color));
            FillRect(target, &rect, brush);
            let _ = DeleteObject(brush.into());
        };
        fill(area, 0xFFFFFF);
        SetBkMode(target, TRANSPARENT);
        for (i, row) in rows.iter().enumerate() {
            let top = line * i as i32;
            if row.chosen {
                fill(RECT { left: 0, top, right: area.right, bottom: top + line }, 0xFBE6D3);
            }
            for (text, font, align, faint) in [(&row.text, large, DT_LEFT, row.faint), (&row.hint, small, DT_RIGHT, true)] {
                if text.is_empty() {
                    continue;
                }
                SelectObject(target, font.into());
                SetTextColor(target, COLORREF(if faint { 0x808080 } else { 0x202020 }));
                let mut rect = RECT { left: side, top, right: area.right - side, bottom: top + line };
                DrawTextW(target, &mut wide(text), &mut rect, align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            }
        }
    }
    SelectObject(target, old);
    for font in [large, small] {
        let _ = DeleteObject(font.into());
    }
    if to.is_none() {
        ReleaseDC(Some(window), target);
    }
    size
}

#[cfg(test)]
mod tests {
    use super::width_name;

    #[test]
    fn names_the_width_of_single_symbols_only() {
        for c in ["&", "[", "-", ";"] {
            assert_eq!(width_name(c), "半角", "{c}");
        }
        for c in ["＆", "「", "［", "・", "ー", "。", "～"] {
            assert_eq!(width_name(c), "全角", "{c}");
        }
        for c in ["", "a", "Ａ", "１", "1", "圏", "f(", "--"] {
            assert_eq!(width_name(c), "", "{c}");
        }
    }
}
