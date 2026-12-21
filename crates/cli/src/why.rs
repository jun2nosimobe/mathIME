//! なぜその変換になるのかを、語ごとのコストで見せる。

use mk_core::{Context, Engine, Note, Part};

fn note(p: &Part) -> String {
    let name = match p.note {
        Note::Dictionary => "辞書",
        Note::Own => "自分の語",
        Note::Kana => "辞書に無いかな",
        Note::English => "英単語",
        Note::Compound => "英単語をつなげた語",
        Note::Unknown => "辞書に無い英字",
        Note::Variable => "記号の隣の 1 字",
        Note::OpenN => "辞書、母音の前の n を ん と読んだ",
        Note::Accented => "修飾付きの語",
        Note::Math => "数式",
        Note::Count => "数を表す式",
        Note::Number => "数字",
        Note::Symbol => "記号",
        Note::Space => "空白",
        Note::Pending => "打ちかけ",
        Note::Fixed => "手で選んだ",
    };
    if p.favoured { format!("{name}、区切られている") } else { name.into() }
}

fn total(parts: &[Part]) -> i32 {
    parts.iter().map(|p| p.cost.total()).sum()
}

/// 全角の文字を 2 と数えた幅。
fn pad(text: &str, width: usize) -> String {
    let n: usize = text.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
    format!("{text}{}", " ".repeat(width.saturating_sub(n)))
}

/// もう片方に無い語に * を付ける。
fn show(keys: &str, title: &str, parts: &[Part], other: &[Part]) {
    println!("{title}: {}  合計 {}", parts.iter().map(|p| p.text.as_str()).collect::<String>(), total(parts));
    println!("    {}{}      語  つながり    規則  語の組      計", pad("打鍵", 16), pad("表記", 16));
    for p in parts {
        let mark = if other.is_empty() || other.contains(p) { ' ' } else { '*' };
        let c = p.cost;
        println!("  {mark} {}{}{:8}{:10}{:8}{:8}{:8}  {}", pad(&keys[p.start..p.end], 16), pad(&p.text, 16), c.word, c.link, c.rule, c.pair, c.total(), note(p));
    }
}

pub fn run(engine: &Engine, keys: &str, want: Option<&str>) {
    let words = engine.decode(keys.as_bytes(), Context::default(), &[], true);
    let text: String = words.iter().map(|w| w.text.as_str()).collect();
    let explain = |text: &str| engine.explain(keys.as_bytes(), Context::default(), text);
    let Ok(got) = explain(&text) else { return println!("{text}: 内訳を出せませんでした。") };
    match want.map(|w| (w, explain(w))) {
        None => show(keys, "変換", &got, &[]),
        Some((_, Ok(wanted))) => {
            show(keys, "変換", &got, &wanted);
            println!();
            show(keys, "出てほしい文", &wanted, &got);
            println!("\n差は {}。* の語が違う所。", total(&wanted) - total(&got));
        }
        Some((want, Err(at))) => {
            show(keys, "変換", &got, &[]);
            println!("\n{want} は、この打鍵からは作れません。作れたのは「{}」まで。語が辞書に無いか、打鍵が読みと違います。", &want[..at]);
        }
    }
}
