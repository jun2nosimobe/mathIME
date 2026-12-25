//! mathime.exe とつなぐ。アプリの画面のスレッドで待つので、どの待ちにも短い期限を付ける。

use mk_proto::{pipe_name, read, write, Event, Keys, Reply, Request, VERSION};
use std::cell::Cell;
use std::io::{Error, ErrorKind, Read, Write};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::{w, Result, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, E_ACCESSDENIED, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Security::{GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel, TOKEN_MANDATORY_LABEL, TOKEN_QUERY};
use windows::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE, OPEN_EXISTING, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT};
use windows::Win32::System::Pipes::{GetNamedPipeServerProcessId, GetNamedPipeServerSessionId};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::SystemServices::{SECURITY_MANDATORY_HIGH_RID, SECURITY_MANDATORY_MEDIUM_RID};
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

/// 1 往復 (書く・読む) に待つ長さの合計。ふだんは 1 ミリ秒もかからない。
const PATIENCE: Duration = Duration::from_millis(400);
/// つながらなかったり、返事が無かったりしたときに、次に試すまで。この間は、キーをすぐアプリに渡す。
/// 続けて失敗するたびに倍にし、MAX_RETRY で止める (固まった exe を、1 秒ごとに待ちに行かないため)。
const RETRY: Duration = Duration::from_secs(1);
const MAX_RETRY: Duration = Duration::from_secs(60);
/// 起動しても使えなかったときに、次に起動するまで。続けて失敗するたびに倍にする。
const RELAUNCH: Duration = Duration::from_secs(10);
/// 起動してから使えるようになるまでに、待ってよい長さ。
const START: Duration = Duration::from_millis(600);

/// テストで、ふだん使っているものとは別の exe につなぐための番号。
#[doc(hidden)]
pub static SHIFT: AtomicU32 = AtomicU32::new(0);

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

struct Pipe {
    file: Handle,
    event: Handle,
    /// 今の 1 往復の期限。
    until: Cell<Instant>,
}

impl Pipe {
    fn open() -> Result<Pipe> {
        if is_elevated() {
            return Err(E_ACCESSDENIED.into());
        }
        unsafe {
            let mut session = 0;
            ProcessIdToSessionId(GetCurrentProcessId(), &mut session)?;
            let name = HSTRING::from(pipe_name(session + SHIFT.load(Ordering::Relaxed)));
            // 相手が偽物でも、こちらの権限では動けないようにする
            let flags = FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
            let file = Handle(CreateFileW(&name, (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_NONE, None, OPEN_EXISTING, flags, None)?);
            let mut other = session;
            if GetNamedPipeServerSessionId(file.0, &mut other).is_ok() && other != session {
                return Err(E_ACCESSDENIED.into());
            }
            if SHIFT.load(Ordering::Relaxed) == 0 && is_other_program(file.0) {
                return Err(E_ACCESSDENIED.into());
            }
            Ok(Pipe { event: Handle(CreateEventW(None, true, false, None)?), file, until: Cell::new(Instant::now()) })
        }
    }

    /// 読み書きを始め、期限まで待つ。間に合わなければ取り消し、取り消し終わるまで待ってから返す
    /// (待たずに返すと、返した後でバッファに書き込まれる)。
    fn wait(&self, start: impl FnOnce(*mut OVERLAPPED) -> Result<()>) -> std::io::Result<usize> {
        let mut state = OVERLAPPED { hEvent: self.event.0, ..Default::default() };
        let state: *mut OVERLAPPED = &mut state;
        let mut count = 0;
        unsafe {
            if let Err(error) = start(state) {
                if error.code() != ERROR_IO_PENDING.to_hresult() {
                    return Err(Error::other(error));
                }
            }
            let left = self.until.get().saturating_duration_since(Instant::now());
            let late = WaitForSingleObject(self.event.0, left.as_millis() as u32) != WAIT_OBJECT_0;
            if late {
                let _ = CancelIoEx(self.file.0, Some(state));
            }
            let result = GetOverlappedResult(self.file.0, state, &mut count, true);
            if late {
                return Err(ErrorKind::TimedOut.into());
            }
            result.map_err(Error::other)?;
        }
        Ok(count as usize)
    }
}

impl Read for &Pipe {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        self.wait(|state| unsafe { ReadFile(self.file.0, Some(to), None, Some(state)) })
    }
}

impl Write for &Pipe {
    fn write(&mut self, from: &[u8]) -> std::io::Result<usize> {
        self.wait(|state| unsafe { WriteFile(self.file.0, Some(from), None, Some(state)) })
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[derive(Default)]
pub struct Link {
    /// 受け取るキー。exe が決める。
    pub keys: Keys,
    pipe: Option<Pipe>,
    /// 最後に、つながらなかったか返事が無かったとき。
    failed: Option<Instant>,
    /// 続けて失敗した回数。つながったら 0 に戻す。
    misses: u32,
    launched: Option<Instant>,
    /// 起動しても使えなかった、続けての回数。
    tries: u32,
}

impl Link {
    /// 使えるか。つながっていなければ、つなぐ。止まっていれば、起動する。
    pub fn ready(&mut self) -> bool {
        if self.pipe.is_some() {
            return true;
        }
        if self.failed.is_some_and(|t| t.elapsed() < self.retry()) {
            return false;
        }
        self.failed = None;
        if self.connect() {
            return true;
        }
        // 返事をしない相手を、2 度は待たない
        if self.failed.is_none() {
            self.launch();
            while self.launched.is_some_and(|t| t.elapsed() < START) {
                std::thread::sleep(Duration::from_millis(10));
                if self.connect() {
                    return true;
                }
            }
            // 待っている間に返事が無かったときは、もう数えてある
            if self.failed.is_none() {
                self.fail();
            }
        }
        false
    }

    /// 次に試すまでの間。
    fn retry(&self) -> Duration {
        (RETRY * 2u32.pow(self.misses.saturating_sub(1).min(6))).min(MAX_RETRY)
    }

    fn fail(&mut self) {
        self.failed = Some(Instant::now());
        self.misses = self.misses.saturating_add(1);
    }

    fn connect(&mut self) -> bool {
        self.pipe = Pipe::open().ok();
        let connected = self.ask(Event::Hello).is_some();
        if connected {
            (self.launched, self.tries, self.misses) = (None, 0, 0);
        }
        connected
    }

    /// 受け取るキーだけを聞いておく。止まっていれば起動する。起動は待たない。
    pub fn prepare(&mut self) {
        if self.connect() {
            // どのアプリでも呼ばれるので、打ち始めるまではつないだままにしない
            self.pipe = None;
        } else if self.failed.is_none() {
            self.launch();
        }
    }

    fn launch(&mut self) {
        let wait = RELAUNCH * 2u32.pow(self.tries.min(6));
        if self.launched.is_none_or(|t| t.elapsed() >= wait) && launch().is_ok() {
            self.tries += self.launched.is_some() as u32;
            self.launched = Some(Instant::now());
        }
    }

    pub fn is_connected(&self) -> bool {
        self.pipe.is_some()
    }

    /// 1 往復する。つながっていなければ、つなぐ。
    pub fn send(&mut self, event: Event) -> Option<Reply> {
        if self.ready() { self.ask(event) } else { None }
    }

    /// 1 往復する。つながっていなければ、何もしない。
    pub fn ask(&mut self, event: Event) -> Option<Reply> {
        let mut pipe = self.pipe.as_ref()?;
        pipe.until.set(Instant::now() + PATIENCE);
        match write(&mut pipe, &Request { version: VERSION, event }).and_then(|_| read::<Reply>(&mut pipe)) {
            Ok(reply) => {
                if let Some(keys) = &reply.keys {
                    self.keys = keys.clone();
                }
                Some(reply)
            }
            Err(error) => {
                self.pipe = None;
                if error.kind() == ErrorKind::TimedOut {
                    self.fail();
                }
                None
            }
        }
    }
}

/// パイプの向こうが、登録した exe ではないと分かるか。打った文字を、別のプログラムに渡さないため。
/// 権限の低いアプリからは調べられないので、そのときは疑わない。
fn is_other_program(pipe: HANDLE) -> bool {
    let check = || unsafe {
        let mut id = 0;
        GetNamedPipeServerProcessId(pipe, &mut id)?;
        let process = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id)?);
        let (mut path, mut len) = ([0u16; 1024], 1024);
        QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len)?;
        let registered = server()?;
        let lower = |path: &[u16]| String::from_utf16_lossy(path).to_lowercase();
        Ok::<_, windows::core::Error>(lower(&path[..len as usize]) != lower(PCWSTR(registered.as_ptr()).as_wide()))
    };
    check().unwrap_or(false)
}

/// 登録のときに書いた、exe の場所。管理者でないと書き換えられない。
fn server() -> Result<[u16; 1024]> {
    let mut path = [0u16; 1024];
    let mut size = size_of_val(&path) as u32;
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, w!("Software\\mathIME"), w!("Server"), RRF_RT_REG_SZ, None, Some(path.as_mut_ptr().cast()), Some(&mut size)).ok()? };
    Ok(path)
}

/// このプロセスの整合性レベル (低・中・高 …) の番号。
fn integrity() -> Result<u32> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let token = Handle(token);
        let mut buffer = [0u64; 16];
        let mut len = 0;
        GetTokenInformation(token.0, TokenIntegrityLevel, Some(buffer.as_mut_ptr().cast()), size_of_val(&buffer) as u32, &mut len)?;
        let sid = (*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let last = *GetSidSubAuthorityCount(sid) as u32 - 1;
        Ok(*GetSidSubAuthority(sid, last))
    }
}

/// ふつうの権限で動いているか。管理者のアプリから起動すると、変換の側まで管理者になってしまう。
/// 権限の低いアプリから起動すると、ほかのアプリからつながらない。
fn is_ordinary() -> Result<bool> {
    Ok(integrity()? == SECURITY_MANDATORY_MEDIUM_RID as u32)
}

/// 管理者の権限で動くアプリか (読めなければ、そうとみなす)。そこでは変換せず、キーをそのままアプリに渡す。
/// exe と辞書はふつうの権限で書き換えられる場所にあるので、打った文字を渡すと、管理者の窓を覗いたり
/// 操作したりする抜け道になる。
pub fn is_elevated() -> bool {
    static ELEVATED: OnceLock<bool> = OnceLock::new();
    *ELEVATED.get_or_init(|| integrity().map_or(true, |rid| rid >= SECURITY_MANDATORY_HIGH_RID as u32))
}

fn launch() -> Result<()> {
    if !is_ordinary()? {
        return Err(E_ACCESSDENIED.into());
    }
    unsafe {
        let path = server()?;
        let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
        let mut process = PROCESS_INFORMATION::default();
        let mut result = Ok(());
        // アプリが終わっても一緒に終わらないように。許されていなければ、付けずにやり直す
        for flags in [CREATE_BREAKAWAY_FROM_JOB, PROCESS_CREATION_FLAGS(0)] {
            result = CreateProcessW(PCWSTR(path.as_ptr()), None, None, None, false, flags, None, w!("C:\\"), &start, &mut process);
            if result.is_ok() {
                let _ = (Handle(process.hProcess), Handle(process.hThread));
                break;
            }
        }
        result
    }
}

/// exe が覚えている今のモードが日常か (HKCU\Software\mathIME の Mode)。読めなければ None (権限の低いアプリなど)。
pub fn saved_daily() -> Option<bool> {
    let mut text = [0u16; 16];
    let mut size = (text.len() * 2) as u32;
    unsafe { RegGetValueW(HKEY_CURRENT_USER, w!("Software\\mathIME"), w!("Mode"), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)).ok().ok()? };
    Some(String::from_utf16_lossy(&text).trim_end_matches('\0') == "daily")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_longer_after_each_failure() {
        let mut link = Link::default();
        let mut waits = Vec::new();
        for _ in 0..9 {
            link.fail();
            waits.push(link.retry().as_secs());
        }
        assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60, 60]);
        link.misses = 0;
        assert_eq!(link.retry(), RETRY);
    }
}
