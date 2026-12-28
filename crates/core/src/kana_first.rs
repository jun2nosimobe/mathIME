//! 打っている間は、漢字でもひらがなでも書く語 (言う・いう) を、ひらがなで見せる。
//!
//! 変換の結果は変えず、見せるときに書き換えるだけ。だから語の区切りや、ほかの語の選び方には響かない。
//! Space を押した後は使わない (ふだんの、よく使う順の候補から選ぶ)。表は settings/kana.tsv。

use crate::engine::{Engine, Kind, Word};
use crate::{kana, romaji};
use std::collections::HashMap;

/// 語の種類。隣の語とつながって 1 語になる (取り|直す) かどうかが違う。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    /// 動詞と形容詞。
    Inflected,
    Noun,
    Adverb,
}

/// ひらがなで見せる語の表。活用する語は、活用した形を全部持つ。
#[derive(Default)]
pub struct KanaFirst(HashMap<String, Vec<(String, Class)>>);

impl KanaFirst {
    /// 「漢字 <TAB> 読み <TAB> 種類」の行から作る。種類は 五段・一段・形容詞・名詞・副詞。読めない行は、行番号つきで返す。
    pub fn parse(text: &str) -> (KanaFirst, Vec<String>) {
        let (mut table, mut errors) = (KanaFirst::default(), Vec::new());
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let row: Vec<&str> = line.split('\t').map(str::trim).collect();
            let added = if let [word, reading, kind] = row[..] { table.add(word, reading, kind) } else { None };
            if added.is_none() {
                errors.push(format!("{} 行目が読めません: {line}", i + 1));
            }
        }
        (table, errors)
    }

    fn add(&mut self, word: &str, reading: &str, kind: &str) -> Option<()> {
        let last = reading.chars().last()?;
        let class = match kind {
            "名詞" => Class::Noun,
            "副詞" => Class::Adverb,
            _ => Class::Inflected,
        };
        let endings: Vec<&str> = match kind {
            "名詞" | "副詞" => vec![""],
            "一段" if last == 'る' => vec!["", "る", "れ", "ろ", "よ"],
            "形容詞" if last == 'い' => vec!["い", "く", "かっ", "けれ", "さ", "かろ"],
            "五段" => match last {
                'う' => vec!["わ", "い", "う", "え", "お", "っ"],
                'く' => vec!["か", "き", "く", "け", "こ", "い", "っ"],
                'ぐ' => vec!["が", "ぎ", "ぐ", "げ", "ご", "い"],
                'す' => vec!["さ", "し", "す", "せ", "そ"],
                'つ' => vec!["た", "ち", "つ", "て", "と", "っ"],
                'ぶ' => vec!["ば", "び", "ぶ", "べ", "ぼ", "ん"],
                'む' => vec!["ま", "み", "む", "め", "も", "ん"],
                'る' => vec!["ら", "り", "る", "れ", "ろ", "っ"],
                _ => return None,
            },
            _ => return None,
        };
        let cut = |text: &str| Some(if class == Class::Inflected { text.strip_suffix(last)?.to_string() } else { text.to_string() });
        let (word, reading) = (cut(word)?, cut(reading)?);
        kana::encode(&reading)?;
        for end in endings {
            self.0.entry(word.clone() + end).or_default().push((reading.clone() + end, class));
        }
        Some(())
    }
}

impl Engine {
    /// 打っている間に見せる形。words の中の、ひらがなで見せる語だけを書き換える。手で選んだ語 (fixed) は変えない。
    pub fn kana_first(&self, keys: &[u8], words: &[Word], fixed: &[Word]) -> Vec<Word> {
        let class = |w: &Word| -> Option<(String, Class)> {
            let forms = self.kana_first.0.get(&w.text).filter(|_| w.kind == Kind::Japanese)?;
            let reading = reading(keys, w)?;
            forms.iter().find(|f| f.0 == reading && !fixed.contains(w)).cloned()
        };
        let mut out = words.to_vec();
        for (i, w) in words.iter().enumerate() {
            let Some((reading, own)) = class(w) else { continue };
            let next = words.get(i + 1).filter(|n| n.kind == Kind::Japanese && n.text.starts_with(is_kanji));
            let before = i.checked_sub(1).map(|i| &words[i]).filter(|b| b.kind == Kind::Japanese && b.text.contains(is_kanji));
            // 隣の漢字の語とつながって 1 語になるなら、交ぜ書き (取り直す → とり直す) になるので変えない
            let joined = match own {
                Class::Inflected => next.is_some() && joins(&w.text) || before.is_some_and(|b| joins(&b.text) && class(b).is_none_or(|c| c.1 == Class::Inflected)),
                Class::Noun => next.is_some(),
                Class::Adverb => false,
            };
            if !joined {
                out[i].text = reading;
            }
        }
        out
    }
}

fn is_kanji(c: char) -> bool {
    matches!(c, '\u{4E00}'..='\u{9FFF}' | '々')
}

/// 後ろの動詞とつながりうる終わり方か。漢字 (見) か、い段・え段のかな (取り・受け)。
fn joins(text: &str) -> bool {
    text.ends_with(|c| is_kanji(c) || "いきぎしじちにびみりえけげせてねべめれ".contains(c))
}

/// 語の打鍵の読み。後ろの子音で決まる っ (itte の t) もあるので、語の終わりで切らずに読む。
fn reading(keys: &[u8], w: &Word) -> Option<String> {
    let (mut out, mut at) = (Vec::new(), w.start);
    while at < w.end {
        let step = romaji::longest(keys, at)?;
        out.extend_from_slice(step.kana);
        at = step.end;
    }
    (at == w.end).then(|| kana::hiragana(&out))
}
