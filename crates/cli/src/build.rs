//! 基本の辞書を作る。元は learn_math_japanese の v2 (日本語とつながりの表)、Mozc の id.def、ime_eng (英語)。
//! 数学のモードの辞書は learn_math_japanese の v2 から、日常のモードの辞書は Mozc の元の辞書 (data/src/mozc_oss) から作る。
//! v2 は Mozc の固有名詞 (人名・地名など約 37 万語) を除き、数学の語のコストを変えたものなので、日常には元の方を使う。
//! つながりの表は同じ。重ねる層の違いは japanese・english・pairs の説明。

use crate::adjust::{self, Words};
use crate::{root, Result};
use mk_core::dict::{DictSource, SourceEntry};
use mk_core::pos::class::{ATTACH, CONTENT, PREFIX, SYMBOL};
use mk_core::pos::{HEAD, NOUN};
use mk_core::Mode;
use rusqlite::{Connection, OpenFlags};

/// 英語の辞書の重み (−100·log10 p) を、日本語の辞書のコスト (−500·ln p) に直す倍率。
const ENGLISH_SCALE: f64 = 11.5;
/// settings/math/english.tsv の語のコスト。pullback や fibration と同じくらい。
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

/// 日本語の語 (読み・表記・品詞) ごとのコストに、層を重ねる。
///
/// | 層 | ファイル | 数学 | 日常 |
/// | --- | --- | --- | --- |
/// | 数学の文章に出ない語を下げる | data/src/counts.tsv | ○ | |
/// | かなの読みから出る数字を上げる | (adjust.rs) | ○ | |
/// | 表記の好み | settings/notation.tsv | ○ | ○ |
/// | 熟語の一部をひらがなにした語を消す | (adjust.rs) | ○ | ○ |
/// | 数学者の名前 | settings/names.tsv | ○ | |
/// | 数学の語 | settings/math/terms.tsv | ○ | |
/// | 足す名詞 | settings/nouns.tsv | ○ | ○ |
/// | 手で下げる語 | settings/demote.tsv | ○ | ○ |
/// | 数学で使わないので下げる語 | settings/math/demote.tsv | ○ | |
/// | 記号の候補 | settings/symbols.tsv | ○ | ○ |
fn japanese(mut best: Words, features: &[Vec<String>], db: &str, mode: Mode) -> Result<Vec<SourceEntry>> {
    // 語の回数は辞書の元と同じ所に、表記の好みは設定に置く。無ければ、そのまま使う
    if mode == Mode::Math {
        let counts = std::path::Path::new(db).with_file_name("counts.tsv");
        let counts = std::env::var_os("MK_COUNTS").map_or(counts, Into::into);
        if let Ok(counts) = std::fs::read_to_string(counts) {
            println!("  数学の文章に出ないので下げた語 {}", adjust::demote(&mut best, features, &counts));
        }
    }
    if mode == Mode::Math {
        println!("  上げた数字の語 {}", adjust::digits(&mut best));
    }
    let rules = std::env::var_os("MK_NOTATION").map_or_else(|| root().join("settings/notation.tsv"), Into::into);
    if let Ok(rules) = std::fs::read_to_string(rules) {
        println!("  表記の好みに合わせた語 {}", adjust::prefer(&mut best, features, &rules)?);
    }
    println!("  消した語尾の切れ端 {}", adjust::drop_endings(&mut best, features));
    let dropped = adjust::drop_partly_kana(&mut best, features);
    println!("  消した交ぜ書き {}", dropped.len());
    if let Some(path) = std::env::var_os("MK_DROPPED") {
        std::fs::write(path, dropped.iter().map(|(t, f)| format!("{t}\t{f}\n")).collect::<String>())?;
    }
    if mode == Mode::Math {
        // 数学者の名前。入れないと、名前の半分で切れる (エルハートの定理 が 得るハートの定理)。英語のつづりは、下の english で入れる
        let names = std::fs::read_to_string(mk_data::names_path(&root())).unwrap_or_default();
        for name in mk_core::Names::parse(&names).0.japanese {
            let cost = name.rarity as i64;
            let slot = best.entry((mk_core::kana::hiragana(&name.key), name.text, NOUN, NOUN)).or_insert(cost);
            *slot = cost.min(*slot);
        }
    }
    let files: &[&str] = if mode == Mode::Math { &["nouns.tsv", "math/terms.tsv"] } else { &["nouns.tsv"] };
    for file in files {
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
    let files: &[&str] = if mode == Mode::Math { &["demote.tsv", "math/demote.tsv"] } else { &["demote.tsv"] };
    for file in files {
        if let Ok(rules) = std::fs::read_to_string(root().join("settings").join(file)) {
            println!("  手で下げた語 {} ({file})", adjust::lower(&mut best, &rules).map_err(|e| format!("{file}: {e}"))?);
        }
    }
    if let Ok(rules) = std::fs::read_to_string(root().join("settings/symbols.tsv")) {
        println!("  足した記号 {}", adjust::symbols(&mut best, features, NOUN, &rules)?);
    }
    let mut japanese: Vec<SourceEntry> = best
        .into_iter()
        .map(|((reading, text, lid, rid), cost)| SourceEntry { reading, text, cost: cost as i16, lid, rid })
        .collect();
    japanese.sort_by(|a, b| (&a.reading, a.cost, &a.text, a.lid, a.rid).cmp(&(&b.reading, b.cost, &b.text, b.lid, b.rid)));
    Ok(japanese)
}

/// 英語の辞書。数学のモードでは、settings/math/english.tsv の数学の英単語を足す。
fn english(db: &str, mode: Mode) -> Result<Vec<SourceEntry>> {
    let db = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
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
    if mode != Mode::Math {
        return Ok(english);
    }
    let words = std::fs::read_to_string(root().join("settings/math/english.tsv")).unwrap_or_default();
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
        cheapest.insert(reading.clone(), cost);
        english.push(SourceEntry { reading, text: word.into(), cost, lid: NOUN, rid: NOUN });
    }
    // 辞書に無い名前 (予測で先に出すもの)。かなに読めるもの (tate) は、日本語の邪魔になるので入れない
    let names = std::fs::read_to_string(mk_data::names_path(&root())).unwrap_or_default();
    for name in mk_core::Names::parse(&names).0.english {
        let reading = name.text.to_ascii_lowercase();
        if !cheapest.contains_key(&reading) && mk_core::romaji::reading(&reading).is_none() {
            english.push(SourceEntry { reading, text: name.text, cost: name.rarity as i16, lid: NOUN, rid: NOUN });
        }
    }
    Ok(english)
}

/// 続きやすい語の組。手で書いた組 (settings/pairs.tsv、雨 → 降る のような、ふだんの文の組) はどちらのモードでも、
/// 数学の文章から数えた組 (data/src/pairs.tsv) は数学のモードだけ。同じ組は大きい方。
fn pairs(db: &str, mode: Mode) -> Vec<(String, String, u16)> {
    let hand = std::fs::read_to_string(root().join("settings/pairs.tsv")).unwrap_or_default();
    let counted = if mode == Mode::Math {
        let path = std::env::var_os("MK_PAIRS").map_or_else(|| std::path::Path::new(db).with_file_name("pairs.tsv"), Into::into);
        std::fs::read_to_string(path).unwrap_or_default()
    } else {
        String::new()
    };
    let mut merged: std::collections::BTreeMap<(String, String), u16> = Default::default();
    for l in counted.lines().chain(hand.lines().filter(|l| !l.starts_with('#'))) {
        let mut p = l.split('\t').map(str::trim);
        if let (Some(a), Some(b), Some(Ok(n))) = (p.next(), p.next(), p.next().map(str::parse::<u16>)) {
            let slot = merged.entry((a.into(), b.into())).or_insert(n);
            *slot = n.max(*slot);
        }
    }
    merged.into_iter().map(|((a, b), n)| (a, b, n)).collect()
}

/// 予測変換の句の数え方。回数 n の句のコストを PHRASE_BASE − PHRASE_SLOPE·ln n にする。
/// 数学の辞書の名詞のコストと回数の関係に合わせた (7 回でコスト 5300、2000 回で 3750 くらい)。
const PHRASE_BASE: f64 = 5850.0;
const PHRASE_SLOPE: f64 = 275.0;

/// Mozc に無い数学の辞書の名詞 (v2 が数学の文章から足した語) を句にするときに、文章で数えた句より後ろに出す分。
const LEARNED: i64 = 1000;
/// Wikipedia の句に足すコスト。もとの句の後に並べる (足さないと、もとの句を押し出して 3 番までが下がる)。
const WIKI: i16 = 1000;
/// Wikipedia の句を変換の語にするときに足すコスト。小さいと、もとの語の並び (余弦級数・多重線形) に勝ちすぎる。
const WIKI_WORD: i16 = 2000;

/// 予測変換の句。数学のモードだけ。予測は句からだけ出す (辞書の語には 回転寿司・補助金 のような日常の語が多い) ので、
/// 数学の語をここに集める: 文章で数えた名詞と名詞の並び (tools/phrases.py)・数学の語 (settings/math/terms.tsv)・
/// Mozc に無い数学の辞書の名詞 (learned)。同じ読みと表記なら安い方。
fn phrases(db: &str, mode: Mode, learned: &[(String, String, i64)]) -> Result<Vec<SourceEntry>> {
    if mode != Mode::Math {
        return Ok(Vec::new());
    }
    let path = std::env::var_os("MK_PHRASES").map_or_else(|| std::path::Path::new(db).with_file_name("phrases.tsv"), Into::into);
    let counted = std::fs::read_to_string(path).unwrap_or_default();
    let mut best: std::collections::BTreeMap<(String, String), i16> = Default::default();
    for line in counted.lines() {
        let [reading, text, n] = line.split('\t').collect::<Vec<_>>()[..] else { return Err(format!("phrases.tsv: {line}").into()) };
        best.insert((reading.into(), text.into()), phrase_cost(n)?);
    }
    for (reading, text, cost) in learned {
        let slot = best.entry((reading.clone(), text.clone())).or_insert(i16::MAX);
        *slot = ((cost + LEARNED).min(i16::MAX as i64) as i16).min(*slot);
    }
    // 頭に付く字 (余・零) は語でないので入れない
    let terms = std::fs::read_to_string(root().join("settings/math/terms.tsv")).unwrap_or_default();
    for line in terms.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        if let [reading, text, cost] = line.split('\t').map(str::trim).collect::<Vec<_>>()[..] {
            let slot = best.entry((reading.into(), text.into())).or_insert(i16::MAX);
            *slot = cost.parse::<i16>()?.min(*slot);
        }
    }
    Ok(best.into_iter().map(|((reading, text), cost)| SourceEntry { reading, text, cost, lid: NOUN, rid: NOUN }).collect())
}

/// 句の回数をコストにする。
fn phrase_cost(n: &str) -> Result<i16> {
    Ok((PHRASE_BASE - PHRASE_SLOPE * n.parse::<f64>()?.ln()).max(0.0) as i16)
}

/// Wikipedia から数えた句 (data/src/wiki_phrases.tsv、tools/phrases.py) と語の組 (wiki_pairs.tsv、tools/word_counts.py) を、
/// 数学の辞書に足す別の辞書 data/wiki.dict にする。元が無ければ None。本文が CC BY-SA 4.0 なので、数学の辞書には混ぜない。
/// 句は予測に使うほか、変換の語にもする。数学の辞書 (japanese) にある表記は、そこより安くなるときだけ
/// (入れないと、計算機科学 が新しく入る 計算幾何学 に負ける)。
fn wiki(db: &str, japanese: &[SourceEntry]) -> Result<Option<DictSource>> {
    let read = |name| std::fs::read_to_string(std::path::Path::new(db).with_file_name(name));
    let Ok(text) = read("wiki_phrases.tsv") else { return Ok(None) };
    // 本体での、表記ごとのいちばん安いコスト
    let mut known: std::collections::HashMap<&str, i16> = Default::default();
    for e in japanese {
        let slot = known.entry(&e.text).or_insert(e.cost);
        *slot = e.cost.min(*slot);
    }
    let (mut words, mut phrases) = (Vec::new(), Vec::new());
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let [reading, text, n] = line.split('\t').collect::<Vec<_>>()[..] else { return Err(format!("wiki_phrases.tsv: {line}").into()) };
        let entry = |add: i16, id: u16| -> Result<SourceEntry> { Ok(SourceEntry { reading: reading.into(), text: text.into(), cost: phrase_cost(n)? + add, lid: id, rid: id }) };
        phrases.push(entry(WIKI, 0)?);
        let word = entry(WIKI_WORD, NOUN)?;
        if known.get(text).is_none_or(|&cost| word.cost < cost) {
            words.push(word);
        }
    }
    let mut pairs = Vec::new();
    for line in read("wiki_pairs.tsv").unwrap_or_default().lines().filter(|l| !l.starts_with('#')) {
        let [prev, next, bonus] = line.split('\t').collect::<Vec<_>>()[..] else { return Err(format!("wiki_pairs.tsv: {line}").into()) };
        pairs.push((prev.into(), next.into(), bonus.parse()?));
    }
    println!("  Wikipedia の語 {} / 組 {} / 予測の句 {}", words.len(), pairs.len(), phrases.len());
    Ok(Some(DictSource { japanese: words, english: vec![], classes: vec![], matrix: vec![], pairs, phrases }))
}

fn kanji_or_katakana(c: char) -> bool {
    matches!(c, 'ァ'..='ヶ' | 'ー' | '一'..='龥' | '々')
}

/// Mozc の元の辞書 (読み・左の品詞・右の品詞・コスト・表記)。フォルダが無ければ None。
/// 読みがかなでない行 (10がつのこと) と、英字の入った語でコスト 3000 以上のもの (えむていど → M程度。英字は英字で打つ) は外す。
fn mozc(folder: &std::path::Path, ids: usize) -> Result<Option<Words>> {
    let mut files: Vec<_> = match std::fs::read_dir(folder) {
        Ok(list) => list.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("dictionary"))).collect(),
        Err(_) => return Ok(None),
    };
    files.sort();
    if files.is_empty() {
        return Ok(None);
    }
    let mut words = Words::new();
    let mut skipped = 0;
    for file in files {
        for line in std::fs::read_to_string(&file)?.lines() {
            let p: Vec<&str> = line.split('\t').collect();
            let [reading, lid, rid, cost, text, ..] = p[..] else { continue };
            let (lid, rid, cost): (u16, u16, i64) = (lid.parse()?, rid.parse()?, cost.parse()?);
            let latin = text.bytes().any(|c| c.is_ascii_alphabetic()) && cost >= 3000;
            if mk_core::kana::encode(reading).is_none() || latin || lid as usize >= ids || rid as usize >= ids {
                skipped += 1;
                continue;
            }
            let slot = words.entry((reading.into(), text.into(), lid, rid)).or_insert(cost);
            *slot = cost.min(*slot);
        }
    }
    println!("Mozc の元の辞書 {} 語 (外した行 {skipped})", words.len());
    Ok(Some(words))
}

/// 数学の辞書 (data/base.dict) と日常の辞書 (data/daily.dict) を作る。元の語とつながりの表は同じで、重ねる層が違う。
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

    // v1 の独自の品詞の語 (えっくす → x のような記号の読み) は、ここで外れる
    let db = Connection::open_with_flags(&args[0], OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut math = Words::new();
    let mut q = db.prepare("SELECT yomi, word, weight, lid, rid FROM dictionary WHERE lid < ?1 AND rid < ?1")?;
    let mut rows = q.query([ids as i64])?;
    while let Some(r) = rows.next()? {
        let cost: i64 = r.get(2)?;
        let slot = math.entry((r.get(0)?, r.get(1)?, r.get(3)?, r.get(4)?)).or_insert(cost);
        *slot = cost.min(*slot);
    }
    let folder = std::env::var_os("MK_MOZC").map_or_else(|| std::path::Path::new(&args[0]).with_file_name("mozc_oss"), Into::into);
    let daily = match mozc(&folder, ids)? {
        Some(words) => words,
        None => {
            println!("{} が無いので、日常の辞書も数学の辞書の元から作ります", folder.display());
            math.clone()
        }
    };

    // Mozc に無い数学の辞書の名詞 (2 字以上の漢字・カタカナ)。Mozc の元が無ければ、日常の辞書も同じ元なので空になる
    let mozc: std::collections::HashSet<&str> = daily.keys().map(|k| k.1.as_str()).collect();
    let mut learned: Vec<(String, String, i64)> = Vec::new();
    for ((reading, text, lid, _), &cost) in &math {
        let noun = features.get(*lid as usize).is_some_and(|f| f.first().map(String::as_str) == Some("名詞"));
        if noun && classes[*lid as usize] == CONTENT && text.chars().count() >= 2 && !mozc.contains(text.as_str()) && text.chars().all(kanji_or_katakana) {
            learned.push((reading.clone(), text.clone(), cost));
        }
    }
    drop(mozc);
    let mut learned = Some(learned);
    for (mode, source) in [(Mode::Math, math), (Mode::Daily, daily)] {
        println!("{}の辞書", mode.name());
        let japanese = japanese(source, &features, &args[0], mode)?;
        let english = english(&args[3], mode)?;
        let pairs = pairs(&args[0], mode);
        let phrases = phrases(&args[0], mode, &learned.take().unwrap_or_default())?;
        println!("  日本語 {} 語 / 英語 {} 語 / 品詞 {ids} / 続きやすい語の組 {} / 予測の句 {}", japanese.len(), english.len(), pairs.len(), phrases.len());
        let extra = if mode == Mode::Math { wiki(&args[0], &japanese)? } else { None };
        let source = DictSource { japanese, english, classes: classes.clone(), matrix: matrix.clone(), pairs, phrases };
        let (bytes, extra) = match extra {
            Some(extra) => source.build_with(&extra).map(|x| (x.0, Some(x.1)))?,
            None => (source.build()?, None),
        };
        let out = mk_data::dict_path(&root(), mode);
        std::fs::create_dir_all(out.parent().unwrap())?;
        mk_data::replace(&out, &bytes)?;
        if let Some(extra) = extra {
            mk_data::replace(&mk_data::wiki_path(&root()), &extra)?;
        }
        println!("  {} ({:.1} MB)", out.display(), bytes.len() as f64 / 1e6);
    }
    Ok(())
}
