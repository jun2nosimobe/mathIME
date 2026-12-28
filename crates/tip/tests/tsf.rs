//! 登録せずに、本物の TSF の上で動かす。文書は TSF が持っている既定のものを使う。
//! 変換の側 (target/release/mathime.exe) と辞書が要るので、ふだんの cargo test では飛ばす。
//!   cargo build --release; cargo test --release -p mk-tip -- --ignored

use mathime_tip::{new_parts, SHIFT};
use std::cell::Cell;
use std::path::Path;
use std::process::{Child, Command};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use windows::core::{implement, Interface, Result};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
use windows::Win32::System::Pipes::{CreateNamedPipeW, PIPE_TYPE_BYTE, PIPE_WAIT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardState, SetKeyboardState, VkKeyScanW, VK_CONTROL, VK_SHIFT};
use windows::Win32::UI::TextServices::*;

type Body = Box<dyn FnOnce(u32) -> Result<()>>;

#[implement(ITfEditSession)]
struct Edit(Cell<Option<Body>>);

impl ITfEditSession_Impl for Edit_Impl {
    fn DoEditSession(&self, ec: u32) -> Result<()> {
        self.0.take().unwrap()(ec)
    }
}

struct Field {
    thread: ITfThreadMgr,
    keys: ITfKeyEventSink,
    document: ITfDocumentMgr,
    context: ITfContext,
    service: ITfTextInputProcessorEx,
    client: u32,
}

impl Field {
    fn new() -> Field {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let thread: ITfThreadMgr = CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER).unwrap();
            let client = thread.Activate().unwrap();
            let document = thread.CreateDocumentMgr().unwrap();
            let (mut context, mut cookie) = (None, 0);
            document.CreateContext(client, 0, None, &mut context, &mut cookie).unwrap();
            let context = context.unwrap();
            document.Push(&context).unwrap();
            let (service, keys) = new_parts();
            // 登録していないので、キーの受け取りだけは断られる
            assert!(service.ActivateEx(&thread, client, 0).is_err());
            thread.SetFocus(&document).unwrap();
            Field { keys, thread, document, context, service, client }
        }
    }

    /// アプリがするのと同じ順に、キーを渡す。受け取ってもらえたか。
    fn key(&self, code: u16) -> bool {
        let w = WPARAM(code as usize);
        unsafe { self.keys.OnTestKeyDown(&self.context, w, LPARAM(1)).unwrap().as_bool() && self.keys.OnKeyDown(&self.context, w, LPARAM(1)).unwrap().as_bool() }
    }

    fn with(&self, modifier: u16, code: u16) -> bool {
        hold(modifier, true);
        let taken = self.key(code);
        hold(modifier, false);
        taken
    }

    fn type_text(&self, text: &str) {
        for c in text.encode_utf16() {
            let code = unsafe { VkKeyScanW(c) } as u16;
            let taken = if code >> 8 == 1 { self.with(VK_SHIFT.0, code & 0xff) } else { self.key(code & 0xff) };
            assert!(taken, "{}", c as u8 as char);
        }
    }

    fn edit(&self, body: impl FnOnce(u32) -> Result<()> + 'static) {
        let session: ITfEditSession = Edit(Cell::new(Some(Box::new(body)))).into();
        unsafe { self.context.RequestEditSession(self.client, &session, TF_ES_SYNC | TF_ES_READWRITE) }.unwrap().unwrap();
    }

    /// 文書の全体。
    fn text(&self) -> String {
        let seen = Rc::new(Cell::new(String::new()));
        let (to, context) = (seen.clone(), self.context.clone());
        self.edit(move |ec| unsafe {
            let range = context.GetStart(ec)?;
            let (mut text, mut len, mut moved) = ([0; 200], 0, 0);
            range.ShiftEnd(ec, 200, &mut moved, std::ptr::null())?;
            range.GetText(ec, 0, &mut text, &mut len)?;
            to.set(String::from_utf16_lossy(&text[..len as usize]));
            Ok(())
        });
        seen.take()
    }

    fn composing(&self) -> bool {
        unsafe {
            let all = self.context.cast::<ITfContextComposition>().unwrap().EnumCompositions().unwrap();
            let (mut one, mut count) = ([None], 0);
            let _ = all.Next(&mut one, &mut count);
            count == 1
        }
    }
}

impl Drop for Field {
    fn drop(&mut self) {
        unsafe {
            self.service.Deactivate().unwrap();
            let _ = self.document.Pop(TF_POPF_ALL);
            let _ = self.thread.Deactivate();
        }
    }
}

fn hold(key: u16, down: bool) {
    let mut state = [0; 256];
    unsafe {
        GetKeyboardState(&mut state).unwrap();
        state[key as usize] = if down { 0x80 } else { 0 };
        SetKeyboardState(&state).unwrap();
    }
}

const SHIFTED: u32 = 1000;

/// どの exe につなぐか (SHIFT) と、キーボードの状態はテストのあいだで共有なので、1 つずつ走らせる。
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

const ENTER: u16 = 0x0d;
const SPACE: u16 = 0x20;
const SWITCH: u16 = 0xf3;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// 自分が起動したものだけを、終わりに止める。
struct Server(Child);

impl Server {
    fn start() -> Server {
        Server::start_in(Path::new(ROOT))
    }

    /// 辞書と設定を、別の場所のものにする。
    fn start_in(root: &Path) -> Server {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/release/mathime.exe");
        let mut session = 0;
        unsafe { ProcessIdToSessionId(std::process::id(), &mut session).unwrap() };
        Server(Command::new(path).arg((session + SHIFTED).to_string()).env("MK_ROOT", root).env("MK_MODE", "math").spawn().unwrap())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore]
fn types_into_a_document() {
    let _one = one_at_a_time();
    SHIFT.store(SHIFTED, Ordering::Relaxed);
    let server = Server::start();
    std::thread::sleep(Duration::from_millis(500));
    let field = Field::new();

    // 打っている間は下線付き、Enter で確定
    field.type_text("kansuu");
    assert_eq!((field.text().as_str(), field.composing()), ("関数", true));
    assert!(field.key(ENTER));
    assert_eq!((field.text().as_str(), field.composing()), ("関数", false));

    // 打っていないときの Enter と空白は、アプリのもの
    assert!(!field.key(ENTER) && !field.key(SPACE));

    // 確定した「の」は、続けて英語を打っても変わらない
    field.type_text("no");
    field.key(ENTER);
    field.type_text("Hom");
    assert_eq!(field.text(), "関数のHom");
    assert!(field.key(SPACE));
    assert_eq!((field.text().as_str(), field.composing()), ("関数のHom ", false));

    // 候補を出して、次を選ぶ
    field.type_text("atai");
    let first = field.text();
    field.key(SPACE);
    field.key(SPACE);
    assert_ne!(field.text(), first);
    assert!(field.key(ENTER));
    assert!(!field.composing());

    // Ctrl+S は、確定してからアプリに渡す
    field.type_text("ka");
    assert!(!field.with(VK_CONTROL.0, b'S' as u16));
    assert!(!field.composing());

    // 無変換で、ひらがな・カタカナ・英字と回る。Shift+無変換で、打ったままの英字を確定する
    let before = field.text();
    field.type_text("kansuu");
    for form in ["かんすう", "カンスウ", "kansuu", "かんすう"] {
        assert!(field.key(0x1d));
        assert_eq!((field.text(), field.composing()), (before.clone() + form, true));
    }
    assert!(field.with(VK_SHIFT.0, 0x1d));
    assert_eq!((field.text(), field.composing()), (before + "kansuu", false));
    assert!(!field.key(0x1d));

    // 切ると何も受け取らず、入れると戻る
    assert!(field.key(SWITCH));
    assert!(!field.key(b'A' as u16));
    assert!(field.key(SWITCH));
    field.type_text("a");
    assert!(field.composing());

    // 入力欄を離れると、見えているとおりに残る
    let before = field.text();
    // (窓の無いテストでは TSF が知らせてこないので、知らせも直接渡す)
    let focus: ITfThreadMgrEventSink = field.keys.cast().unwrap();
    unsafe { focus.OnSetFocus(&field.document, &field.document).unwrap() };
    assert!(field.composing(), "同じ欄なら続ける");
    unsafe { focus.OnSetFocus(None, &field.document).unwrap() };
    assert_eq!((field.text(), field.composing()), (before, false));

    // 長く打っても遅くない
    let mut slowest = Duration::ZERO;
    for c in "kompakutohausudorufukuukannorenzokukansuuhasaidaichiwotoru".chars() {
        let start = Instant::now();
        field.type_text(&c.to_string());
        slowest = slowest.max(start.elapsed());
    }
    println!("いちばん遅いキー: {slowest:?}");
    assert!(slowest < Duration::from_millis(50));
    let before = field.text();

    // 変換の側が落ちても、見えている文字と打った文字は残り、アプリは固まらない
    drop(server);
    let start = Instant::now();
    field.type_text("x");
    assert_eq!((field.text(), field.composing()), (before + "x", false));
    assert!(!field.key(b'A' as u16));
    assert!(start.elapsed() < Duration::from_secs(1));

    // 起動し直すと、また使える
    let _server = Server::start();
    std::thread::sleep(Duration::from_millis(1200));
    field.type_text("ka");
    assert!(field.composing());
}

/// キーの割り当ては、DLL を入れ直さなくても変えられる。
#[test]
#[ignore]
fn follows_the_key_settings() {
    let _one = one_at_a_time();
    SHIFT.store(SHIFTED, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("mathime-test-{}", std::process::id()));
    std::fs::create_dir_all(root.join("data")).unwrap();
    std::fs::create_dir_all(root.join("settings")).unwrap();
    for name in ["data/base.dict", "data/daily.dict"] {
        std::fs::copy(Path::new(ROOT).join(name), root.join(name)).unwrap();
    }
    let write = |text: &str| std::fs::write(root.join("settings/keys.tsv"), text).unwrap();
    write("Ctrl+M\t確定\nEnter\t一字消す\nCtrl+Space\t入切\n");
    let server = Server::start_in(&root);
    std::thread::sleep(Duration::from_millis(700));
    let field = Field::new();
    field.type_text("kai");
    assert!(field.key(ENTER) && field.composing());
    assert!(field.with(VK_CONTROL.0, b'M' as u16));
    assert!(!field.composing());
    assert!(!field.with(VK_CONTROL.0, b'M' as u16), "打っていないときは、アプリのもの");
    // 入切のキーも変わる
    assert!(!field.key(SWITCH));
    assert!(field.with(VK_CONTROL.0, SPACE));
    assert!(!field.key(b'A' as u16));
    assert!(field.with(VK_CONTROL.0, SPACE));

    // 動いている間に書き換えても、次に打ち始めるところから効く
    write("Enter\t確定\n");
    std::thread::sleep(Duration::from_secs(4));
    field.type_text("kai");
    assert!(field.key(ENTER) && !field.composing());
    field.type_text("kai");
    assert!(!field.with(VK_CONTROL.0, b'M' as u16));
    assert!(!field.composing(), "割り当ての無いキーは、確定してからアプリに渡す");
    drop(server);
    let _ = std::fs::remove_dir_all(&root);
}

/// 打っている途中で exe が入れ替わっても (入れ替えのときなど)、見えている文字を失わない。
#[test]
#[ignore]
fn survives_a_new_server() {
    let _one = one_at_a_time();
    SHIFT.store(SHIFTED, Ordering::Relaxed);
    let server = Server::start();
    std::thread::sleep(Duration::from_millis(500));
    let field = Field::new();
    field.type_text("kansuu");
    drop(server);
    let _server = Server::start();
    std::thread::sleep(Duration::from_millis(500));
    field.type_text("x");
    assert_eq!((field.text().as_str(), field.composing()), ("関数x", false));
    std::thread::sleep(Duration::from_millis(1100));
    field.type_text("kansuu");
    assert_eq!((field.text().as_str(), field.composing()), ("関数x関数", true));
}

/// exe が固まっていても、アプリを待たせるのは 1 度だけで、その後はふつうに打てる。
#[test]
#[ignore]
fn does_not_wait_for_a_silent_server() {
    const SILENT: u32 = 2000;
    let _one = one_at_a_time();
    SHIFT.store(SILENT, Ordering::Relaxed);
    let mut session = 0;
    unsafe { ProcessIdToSessionId(std::process::id(), &mut session).unwrap() };
    let name = windows::core::HSTRING::from(format!(r"\\.\pipe\mathime-{}", session + SILENT));
    let pipes: Vec<_> = (0..8).map(|_| unsafe { CreateNamedPipeW(&name, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE | PIPE_WAIT, 8, 4096, 4096, 0, None) }).collect();
    assert!(pipes.iter().all(|p| !p.is_invalid()));
    let start = Instant::now();
    let field = Field::new();
    println!("使い始め: {:?}", start.elapsed());
    assert!(start.elapsed() < Duration::from_millis(700));
    let start = Instant::now();
    for _ in 0..20 {
        // 受け取らなかったキーは、アプリが自分で入れる
        assert!(!field.key(b'A' as u16));
    }
    println!("20 キー: {:?}", start.elapsed());
    assert!(start.elapsed() < Duration::from_millis(700));
}

/// 1 キーの往復 (DLL → exe → 文書に書く) の速さ。設計の目標は、中央値 5 ms・99% が 20 ms 以内。
#[test]
#[ignore]
fn round_trips_are_quick() {
    let _one = one_at_a_time();
    SHIFT.store(SHIFTED, Ordering::Relaxed);
    let _server = Server::start();
    std::thread::sleep(Duration::from_millis(500));
    let field = Field::new();
    let sentences = ["kompakutohausudorufukuukannorenzokukansuuhasaidaichiwotoru.", "$x^2+y^2=1$noteigiikitoshite,derivedkennwokangaeru.", "konotokiha,sheafnocohomologyhakierukotogawakaru."];
    let mut times = Vec::new();
    for _ in 0..4 {
        for sentence in sentences {
            for c in sentence.chars() {
                let start = Instant::now();
                field.type_text(&c.to_string());
                times.push(start.elapsed());
            }
            let start = Instant::now();
            assert!(field.key(ENTER));
            times.push(start.elapsed());
        }
    }
    times.sort();
    let at = |p: usize| times[(times.len() - 1) * p / 100];
    println!("{} キー  中央値 {:?}  99% {:?}  最長 {:?}", times.len(), at(50), at(99), times[times.len() - 1]);
    assert!(at(50) < Duration::from_millis(5));
    assert!(at(99) < Duration::from_millis(20));
}

/// かな キーで、数学と日常のモードを替える。打ちかけは確定してから替わり、日常では辞書と記号が変わる。
#[test]
#[ignore]
fn switches_modes() {
    // VK_DBE_HIRAGANA (かな キー)
    const KANA: u16 = 0xF2;
    let _one = one_at_a_time();
    SHIFT.store(SHIFTED, Ordering::Relaxed);
    let server = Server::start();
    std::thread::sleep(Duration::from_millis(500));
    let field = Field::new();
    field.type_text("hokaku.");
    assert_eq!(field.text(), "補角.");
    assert!(field.key(KANA));
    assert_eq!((field.text().as_str(), field.composing()), ("補角.", false));
    field.type_text("hokaku.");
    assert!(field.key(ENTER));
    assert_eq!(field.text(), "補角.捕獲。");
    assert!(field.key(KANA));
    field.type_text("hokaku");
    assert!(field.key(ENTER));
    assert_eq!(field.text(), "補角.捕獲。補角");
    drop(server);
}

/// 数学のモードの Tab は予測。打っていないときの Tab は、アプリのもの。
#[test]
#[ignore]
fn tab_predicts_in_math_mode() {
    const TAB: u16 = 0x09;
    let _one = one_at_a_time();
    SHIFT.store(SHIFTED, Ordering::Relaxed);
    let server = Server::start();
    std::thread::sleep(Duration::from_millis(500));
    let field = Field::new();
    assert!(!field.key(TAB), "打っていないときは、アプリのもの");
    field.type_text("kohomo");
    assert!(field.key(TAB));
    assert!(field.key(ENTER));
    assert_eq!(field.text(), "コホモロジー");
    // 予測を選んだまま、続けて打てる
    field.type_text("kohomo");
    assert!(field.key(TAB));
    field.type_text("no");
    assert!(field.key(ENTER));
    assert_eq!(field.text(), "コホモロジーコホモロジーの");
    drop(server);
}

/// 送って空になった欄では、前に確定した文の続きと見ない。
#[test]
#[ignore]
fn an_emptied_field_starts_afresh() {
    let _one = one_at_a_time();
    SHIFT.store(SHIFTED, Ordering::Relaxed);
    let _server = Server::start();
    std::thread::sleep(Duration::from_millis(500));
    let field = Field::new();
    field.type_text("hai");
    let fresh = field.text();
    field.key(ENTER);
    let clear = || {
        let context = field.context.clone();
        field.edit(move |ec| unsafe {
            let (all, mut moved) = (context.GetStart(ec)?, 0);
            all.ShiftEnd(ec, 200, &mut moved, std::ptr::null())?;
            all.SetText(ec, 0, &[])
        });
    };
    clear();
    field.type_text("$x$");
    field.key(ENTER);
    field.type_text("hai");
    assert_ne!(field.text(), "$x$".to_string() + &fresh, "続けて打てば、式の後ろとして読む");
    field.key(ENTER);
    clear();
    field.type_text("$x$");
    field.key(ENTER);
    clear();
    field.type_text("hai");
    assert_eq!(field.text(), fresh);
}
