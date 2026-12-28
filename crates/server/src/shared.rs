//! みんなで使う辞書と設定。ファイルが変わったら読み直し、次に打ち始めるところから使う。
//! 辞書はモード (数学・日常) ごとに 1 つ。日常の辞書は、日常のモードに切り替えたときに初めて開く。モードは HKCU\Software\mathIME に覚える。

use crate::keys::{self, Keymap};
use mk_core::{Engine, Mode};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Registry::{RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ};
use windows::Win32::Storage::FileSystem::{FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE};
use windows::Win32::System::Threading::{WaitForMultipleObjects, INFINITE};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

type Stamp = Vec<Option<SystemTime>>;

/// 読んだ辞書。
struct Engines {
    /// 何回目に読んだものか。
    number: u64,
    math: Arc<Engine>,
    /// 日常のモードにしたことが無ければ None。
    daily: Option<Arc<Engine>>,
    /// 日常の辞書を開けなかった。打つたびに開き直さないように、読み直すまで覚えておく。
    broken: bool,
}

pub struct Shared {
    root: PathBuf,
    engines: RwLock<Engines>,
    mode: Mutex<Mode>,
    /// 打っている間に、予測を窓に見せるか。
    ahead: AtomicBool,
    keymap: RwLock<Arc<Keymap>>,
    /// いま使っているファイルの日付。読み直している間は、ほかのスレッドを待たせる。
    loaded: Mutex<Stamp>,
    /// 読めなかったものの知らせ。トレイの説明に出す。
    error: Mutex<Option<String>>,
    /// 変わったことを知らせる窓。
    listener: Mutex<Option<(isize, u32)>>,
}

impl Shared {
    pub fn new(root: PathBuf) -> Result<Arc<Shared>, String> {
        let loaded = Mutex::new(stamp(&root));
        let mode = fixed_mode().unwrap_or_else(saved_mode);
        let (engines, trouble) = load(&root, mode == Mode::Daily)?;
        let engines = RwLock::new(engines);
        // 割り当てが読めなくても、打てるようにはする
        let (keymap, error) = match keys::load(&root) {
            Ok(keymap) => (keymap, trouble),
            Err(error) => (keys::built_in(), Some(format!("はじめのキーの割り当てを使っています ({error})"))),
        };
        let keymap = RwLock::new(Arc::new(keymap));
        let mode = Mutex::new(mode);
        let ahead = AtomicBool::new(fixed_mode().is_some() || saved(w!("Ahead")) != "off");
        Ok(Arc::new(Shared { root, engines, mode, ahead, keymap, loaded, error: Mutex::new(error), listener: Mutex::default() }))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 今のモードの辞書と、その番号。番号は、読み直すかモードを替えると変わる (覚えている語の番号は、前の辞書のもの)。
    /// 日常の辞書が開けなければ、数学の辞書を渡す。
    pub fn engine(&self) -> (u64, Arc<Engine>) {
        if self.mode() == Mode::Daily {
            if let Some(daily) = self.daily() {
                return daily;
            }
        }
        let engines = self.engines.read().unwrap();
        (engines.number * 2, engines.math.clone())
    }

    /// 日常の辞書。まだ開いていなければ開く。
    fn daily(&self) -> Option<(u64, Arc<Engine>)> {
        let engines = self.engines.read().unwrap();
        if let Some(daily) = &engines.daily {
            return Some((engines.number * 2 + 1, daily.clone()));
        }
        drop(engines);
        // 同時に来たほかのスレッドが、2 度開かないように
        let mut engines = self.engines.write().unwrap();
        if engines.broken {
            return None;
        }
        if engines.daily.is_none() {
            match mk_data::load(&self.root, Mode::Daily) {
                Ok((engine, trouble)) => {
                    engines.daily = Some(Arc::new(engine));
                    if trouble.is_some() {
                        let mut error = self.error.lock().unwrap();
                        *error = merge([error.take(), trouble]);
                    }
                }
                Err(error) => {
                    engines.broken = true;
                    *self.error.lock().unwrap() = Some(format!("日常の辞書を開けません ({error})"));
                    crate::record::note("日常の辞書を開けなかった");
                    return None;
                }
            }
        }
        engines.daily.clone().map(|daily| (engines.number * 2 + 1, daily))
    }

    pub fn mode(&self) -> Mode {
        *self.mode.lock().unwrap()
    }

    /// モードを替えて、覚えておく。トレイの表示も替える。
    /// 日常にしたときは、次に打つときに待たないように、ここで辞書を開いておく。
    pub fn set_mode(&self, mode: Mode) {
        *self.mode.lock().unwrap() = mode;
        if fixed_mode().is_none() {
            save_mode(mode);
        }
        if mode == Mode::Daily {
            self.daily();
        }
        self.tell();
    }

    pub fn ahead(&self) -> bool {
        self.ahead.load(Ordering::Relaxed)
    }

    /// 予測を窓に見せるかを替えて、覚えておく。
    pub fn set_ahead(&self, on: bool) {
        self.ahead.store(on, Ordering::Relaxed);
        if fixed_mode().is_none() {
            save(w!("Ahead"), if on { "on" } else { "off" });
        }
    }

    fn tell(&self) {
        if let Some((window, message)) = *self.listener.lock().unwrap() {
            unsafe {
                let _ = PostMessageW(Some(HWND(window as _)), message, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn keymap(&self) -> Arc<Keymap> {
        self.keymap.read().unwrap().clone()
    }

    /// 自分で足した語の数。
    pub fn words(&self) -> usize {
        let engine = self.engine().1;
        engine.user.words.len() + engine.user.english.len()
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().unwrap().clone()
    }

    pub fn notify(&self, window: HWND, message: u32) {
        *self.listener.lock().unwrap() = Some((window.0 as isize, message));
    }

    /// ファイルが変わっていれば読み直す。読めなければ、前のものを使い続ける。
    pub fn reload(&self) {
        let mut loaded = self.loaded.lock().unwrap();
        let now = stamp(&self.root);
        if *loaded == now {
            return;
        }
        // 自分の語が読めないときも、語の無い辞書に替えずに、前のものを使い続ける。日常の辞書は、開いていたときだけ読み直す
        let opened = self.engines.read().unwrap().daily.is_some();
        let engine = match mk_data::words(&self.root).map_err(|e| format!("words.tsv: {e}")).and_then(|_| load(&self.root, opened)) {
            Ok((engines, trouble)) => {
                let mut current = self.engines.write().unwrap();
                *current = Engines { number: current.number + 1, ..engines };
                trouble
            }
            Err(error) => Some(format!("前の辞書を使っています ({error})")),
        };
        let keymap = match keys::load(&self.root) {
            Ok(keymap) => {
                *self.keymap.write().unwrap() = Arc::new(keymap);
                None
            }
            Err(error) => Some(format!("前のキーの割り当てを使っています ({error})")),
        };
        let error = engine.or(keymap);
        if error.is_some() {
            // 中身 (自分の語の行を含むことがある) は書かない。設定の窓に出ている
            crate::record::note("辞書か設定を読み直せなかった");
        }
        *self.error.lock().unwrap() = error;
        *loaded = now;
        self.tell();
    }

    /// ファイルが変わったら読み直す。ふだんは Windows からの知らせを待つだけで、何もしない。
    pub fn watch(self: &Arc<Self>) {
        let shared = self.clone();
        std::thread::spawn(move || {
            let folders = ["data", "settings"].map(|f| changes(&shared.root.join(f)));
            let known: Vec<HANDLE> = folders.iter().flatten().copied().collect();
            // 知らせを頼めなかったフォルダがあれば、ときどき自分で見る
            let patience = if known.len() == folders.len() { INFINITE } else { 60_000 };
            loop {
                // 頼む前や、読み直している間の変更も拾えるように、先に見る
                let mut last = stamp(&shared.root);
                loop {
                    // 書いている途中を読まないように、日付が落ち着くのを待つ
                    std::thread::sleep(Duration::from_millis(500));
                    let now = stamp(&shared.root);
                    if now == last {
                        break;
                    }
                    last = now;
                }
                shared.reload();
                unsafe {
                    if known.is_empty() {
                        std::thread::sleep(Duration::from_millis(patience as u64));
                    } else {
                        let woken = WaitForMultipleObjects(&known, false, patience);
                        if let Some(&folder) = known.get(woken.0.wrapping_sub(WAIT_OBJECT_0.0) as usize) {
                            let _ = FindNextChangeNotification(folder);
                        }
                    }
                }
            }
        });
    }
}

/// 数学の辞書と、daily なら日常の辞書も読む。
fn load(root: &Path, daily: bool) -> Result<(Engines, Option<String>), String> {
    let (math, first) = mk_data::load(root, Mode::Math)?;
    let (daily, second) = if daily { mk_data::load(root, Mode::Daily).map(|(e, t)| (Some(Arc::new(e)), t))? } else { (None, None) };
    Ok((Engines { number: 0, math: Arc::new(math), daily, broken: false }, merge([first, second])))
}

/// 知らせを 1 つにまとめる。自分の語の知らせは、どちらの辞書を読んでも出るので、同じものは 1 つにする。
fn merge(list: [Option<String>; 2]) -> Option<String> {
    let mut notes: Vec<&str> = Vec::new();
    for note in list.iter().flatten().flat_map(|t| t.split('、')) {
        if !notes.contains(&note) {
            notes.push(note);
        }
    }
    (!notes.is_empty()).then(|| notes.join("、"))
}

/// 環境変数 MK_MODE で決めたモード (テスト)。このときは、ふだんのモードを読まず、替えても覚えない。
fn fixed_mode() -> Option<Mode> {
    std::env::var_os("MK_MODE").map(|_| mk_data::env_mode())
}

/// 前に使っていたモード。覚えていなければ数学。
fn saved_mode() -> Mode {
    if saved(w!("Mode")) == "daily" { Mode::Daily } else { Mode::Math }
}

/// HKCU\Software\mathIME に覚えた値。無ければ空。
fn saved(name: PCWSTR) -> String {
    let mut text = [0u16; 16];
    let mut size = (text.len() * 2) as u32;
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, w!("Software\\mathIME"), name, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)) };
    if read.is_err() {
        return String::new();
    }
    String::from_utf16_lossy(&text).trim_end_matches('\0').to_string()
}

/// モードを覚えておく。DLL もこれを読んで、タスクバーの字を決める。
fn save_mode(mode: Mode) {
    save(w!("Mode"), if mode == Mode::Daily { "daily" } else { "math" });
}

fn save(name: PCWSTR, value: &str) {
    let value: Vec<u16> = value.encode_utf16().chain([0]).collect();
    unsafe {
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, w!("Software\\mathIME"), name, REG_SZ.0, Some(value.as_ptr().cast()), (value.len() * 2) as u32);
    }
}

/// フォルダの中のファイルが変わったときの知らせ。
fn changes(folder: &Path) -> Option<HANDLE> {
    let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE;
    unsafe { FindFirstChangeNotificationW(&HSTRING::from(folder), false, what).ok() }
}

fn stamp(root: &Path) -> Stamp {
    let files = [mk_data::dict_path(root, Mode::Math), mk_data::dict_path(root, Mode::Daily), mk_data::wiki_path(root), mk_data::words_path(root), root.join("settings/habits.tsv"), mk_data::accents_path(root), mk_data::names_path(root), mk_data::kana_path(root), keys::path(root)];
    files.iter().map(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok()).collect()
}
