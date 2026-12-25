//! 変換・候補・打っている途中の見え方を、すべてファイルに書き出す。
//! 整理の前後で比べて、結果が変わっていないことを確かめるのに使う。
//!   cargo run --release -p mk-data --example snapshot -- 出力.txt
use mk_core::{Context, Engine, Key, Session};
use mk_data::check::{convert, parallel};
use std::fmt::Write;
use std::hash::{DefaultHasher, Hash, Hasher};

/// 変換した語と品詞、文節ごとの候補の全部。
fn sentence(engine: &Engine, keys: &str) -> String {
    let words = convert(engine, keys);
    let cut: Vec<String> = words.iter().map(|w| format!("{}/{}/{}/{}", w.text, w.lid, w.rid, w.id)).collect();
    let mut out = format!("{keys}\t{}", cut.join("|"));
    for clause in engine.clauses(&words) {
        let list = engine.clause_candidates(keys.as_bytes(), &words, &clause, Context::default());
        let list: Vec<String> = list.iter().map(|c| format!("{}/{}/{}/{}", c.text, c.lid, c.rid, c.id)).collect();
        write!(out, "\t{}", list.join(" ")).unwrap();
    }
    out
}

/// キーを順に押したときの、アプリへの返事と窓の中身のすべて (ハッシュ)。違いを探せるように、最後の見え方も付ける。
fn session(engine: &Engine, keys: &[Key]) -> String {
    let (mut s, mut hash, mut shown) = (Session::default(), DefaultHasher::new(), String::new());
    for &key in keys {
        let out = s.press(engine, key);
        format!("{out:?}{:?}", s.preview(engine, 9)).hash(&mut hash);
        shown = out.commit + &out.preedit.iter().map(|p| p.text.as_str()).collect::<String>();
    }
    format!("{:016x}\t{shown}\t{keys:?}", hash.finish())
}

fn random_keys() -> Vec<Vec<Key>> {
    let mut seed: u64 = 88172645463325252;
    let mut random = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let special = [
        Key::Space, Key::Space, Key::ShiftSpace, Key::Backspace, Key::Esc, Key::Left, Key::Right, Key::ShiftLeft, Key::ShiftRight, Key::Up, Key::Down,
        Key::Hiragana, Key::Katakana, Key::Raw, Key::Cycle, Key::CommitRaw, Key::Enter, Key::Other,
    ];
    let sets: [&[u8]; 3] = [
        b"!\"#$%&'()*+,-./0123456789:;<=>?@ABCXYZ[\\]^_`abcnxyz{|}~",
        b"aiueoaiueoaiueonnkkssttyyhhrmgdbpzjwxlfcv-'$\\{}.,1",
        b"aiueonn=<>+-,()[]xyz1",
    ];
    (0..6000)
        .map(|_| {
            let set = sets[random(3)];
            (0..40).map(|_| if random(8) > 0 { Key::Char(set[random(set.len())]) } else { special[random(special.len())] }).collect()
        })
        .collect()
}

fn main() {
    let path = std::env::args().nth(1).expect("出力するファイル");
    let root = mk_data::root();
    let engine = mk_data::load(&root, mk_data::env_mode()).unwrap().0;
    let mut sentences: Vec<String> = Vec::new();
    for (file, column) in [("cases.tsv", 2), ("cases_unseen.tsv", 2), ("regress.tsv", 0)] {
        let text = std::fs::read_to_string(root.join("tests").join(file)).unwrap();
        sentences.extend(text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split('\t').nth(column).map(str::to_string)));
    }
    let typed = |text: &String| text.bytes().map(|c| if c == b' ' { Key::Space } else { Key::Char(c) }).chain([Key::Left, Key::Down, Key::Enter]).collect();
    let mut keys: Vec<Vec<Key>> = sentences.iter().map(typed).collect();
    keys.extend(random_keys());
    let mut out = parallel(&sentences, |s| sentence(&engine, s));
    out.extend(parallel(&keys, |k| session(&engine, k)));
    println!("{} 文、{} 組の打鍵", sentences.len(), keys.len());
    std::fs::write(path, out.join("\n")).unwrap();
}
