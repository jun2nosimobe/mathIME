//! 辞書と設定を読んで、変換できる形にする。

pub mod add;
pub mod check;
pub mod habits;

use mk_core::{Accents, Dict, Engine, Habits, KanaFirst, Math, Mode, Names, UserDict};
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

/// 予測で先に出す名前の表。
pub fn names_path(root: &Path) -> PathBuf {
    root.join("settings/names.tsv")
}

/// 打っている間は、ひらがなで見せる語の表。
pub fn kana_path(root: &Path) -> PathBuf {
    root.join("settings/kana.tsv")
}

/// モードの辞書。数学は data/base.dict、日常は data/daily.dict (どちらも mk build-dict が作る)。
pub fn dict_path(root: &Path, mode: Mode) -> PathBuf {
    root.join(match mode {
        Mode::Math => "data/base.dict",
        Mode::Daily => "data/daily.dict",
    })
}

/// Wikipedia から数えた語・組・予測の句 (CC BY-SA 4.0 なので別のファイル。mk build-dict が本体といっしょに作る)。無くてもよい。
pub fn wiki_path(root: &Path) -> PathBuf {
    root.join("data/wiki.dict")
}

/// 辞書のファイルを割り付けて開く。
fn open(path: &Path) -> std::result::Result<Dict, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e} (mk build-dict で作る)", path.display()))?;
    // 割り付けている間に書き換わると壊れるが、辞書は別のファイルに書いてから置き換える (replace)
    let map = unsafe { memmap2::Mmap::map(&file) }.map_err(|e| format!("{}: {e}", path.display()))?;
    Dict::new(map)
}

/// 環境変数 MK_MODE (daily か math) のモード。無ければ数学。mk と、例のプログラムで使う。
pub fn env_mode() -> Mode {
    match std::env::var("MK_MODE").as_deref() {
        Ok("daily") => Mode::Daily,
        _ => Mode::Math,
    }
}

/// モードの辞書と設定を読む。読めなかった行などがあれば、その知らせも返す (残りは使える)。
/// 日常の辞書がまだ無ければ、数学の辞書を数学の規則なしで使う。
pub fn load(root: &Path, mode: Mode) -> std::result::Result<(Engine, Option<String>), String> {
    let mut path = dict_path(root, mode);
    let mut missing = None;
    if mode == Mode::Daily && !path.is_file() {
        missing = Some("日常の辞書 (data/daily.dict) が無いので、数学の辞書を使っています".to_string());
        path = dict_path(root, Mode::Math);
    }
    let mut engine = Engine::new(open(&path)?);
    engine.habits = habits(root)?;
    let (user, errors) = match words(root) {
        Ok(text) => UserDict::parse(&text),
        Err(error) => (UserDict::default(), vec![error]),
    };
    engine.user = user;
    let table = std::fs::read_to_string(kana_path(root)).unwrap_or_default();
    let (table, unopened) = KanaFirst::parse(&table);
    engine.kana_first = table;
    let (mut unread, mut nameless) = (Vec::new(), Vec::new());
    match mode {
        Mode::Math => {
            let accents;
            (accents, unread) = Accents::parse(&std::fs::read_to_string(accents_path(root)).unwrap_or_default());
            let names = std::fs::read_to_string(names_path(root)).unwrap_or_default();
            let (names, wrong) = Names::parse(&names);
            nameless = wrong;
            engine.math = Some(Math { accents, names, ..Math::default() });
            // 語が足されるだけなので、読めなくても知らせるだけで続ける
            let wiki = wiki_path(root);
            if wiki.is_file() {
                match open(&wiki) {
                    Ok(dict) if dict.stamp == engine.dict.stamp => engine.extra = Some(dict),
                    Ok(_) => missing = Some("wiki.dict: base.dict といっしょに作ったものではありません (mk build-dict で作り直す)".into()),
                    Err(error) => missing = Some(format!("wiki.dict: {error}")),
                }
            }
            engine.half_width = mk_core::symbols::HALF_WIDTH.into();
        }
        Mode::Daily => {
            engine.math = None;
            engine.half_width = mk_core::symbols::DAILY_HALF_WIDTH.into();
        }
    }
    let mut trouble: Vec<String> = [("words.tsv", errors), ("accents.tsv", unread), ("names.tsv", nameless), ("kana.tsv", unopened)].iter().filter(|e| !e.1.is_empty()).map(|(file, e)| format!("{file}: {}", e.join(" / "))).collect();
    trouble.extend(missing);
    Ok((engine, (!trouble.is_empty()).then(|| trouble.join("、"))))
}

/// ファイルを置き換える。書いている途中で止まっても元のものが残り、書きかけが見えないように、別の名前で書いてから名前を変える。
pub fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temp = path.with_extension("tmp");
    let mut file = std::fs::File::create(&temp)?;
    std::io::Write::write_all(&mut file, bytes)?;
    // 名前だけが先に変わって、中身が空のまま電源が落ちることがないように
    file.sync_all()?;
    drop(file);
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
