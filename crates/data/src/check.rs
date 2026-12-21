//! 評価の文と、これまでに直した例。変換が崩れていないかを見るのに使う。

use crate::{root, Result};
use mk_core::{Context, Engine, Word};

pub struct Case {
    pub kind: String,
    pub want: String,
    pub keys: String,
    /// 比べる相手 (前の IME) で、Space で正しくなったか。分からなければ None。
    pub base: Option<bool>,
}

/// 種類・出てほしい文・打鍵・比べる相手で正しいか、の TSV。
pub fn cases() -> Result<Vec<Case>> {
    // 別の文で確かめるときは、環境変数 MK_CASES に場所を書く
    let path = std::env::var_os("MK_CASES").map_or_else(|| root().join("tests/cases.tsv"), Into::into);
    let text = std::fs::read_to_string(path)?;
    Ok(text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let mut p = l.split('\t');
            Some(Case { kind: p.next()?.into(), want: p.next()?.into(), keys: p.next()?.into(), base: p.next().and_then(|b| b.parse().ok()) })
        })
        .collect())
}

/// これまでに直した例。打鍵・出てほしい文。
pub fn regress() -> Result<Vec<(String, String)>> {
    let text = std::fs::read_to_string(root().join("tests/regress.tsv"))?;
    Ok(text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| l.split_once('\t').map(|(a, b)| (a.to_string(), b.split('\t').next().unwrap_or("").to_string())))
        .collect())
}

/// 句読点の形・全角と半角・空白の違いは数えない。
pub fn normal(text: &str) -> String {
    text.chars()
        .filter_map(|c| match c {
            ' ' | '　' => None,
            '、' | '，' => Some(','),
            '。' | '．' => Some('.'),
            '！'..='～' => char::from_u32(c as u32 - 0xFEE0),
            c => Some(c),
        })
        .collect()
}

pub fn join(words: &[Word]) -> String {
    words.iter().map(|w| w.text.as_str()).collect()
}

/// 表記の好みだけが違う文を、同じとみなすための書き換え。漢字とかなの違いは、かなにそろえる。
pub struct Same(Vec<Rule>);

struct Rule {
    from: String,
    to: String,
    /// 活用する語なら、後ろに来るかな (取る → ら・り・る・れ・ろ・っ)。
    next: Option<String>,
}

impl Same {
    pub fn load() -> Result<Same> {
        let read = |path: &str| std::fs::read_to_string(root().join(path));
        let rows = |text: String| -> Vec<Vec<String>> { text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).map(|l| l.split('\t').map(|x| x.trim().to_string()).collect()).collect() };
        let mut rules = Vec::new();
        for row in rows(read("settings/notation.tsv")?) {
            let [good, bad, base, pos, ..] = row.as_slice() else { continue };
            let word = if good == base { bad } else { good };
            if !matches!(pos.as_str(), "動詞" | "形容詞") {
                rules.push(Rule { from: word.clone(), to: base.clone(), next: None });
                continue;
            }
            // 最後のかなが活用で変わる
            let last = base.chars().last().unwrap_or_default();
            let (Some(from), Some(to)) = (word.strip_suffix(last), base.strip_suffix(last)) else { continue };
            let row = ["かきくけこい", "がぎぐげごい", "さしすせそ", "たちつてとっ", "なにぬねのん", "ばびぶべぼん", "まみむめもん", "らりるれろっ", "わいうえおっ"];
            // 一段の動詞は、後ろに何でも来る (見る → 見た)
            let ichidan = last == 'る' && to.ends_with(|c| "いきぎしじちにひびみりえけげせてでねへべめれ".contains(c));
            let next = if pos == "形容詞" { Some("いくかけさ".to_string()) } else if ichidan { None } else { row.iter().find(|r| r.contains(last) && !(last == 'い')).map(|r| r.to_string()) };
            rules.push(Rule { from: from.into(), to: to.into(), next });
        }
        for row in rows(read("tests/variants.tsv")?) {
            rules.extend(row[1..].iter().map(|x| Rule { from: x.clone(), to: row[0].clone(), next: None }));
        }
        rules.sort_by_key(|r| std::cmp::Reverse(r.from.len()));
        Ok(Same(rules))
    }

    pub fn normal(&self, text: &str) -> String {
        let text = normal(text);
        let (mut out, mut rest) = (String::new(), text.as_str());
        while let Some(c) = rest.chars().next() {
            let fits = |r: &&Rule| rest.strip_prefix(r.from.as_str()).is_some_and(|after| r.next.as_ref().is_none_or(|n| after.starts_with(|c| n.contains(c))));
            match self.0.iter().find(fits) {
                Some(r) => {
                    out += &r.to;
                    rest = &rest[r.from.len()..];
                }
                None => {
                    out.push(c);
                    rest = &rest[c.len_utf8()..];
                }
            }
        }
        out
    }
}

/// 全部の文を、いくつかのスレッドに分けて処理する。
pub fn parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let n = std::thread::available_parallelism().map_or(4, |n| n.get());
    let size = items.len().div_ceil(n).max(1);
    std::thread::scope(|s| {
        let parts: Vec<_> = items.chunks(size).map(|c| s.spawn(|| c.iter().map(&f).collect::<Vec<R>>())).collect();
        parts.into_iter().flat_map(|p| p.join().unwrap()).collect()
    })
}

pub fn convert(engine: &Engine, keys: &str) -> Vec<Word> {
    engine.decode(keys.as_bytes(), Context::default(), &[], true)
}
