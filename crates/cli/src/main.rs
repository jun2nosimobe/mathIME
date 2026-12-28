//! 開発用の道具。使い方は README.md。

mod add;
mod adjust;
mod build;
mod eval;
mod rules;
mod why;

use mk_core::{Context, Engine, Habits, Key, Session};
use std::error::Error;
use std::path::PathBuf;
use std::time::Instant;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const USAGE: &str = "\
mk build-dict 日本語の辞書.db つながりの表.dat id.def 英語の辞書.db   基本の辞書 (data/base.dict) を作る
mk try 打鍵 [打鍵 …]                                        変換して、語の切れ目と候補を出す
mk predict 打鍵 [打鍵 …] | -                                打鍵で始まる語の予測 (Tab) を、安い順に出す。- なら打鍵を標準入力から読む
mk spell つづり [つづり …]                                  つづりを直した形を、近い順に出す
mk spell つづりと正しい形.tsv                                直した形が 1 番目・3 番目までに出る割合と、文に挟んだときの割合を測る
mk foresee [-v]                                            評価の文を 1 字ずつ打ち、打っている間に見せる予測がどれだけ当たるかを、確度の線ごとに測る
mk why 打鍵 [出てほしい文]                                   なぜその変換になるか。出てほしい文との差を、語ごとのコストで出す
mk rules [規則の名前]                                       規則を 1 つずつ切って、評価の文がどれだけ変わるかを測る (名前を書けば、変わる文も出す)
mk type 打鍵                                               1 打鍵ごとの見え方 (空白は変換、タブは予測、最後に Enter)
mk eval [-v]                                               tests/cases.tsv と tests/regress.tsv で確かめる (-v で外れた文)
mk live [--sweep]                                          1 打鍵ごとの見え方が、どれだけ揺れるかを測る (--sweep で係数を変える)
mk make-cases 読み付きの文.tsv 出力.tsv                     読みから打鍵を作って、評価の文にする
mk missing 読みと表記.tsv                                   1 語ずつ変換し、違うものになる語を出す
mk english 英語の辞書.db                                    英語の辞書の語を日本語の文に挟み、英字のまま残らない語を出す
mk bench                                                   変換の速さを測る
mk add 読み 表記 [コスト]                                   自分の語を足す (コストを書かなければ自動で決める)
mk add-list 読みと表記.tsv                                  一覧の語をまとめて足す。要らないものと、ほかを崩すものは足さない
mk add 英単語                                              自分の英単語を足す
";

pub fn root() -> PathBuf {
    mk_data::root()
}

pub fn load() -> Result<Engine> {
    let (engine, trouble) = mk_data::load(&root(), mk_data::env_mode())?;
    trouble.inspect(|t| eprintln!("{t}"));
    Ok(engine)
}

pub fn habits() -> Result<Habits> {
    Ok(mk_data::habits(&root())?)
}

fn try_keys(engine: &Engine, keys: &str) {
    let words = engine.decode(keys.as_bytes(), Context::default(), &[], true);
    let joined: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    println!("{keys} → {}", joined.join("|"));
    for c in engine.clauses(&words) {
        let list = engine.clause_candidates(keys.as_bytes(), &words, &c, Context::default());
        let list: Vec<&str> = list.iter().take(9).map(|c| c.text.as_str()).collect();
        println!("    {}: {}", c.text, list.join(" "));
    }
}

fn type_keys(engine: &Engine, keys: &str) {
    let mut session = Session::default();
    let mut text = String::new();
    for key in keys.bytes().map(|c| match c {
        b' ' => Key::Space,
        b'\t' => Key::Predict,
        b'\x0b' => Key::ShiftSpace,
        c => Key::Char(c),
    }).chain([Key::Enter]) {
        let out = session.press(engine, key);
        text += &out.commit;
        let shown: Vec<String> = out.preedit.iter().map(|p| if p.focus { format!("[{}]", p.text) } else { p.text.clone() }).collect();
        let list = out.candidates.map_or(String::new(), |(l, at)| format!("    候補 {}: {}", at + 1, l.iter().take(9).cloned().collect::<Vec<_>>().join(" ")));
        let preview = session.preview(engine, 4);
        let ahead = if preview.ahead.is_empty() { String::new() } else { format!("    予測 {}", preview.ahead) };
        let preview = if preview.list.is_empty() { ahead } else { format!("    窓 {}{ahead}", preview.list.join(" ")) };
        println!("{text}|{}{list}{preview}", shown.concat());
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest = args.get(1..).unwrap_or(&[]);
    match args.first().map(String::as_str) {
        Some("build-dict") if rest.len() == 4 => build::run(rest),
        Some("try") if !rest.is_empty() => {
            let engine = load()?;
            rest.iter().for_each(|k| try_keys(&engine, k));
            Ok(())
        }
        Some("predict") if !rest.is_empty() => {
            let engine = load()?;
            // - なら、打鍵を 1 行に 1 つずつ標準入力から読む (評価用)
            let lines: Vec<String> = if rest == ["-"] { std::io::stdin().lines().collect::<std::io::Result<_>>()? } else { rest.to_vec() };
            for keys in &lines {
                let list: Vec<String> = engine.predict(keys.as_bytes(), 0, Default::default(), 18).into_iter().map(|g| g.candidate.text).collect();
                println!("{keys}\t{}", list.join(" "));
            }
            Ok(())
        }
        Some("spell") if rest.len() == 1 && rest[0].ends_with(".tsv") => eval::spell(&load()?, &rest[0]),
        Some("spell") if !rest.is_empty() => {
            let engine = load()?;
            rest.iter().for_each(|w| println!("{w}\t{}", engine.spellings(w, 9).join(" ")));
            Ok(())
        }
        Some("foresee") => eval::foresee(&load()?, rest.iter().any(|a| a == "-v")),
        Some("why") if (1..=2).contains(&rest.len()) => {
            why::run(&load()?, &rest[0], rest.get(1).map(String::as_str));
            Ok(())
        }
        Some("rules") if rest.len() <= 1 => rules::run(rest.first().map(String::as_str)),
        Some("type") if rest.len() == 1 => {
            type_keys(&load()?, &rest[0]);
            Ok(())
        }
        Some("eval") => eval::run(&load()?, rest.iter().any(|a| a == "-v")),
        Some("live") => eval::live(&mut load()?, rest.iter().any(|a| a == "--sweep")),
        Some("make-cases") if rest.len() == 2 => eval::make_cases(&rest[0], &rest[1], &habits()?),
        Some("missing") if rest.len() == 1 => eval::missing(&load()?, &rest[0]),
        Some("english") if rest.len() == 1 => eval::english(&load()?, &rest[0]),
        Some("bench") => bench(),
        Some("add-list") if rest.len() == 1 => add::list(&mut load()?, &rest[0]),
        Some("add") if (2..=3).contains(&rest.len()) => add::run(&mut load()?, rest),
        Some("add") if rest.len() == 1 && rest[0].is_ascii() => add::run(&mut load()?, &[rest[0].clone(), rest[0].clone()]),
        _ => {
            eprint!("{USAGE}");
            std::process::exit(2);
        }
    }
}

fn bench() -> Result<()> {
    let t = Instant::now();
    let engine = load()?;
    println!("辞書の読み込み {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
    let cases = eval::cases()?;
    // 1 文字打つたびに全体を変換し直したときの、1 打鍵ごとの時間
    let mut times: Vec<(f64, usize)> = Vec::new();
    for c in cases.iter().filter(|c| matches!(c.kind.as_str(), "tex" | "mixed" | "sentence")) {
        for end in 1..=c.keys.len() {
            let t = Instant::now();
            std::hint::black_box(engine.decode(&c.keys.as_bytes()[..end], Context::default(), &[], end == c.keys.len()));
            times.push((t.elapsed().as_secs_f64() * 1000.0, end));
        }
    }
    for (name, range) in [("40 打鍵まで", 0..41), ("41〜80", 41..81), ("81〜160", 81..161), ("全部", 0..usize::MAX)] {
        let mut v: Vec<f64> = times.iter().filter(|t| range.contains(&t.1)).map(|t| t.0).collect();
        if v.is_empty() {
            continue;
        }
        v.sort_by(f64::total_cmp);
        let at = |q: f64| v[((v.len() - 1) as f64 * q) as usize];
        println!("{name}: {} 回  中央値 {:.2} ms  99% {:.2} ms  最長 {:.2} ms", v.len(), at(0.5), at(0.99), at(1.0));
    }
    Ok(())
}
