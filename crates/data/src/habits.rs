//! つづりの癖 (settings/habits.tsv) を、設定の画面で選べる形にする。
//! 画面では「し は si で打つ」のように選び、使わないほうのつづりにコストを付けて書き出す。

use mk_core::Habits;

/// 使わないつづりに付けるコスト。日本語の正解率を変えない範囲で選んだ値 (6000 では、うっかり打ったときに崩れ始める)。
pub const UNUSED: i32 = 4000;

/// 同じかなを打つつづりの組。options のどれか 1 つを選ぶと、ほかの組のつづりを使わないものにする。
pub struct Group {
    pub kana: &'static str,
    pub options: &'static [&'static [&'static str]],
}

pub const GROUPS: &[Group] = &[
    Group { kana: "し", options: &[&["si"], &["shi"]] },
    Group { kana: "ち", options: &[&["ti"], &["chi"]] },
    Group { kana: "つ", options: &[&["tu"], &["tsu"]] },
    Group { kana: "ふ", options: &[&["hu"], &["fu"]] },
    Group { kana: "じ", options: &[&["ji"], &["zi"]] },
    Group { kana: "しゃ しゅ しょ", options: &[&["sha", "shu", "sho", "she"], &["sya", "syu", "syo", "sye"]] },
    Group { kana: "ちゃ ちゅ ちょ", options: &[&["tya", "tyu", "tyo", "tye"], &["cha", "chu", "cho", "che"], &["cya", "cyu", "cyo", "cye"]] },
    Group { kana: "じゃ じゅ じょ", options: &[&["ja", "ju", "jo", "je"], &["zya", "zyu", "zyo", "zye"], &["jya", "jyu", "jyo", "jye"]] },
];

/// 小さいかなを、前に l か x を付けて打つつづり。
pub const SMALL: &[&str] = &["la", "li", "lu", "le", "lo", "xa", "xi", "xu", "xe", "xo", "lya", "lyu", "lyo", "xya", "xyu", "xyo", "lwa", "xwa", "ltu", "ltsu", "xtu", "xtsu"];

/// ほとんど使わないつづり。
pub const RARE: &[&str] = &[
    "kye", "kyi", "hye", "mye", "rye", "gye", "bye", "pye", "nye", "whi", "whe", "who", "thu", "dhu", "twu", "dwu", "tsi", "tsa", "tse", "tso", "kwa", "gwa", "fyu", "dya", "dyu", "dyo",
];

/// 画面で選んだもの。
#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    /// 組ごとに、選んだ options の番号。None はどれも使う。
    pub groups: Vec<Option<usize>>,
    /// 小さいかなの l・x を使わない。
    pub small: bool,
    pub rare: bool,
    /// 画面に出ないつづりの行 (自分で書き足したもの)。そのまま残す。
    pub other: Vec<(String, i32)>,
}

impl Default for Choices {
    fn default() -> Self {
        Choices { groups: vec![None; GROUPS.len()], small: false, rare: false, other: Vec::new() }
    }
}

fn known(spelling: &str) -> bool {
    Habits::default().set(spelling, 0)
}

fn covered(spelling: &str) -> bool {
    GROUPS.iter().any(|g| g.options.iter().any(|o| o.contains(&spelling))) || SMALL.contains(&spelling) || RARE.contains(&spelling)
}

/// habits.tsv を読む。読めない行は飛ばす (読むときの誤りは mk_data::habits が知らせる)。
pub fn read(text: &str) -> Choices {
    let mut costs: Vec<(String, i32)> = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        if let Some((spelling, cost)) = line.split_once('\t') {
            if let Ok(cost) = cost.trim().parse() {
                costs.push((spelling.trim().to_string(), cost));
            }
        }
    }
    let unused = |s: &&str| !known(s) || costs.iter().any(|c| c.0 == *s && c.1 > 0);
    let groups = GROUPS
        .iter()
        .map(|g| (0..g.options.len()).find(|&i| g.options.iter().enumerate().all(|(j, o)| (i == j) != o.iter().all(unused))))
        .collect();
    let all = |list: &[&str]| list.iter().all(unused);
    let other = costs.iter().filter(|c| !covered(&c.0)).cloned().collect();
    Choices { groups, small: all(SMALL), rare: all(RARE), other }
}

/// habits.tsv に書く中身。
pub fn write(choices: &Choices) -> String {
    let mut out = String::from(
        "# つづりの癖。つづり <TAB> コスト。0 なら普段使うつづり、大きいほど「日本語ではなさそう」と見る (読めなくはならない)。\n\
         # 設定の画面から書き換えると、画面に出ないつづりの行だけが残る\n",
    );
    let mut block = |title: String, list: Vec<&str>| {
        let list: Vec<&str> = list.into_iter().filter(|s| known(s)).collect();
        if !list.is_empty() {
            out += &format!("# {title}\n");
            list.iter().for_each(|s| out += &format!("{s}\t{UNUSED}\n"));
        }
    };
    for (g, chosen) in GROUPS.iter().zip(&choices.groups) {
        if let Some(i) = *chosen {
            let unused = g.options.iter().enumerate().filter(|(j, _)| *j != i).flat_map(|(_, o)| o.iter().copied()).collect();
            block(format!("{} は {} と打つので、使わないもの", g.kana, g.options[i][0]), unused);
        }
    }
    if choices.small {
        block("小さいかな".into(), SMALL.to_vec());
    }
    if choices.rare {
        block("ほとんど使わないもの".into(), RARE.to_vec());
    }
    if !choices.other.is_empty() {
        out += "# 自分で書き足したもの\n";
        choices.other.iter().for_each(|(s, c)| out += &format!("{s}\t{c}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 書いて読むと、同じものに戻る。
    #[test]
    fn choices_survive_a_round_trip() {
        let choices = Choices { groups: vec![Some(0), Some(1), None, Some(0), Some(0), Some(0), Some(0), Some(2)], small: true, rare: false, other: vec![("wo".into(), 100)] };
        assert_eq!(read(&write(&choices)), choices);
        assert_eq!(read(""), Choices::default());
        assert_eq!(write(&Choices::default()).lines().filter(|l| !l.starts_with('#')).count(), 0);
    }

    /// 手で書いていた settings/habits.tsv も、同じつづりを使わないものとして読める。
    #[test]
    fn the_old_file_reads_as_choices() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../settings/habits.tsv")).unwrap();
        let choices = read(&text);
        assert_eq!(choices.groups, vec![Some(0); GROUPS.len()]);
        assert!(choices.small && choices.rare && choices.other.is_empty());
        let unused = |text: &str| {
            let mut list: Vec<String> = text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).map(|l| l.split('\t').next().unwrap().to_string()).collect();
            list.sort();
            list
        };
        let (before, after) = (unused(&text), unused(&write(&choices)));
        // 書き直すと、表にあって前は書き漏らしていたつづり (jye など) だけが増える
        assert!(before.iter().all(|s| after.contains(s)), "{before:?} {after:?}");
    }
}
