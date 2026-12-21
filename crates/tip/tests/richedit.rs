//! 登録した DLL を、リッチエディットの入力欄で動かす (tools/install.ps1 の後で)。
//! DLL は前に出ている窓でしか読み込まれないので、小さな窓が 2 秒ほど前に出る。キーは自分の窓にだけ渡す。
//!   cargo test --release -p mk-tip --test richedit -- --ignored --nocapture

use mathkeyboard_tip::{new_parts, CLSID, LANGUAGE, PROFILE};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, GUID};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::LoadLibraryW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Controls::EM_SETREADONLY;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, SetFocus, VkKeyScanW, HKL, LASTINPUTINFO};
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// 窓を前に出す。終わったら、元の窓に戻す。
struct Front(HWND);

impl Front {
    unsafe fn take(window: HWND) -> Front {
        // 触っている最中は避ける
        let mut input = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        for _ in 0..300 {
            let _ = GetLastInputInfo(&mut input);
            if GetTickCount().wrapping_sub(input.dwTime) > 1500 {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let before = GetForegroundWindow();
        let (here, there) = (GetCurrentThreadId(), GetWindowThreadProcessId(before, None));
        let _ = AttachThreadInput(here, there, true);
        let _ = SetForegroundWindow(window);
        let _ = AttachThreadInput(here, there, false);
        Front(before)
    }
}

impl Drop for Front {
    fn drop(&mut self) {
        unsafe {
            let _ = SetForegroundWindow(self.0);
        }
    }
}

/// たまっている知らせを届けながら待つ。
fn settle(time: Duration) {
    let start = Instant::now();
    let mut message = MSG::default();
    while start.elapsed() < time {
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn text(window: HWND) -> String {
    let mut text = [0; 200];
    let len = unsafe { GetWindowTextW(window, &mut text) };
    String::from_utf16_lossy(&text[..len as usize])
}

#[test]
#[ignore]
fn works_when_registered() {
    run(true);
}

/// 登録しているものではなく、いまのソースの方を、直接動かす。
#[test]
#[ignore]
fn works_in_a_rich_edit() {
    run(false);
}

/// 直接動かすときは、ふだん使っている exe ではなく、いまのソースの方を別の番号で起動する。
struct Server(std::process::Child);

impl Server {
    fn start() -> Server {
        let mut session = 0;
        unsafe { windows::Win32::System::RemoteDesktop::ProcessIdToSessionId(std::process::id(), &mut session).unwrap() };
        mathkeyboard_tip::SHIFT.store(1001, std::sync::atomic::Ordering::Relaxed);
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/release/mathkeyboard.exe");
        let server = std::process::Command::new(path).arg((session + 1001).to_string()).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(700));
        Server(server)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// 候補の窓。server があれば、それが出しているもの。
fn find_popup(server: Option<&Server>) -> HWND {
    let mut last = None;
    loop {
        let popup = unsafe { FindWindowExW(None, last, w!("mathkeyboard.candidates"), None).expect("候補の窓が無い") };
        let mut owner = 0;
        unsafe { GetWindowThreadProcessId(popup, Some(&mut owner)) };
        if server.is_none_or(|s| s.0.id() == owner) {
            return popup;
        }
        last = Some(popup);
    }
}

/// 前に出す窓とキーボードの状態は共有なので、1 つずつ走らせる。
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn run(registered: bool) {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let server = (!registered).then(Server::start);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        LoadLibraryW(w!("msftedit.dll")).unwrap();
        let thread: ITfThreadMgr = CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER).unwrap();
        let client = thread.Activate().unwrap();
        let style = WS_POPUP | WS_BORDER | WINDOW_STYLE(ES_MULTILINE as u32);
        let window = CreateWindowExW(WS_EX_TOPMOST, w!("RICHEDIT50W"), w!(""), style, 100, 100, 500, 80, None, None, None, None).unwrap();
        // TSF を使う
        SendMessageW(window, WM_USER + 204, Some(WPARAM(0x10000)), Some(LPARAM(0x10000)));
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        let _front = registered.then(|| Front::take(window));
        let _ = SetFocus(Some(window));
        // このテストの中でだけ、使う入力方式を変える
        let profiles: ITfInputProcessorProfileMgr = CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER).unwrap();
        let mut now = TF_INPUTPROCESSORPROFILE::default();
        let _ = profiles.GetActiveProfile(&GUID_TFCAT_TIP_KEYBOARD, &mut now);
        // ふだんから登録したものを使っていると、それも一緒に動いてしまうので、直接動かすときは Microsoft IME にしておく
        const MICROSOFT: (GUID, GUID) = (GUID::from_u128(0x03b5835f_f03c_411b_9ce2_aa23e1171e36), GUID::from_u128(0xa76c93d9_5523_4e90_aafa_4db112f9ac76));
        let (class, profile) = if registered { (CLSID, PROFILE) } else { MICROSOFT };
        println!("ふだんの入力方式が mathkeyboard: {}", now.clsid == CLSID);
        profiles.ActivateProfile(TF_PROFILETYPE_INPUTPROCESSOR, LANGUAGE, &class, &profile, HKL::default(), TF_IPPMF_FORPROCESS | TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE).unwrap();
        let (service, sink) = new_parts();
        if !registered {
            let _ = service.ActivateEx(&thread, client, 0);
        }
        settle(Duration::from_millis(800));

        let keys: ITfKeystrokeMgr = thread.cast().unwrap();
        let context = thread.GetFocus().unwrap().GetTop().unwrap();
        let key = |code: u16| {
            let w = WPARAM(code as usize);
            let l = LPARAM(1);
            let taken = if registered {
                keys.TestKeyDown(w, l).unwrap().as_bool() && keys.KeyDown(w, l).unwrap().as_bool()
            } else {
                sink.OnTestKeyDown(&context, w, l).unwrap().as_bool() && sink.OnKeyDown(&context, w, l).unwrap().as_bool()
            };
            settle(Duration::from_millis(20));
            taken
        };
        if registered {
            assert!(thread.IsThreadFocus().unwrap().as_bool(), "前に出せなかった");
            assert_eq!(keys.GetForeground(), Ok(CLSID), "DLL が読み込まれていない");
        }
        // タスクバーの表示。押すと切り替わる
        let item = thread.cast::<ITfLangBarItemMgr>().unwrap().GetItem(&GUID_LBI_INPUTMODE).unwrap();
        let item: ITfLangBarItemButton = item.cast().unwrap();
        let click = || item.OnClick(TF_LBI_CLK_LEFT, POINT::default(), &RECT::default()).unwrap();
        assert_eq!(item.GetText().unwrap(), "あ");
        click();
        assert_eq!(item.GetText().unwrap(), "A");
        assert!(!key(b'A' as u16), "切なのに受け取る");
        click();
        assert_eq!(item.GetText().unwrap(), "あ");
        let icon = item.GetIcon().unwrap();
        assert!(DestroyIcon(icon).is_ok());

        for c in "kansuunotaiwo".encode_utf16() {
            assert!(key(VkKeyScanW(c) as u16 & 0xff), "キーを受け取らない");
        }
        println!("打ちかけ: {}", text(window));
        assert!(text(window).starts_with("関数の"));
        key(0x20);
        key(0x20);
        println!("変換中: {}", text(window));

        // 候補の窓が、文字のすぐ下に出ているか
        settle(Duration::from_millis(200));
        let popup = find_popup(server.as_ref());
        let (mut at, mut field) = (RECT::default(), RECT::default());
        GetWindowRect(popup, &mut at).unwrap();
        GetWindowRect(window, &mut field).unwrap();
        println!("候補の窓: {at:?} 入力欄: {field:?}");
        assert!(IsWindowVisible(popup).as_bool());
        assert!(at.left >= field.left && at.left < field.right && at.top > field.top && at.top < field.bottom);

        let shown = text(window);
        key(0x0d);
        settle(Duration::from_millis(100));
        assert_eq!(text(window), shown);
        assert!(!IsWindowVisible(popup).as_bool());

        // 打っている間も窓が出て、いちばん下の行を押すと、打ったままの英字で確定する
        if registered {
            for c in "kennno".encode_utf16() {
                key(VkKeyScanW(c) as u16 & 0xff);
            }
            settle(Duration::from_millis(200));
            assert!(IsWindowVisible(popup).as_bool(), "打っている間の窓が出ていない");
            GetClientRect(popup, &mut at).unwrap();
            PostMessageW(Some(popup), WM_LBUTTONUP, WPARAM(0), LPARAM(((at.bottom as isize - 10) << 16) | 20)).unwrap();
            settle(Duration::from_millis(300));
            println!("押した後: {}", text(window));
            assert_eq!(text(window), format!("{shown}kennno"));
            assert!(!IsWindowVisible(popup).as_bool());
        }

        // 読み取り専用の欄では受け取らない (1 文字のキーが、アプリの操作になっていることがある)
        SendMessageW(window, EM_SETREADONLY, Some(WPARAM(1)), None);
        assert!(!key(b'A' as u16), "読み取り専用なのに受け取る");
        SendMessageW(window, EM_SETREADONLY, Some(WPARAM(0)), None);

        // 入力欄から離れると、見えているとおりに残る
        key(b'A' as u16);
        let shown = text(window);
        let _ = SetFocus(None);
        settle(Duration::from_millis(100));
        assert_eq!(text(window), shown);
        println!("終わり: {shown}");
        if !registered {
            service.Deactivate().unwrap();
        }
        let _ = DestroyWindow(window);
        let _ = thread.Deactivate();
    }
}
