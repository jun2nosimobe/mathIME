//! 評価の文を変換して、出てほしい文になるかを数える。

use crate::Result;
pub use mk_data::check::{cases, regress};
use mk_data::check::{convert, join, normal, parallel, Case, Same};
use mk_core::{Context, Engine, Habits, Key, Session, Word};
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
    // 直した例 (tests/regress.tsv) は、数学のモードの約束
    if engine.mode() != mk_core::Mode::Math {
        return Ok(());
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
/// 出たものは、settings/math/english.tsv にコスト付きで書くか、負けた日本語の語を settings/demote.tsv で下げる。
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

/// つづりを間違えた語 (組・打つ形・正しい形) を直した形が、候補に出る割合。単独で打ったときと、文に挟んで変換したときの両方。
/// A は重みを決めるのに見た組、B は見ずに確かめるための組。
pub fn spell(engine: &Engine, path: &str) -> Result<()> {
    let text = std::fs::read_to_string(path)?;
    let rows: Vec<Vec<&str>> = text.lines().filter(|l| !l.starts_with('#')).map(|l| l.split('\t').collect()).collect();
    if let Some(bad) = rows.iter().find(|r| r.len() != 3) {
        return Err(format!("{path}: {}", bad.join("\t")).into());
    }
    // 挟む文と、語の始まり
    let places = [("", ""), ("", "noteiri"), ("sokode", "wotukau"), ("kono", "hahituyoudearu")];
    let start = std::time::Instant::now();
    let lists: Vec<Vec<String>> = rows.iter().map(|r| engine.spellings(r[1], 9)).collect();
    let spent = start.elapsed().as_secs_f64() * 1e3 / rows.len() as f64;
    let within = parallel(&rows, |r| {
        places.map(|(before, after)| {
            let keys = format!("{before}{}{after}", r[1]);
            let words = convert(engine, &keys);
            let (from, to) = (before.len(), before.len() + r[1].len());
            let clause = engine.clauses(&words).into_iter().find(|c| c.start == from && c.end == to);
            clause.and_then(|c| engine.clause_candidates(keys.as_bytes(), &words, &c, Default::default()).iter().position(|x| x.text == r[2]))
        })
    });
    for set in ["A", "B"] {
        let at: Vec<usize> = (0..rows.len()).filter(|&i| rows[i][0] == set).collect();
        let share = |hit: &dyn Fn(usize) -> bool| at.iter().filter(|&&i| hit(i)).count() as f64 * 100.0 / at.len().max(1) as f64;
        println!("{set} ({} 語)  1 番目 {:.1}%  3 番目まで {:.1}%", at.len(), share(&|i| lists[i].first().is_some_and(|x| x == rows[i][2])), share(&|i| lists[i].iter().take(3).any(|x| x == rows[i][2])));
        for (n, (before, after)) in places.iter().enumerate() {
            println!("   {before}〜{after}: 候補の 3 番目まで {:.1}%", share(&|i| within[i][n].is_some_and(|x| x < 4)));
        }
    }
    println!("1 語 {spent:.2} ms");
    for (r, (list, within)) in rows.iter().zip(lists.iter().zip(&within)) {
        if list.first().is_none_or(|x| x != r[2]) || within.iter().any(|x| x.is_none_or(|x| x >= 4)) {
            println!("{}\t{}\t{:?}\t{}", r[1], r[2], within.map(|x| x.map_or(-1, |x| x as i32 + 1)), list.join(" "));
        }
    }
    Ok(())
}

/// 評価の文を 1 字ずつ打ち、打っている間に見せる予測 (Session::foresee) が、打ち終えた文の続きと合うかを、確度の線ごとに数える。
/// 変換が正しい文だけを使う。省ける打鍵は、当たりが出たらすぐ Tab を押し、その語の続きを打たないとしたとき。
pub fn foresee(engine: &Engine, verbose: bool) -> Result<()> {
    const LINES: [f64; 7] = [0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9];
    /// 文が多いときは、とびとびに、この数くらいを使う。
    const ENOUGH: usize = 500;
    #[derive(Default, Clone)]
    struct Tally {
        shown: usize,
        hit: usize,
        saved: usize,
        /// この打鍵までは、もう Tab で入れた。
        skip: usize,
        wrong: Vec<(String, String)>,
    }
    let cases = cases()?;
    let same = Same::load()?;
    let cases: Vec<_> = cases.iter().filter(|c| !c.kind.starts_with("term")).collect();
    let cases: Vec<_> = cases.iter().step_by((cases.len() / ENOUGH).max(1)).collect();
    let got = parallel(&cases, |c| {
        let done = convert(engine, &c.keys);
        if same.normal(&join(&done)) != same.normal(&c.want) {
            return None;
        }
        let mut tallies = vec![Tally::default(); LINES.len()];
        let mut session = Session::default();
        for (i, b) in c.keys.bytes().enumerate() {
            let out = session.press(engine, if b == b' ' { Key::Space } else { Key::Char(b) });
            // 空白で確定したら、位置が合わなくなる
            if !out.commit.is_empty() {
                break;
            }
            let prospects: Vec<_> = session.prospects(engine).collect();
            for (t, least) in tallies.iter_mut().zip(LINES) {
                let Some((start, f)) = prospects.iter().find_map(|(start, list)| Some((*start, mk_core::foresee::choose(list, least)?))) else { break };
                t.shown += 1;
                let text = &f.guess.candidate.text;
                let from = done.iter().position(|w| w.start == start).unwrap_or(done.len());
                if join(&done[from..]).starts_with(text.as_str()) {
                    t.hit += 1;
                    let mut length = 0;
                    let end = done[from..].iter().find(|w| {
                        length += w.text.len();
                        length >= text.len()
                    });
                    if let Some(end) = end.filter(|w| i >= t.skip && w.end > i + 2) {
                        (t.saved, t.skip) = (t.saved + end.end - i - 2, end.end);
                    }
                } else if !t.wrong.iter().any(|w| w.1 == *text) {
                    t.wrong.push((c.keys[..=i].to_string(), text.clone()));
                }
            }
        }
        Some((c.keys.len(), tallies))
    });
    let got: Vec<_> = got.into_iter().flatten().collect();
    let keys: usize = got.iter().map(|g| g.0).sum();
    println!("確度の線   見える打鍵   当たり   1 文あたりの外れ (種類)   省ける打鍵");
    for (n, least) in LINES.iter().enumerate() {
        let sum = |f: fn(&Tally) -> usize| got.iter().map(|g| f(&g.1[n])).sum::<usize>();
        let share = |a: usize, b: usize| 100.0 * a as f64 / b.max(1) as f64;
        let (shown, wrong) = (sum(|t| t.shown), sum(|t| t.wrong.len()));
        println!("{least:.1}        {:5.1}%       {:5.1}%     {:.2}                       {:.1}%", share(shown, keys), share(sum(|t| t.hit), shown), wrong as f64 / got.len() as f64, share(sum(|t| t.saved), keys));
        if verbose && *least == 0.6 {
            for (keys, text) in got.iter().flat_map(|g| &g.1[n].wrong).step_by((wrong / 50).max(1)) {
                let tail: String = keys.chars().rev().take(18).collect::<Vec<_>>().into_iter().rev().collect();
                println!("    {tail} … {text}");
            }
        }
    }
    Ok(())
}
