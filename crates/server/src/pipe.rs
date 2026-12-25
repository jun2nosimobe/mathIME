//! 名前付きパイプの待ち受け。アプリ 1 つにつき 1 本で、それぞれ別のスレッドで受ける。

use crate::Client;
use mk_proto::{pipe_name, read, write, Event, Request};
use std::fs::File;
use std::os::windows::io::{FromRawHandle, RawHandle};
use windows::core::{Result, HSTRING, PWSTR};
use windows::Win32::Foundation::{GetLastError, CloseHandle, LocalFree, ERROR_ALREADY_EXISTS, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, GetCurrentProcessId, OpenProcessToken};

/// この PC にログインしている人ごとの番号。
pub fn session() -> u32 {
    let mut session = 0;
    unsafe {
        let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut session);
    }
    session
}

/// 二重に起動していないか。
pub fn only_one(number: u32) -> bool {
    unsafe {
        // 終わるまで持ち続けるので、閉じない
        CreateMutexW(None, false, &HSTRING::from(format!("Local\\mathime-{number}"))).is_ok() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

fn my_sid() -> Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let mut buffer = [0u64; 32];
        let mut len = 0;
        let got = GetTokenInformation(token, TokenUser, Some(buffer.as_mut_ptr().cast()), size_of_val(&buffer) as u32, &mut len);
        let _ = CloseHandle(token);
        got?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let sid = text.to_string().unwrap_or_default();
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(sid)
    }
}

/// 同時に待ち受けておく数。1 つだけだと、いくつものアプリが一度につなぎに来たときに (入力方式を替えたときなど) 断ってしまう。
const DOORS: usize = 8;

/// 待ち受ける。戻るのは、パイプを作れなかったときだけ。
pub fn serve(number: u32, client: impl Fn() -> Client + Clone + Send + 'static) -> Result<()> {
    let (failed, failure) = std::sync::mpsc::channel();
    for door in 0..DOORS {
        let (failed, client) = (failed.clone(), client.clone());
        // 1 つ目が作れてから残りを作る
        let (made, ready) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            if let Err(error) = listen(number, door == 0, made, client) {
                let _ = failed.send(error);
            }
        });
        if ready.recv().is_err() {
            break;
        }
    }
    failure.recv().map_or(Ok(()), Err)
}

fn listen(number: u32, first: bool, made: std::sync::mpsc::Sender<()>, client: impl Fn() -> Client + Clone + Send + 'static) -> Result<()> {
    unsafe {
        let name = HSTRING::from(pipe_name(number));
        // 読み書きできるのは、本人と、本人が動かしているストアアプリ (AC) だけ。権限の低いプロセス (LW) からも書ける
        let rule = HSTRING::from(format!("D:P(A;;GA;;;{})(A;;GRGW;;;AC)S:(ML;;NW;;;LW)", my_sid()?));
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&rule, SDDL_REVISION_1, &mut descriptor, None)?;
        let security = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: descriptor.0, bInheritHandle: false.into() };
        let mut first = if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { Default::default() };
        loop {
            let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
            let pipe = CreateNamedPipeW(&name, PIPE_ACCESS_DUPLEX | first, mode, PIPE_UNLIMITED_INSTANCES, 4096, 4096, 0, Some(&security));
            if pipe.is_invalid() {
                return Err(windows::core::Error::from_thread());
            }
            first = Default::default();
            let _ = made.send(());
            if let Err(error) = ConnectNamedPipe(pipe, None) {
                if error.code() != ERROR_PIPE_CONNECTED.to_hresult() {
                    let _ = CloseHandle(pipe);
                    continue;
                }
            }
            let mut file = File::from_raw_handle(pipe.0 as RawHandle);
            let client = client.clone();
            std::thread::spawn(move || {
                let mut client = client();
                let clock = crate::watchdog::Clock::new();
                while let Ok(request) = read::<Request>(&mut file) {
                    let kind = kind(&request.event);
                    if write(&mut file, &clock.time(kind, || client.answer(request))).is_err() {
                        break;
                    }
                }
            });
        }
    }
}

/// 記録に書く、知らせの種類。キーの名前や文は書かない。
fn kind(event: &Event) -> &'static str {
    match event {
        Event::Hello => "挨拶",
        Event::Key(_) => "キー",
        Event::Finish => "確定",
        Event::Reset => "忘れる",
        Event::Before(_) => "前の文",
        Event::Caret(_) => "位置",
        Event::Mode => "モード",
        Event::Unknown => "知らない知らせ",
    }
}
