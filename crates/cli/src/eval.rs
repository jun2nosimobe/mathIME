//! 評価の文を変換して、出てほしい文になるかを数える。

use crate::Result;
pub use mk_data::check::{cases, regress};
use mk_data::check::{convert, join, normal, parallel, Case, Same};
use mk_core::{Context, Engine, Habits, Word};
use std::collections::BTreeMap;

/// 英字と数字の並び。日本語と英語の分かれ方が合っているかを見る。
fn latin(text: &str) -> Vec<String> {
    let t: String = normal(text).chars().map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' }).collect();
    t.split_whitespace().map(str::to_string).collect()
}

pub fn run(engine: &Engine, verbose: bool) -> Result<()> {
    let cases = cases()?;
    let same = Same::load()?;
    let results = parallel(&cases, |c| {
        let words = convert(engine, &c.keys);
        let text = join(&words);
        // どの文節も、出てほしい語が候補 9 個までにあるか
        let want = normal(&c.want);
        let mut reach = vec![0usize];
        for clause in engine.clauses(&words) {
            let list = engine.clause_candidates(c.keys.as_bytes(), &words, &clause, Context::default());
            let list: Vec<String> = list.iter().take(9).map(|x| normal(&x.text)).collect();
            let mut next: Vec<usize> = Vec::new();
            for &at in &reach {
                next.extend(list.iter().filter(|x| want[at..].starts_with(x.as_str())).map(|x| at + x.len()));
            }
            next.sort();
            next.dedup();
            reach = next;
        }
        (text, words, reach.contains(&want.len()))
    });
    let mut table: BTreeMap<usize, (String, [usize; 7])> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for (c, (text, words, found)) in cases.iter().zip(&results) {
        let at = order.iter().position(|k| *k == c.kind).unwrap_or_else(|| {
            order.push(c.kind.clone());
            order.len() - 1
        });
        let t = &mut table.entry(at).or_insert((c.kind.clone(), [0; 7])).1;
        let ok = normal(text) == normal(&c.want);
        t[0] += 1;
        t[1] += ok as usize;
        t[2] += (latin(text) == latin(&c.want)) as usize;
        t[3] += (ok || *found) as usize;
        t[4] += c.base.is_some() as usize;
        t[5] += (c.base == Some(true)) as usize;
        let alike = ok || same.normal(text) == same.normal(&c.want);
        t[6] += alike as usize;
        if verbose && !ok {
            let cut: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
            println!("{}\t{}\t{}\t{}", c.kind, c.want, cut.join("|"), if alike { "好みの違い" } else if *found { "候補にある" } else { "" });
        }
    }
    println!("種類         件数    変換  好み除く  区切り  候補9   (前の IME)");
    for (kind, t) in table.values() {
        let p = |x: usize, n: usize| if n == 0 { "    -".into() } else { format!("{:5.1}%", 100.0 * x as f64 / n as f64) };
        println!("{kind:10} {:5}  {}   {}  {}  {}   {}", t[0], p(t[1], t[0]), p(t[6], t[0]), p(t[2], t[0]), p(t[3], t[0]), p(t[5], t[4]));
    }
    let regress = regress()?;
    let got = parallel(&regress, |(keys, _)| join(&convert(engine, keys)));
    let bad: Vec<_> = regress.iter().zip(&got).filter(|((_, want), got)| want != *got).collect();
    println!("直した例     {}/{}", regress.len() - bad.len(), regress.len());
    for ((keys, want), got) in &bad {
        println!("    {keys}: 出てほしい {want} / 結果 {got}");
    }
    Ok(())
}

/// 1 文字ずつ打ったとき、最後の文節より前の見え方が変わった打鍵を数える。
pub fn live(engine: &mut Engine, sweep: bool) -> Result<()> {
    if !sweep {
        return live_one(engine);
    }
    for (keep, loose) in [(0, 1), (200, 1), (300, 1), (400, 1), (600, 1), (1000, 1)] {
        (engine.weights.keep, engine.weights.loose) = (keep, loose);
        println!("優遇 {keep} / 後ろの {loose} 文節は自由");
        live_one(engine)?;
    }
    Ok(())
}

fn live_one(engine: &Engine) -> Result<()> {
    let cases = cases()?;
    let cases: Vec<&Case> = cases.iter().filter(|c| matches!(c.kind.as_str(), "tex" | "mixed" | "sentence" | "gold")).collect();
    let results = parallel(&cases, |c| {
        let keys = c.keys.as_bytes();
        let mut last: Vec<Word> = Vec::new();
        let mut steps = Vec::new();
        for end in 1..=keys.len() {
            last = engine.live(&keys[..end], Context::default(), &[], &last, end == keys.len());
            steps.push(last.clone());
        }
        // 打鍵の位置 end までの見え方。その位置で語が切れていなければ None
        let upto = |words: &[Word], end: usize| -> Option<String> {
            let n = words.iter().position(|w| w.end == end)?;
            Some(join(&words[..=n]))
        };
        let (mut strokes, mut changed, mut broken) = (0, 0, 0);
        let mut shown: Option<(usize, String)> = None;
        for words in &steps {
            strokes += 1;
            if let Some((at, text)) = &shown {
                if upto(words, *at).as_deref() != Some(text) {
                    changed += 1;
                    broken += (upto(&last, *at).as_ref() == Some(text)) as usize;
                }
            }
            let clauses = engine.clauses(words);
            shown = clauses.len().checked_sub(2).map(|i| clauses[i].end).and_then(|at| Some((at, upto(words, at)?)));
        }
        let ok = normal(&join(&last)) == normal(&c.want);
        (c.kind.clone(), strokes, changed, broken, ok as usize)
    });
    println!("最後の文節より前の見え方が変わった打鍵 (うち、最後の結果と同じだったものが崩れた)");
    for kind in ["tex", "mixed", "gold", "sentence"] {
        let sum = results.iter().filter(|r| r.0 == kind).fold((0, 0, 0, 0, 0), |a, r| (a.0 + 1, a.1 + r.1, a.2 + r.2, a.3 + r.3, a.4 + r.4));
        if sum.0 == 0 {
            continue;
        }
        println!("{kind:10} {:4} 文 {:6} 打鍵  変わった {:5} ({:.1}%)  崩れた {:5} ({:.1}%, 1 文あたり {:.1} 回)  最後に正しい {:.1}%", sum.0, sum.1, sum.2,
            100.0 * sum.2 as f64 / sum.1 as f64, sum.3, 100.0 * sum.3 as f64 / sum.1 as f64, sum.3 as f64 / sum.0 as f64, 100.0 * sum.4 as f64 / sum.0 as f64);
    }
    Ok(())
}

/// 「種類・文・読み」の TSV から、打鍵を付けた評価の文を作る。読みの中の英字と数式は、打ったとおりに残す。
pub fn make_cases(input: &str, output: &str, habits: &Habits) -> Result<()> {
    let (mut out, mut skipped) = (String::from("# 種類\t出てほしい文\t打鍵\n"), 0);
    for line in std::fs::read_to_string(input)?.lines().filter(|l| !l.starts_with('#')) {
        let p: Vec<&str> = line.split('\t').collect();
        let &[kind, want, reading, ..] = p.as_slice() else { continue };
        match keys_of(reading, habits) {
            Some(keys) => out += &format!("{kind}\t{want}\t{keys}\n"),
            None => skipped += 1,
        }
    }
    std::fs::write(output, out)?;
    println!("{output} (打鍵にできなかった文 {skipped})");
    Ok(())
}

fn keys_of(reading: &str, habits: &Habits) -> Option<String> {
    let (mut keys, mut kana) = (String::new(), String::new());
    for c in reading.chars().chain(['\0']) {
        let direct = match c {
            '、' | '，' => ",",
            '。' | '．' => ".",
            '・' => "/",
            '「' => "[",
            '」' => "]",
            '\0' => "",
            c if c.is_ascii() => &c.to_string(),
            c => {
                kana.push(c);
                continue;
            }
        };
        keys += &mk_core::romaji::keys_for(&std::mem::take(&mut kana), habits)?;
        keys += direct;
    }
    Some(keys)
}

/// 「読み<TAB>表記<TAB>…」の語を 1 つずつ変換し、違うものになる行を、出たものを付けて書く。抜けている用語を探すのに使う。
pub fn missing(engine: &Engine, input: &str) -> Result<()> {
    let text = std::fs::read_to_string(input)?;
    let lines: Vec<&str> = text.lines().filter(|l| !l.starts_with('#')).collect();
    let got = parallel(&lines, |line| {
        let mut p = line.split('\t');
        let (reading, want) = (p.next()?, p.next()?);
        let words = convert(engine, &mk_core::romaji::keys_for(reading, &engine.habits)?);
        let cut: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        (cut.concat() != want).then(|| cut.join("|"))
    });
    for (line, got) in lines.iter().zip(got) {
        if let Some(got) = got {
            println!("{line}\t{got}");
        }
    }
    Ok(())
}

/// 英語の辞書の語を、1 語ずつ日本語の文に挟んで変換し、英字のまま残らない語を出す (よく使う語から)。
/// 出たものは、settings/english.tsv にコスト付きで書くか、負けた日本語の語を settings/demote.tsv で下げる。
pub fn english(engine: &Engine, db: &str) -> Result<()> {
    let db = rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut q = db.prepare("SELECT word, weight FROM english_math_dictionary WHERE type = 0 ORDER BY weight, word")?;
    let words: Vec<(String, i64)> = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<std::result::Result<_, _>>()?;
    let words: Vec<(String, i64)> = words.into_iter().filter(|(w, _)| w.len() >= 2 && w.bytes().all(|b| b.is_ascii_alphabetic())).collect();
    let got = parallel(&words, |(word, _)| {
        let places = [word.clone(), format!("{word}nokenn"), format!("kennno{word}"), format!("{word}toha")];
        places.iter().find_map(|keys| {
            let words = convert(engine, keys);
            (!words.iter().any(|w| &w.text == word)).then(|| format!("{keys}\t{}", words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join("|")))
        })
    });
    let mut n = 0;
    for ((word, weight), got) in words.iter().zip(got) {
        if let Some(got) = got {
            n += 1;
            println!("{word}\t{weight}\t{got}");
        }
    }
    eprintln!("{} 語のうち {n} 語", words.len());
    Ok(())
}
