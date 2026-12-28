//! 変換をする側。DLL からパイプでキーを受け取り、状態を進めて、アプリに入れる文字を返す。
//!
//! 打った文字・入力欄の名前・ウィンドウの名前は、どこにも書き残さない。

#![windows_subsystem = "windows"]

mod keys;
mod pipe;
mod popup;
mod record;
mod settings;
mod shared;
mod tray;
mod watchdog;

use keys::Keymap;
use mk_core::{Engine, Key, Mode, Session};
use mk_proto::{Event, Piece, Reply, Request};
use shared::Shared;
use std::sync::Arc;

/// 打っている間に見せる候補の数。
const PREVIEW: usize = 4;

/// つながっているアプリ 1 つ分 (細かくは、アプリの中のスレッド 1 つ分)。
pub struct Client {
    shared: Arc<Shared>,
    /// 打ちかけの語は辞書の中の番号を覚えているので、打っている間は辞書を替えない。
    /// 打っていない間は持たない (使わなくなった古い辞書を、メモリに残さないため)。
    engine: Option<Arc<Engine>>,
    /// 前に使った辞書の番号。
    used: u64,
    /// DLL に知らせてあるキーの割り当て。
    keymap: Option<Arc<Keymap>>,
    session: Session,
    popup: popup::Handle,
    /// 候補の窓を、このアプリが出しているか。
    showing: bool,
}

impl Client {
    fn new(shared: Arc<Shared>, popup: popup::Handle) -> Client {
        Client { engine: None, used: 0, keymap: None, shared, session: Session::default(), popup, showing: false }
    }

    /// 返事には、いつも今のモードを入れる (DLL がタスクバーの字を合わせる)。
    fn answer(&mut self, request: Request) -> Reply {
        let mut reply = self.respond(request);
        reply.daily = Some(self.shared.mode() == Mode::Daily);
        reply
    }

    fn respond(&mut self, request: Request) -> Reply {
        if let Event::Mode = request.event {
            // 打っている途中なら、DLL が先に確定している。辞書が替わるので、覚えている語も忘れる
            self.shared.set_mode(self.shared.mode().other());
            self.engine = None;
            self.session = Session::default();
            if self.showing {
                self.popup.hide();
                self.showing = false;
            }
            return Reply { handled: true, ..Reply::default() };
        }
        if let Event::Caret(rect) = request.event {
            if self.showing {
                self.popup.place(rect);
            }
            return Reply::default();
        }
        if let Event::Unknown = request.event {
            return Reply::default();
        }
        // 打っている途中で、キーの働きが変わらないように
        let current = self.shared.keymap();
        let changed = !self.session.is_composing() && !self.keymap.as_ref().is_some_and(|k| Arc::ptr_eq(k, &current));
        let keys = changed.then(|| current.keys.clone());
        let keymap = if changed { self.keymap.insert(current) } else { self.keymap.get_or_insert(current) }.clone();
        let engine = self.engine.take().unwrap_or_else(|| {
            let (number, engine) = self.shared.engine();
            if number != self.used {
                self.used = number;
                // 覚えている語の番号も、前の辞書のもの
                self.session = Session::default();
            }
            engine
        });
        let mut out = match request.event {
            Event::Key(name) => self.session.press(&engine, keymap.read(&name)),
            Event::Finish => self.session.press(&engine, Key::Other),
            Event::Reset | Event::Hello => {
                self.session.reset();
                mk_core::Output::default()
            }
            Event::Before(text) => {
                self.session.read_before(&engine, &text);
                mk_core::Output::default()
            }
            Event::Caret(_) | Event::Unknown | Event::Mode => unreachable!(),
        };
        let preview = self.session.preview(&engine, PREVIEW);
        self.engine = self.session.is_composing().then_some(engine);
        let content = match out.candidates.take() {
            Some((list, at)) => popup::Content { list, at: Some(at), raw: preview.raw, ahead: String::new(), full: preview.full },
            None => popup::Content { list: preview.list, at: None, raw: preview.raw, ahead: if self.shared.ahead() { preview.ahead } else { String::new() }, full: preview.full },
        };
        let candidates = content != popup::Content::default();
        if candidates {
            self.popup.show(content);
        } else if self.showing {
            self.popup.hide();
        }
        self.showing = candidates;
        let preedit = out.preedit.into_iter().map(|p| Piece { text: p.text, focus: p.focus }).collect();
        Reply { handled: out.handled, commit: out.commit, preedit, candidates, keys, daily: None }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if self.showing {
            self.popup.hide();
        }
    }
}

fn main() {
    // 設定の窓だけを出す (スタートメニューなどから)。変換はしないので、動いている exe とぶつからない
    if std::env::args().nth(1).as_deref() == Some("--settings") {
        match Shared::new(mk_data::root()) {
            Ok(shared) => tray::settings_alone(shared),
            Err(error) => popup::complain(&error),
        }
        return;
    }
    // テストでは、ふだん使っているものとぶつからないように、別の番号で動かす (番号だけなら、トレイも出さない)
    let number = std::env::args().nth(1).and_then(|n| n.parse().ok()).unwrap_or_else(pipe::session);
    if !pipe::only_one(number) {
        return;
    }
    record::start();
    let shared = match Shared::new(mk_data::root()) {
        Ok(shared) => shared,
        Err(error) => return popup::complain(&error),
    };
    shared.watch();
    if std::env::args().len() != 2 {
        tray::start(shared.clone());
    }
    let popup = popup::start();
    if let Err(error) = pipe::serve(number, move || Client::new(shared.clone(), popup.clone())) {
        popup::complain(&format!("パイプを作れませんでした: {error}"));
    }
}
