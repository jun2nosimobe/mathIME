//! 変換の規則の一覧。1 つずつ切って、評価の文がどれだけ変わるかを測る。

use crate::{load, Result};
use mk_core::{Accents, Engine, Habits, Math, Word};
use mk_data::check::{cases, convert, join, normal, parallel, regress};

/// 使えなくするための、とても高いコスト。
const NEVER: i32 = 100_000;

struct Rule {
    name: &'static str,
    /// 例: 打鍵と、規則があるときの変換。
    keys: &'static str,
    want: &'static str,
    off: fn(&mut Engine),
}

const RULES: &[Rule] = &[
    Rule { name: "区切られた英字", keys: "(ii)yori", want: "(ii)より", off: |e| e.weights.delimited = 0 },
    Rule { name: "大文字で始まる英字", keys: "Lebesguesekibun", want: "Lebesgue積分", off: |e| e.weights.capital = 0 },
    Rule { name: "英単語をつなげた語", keys: "welldefinedsei", want: "welldefined性", off: |e| e.weights.compound = NEVER },
    Rule { name: "英語を続けない", keys: "derivedkenn", want: "derived圏", off: |e| e.weights.glued = 0 },
    Rule { name: "つづりの癖", keys: "shannonnoteiri", want: "Shannonの定理", off: |e| e.habits = Habits::default() },
    Rule { name: "修飾付きの語", keys: "kunnethnokousiki", want: "Kunnethの公式", off: |e| math(e).accents = Accents::default() },
    Rule { name: "記号の隣の母音", keys: "a=btosuru", want: "a=bとする", off: |e| math(e).weights.variable = NEVER },
    Rule { name: "1 字だけの n", keys: "n-zigenn", want: "n-次元", off: |e| math(e).weights.lone_n = false },
    Rule { name: "式の後ろの助詞", keys: "$x$ to", want: "$x$ と", off: |e| math(e).weights.particles = false },
    Rule { name: "数を表す式 (数字)", keys: "$1$tume", want: "$1$つ目", off: |e| math(e).weights.digits = NEVER },
    Rule { name: "数を表す式 (文字)", keys: "$n$konotenn", want: "$n$個の点", off: |e| math(e).weights.letters = NEVER },
    Rule { name: "数としてつなぐ 1 字", keys: "psinn", want: "p進", off: |e| math(e).weights.letter = NEVER },
    Rule { name: "伸ばし棒", keys: "do-biru-to", want: "ドービルーと", off: |e| e.weights.long = NEVER },
    Rule { name: "日本語の後のハイフン", keys: "kennkyuu-", want: "研究ー", off: |e| e.weights.dash = 0 },
    Rule { name: "n 1 つの ん", keys: "konna", want: "こんな", off: |e| e.weights.single_n = 0 },
    Rule { name: "語の組", keys: "$x$noti", want: "$x$の値", off: |e| e.weights.pairs = false },
];

/// 数学のモードの規則。mk rules は数学のモードで測る。
fn math(e: &mut Engine) -> &mut Math {
    e.math.as_mut().expect("数学のモードで測る")
}

/// 語の切れ目。文に出てこない文字。
const CUT: char = '¦';

/// 語の切れ目も付けた変換。切れ目が変わると、文節の選び方も変わるため。
fn cut(words: &[Word]) -> String {
    words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(&CUT.to_string())
}

/// 直した例も含めた、全部の文 (打鍵, 出てほしい文)。
fn sentences() -> Result<Vec<(String, String)>> {
    Ok(cases()?.into_iter().map(|c| (c.keys, c.want)).chain(regress()?).collect())
}

pub fn run(name: Option<&str>) -> Result<()> {
    let sentences = sentences()?;
    let convert_all = |e: &Engine| parallel(&sentences, |(keys, _)| cut(&convert(e, keys)));
    let engine = load()?;
    let before = convert_all(&engine);
    println!("{} 文。規則を切ると、正しかった文が外れる数 / 外れていた文が正しくなる数 / ほかに変わる数 (語の切れ目も見る)", sentences.len());
    for rule in RULES.iter().filter(|r| name.is_none_or(|n| n == r.name)) {
        let mut off = load()?;
        (rule.off)(&mut off);
        let after = convert_all(&off);
        let mut counts = [0; 3];
        let mut changed = Vec::new();
        for (((keys, want), b), a) in sentences.iter().zip(&before).zip(&after).filter(|((_, b), a)| b != a) {
            let right = |text: &String| normal(&text.replace(CUT, "")) == normal(want);
            counts[if right(b) && !right(a) { 0 } else if right(a) && !right(b) { 1 } else { 2 }] += 1;
            changed.push(format!("    {keys}\n        今 {b}\n        切 {a}"));
        }
        let show = |e: &Engine| join(&convert(e, rule.keys));
        println!("{:4} /{:4} /{:4}  {}  ({} → {}、切ると {})", counts[0], counts[1], counts[2], rule.name, rule.keys, show(&engine), show(&off));
        if show(&engine) != rule.want {
            println!("    例が {} になりません", rule.want);
        }
        if name.is_some() {
            changed.iter().for_each(|c| println!("{c}"));
        }
    }
    Ok(())
}
