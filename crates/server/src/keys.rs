//! キーの割り当て (settings/keys.tsv)。DLL は押されたキーの名前だけを知らせ、働きはここで決める。

use mk_core::Key;
use mk_proto::Keys;
use std::path::{Path, PathBuf};

const DEFAULT: &str = include_str!("../../../settings/keys.tsv");

const ACTIONS: &[(&str, Key)] = &[
    ("変換", Key::Space),
    ("日本語として変換", Key::ShiftSpace),
    ("次の候補", Key::Down),
    ("前の候補", Key::Up),
    ("前の文節", Key::Left),
    ("次の文節", Key::Right),
    ("文節を縮める", Key::ShiftLeft),
    ("文節を伸ばす", Key::ShiftRight),
    ("確定", Key::Enter),
    ("一字消す", Key::Backspace),
    ("取り消す", Key::Esc),
    ("形を回す", Key::Cycle),
    ("英字で確定", Key::CommitRaw),
    ("ひらがな", Key::Hiragana),
    ("カタカナ", Key::Katakana),
    ("英字", Key::Raw),
    ("予測", Key::Predict),
];

/// 割り当てを自分で決めていた頃の DLL が使う名前。まだ開き直していないアプリに残っている。
const OLD: &[(&str, &str)] = &[
    ("ShiftSpace", "Shift+Space"),
    ("ShiftLeft", "Shift+Left"),
    ("ShiftRight", "Shift+Right"),
    ("Hiragana", "F6"),
    ("Katakana", "F7"),
    ("Raw", "F10"),
    ("Cycle", "無変換"),
    ("CommitRaw", "Shift+無変換"),
];

#[derive(Debug)]
pub struct Keymap {
    names: Vec<(String, Key)>,
    /// DLL に渡す一覧。
    pub keys: Keys,
}

pub fn path(root: &Path) -> PathBuf {
    root.join("settings/keys.tsv")
}

/// 設定が無ければ、はじめの割り当てを使う。
pub fn load(root: &Path) -> Result<Keymap, String> {
    parse(std::fs::read_to_string(path(root)).as_deref().unwrap_or(DEFAULT))
}

pub fn built_in() -> Keymap {
    parse(DEFAULT).unwrap()
}

/// いつでも効く働き (打っていないときにも)。DLL が受け取って、exe に知らせる。
const ANYTIME: [&str; 4] = ["入切", "入", "切", "モードを替える"];

/// 設定の画面で選べる働き。
pub fn actions() -> impl Iterator<Item = &'static str> {
    ACTIONS.iter().map(|a| a.0).chain(ANYTIME)
}

/// 設定の画面で選べるキー (修飾キーは別に選ぶ)。英字と数字は、Ctrl・Alt・Win と組み合わせたときだけ。
pub fn names() -> Vec<String> {
    let plain = "Space Enter Backspace Esc Tab Left Right Up Down Home End PageUp PageDown Insert Delete 変換 無変換 かな 英数 半角/全角 ImeOn ImeOff";
    let mut out: Vec<String> = plain.split(' ').map(String::from).collect();
    out.extend((1..=24).map(|n| format!("F{n}")));
    out.extend(('A'..='Z').chain('0'..='9').map(String::from));
    out
}

/// キーと働きの組を、書いてある順に。
pub fn entries(text: &str) -> Vec<(String, String)> {
    let lines = text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    lines.filter_map(|l| l.split_once('\t')).map(|(k, a)| (k.trim().to_string(), a.trim().to_string())).collect()
}

/// keys.tsv に書く中身。はじめの説明を付け、働きの順に並べる。読めない組なら Err。
pub fn render(entries: &[(String, String)]) -> Result<String, String> {
    if let Some((key, action)) = entries.iter().find(|e| !actions().any(|a| a == e.1)) {
        return Err(format!("知らない働き: {key} {action}"));
    }
    let mut out: String = DEFAULT.lines().take_while(|l| l.starts_with('#')).map(|l| format!("{l}\n")).collect();
    for (title, list) in [("打っている間", ACTIONS.iter().map(|a| a.0).collect::<Vec<_>>()), ("いつでも", ANYTIME.to_vec())] {
        out += &format!("\n# {title}\n");
        for action in list {
            entries.iter().filter(|e| e.1 == action).for_each(|(k, a)| out += &format!("{k}\t{a}\n"));
        }
    }
    parse(&out)?;
    Ok(out)
}

pub fn default_text() -> &'static str {
    DEFAULT
}

fn parse(text: &str) -> Result<Keymap, String> {
    let mut names: Vec<(String, Key)> = Vec::new();
    let mut keys = Keys { toggle: Vec::new(), on: Vec::new(), off: Vec::new(), mode: Vec::new(), composing: Vec::new(), idle: Vec::new() };
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let (name, action) = line.split_once('\t').map(|(a, b)| (a.trim(), b.trim())).ok_or_else(|| format!("keys.tsv: {line}"))?;
        // 1 文字の名前は、打った文字と区別できない
        if name.chars().count() < 2 {
            return Err(format!("keys.tsv: 文字のキーには割り当てられません: {line}"));
        }
        match action {
            "入切" => keys.toggle.push(name.into()),
            "入" => keys.on.push(name.into()),
            "切" => keys.off.push(name.into()),
            "モードを替える" => keys.mode.push(name.into()),
            _ => {
                let action = ACTIONS.iter().find(|a| a.0 == action).ok_or_else(|| format!("keys.tsv: 知らない働き: {line}"))?;
                names.push((name.into(), action.1));
            }
        }
    }
    for (name, key) in names.clone() {
        let shifted = format!("Shift+{name}");
        if !name.contains('+') && !names.iter().any(|n| n.0 == shifted) {
            names.push((shifted, key));
        }
    }
    keys.composing = names.iter().map(|n| n.0.clone()).collect();
    Ok(Keymap { names, keys })
}

impl Keymap {
    /// 知らない名前は、確定してアプリに渡すキーとして扱う。
    pub fn read(&self, name: &str) -> Key {
        if let [c @ b'!'..=b'~'] = name.as_bytes() {
            return Key::Char(*c);
        }
        let name = OLD.iter().find(|o| o.0 == name).map_or(name, |o| o.1);
        self.names.iter().find(|n| n.0 == name).map_or(Key::Other, |n| n.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_map_covers_every_action() {
        let map = parse(DEFAULT).unwrap();
        for (action, key) in ACTIONS {
            assert!(map.names.iter().any(|n| n.1 == *key), "{action}");
        }
        assert_eq!(map.read("a"), Key::Char(b'a'));
        assert_eq!(map.read("Shift+無変換"), Key::CommitRaw);
        assert_eq!(map.read("CommitRaw"), Key::CommitRaw);
        assert_eq!(map.read("Space"), Key::Space);
        assert_eq!(map.read("Tab"), Key::Predict);
        // Shift を押したままの Enter も、確定
        assert_eq!(map.read("Shift+Enter"), Key::Enter);
        assert_eq!(map.read("Ctrl+S"), Key::Other);
        assert_eq!(map.read("Other"), Key::Other);
        assert_eq!(map.keys.toggle, ["半角/全角"]);
        assert_eq!(map.keys.mode, ["かな"]);
        assert!(map.keys.composing.iter().any(|k| k == "Shift+Enter"));
    }

    #[test]
    fn the_settings_window_keeps_the_map() {
        let list = entries(DEFAULT);
        let text = render(&list).unwrap();
        assert_eq!(entries(&text), list);
        assert!(list.iter().all(|(k, a)| actions().any(|x| x == a) && (names().contains(k) || k.split('+').next_back().is_some_and(|n| names().iter().any(|x| x == n)))));
        assert!(render(&[("Ctrl+M".into(), "踊る".into())]).is_err());
    }

    #[test]
    fn keys_can_be_changed() {
        let map = parse("Ctrl+M\t確定\nCtrl+Space\t入切\n").unwrap();
        assert_eq!(map.read("Ctrl+M"), Key::Enter);
        assert_eq!(map.read("Enter"), Key::Other);
        assert_eq!(map.keys.toggle, ["Ctrl+Space"]);
        assert!(parse("a\t確定").is_err());
        assert!(parse("F5\t踊る").is_err());
        assert!(parse("F5 確定").is_err());
    }
}
