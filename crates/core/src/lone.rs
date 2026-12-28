//! かな 1 文字だけを打ったときは、ひらがなを 1 番目にする。
//!
//! 1 文字だけでは、どの漢字か決める手がかりがほとんど無く、辞書のコストの小さな差で 区・補・日 などが選ばれる。
//! 漢字が 1 番目でよいのは、左にある字と合わせて決まるもの (n次・関数化・3個) だけなので、それを表に書く。

use crate::engine::{Context, Engine, Kind, Request};
use crate::romaji;

/// カーソルのすぐ左にある字。かな 1 文字だけを打つときに見る。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Edge {
    /// 文頭・記号の後・分からない。
    #[default]
    Start,
    /// 漢字 1 字。送り仮名が続くことが多い (書 + く)。
    Stem,
    /// 2 字以上の漢字・カタカナ・英単語。
    Noun,
    /// 英単語と空白。次も英語かもしれない (is a)。
    English,
    /// 数・式・1 字だけの英字。
    Number,
    Kana,
}

impl Edge {
    /// カーソルの前の文から。末尾の空白は飛ばす。
    pub fn of(text: &str) -> Edge {
        let mut back = text.trim_end_matches(' ').chars().rev();
        let Some(last) = back.next() else { return Edge::Start };
        let before = back.next();
        let kanji = |c: char| matches!(c, '\u{4E00}'..='\u{9FFF}' | '々' | '〆');
        match last {
            'ぁ'..='ゔ' => Edge::Kana,
            'ァ'..='ヺ' | 'ー' => Edge::Noun,
            '一' | '二' | '三' | '四' | '五' | '六' | '七' | '八' | '九' | '十' if !before.is_some_and(kanji) => Edge::Number,
            c if kanji(c) => if before.is_some_and(kanji) { Edge::Noun } else { Edge::Stem },
            '0'..='9' | '$' | ')' | '}' => Edge::Number,
            c if c.is_alphabetic() => match before {
                Some(b) if b.is_alphabetic() => if text.ends_with(' ') { Edge::English } else { Edge::Noun },
                _ => Edge::Number,
            },
            _ => Edge::Start,
        }
    }
}

/// 1 番目でもよい漢字。(左にある字, 読みと漢字の並び)
const MATH: &[(Edge, &str)] = &[
    (Edge::Start, "ち値じ次ず図"),
    (Edge::Noun, "ち値じ次ず図か化こ個ど度ご語わ和ば場ぶ部ろ路さ差"),
    (Edge::English, "ち値じ次ず図か化こ個ど度ご語わ和ば場ぶ部ろ路さ差"),
    (Edge::Number, "ち値じ次ず図こ個ど度め目ぶ部"),
    (Edge::Kana, "ち値じ次ず図み見め目ま間"),
];
const DAILY: &[(Edge, &str)] = &[(Edge::Noun, "こ個ど度ご語ぶ部"), (Edge::Number, "じ時じ次こ個ど度め目ぶ部"), (Edge::Kana, "み見め目ま間")];

impl Engine {
    /// 打鍵の全体がかな 1 文字で、ひらがなを 1 番目にするなら、その文字 (kana.rs の番号)。
    pub(crate) fn lone_kana(&self, keys: &[u8], context: Context) -> Option<u8> {
        if keys.len() > 3 || !keys.last().is_some_and(|c| b"aiueo".contains(c)) {
            return None;
        }
        let step = romaji::longest(keys, 0).filter(|s| s.end == keys.len())?;
        let &[kana] = step.kana else { return None };
        let table = if self.math.is_some() { MATH } else { DAILY };
        let kanji = table.iter().find(|(edge, _)| *edge == context.edge).map_or("", |t| t.1);
        if kanji.is_empty() {
            return Some(kana);
        }
        let first = self.cheapest(&Request { context, ..Request::new(keys) }, None);
        let keep = match first.as_slice() {
            [w] if w.kind == Kind::English => context.edge == Edge::English,
            [w] => kanji.contains(&(crate::kana::hiragana(&[kana]) + &w.text)),
            _ => false,
        };
        (!keep).then_some(kana)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges() {
        for (text, edge) in [
            ("", Edge::Start),
            ("である。", Edge::Start),
            ("ので, ", Edge::Start),
            ("これを書", Edge::Stem),
            ("双対な二", Edge::Number),
            ("関数", Edge::Noun),
            ("コンパクト", Edge::Noun),
            ("Hilbert", Edge::Noun),
            ("this is ", Edge::English),
            ("この p", Edge::Number),
            ("$x$ ", Edge::Number),
            ("f(x)", Edge::Number),
            ("関数の", Edge::Kana),
        ] {
            assert_eq!(Edge::of(text), edge, "{text}");
        }
    }
}
