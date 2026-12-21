//! 基本の辞書を作る。元は learn_math_japanese の v2 (日本語とつながりの表)、Mozc の id.def、ime_eng (英語)。

use crate::adjust::{self, Words};
use crate::{root, Result};
use mk_core::dict::{DictSource, SourceEntry};
use mk_core::pos::class::{ATTACH, CONTENT, PREFIX, SYMBOL};
use mk_core::pos::{HEAD, NOUN};
use rusqlite::{Connection, OpenFlags};

/// 英語の辞書の重み (−100·log10 p) を、日本語の辞書のコスト (−500·ln p) に直す倍率。
const ENGLISH_SCALE: f64 = 11.5;
/// english.tsv の語のコスト。pullback や fibration と同じくらい。
const ENGLISH_WORD: i16 = 5000;

/// id.def の品詞から、文節の区切り方を決める。
fn class(line: &str) -> u8 {
    let feature = line.split_once(' ').map_or("", |x| x.1);
    let mut f = feature.split(',');
    let (major, minor) = (f.next().unwrap_or(""), f.next().unwrap_or(""));
    match (major, minor) {
        ("助詞" | "助動詞", _) | ("動詞" | "形容詞", "非自立" | "接尾") | ("名詞", "接尾") => ATTACH,
        ("接頭詞", _) => PREFIX,
        ("記号" | "BOS/EOS", _) => SYMBOL,
        _ => CONTENT,
    }
}

pub fn run(args: &[String]) -> Result<()> {
    let id_def = std::fs::read_to_string(&args[2])?;
    let ids = || id_def.lines().filter(|l| !l.trim().is_empty());
    let classes: Vec<u8> = ids().map(class).collect();
    let features: Vec<Vec<String>> = ids().map(adjust::features).collect();
    let ids = classes.len();
    let raw = std::fs::read(&args[1])?;
    // v2 の表は、v1 の独自の品詞の分だけ大きい正方形。使うのは Mozc の品詞の分だけ
    let side = ((raw.len() / 2) as f64).sqrt() as usize;
    if side * side * 2 != raw.len() || side < ids {
        return Err(format!("つながりの表の大きさが合いません ({} バイト)", raw.len()).into());
    }
    let cell = |r: usize, c: usize| i16::from_le_bytes([raw[(r * side + c) * 2], raw[(r * side + c) * 2 + 1]]);
    let matrix: Vec<i16> = (0..ids).flat_map(|r| (0..ids).map(move |c| (r, c))).map(|(r, c)| cell(r, c)).collect();

    let open = |p: &String| Connection::open_with_flags(p, OpenFlags::SQLITE_OPEN_READ_ONLY);
    let mut best = Words::new();
    let db = open(&args[0])?;
    let mut q = db.prepare("SELECT yomi, word, weight, lid, rid FROM dictionary WHERE lid < ?1 AND rid < ?1")?;
    let mut rows = q.query([ids as i64])?;
    while let Some(r) = rows.next()? {
        let cost: i64 = r.get(2)?;
        let slot = best.entry((r.get(0)?, r.get(1)?, r.get(3)?, r.get(4)?)).or_insert(cost);
        *slot = cost.min(*slot);
    }
    // 語の回数は辞書の元と同じ所に、表記の好みは設定に置く。無ければ、そのまま使う
    let counts = std::path::Path::new(&args[0]).with_file_name("counts.tsv");
    let counts = std::env::var_os("MK_COUNTS").map_or(counts, Into::into);
    if let Ok(counts) = std::fs::read_to_string(counts) {
        println!("数学の文章に出ないので下げた語 {}", adjust::demote(&mut best, &features, &counts));
    }
    let rules = std::env::var_os("MK_NOTATION").map_or_else(|| root().join("settings/notation.tsv"), Into::into);
    if let Ok(rules) = std::fs::read_to_string(rules) {
        println!("表記の好みに合わせた語 {}", adjust::prefer(&mut best, &features, &rules)?);
    }
    for file in ["nouns.tsv", "terms.tsv"] {
        let words = std::fs::read_to_string(root().join("settings").join(file)).unwrap_or_default();
        for line in words.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
            let p: Vec<&str> = line.split('\t').map(str::trim).collect();
            let (reading, text, cost, id) = match p[..] {
                [reading, text, cost] => (reading, text, cost, NOUN),
                [reading, text, cost, "接頭"] => (reading, text, cost, HEAD),
                _ => return Err(format!("{file}: {line}").into()),
            };
            best.insert((reading.into(), text.into(), id, id), cost.parse()?);
        }
    }
    if let Ok(rules) = std::fs::read_to_string(root().join("settings/demote.tsv")) {
        println!("手で下げた語 {}", adjust::lower(&mut best, &rules)?);
    }
    if let Ok(rules) = std::fs::read_to_string(root().join("settings/symbols.tsv")) {
        println!("足した記号 {}", adjust::symbols(&mut best, &features, NOUN, &rules)?);
    }
    let mut japanese: Vec<SourceEntry> = best
        .into_iter()
        .map(|((reading, text, lid, rid), cost)| SourceEntry { reading, text, cost: cost as i16, lid, rid })
        .collect();
    japanese.sort_by(|a, b| (&a.reading, a.cost, &a.text, a.lid, a.rid).cmp(&(&b.reading, b.cost, &b.text, b.lid, b.rid)));

    let db = open(&args[3])?;
    let mut q = db.prepare("SELECT word, weight FROM english_math_dictionary WHERE type = 0 ORDER BY weight, word")?;
    let mut rows = q.query([])?;
    let mut english = Vec::new();
    while let Some(r) = rows.next()? {
        let (text, weight): (String, f64) = (r.get(0)?, r.get(1)?);
        if text.is_ascii() && !text.is_empty() {
            let reading = text.to_ascii_lowercase();
            english.push(SourceEntry { reading, text, cost: (weight * ENGLISH_SCALE) as i16, lid: NOUN, rid: NOUN });
        }
    }
    let words = std::fs::read_to_string(root().join("settings/english.tsv")).unwrap_or_default();
    // 辞書に同じ綴りで形の違う語 (Math) があれば、それより前に出す (math)
    let mut cheapest: std::collections::HashMap<String, i16> = Default::default();
    for e in &english {
        let slot = cheapest.entry(e.reading.clone()).or_insert(e.cost);
        *slot = e.cost.min(*slot);
    }
    for line in words.lines().map(str::trim).filter(|l| !l.starts_with('#') && !l.is_empty()) {
        // 語 <TAB> コスト と書けば、そのコストにする (短くてカナ語に負ける max・todo など)
        let (word, own) = match line.split_once('\t') {
            Some((w, c)) => (w, Some(c.trim().parse::<i16>().map_err(|_| format!("english.tsv: {line}"))?)),
            None => (line, None),
        };
        let reading = word.to_ascii_lowercase();
        let base = own.unwrap_or(ENGLISH_WORD);
        let cost = cheapest.get(&reading).map_or(base, |&c| base.min(c - 1));
        english.push(SourceEntry { reading, text: word.into(), cost, lid: NOUN, rid: NOUN });
    }
    println!("日本語 {} 語 / 英語 {} 語 / 品詞 {ids}", japanese.len(), english.len());
    let pairs = std::env::var_os("MK_PAIRS").map_or_else(|| std::path::Path::new(&args[0]).with_file_name("pairs.tsv"), Into::into);
    // 数えた組 (数学の文章から) に、手で書いた組 (雨 → 降る のような、ふだんの文の組) を足す。同じ組は大きい方
    let hand = std::fs::read_to_string(root().join("settings/pairs.tsv")).unwrap_or_default();
    let mut merged: std::collections::BTreeMap<(String, String), u16> = Default::default();
    for l in std::fs::read_to_string(pairs).unwrap_or_default().lines().chain(hand.lines().filter(|l| !l.starts_with('#'))) {
        let mut p = l.split('\t').map(str::trim);
        if let (Some(a), Some(b), Some(Ok(n))) = (p.next(), p.next(), p.next().map(str::parse::<u16>)) {
            let slot = merged.entry((a.into(), b.into())).or_insert(n);
            *slot = n.max(*slot);
        }
    }
    let pairs: Vec<(String, String, u16)> = merged.into_iter().map(|((a, b), n)| (a, b, n)).collect();
    println!("続きやすい語の組 {}", pairs.len());
    let bytes = DictSource { japanese, english, classes, matrix, pairs }.build()?;
    let out = root().join("data/base.dict");
    std::fs::create_dir_all(out.parent().unwrap())?;
    mk_data::replace_dict(&out, &bytes)?;
    println!("{} ({:.1} MB)", out.display(), bytes.len() as f64 / 1e6);
    Ok(())
}
