//! 変換が終わらなくなったときの見張り。
//!
//! 変換の中の不具合で 1 回の返事が終わらないと、そのスレッドは CPU を使い続け、止める手立てがない。
//! そうなったら exe ごと終わる。DLL は見えている文字を残し、次に打ったときに exe を起動し直す。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

/// 1 回の返事に、これより長くかかったら終わる。ふだんは 1 ミリ秒もかからない。
const LIMIT: Duration = Duration::from_secs(5);

/// 見張っている返事の、始めた時刻 (ORIGIN からのミリ秒 + 1)。0 なら、いま何もしていない。
pub struct Clock(AtomicU64);

static ORIGIN: OnceLock<Instant> = OnceLock::new();
static CLOCKS: Mutex<Vec<Weak<Clock>>> = Mutex::new(Vec::new());

fn now() -> u64 {
    ORIGIN.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

impl Clock {
    /// 新しく見張る。見張りのスレッドは、最初の 1 つで起こす。
    pub fn new() -> Arc<Clock> {
        let clock = Arc::new(Clock(AtomicU64::new(0)));
        let mut clocks = CLOCKS.lock().unwrap_or_else(|e| e.into_inner());
        if clocks.is_empty() {
            std::thread::spawn(watch);
        }
        clocks.retain(|c| c.strong_count() > 0);
        clocks.push(Arc::downgrade(&clock));
        clock
    }

    /// body の間だけ、時間を測る。
    pub fn time<T>(&self, body: impl FnOnce() -> T) -> T {
        self.0.store(now(), Ordering::Relaxed);
        let out = body();
        self.0.store(0, Ordering::Relaxed);
        out
    }
}

/// いちばん長く続いている返事が、何ミリ秒続いているか。
fn longest() -> u64 {
    let clocks = CLOCKS.lock().unwrap_or_else(|e| e.into_inner());
    let at = now();
    clocks.iter().filter_map(Weak::upgrade).map(|c| c.0.load(Ordering::Relaxed)).filter(|&t| t != 0).map(|t| at.saturating_sub(t)).max().unwrap_or(0)
}

fn watch() {
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if longest() > LIMIT.as_millis() as u64 {
            std::process::exit(3);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_only_while_answering() {
        let clock = Clock::new();
        assert_eq!(longest(), 0);
        let during = clock.time(|| {
            std::thread::sleep(Duration::from_millis(30));
            longest()
        });
        assert!(during >= 25, "{during}");
        assert_eq!(longest(), 0);
    }
}
