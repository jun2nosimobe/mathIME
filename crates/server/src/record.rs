//! 不具合を追うための記録 (%LOCALAPPDATA%\mathIME\log.txt)。
//!
//! 書くのは、起動・落ちた場所・遅かった返事の種類と時間だけ。打った文字・候補・入力欄やウィンドウの名前は書かない。
//! panic の文面は、打った文字を含むことがある (文字列の切り出しの失敗など) ので書かず、ソースの場所だけを書く。

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// これより大きくなったら、log.old.txt に移して書き直す。
const SIZE: u64 = 256 * 1024;
/// これより長くかかった返事を書く。ふだんは 1 ミリ秒もかからない。
pub const SLOW: Duration = Duration::from_millis(200);

static LOCK: Mutex<()> = Mutex::new(());

fn path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("mathIME").join("log.txt"))
}

/// 1 行書く。書けなくても、変換は続ける。
pub fn note(line: &str) {
    let Some(path) = path() else { return };
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > SIZE) {
        let _ = std::fs::rename(&path, path.with_file_name("log.old.txt"));
    }
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(&path));
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{} {line}", stamp(SystemTime::now()));
    }
}

/// 起動を書き、panic の場所を書くようにする。
pub fn start() {
    note(&format!("起動 {}", env!("CARGO_PKG_VERSION")));
    std::panic::set_hook(Box::new(|info| {
        let place = info.location().map_or("?".into(), |l| format!("{}:{}", l.file(), l.line()));
        note(&format!("panic {place}"));
    }));
}

/// 世界時の 2026-12-22 03:04:05Z。
fn stamp(at: SystemTime) -> String {
    let secs = at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rest) = ((secs / 86400) as i64, secs % 86400);
    // 1970-01-01 からの日数を、年月日に直す (H. Hinnant の civil_from_days)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}Z", rest / 3600, rest / 60 % 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_in_universal_time() {
        assert_eq!(stamp(UNIX_EPOCH), "1970-01-01 00:00:00Z");
        assert_eq!(stamp(UNIX_EPOCH + Duration::from_secs(1_798_000_000)), "2026-12-23 04:26:40Z");
        assert_eq!(stamp(UNIX_EPOCH + Duration::from_secs(951_782_400)), "2000-02-29 00:00:00Z");
    }
}
