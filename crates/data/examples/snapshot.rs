//! 変換・候補・打っている途中の見え方を、すべてファイルに書き出す。
//! 整理の前後で比べて、結果が変わっていないことを確かめるのに使う。
//!   cargo run --release -p mk-data --example snapshot -- 出力.txt [予測]
//! 「予測」を付けると、Tab と、打っている間の予測だけを、くわしく見る (付けなければ、それ以外)。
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

/// 1 字打つごとに、打っている間の予測 (確度も) と、Tab を押した結果を見る。Esc で打つのに戻って続ける。
fn predictions(engine: &Engine, keys: &str) -> String {
    let (mut s, mut hash, mut shown) = (Session::default(), DefaultHasher::new(), String::new());
    for c in keys.bytes() {
        s.press(engine, if c == b' ' { Key::Space } else { Key::Char(c) });
        for (start, list) in s.prospects(engine) {
            // 足す順で、確度の最後の桁は変わる
            let list: Vec<String> = list.iter().map(|f| format!("{:?} {:.6} {}", f.guess, f.sure, f.name)).collect();
            format!("{start} {list:?}").hash(&mut hash);
        }
        let out = s.press(engine, Key::Predict);
        format!("{out:?}{:?}", s.preview(engine, 9)).hash(&mut hash);
        if let Some((list, _)) = out.candidates {
            shown = list.join(" ");
            s.press(engine, Key::Esc);
        }
    }
    format!("{:016x}\t{keys}\t{shown}", hash.finish())
}

/// 予測を見る打鍵。文と、名前・つづりの間違いを、前に語を置いた形でも。
fn predicted(root: &std::path::Path, sentences: &[String]) -> Vec<String> {
    let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap();
    let mut out: Vec<String> = sentences.iter().step_by(20).cloned().collect();
    let (names, spell) = (read("settings/names.tsv"), read("tests/spell.tsv"));
    let first = |text: &str| -> Vec<String> { text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split('\t').next()).filter(|w| w.is_ascii()).map(str::to_string).collect() };
    for word in first(&names).into_iter().chain(first(&spell)) {
        out.extend([word.to_ascii_lowercase(), format!("kannsuuno{word}"), format!("$x$ha{}", word.to_ascii_lowercase())]);
    }
    let kana = names.lines().filter_map(|l| mk_core::romaji::reading(l.split('\t').skip(2).filter(|t| !t.is_empty()).last()?));
    out.extend(kana.filter_map(|r| mk_core::romaji::keys_for(&r, &Default::default())));
    out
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
    (0..3000)
        .map(|_| {
            let set = sets[random(3)];
            (0..40).map(|_| if random(8) > 0 { Key::Char(set[random(set.len())]) } else { special[random(special.len())] }).collect()
        })
        .collect()
}

fn main() {
    let path = std::env::args().nth(1).expect("出力するファイル");
    let root = mk_data::root();
    let mut engine = mk_data::load(&root, mk_data::env_mode()).unwrap().0;
    // 自分の語も予測に出る
    for (reading, text) in [("りーまんよそうだよ", "リーマン予想だよ"), ("かんすうかいせきがく", "関数解析学"), ("riemannlike", "riemannlike"), ("cohomologyless", "cohomologyless")] {
        assert!(engine.user.add(reading, text, 4000));
    }
    let mut sentences: Vec<String> = Vec::new();
    for (file, column) in [("cases.tsv", 2), ("cases_unseen.tsv", 2), ("regress.tsv", 0)] {
        let text = std::fs::read_to_string(root.join("tests").join(file)).unwrap();
        sentences.extend(text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split('\t').nth(column).map(str::to_string)));
    }
    let out = if std::env::args().nth(2).is_some() {
        let keys = predicted(&root, &sentences);
        println!("予測 {} 組", keys.len());
        parallel(&keys, |k| predictions(&engine, k))
    } else {
        let typed = |text: &String| text.bytes().map(|c| if c == b' ' { Key::Space } else { Key::Char(c) }).chain([Key::Left, Key::Down, Key::Enter]).collect();
        let mut keys: Vec<Vec<Key>> = sentences.iter().step_by(3).map(typed).collect();
        keys.extend(random_keys());
        println!("{} 文、{} 組の打鍵", sentences.len(), keys.len());
        [parallel(&sentences, |s| sentence(&engine, s)), parallel(&keys, |k| session(&engine, k))].concat()
    };
    std::fs::write(path, out.join("\n")).unwrap();
}
