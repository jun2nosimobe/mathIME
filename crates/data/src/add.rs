//! 自分の語を足す。コストは、必要なだけ強く、ほかを崩さないだけ弱く、自動で決める。

use crate::check::{cases, convert, join, normal, parallel, regress};
use crate::{root, words, words_path, Result};
use mk_core::romaji::keys_for;
use mk_core::Engine;

const WEAKEST: i32 = 10000;
const STRONGEST: i32 = 1000;
const STEP: i32 = 250;
/// ちょうど勝てるコストより、これだけ強くしておく (ほかを崩さなければ)。
const MARGIN: i32 = 500;

/// 読みの後ろに付けて、語の終わりの「か」「に」などが助詞に読めなくなっていないかを見る。
const TAILS: &[&str] = &["どうか", "もしれない", "ない", "する", "した", "は", "が", "を", "に", "の", "と", "で", "も", "な", "から", "まで", "より"];

pub enum Added {
    /// 足さなくても出る。
    Needless,
    Done { cost: i32, before: String, guarded: usize, changes: Vec<String> },
    /// 足すと、ほかが変わる。足していない。このコストを指定すれば足せる。
    Breaks { cost: i32, changes: Vec<String> },
}

/// 足して、words.tsv に書く。cost を指定すれば、確かめずに足す。
pub fn add(engine: &mut Engine, reading: &str, text: &str, cost: Option<i32>) -> Result<Added> {
    if [reading, text].iter().any(|t| t.trim().is_empty() || t.contains(['\t', '\n', '\r'])) {
        return Err("読みと表記を書いてください".into());
    }
    let habits = engine.habits.clone();
    // 英単語は打ったとおりに使うので、日本語の部分だけをローマ字に直す
    let to_keys = |head: &str, tail: &str| {
        if reading.is_ascii() {
            Some(keys_for(head, &habits)? + reading + &keys_for(tail, &habits)?)
        } else {
            keys_for(&format!("{head}{reading}{tail}"), &habits)
        }
    };
    let keys = to_keys("", "").ok_or("読みは、ひらがなで書いてください")?;
    let before_word = join(&convert(engine, &keys));
    if let Some(cost) = cost {
        engine.user.add(reading, text, cost);
        save(engine, reading, text)?;
        return Ok(Added::Done { cost, before: before_word, guarded: 0, changes: Vec::new() });
    }

    // 足す前の結果を控える
    let mut frames: Vec<(String, String)> = Vec::new();
    for head in ["", "の"] {
        for tail in TAILS {
            frames.push((to_keys(head, tail).unwrap(), format!("{head}{reading}{tail}")));
        }
    }
    let before = parallel(&frames, |f| join(&convert(engine, &f.0)));
    let cases = cases()?;
    let mut guard: Vec<(String, String)> = cases.iter().map(|c| (c.keys.clone(), normal(&c.want))).collect();
    guard.extend(regress()?.into_iter().map(|(k, w)| (k, normal(&w))));
    let guard: Vec<(String, String)> = {
        let ok = parallel(&guard, |g| normal(&join(&convert(engine, &g.0))) == g.1);
        guard.into_iter().zip(ok).filter(|(_, ok)| *ok).map(|(g, _)| g).collect()
    };

    let wants: Vec<(String, String)> = [("", ""), ("", "の"), ("の", "を")].iter().map(|(a, b)| (to_keys(a, b).unwrap(), format!("{a}{text}{b}"))).collect();
    let wins = |e: &Engine| wants.iter().all(|(k, w)| join(&convert(e, k)) == *w);
    if wins(engine) {
        return Ok(Added::Needless);
    }
    let broken = |e: &Engine| -> Vec<String> {
        let ok = parallel(&guard, |g| normal(&join(&convert(e, &g.0))) == g.1);
        guard.iter().zip(ok).filter(|(_, ok)| !ok).map(|(g, _)| format!("{} → {}", g.1, join(&convert(e, &g.0)))).collect()
    };
    // 「〜かどうか」「〜かもしれない」は、どんな語の後ろにも来るので、足した語に取られてはいけない
    let grammar = |e: &Engine| -> Vec<String> {
        frames
            .iter()
            .zip(&before)
            // 足す前から読めていなかったもの (射影加どうか) は、守らなくてよい
            .filter(|(_, old)| reading.ends_with('か') && (old.ends_with("かどうか") || old.ends_with("かもしれない")))
            .filter_map(|((k, _), old)| Some((old, join(&convert(e, k)))).filter(|(old, new)| *old != new))
            .map(|(old, new)| format!("{old} → {new}"))
            .collect()
    };
    let mut cost = WEAKEST;
    engine.user.add(reading, text, cost);
    while !wins(engine) {
        cost -= STEP;
        if cost < STRONGEST {
            return Err(format!("「{text}」を、いちばん強くしても 1 位にできませんでした。").into());
        }
        engine.user.add(reading, text, cost);
    }
    let mut trouble = [broken(engine), grammar(engine)].concat();
    if trouble.is_empty() {
        engine.user.add(reading, text, cost - MARGIN);
        if [broken(engine), grammar(engine)].concat().is_empty() {
            cost -= MARGIN;
        } else {
            engine.user.add(reading, text, cost);
        }
    } else {
        trouble.truncate(10);
        return Ok(Added::Breaks { cost, changes: trouble });
    }
    let after = frames.iter().zip(&before).map(|(f, b)| (b, join(&convert(engine, &f.0))));
    // 足した語が出るようになったのは、当たり前なので書かない
    let changes = after.filter(|(b, a)| *b != a && !a.contains(text)).take(6).map(|(b, a)| format!("{b} → {a}")).collect();
    save(engine, reading, text)?;
    Ok(Added::Done { cost, before: before_word, guarded: guard.len(), changes })
}

fn save(engine: &Engine, reading: &str, text: &str) -> Result<()> {
    let word = engine.user.words.iter().find(|w| w.reading == reading && w.text == text).map(|w| w.cost);
    let english = || engine.user.english.iter().find(|w| w.0.eq_ignore_ascii_case(reading)).map(|w| w.1);
    let cost = word.or_else(english).ok_or("足せませんでした")?;
    let path = words_path(&root());
    // 手で書いたコメントを残すため、同じ語の行だけを入れ替える
    // 読めないときに空とみなすと、これまでに足した語を消してしまう
    let old = words(&root()).map_err(|e| format!("words.tsv: {e}。書き足していません"))?;
    let same = |l: &&str| !l.starts_with(&format!("{reading}\t{text}\t"));
    let mut lines: Vec<String> = old.lines().filter(same).map(str::to_string).collect();
    lines.push(format!("{reading}\t{text}\t{cost}"));
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, lines.join("\n") + "\n")?;
    std::fs::rename(&temp, &path)?;
    Ok(())
}
