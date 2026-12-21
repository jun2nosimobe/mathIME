//! 辞書と設定を読んで、変換できる形にする。

pub mod add;
pub mod check;
pub mod habits;

use mk_core::{Accents, Dict, Engine, Habits, UserDict};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// 辞書と設定のある場所。data/base.dict と settings/ がこの下にある。
/// MK_ROOT があればそこ。無ければ、exe の隣に辞書があればそこ (配った形)。どちらも無ければ、作ったときのソースのフォルダ。
pub fn root() -> PathBuf {
    if let Some(root) = std::env::var_os("MK_ROOT") {
        return root.into();
    }
    let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf));
    beside.filter(|dir| dir.join("data/base.dict").is_file()).unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/../..").into())
}

pub fn words_path(root: &Path) -> PathBuf {
    root.join("data/words.tsv")
}

/// 修飾の付いた文字を含む語の表。
pub fn accents_path(root: &Path) -> PathBuf {
    root.join("settings/accents.tsv")
}

/// 読めなかった行などがあれば、その知らせも返す (残りは使える)。
pub fn load(root: &Path) -> std::result::Result<(Engine, Option<String>), String> {
    let path = root.join("data/base.dict");
    let file = std::fs::File::open(&path).map_err(|e| format!("{}: {e} (mk build-dict で作る)", path.display()))?;
    // 割り付けている間に書き換わると壊れるが、辞書は別のファイルに書いてから置き換える (replace_dict)
    let map = unsafe { memmap2::Mmap::map(&file) }.map_err(|e| format!("{}: {e}", path.display()))?;
    let mut engine = Engine::new(Dict::new(map)?);
    engine.half_width = mk_core::symbols::HALF_WIDTH.into();
    engine.habits = habits(root)?;
    let (user, errors) = match words(root) {
        Ok(text) => UserDict::parse(&text),
        Err(error) => (UserDict::default(), vec![error]),
    };
    engine.user = user;
    let (accents, unread) = Accents::parse(&std::fs::read_to_string(accents_path(root)).unwrap_or_default());
    engine.accents = accents;
    let trouble: Vec<String> = [("words.tsv", errors), ("accents.tsv", unread)].iter().filter(|e| !e.1.is_empty()).map(|(file, e)| format!("{file}: {}", e.join(" / "))).collect();
    Ok((engine, (!trouble.is_empty()).then(|| trouble.join("、"))))
}

/// 辞書を置き換える。書きかけが見えないように、別の名前で書いてから名前を変える。
pub fn replace_dict(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, bytes)?;
    std::fs::rename(&temp, path)
}

/// 自分の語の一覧。まだ無ければ空。
pub fn words(root: &Path) -> std::result::Result<String, String> {
    match std::fs::read_to_string(words_path(root)) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(String::new()),
        Err(error) if error.kind() == ErrorKind::InvalidData => Err("文字コードが UTF-8 ではないので読めません".into()),
        other => other.map_err(|e| format!("読めません ({e})")),
    }
}

/// つづりの癖。つづり <TAB> コスト。無ければ、どのつづりも同じに扱う。
pub fn habits(root: &Path) -> std::result::Result<Habits, String> {
    let path = std::env::var_os("MK_HABITS").map_or_else(|| root.join("settings/habits.tsv"), Into::into);
    let mut habits = Habits::default();
    let text = std::fs::read_to_string(path).unwrap_or_default();
    for line in text.trim_start_matches('\u{feff}').lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let error = || format!("habits.tsv: {line}");
        let (spelling, cost) = line.split_once('\t').ok_or_else(error)?;
        if !habits.set(spelling, cost.trim().parse().map_err(|_| error())?) {
            return Err(format!("habits.tsv: 知らないつづり {spelling}"));
        }
    }
    Ok(habits)
}
