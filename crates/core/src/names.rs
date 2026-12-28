//! 数学者などの名前 (settings/names.tsv)。予測で、ふつうの語より先に出す。mk build-dict で変換の辞書にも入る。

use crate::{kana, romaji};

/// 出やすさを書いていない名前のコスト。
const RARE: i32 = 6000;
/// 名前を、ふつうの語よりこれだけ安くする。カタカナの名前は、数学の語と頭が重なりやすいので控えめに。
/// 2 人以上の名前 (Riemann-Roch) は安くしない。1 人の名前や、ほかの派生語 (Riemannian) より前に出てしまう。
const BONUS: i32 = 1900;
const KANA_BONUS: i32 = 300;

pub struct Name {
    /// 打つ形。英語なら小文字の英字、日本語ならかなの番号の列。
    pub key: Vec<u8>,
    pub text: String,
    pub cost: i32,
    /// 1 人の名前か。
    pub single: bool,
    /// 表に書いた出やすさ。
    pub rarity: i32,
}

#[derive(Default)]
pub struct Names {
    pub english: Vec<Name>,
    pub japanese: Vec<Name>,
}

impl Names {
    /// 「英語 <TAB> 出やすさ (コスト) <TAB> 日本語 <TAB> 読み」の行から作る。後ろの欄は省ける。読めない行は、行番号つきで返す。
    pub fn parse(text: &str) -> (Names, Vec<String>) {
        let (mut all, mut errors) = (Names::default(), Vec::new());
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let p: Vec<&str> = line.split('\t').map(str::trim).collect();
            let word = p[0];
            let japanese = p.get(2).filter(|t| !t.is_empty()).map(|t| (*t, romaji::reading(p.get(3).unwrap_or(t)).and_then(|r| kana::encode(&r))));
            let letters = word.len() >= 2 && word.starts_with(|c: char| c.is_ascii_alphabetic()) && word.bytes().all(|c| c.is_ascii_alphabetic() || c == b'-');
            let cost = p.get(1).filter(|c| !c.is_empty()).map_or(Some(RARE), |c| c.parse::<i32>().ok());
            if !letters || p.len() > 4 || cost.is_none() || matches!(japanese, Some((_, None))) {
                errors.push(format!("{} 行目が読めません: {line}", i + 1));
                continue;
            }
            let lower = word.to_ascii_lowercase();
            let cost = cost.unwrap_or(RARE);
            let single = !word.contains('-') || word == "Harish-Chandra" || word == "Levi-Civita";
            let less = |bonus: i32| cost - if single { bonus } else { 0 };
            all.english.push(Name { key: lower.into_bytes(), text: word.into(), cost: less(BONUS), single, rarity: cost });
            if let Some((text, Some(key))) = japanese {
                all.japanese.push(Name { key, text: text.into(), cost: less(KANA_BONUS), single, rarity: cost });
            }
        }
        (all, errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list() {
        let (all, errors) = Names::parse("# 名前\nRiemann\t4000\tリーマン\nTakagi\t\t高木\tたかぎ\nAx-Kochen\nOka\t\t岡\nWeil\tヴェイユ\n");
        assert_eq!(errors, ["5 行目が読めません: Oka\t\t岡", "6 行目が読めません: Weil\tヴェイユ"]);
        assert_eq!(all.english.iter().map(|n| (n.text.as_str(), n.cost)).collect::<Vec<_>>(), [("Riemann", 4000 - BONUS), ("Takagi", RARE - BONUS), ("Ax-Kochen", RARE)]);
        assert_eq!(all.japanese.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), ["リーマン", "高木"]);
    }
}
