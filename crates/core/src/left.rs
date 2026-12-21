//! カーソルの前にある文から、左側の文 (Context) を見積もる。
//! 別のところで打った文や、消して打ち直す所では、確定した語の品詞を覚えていない。
//! 平仮名と英数字は打鍵に直して読み、漢字やカタカナは名詞の終わりと見る。

use crate::engine::{Context, Engine};
use crate::pos::NOUN;
use crate::romaji::keys_for;

/// 読む文字の数。これより前は、文頭と見る。
const READ: usize = 24;

impl Engine {
    /// text はカーソルの前の文 (末尾がカーソルの位置)。
    pub fn context_of(&self, text: &str) -> Context {
        let chars: Vec<char> = text.chars().collect();
        let from = chars.len().saturating_sub(READ);
        // 後ろから、打鍵に直せる文字 (平仮名と ASCII) が続く所まで
        let mut start = chars.len();
        while start > from && readable(chars[start - 1]) {
            start -= 1;
        }
        let left = match chars[..start].last() {
            _ if start == from && from > 0 => Context::default(),
            Some(&c) if is_noun_end(c) => Context { rid: NOUN, ..Context::default() },
            _ => Context::default(),
        };
        let tail: String = chars[start..].iter().collect();
        if tail.is_empty() {
            return left;
        }
        // 漢字の後ろの平仮名は、送り仮名か助詞か分からない
        if left != Context::default() && tail.starts_with(|c: char| !c.is_ascii()) {
            return Context::default();
        }
        let Some(keys) = self.keys_of(&tail) else { return Context::default() };
        // 確定した後と同じく、英語の直後に打っても 1 語の途中とは見ない
        let after = self.context_after_text(keys.as_bytes(), left, &tail).unwrap_or_default();
        Context { english: false, ..after }
    }

    /// 平仮名は打ち方の表で、ASCII はそのまま打鍵にする。
    fn keys_of(&self, text: &str) -> Option<String> {
        let mut keys = String::new();
        let mut kana = String::new();
        for c in text.chars() {
            if c.is_ascii() {
                keys += &keys_for(&std::mem::take(&mut kana), &self.habits)?;
                keys.push(c);
            } else {
                kana.push(c);
            }
        }
        Some(keys + &keys_for(&kana, &self.habits)?)
    }
}

fn readable(c: char) -> bool {
    matches!(c, 'ぁ'..='ゔ') || (c.is_ascii_graphic() || c == ' ')
}

/// 漢字・カタカナ。たいてい名詞の終わり。
fn is_noun_end(c: char) -> bool {
    matches!(c, '\u{4E00}'..='\u{9FFF}' | '々' | '〆' | 'ァ'..='ヺ' | 'ー')
}

