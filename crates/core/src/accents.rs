//! 修飾の付いた文字を含む語 (étale、Čech)。打つときは付けずに打ち、候補に付いた形を出す。

use crate::romaji;
use std::collections::{BTreeMap, HashMap};

#[derive(Default)]
pub struct Accents {
    /// 打つ形 (小文字) → 付いた形。
    forms: BTreeMap<String, Vec<String>>,
    /// 英単語としても読めるようにする、打つ形。ローマ字としても読めるもの (ito) は入れない。
    pub words: Vec<String>,
    /// 選ばなくても修飾を付ける、打つ形 → 付いた形 (「+étale」と書いた語)。
    instant: HashMap<String, String>,
}

/// 修飾を外した文字。最後の文字が、その前のすべての元。
const PLAIN: &[&str] = &["áàâäãåāăąa", "çćčĉc", "ďđd", "éèêëēĕęěe", "ğģg", "íìîïīįıi", "łľĺļl", "ñńňņn", "óòôöõøōŏőo", "ŕřr", "śšşșs", "ťţțt", "úùûüūŭůűu", "ýÿy", "źžżz"];

fn plain(c: char) -> Option<String> {
    match c {
        'ß' => Some("ss".into()),
        'æ' => Some("ae".into()),
        'œ' => Some("oe".into()),
        _ if c.is_ascii() => Some(c.into()),
        _ => PLAIN.iter().find(|p| p.contains(c)).and_then(|p| p.chars().last()).map(Into::into),
    }
}

/// ä を ae と打つ書き方。
fn spelled_out(c: char) -> Option<String> {
    Some(match c {
        'ä' => "ae".into(),
        'ö' | 'ø' => "oe".into(),
        'ü' => "ue".into(),
        'å' => "aa".into(),
        _ => plain(c)?,
    })
}

/// 修飾を外した綴り。外せない文字があれば None。
pub fn unaccented(word: &str) -> Option<String> {
    word.chars().map(|c| if c.is_uppercase() { plain(c.to_lowercase().next()?).map(|p| upper(&p)) } else { plain(c) }).collect()
}

impl Accents {
    /// 1 行に 1 語。打つ形を別に決めるときは「打つ形<TAB>語」。頭に + を付けた語は、選ばなくても修飾を付ける。読めない行は、行番号つきで返す。
    pub fn parse(text: &str) -> (Accents, Vec<String>) {
        let (mut all, mut errors) = (Accents::default(), Vec::new());
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (instant, line) = line.strip_prefix('+').map_or((false, line), |rest| (true, rest));
            let (typed, word) = line.split_once('\t').map_or((None, line), |(a, b)| (Some(a.trim()), b.trim()));
            let lower = word.to_lowercase();
            let keys = match typed {
                Some(typed) => vec![Some(typed.to_lowercase())],
                None => vec![lower.chars().map(plain).collect(), lower.chars().map(spelled_out).collect()],
            };
            for key in keys {
                match key.filter(|k| k.len() >= 2 && k.bytes().all(|c| c.is_ascii_alphabetic() || matches!(c, b'-' | b'\''))) {
                    Some(key) => {
                        if instant {
                            all.instant.insert(key.clone(), word.into());
                        }
                        all.add(key, word);
                    }
                    None => errors.push(format!("{} 行目が読めません: {line}", i + 1)),
                }
            }
        }
        (all, errors)
    }

    fn add(&mut self, key: String, word: &str) {
        if !self.forms.contains_key(&key) && romaji::reading(&key).is_none() {
            self.words.push(key.clone());
        }
        let list = self.forms.entry(key).or_default();
        if !list.iter().any(|w| w == word) {
            list.push(word.into());
        }
    }

    /// 打つ形のすべて。
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.forms.keys().map(String::as_str)
    }

    /// 選ばなくても修飾を付ける語なら、付けた形。ハイフンでつないだ語は、部分ごとに見る (pro-etale → pro-étale)。
    pub fn instant(&self, typed: &str) -> Option<String> {
        if self.instant.is_empty() {
            return None;
        }
        let one = |part: &str| {
            let word = self.instant.get(&part.to_ascii_lowercase())?;
            Some(if part.starts_with(|c: char| c.is_ascii_uppercase()) { upper(word) } else { word.clone() })
        };
        one(typed).or_else(|| {
            let mut found = false;
            let part = |p: &str| {
                let word = p.trim_end_matches(['-', '\'']);
                let new = one(word);
                found |= new.is_some();
                new.map_or(p.to_string(), |w| w + &p[word.len()..])
            };
            let joined: String = typed.split_inclusive(['-', '\'']).map(part).collect();
            found.then_some(joined)
        })
    }

    /// 打った英字の、修飾を付けた形。ハイフンでつないだ語は、部分ごとに見る。大文字で始めたものは、大文字で始める。
    pub fn forms(&self, typed: &str) -> Vec<String> {
        let find = |part: &str| -> Vec<String> {
            let capital = part.starts_with(|c: char| c.is_ascii_uppercase());
            let list = self.forms.get(&part.to_ascii_lowercase()).into_iter().flatten();
            list.map(|w| if capital { upper(w) } else { w.clone() }).collect()
        };
        let whole = find(typed);
        if !whole.is_empty() || !typed.contains(['-', '\'']) {
            return whole;
        }
        let parts = typed.split_inclusive(['-', '\'']).map(|p| {
            let word = p.trim_end_matches(['-', '\'']);
            find(word).first().map_or(p.to_string(), |w| format!("{w}{}", &p[word.len()..]))
        });
        let joined: String = parts.collect();
        if joined == typed { Vec::new() } else { vec![joined] }
    }
}

fn upper(word: &str) -> String {
    let mut rest = word.chars();
    rest.next().map_or(String::new(), |c| c.to_uppercase().chain(rest).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn some_accents_need_no_choice() {
        let (all, errors) = Accents::parse("+étale\nétalé\nČech\n+Szőkefalvi-Nagy");
        assert!(errors.is_empty());
        for (typed, want) in [("etale", Some("étale")), ("Etale", Some("Étale")), ("pro-etale", Some("pro-étale")), ("etales", None), ("cech", None), ("pro-p", None), ("etale's", Some("étale's")), ("Szokefalvi-Nagy", Some("Szőkefalvi-Nagy"))] {
            assert_eq!(all.instant(typed).as_deref(), want, "{typed}");
        }
        assert_eq!(all.forms("etale"), ["étale", "étalé"]);
    }

    #[test]
    fn accents_come_back() {
        let (all, errors) = Accents::parse("# 例\nétale\nČech\nKähler\nItô\nErdős\nKőnig\nKönig\nGroessencharakter\tGrößencharakter\n圏\n");
        assert_eq!(errors.len(), 2);
        for (typed, want) in [
            ("etale", "étale"),
            ("Etale", "Étale"),
            ("cech", "Čech"),
            ("kahler", "Kähler"),
            ("Kaehler", "Kähler"),
            ("pro-etale", "pro-étale"),
            ("Cech-to-derived", "Čech-to-derived"),
            ("konig", "Kőnig König"),
            ("groessencharakter", "Größencharakter"),
            ("derived", ""),
        ] {
            assert_eq!(all.forms(typed).join(" "), want, "{typed}");
        }
        assert!(all.words.contains(&"etale".to_string()) == romaji::reading("etale").is_none() && !all.words.contains(&"ito".to_string()));
    }
}
