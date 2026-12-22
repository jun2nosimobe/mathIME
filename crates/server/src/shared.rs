//! みんなで使う辞書と設定。ファイルが変わったら読み直し、次に打ち始めるところから使う。

use crate::keys::{self, Keymap};
use mk_core::Engine;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime};
use windows::core::HSTRING;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Storage::FileSystem::{FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE};
use windows::Win32::System::Threading::{WaitForMultipleObjects, INFINITE};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

type Stamp = Vec<Option<SystemTime>>;

pub struct Shared {
    root: PathBuf,
    /// 何回目に読んだものかの番号と、中身。
    engine: RwLock<(u64, Arc<Engine>)>,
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
        let (engine, trouble) = mk_data::load(&root)?;
        let engine = RwLock::new((0, Arc::new(engine)));
        // 割り当てが読めなくても、打てるようにはする
        let (keymap, error) = match keys::load(&root) {
            Ok(keymap) => (keymap, trouble),
            Err(error) => (keys::built_in(), Some(format!("はじめのキーの割り当てを使っています ({error})"))),
        };
        let keymap = RwLock::new(Arc::new(keymap));
        Ok(Arc::new(Shared { root, engine, keymap, loaded, error: Mutex::new(error), listener: Mutex::default() }))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn engine(&self) -> (u64, Arc<Engine>) {
        self.engine.read().unwrap().clone()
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
        // 自分の語が読めないときも、語の無い辞書に替えずに、前のものを使い続ける
        let engine = match mk_data::words(&self.root).map_err(|e| format!("words.tsv: {e}")).and_then(|_| mk_data::load(&self.root)) {
            Ok((engine, trouble)) => {
                let mut current = self.engine.write().unwrap();
                *current = (current.0 + 1, Arc::new(engine));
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
        if let Some((window, message)) = *self.listener.lock().unwrap() {
            unsafe {
                let _ = PostMessageW(Some(HWND(window as _)), message, WPARAM(0), LPARAM(0));
            }
        }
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

/// フォルダの中のファイルが変わったときの知らせ。
fn changes(folder: &Path) -> Option<HANDLE> {
    let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE;
    unsafe { FindFirstChangeNotificationW(&HSTRING::from(folder), false, what).ok() }
}

fn stamp(root: &Path) -> Stamp {
    let files = [root.join("data/base.dict"), mk_data::words_path(root), root.join("settings/habits.tsv"), mk_data::accents_path(root), keys::path(root)];
    files.iter().map(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok()).collect()
}
