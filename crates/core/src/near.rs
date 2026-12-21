//! 隣の打鍵を見て決める規則。日本語とも英字とも読める所で、どちらのつもりで打ったかの手がかりにする。
//!
//! 道は消さず、コストを変えるだけ (設計書の 2 章)。ここは「当てはまるか」だけを答え、コストは weights.rs に置く。

use crate::romaji;

/// 英単語にも見える助詞。
const PARTICLES: &[&[u8]] = &[b"to", b"no", b"ni", b"ga", b"ha", b"wo", b"de", b"ka", b"mo", b"ya"];

/// 隣にあれば、1 字だけの母音を式の文字と見る記号 (a=b、x_i、[a,b])。
const OPERATORS: &[u8] = b"=<>+*/^_&|'[]{}:";

/// 無い所は空白とみなす。
fn at(keys: &[u8], i: usize) -> u8 {
    keys.get(i).copied().unwrap_or(b' ')
}

fn is_vowel(c: u8) -> bool {
    matches!(c, b'a' | b'i' | b'u' | b'e' | b'o')
}

/// i の前で英数字が切れているか。
fn starts(keys: &[u8], i: usize) -> bool {
    i == 0 || !keys[i - 1].is_ascii_alphanumeric()
}

/// 両側が切れていて、どちらかが空白か括弧の英字。英字のまま使うつもりで打ったと見る。
/// `(ii)yori` → (ii)より、`total complex`
pub(crate) fn delimited(keys: &[u8], i: usize, j: usize) -> bool {
    starts(keys, i) && !at(keys, j).is_ascii_alphanumeric() && (i > 0 && matches!(keys[i - 1], b' ' | b'(') || matches!(keys.get(j), Some(b' ' | b')')))
}

/// `-` の前の、1 字だけの n。ん ではなく英字。
/// `n-zigenn` → n-次元
pub(crate) fn lone_n(keys: &[u8], i: usize, j: usize) -> bool {
    starts(keys, i) && &keys[i..j] == b"n" && keys.get(j) == Some(&b'-')
}

/// 数式の後ろに、空白で区切って打った助詞。英単語とは見ない。
/// `$x$ to $y$` → $x$ と $y$
pub(crate) fn particle(keys: &[u8], i: usize, j: usize) -> bool {
    let after_math = || {
        let text = keys[..i].trim_ascii_end();
        text.len() < i && matches!(text.last(), Some(b'$' | b'}' | b'0'..=b'9'))
    };
    PARTICLES.contains(&&keys[i..j]) && after_math()
}

/// 1 字だけの a・i・u・e・o が、かな (あいうえお) ではなく式の文字か。
/// `a=b`・`e^x`・`[a,b]`・`a-1`・`u(x)`
pub(crate) fn variable(keys: &[u8], i: usize) -> bool {
    let (after, next) = (at(keys, i + 1), at(keys, i + 2));
    if !is_vowel(keys[i]) || !starts(keys, i) || after.is_ascii_alphanumeric() {
        return false;
    }
    let before = if i > 0 { keys[i - 1] } else { b' ' };
    if OPERATORS.contains(&before) || OPERATORS.contains(&after) {
        return true;
    }
    // `,` と `-` は日本語の文にも使うので、その向こう側も 1 字の英字か数のときだけ (a,b、a-1)
    let left = matches!(before, b',' | b'-') && {
        let rest = &keys[..i - 1];
        let item = &rest[rest.iter().rposition(|c| !c.is_ascii_alphanumeric()).map_or(0, |p| p + 1)..];
        match item {
            [c] => before == b',' || !is_vowel(*c),
            _ => !item.is_empty() && item.iter().all(u8::is_ascii_digit),
        }
    };
    left || match after {
        b'(' => true,
        b'-' => next.is_ascii_digit(),
        b',' => next.is_ascii_digit() || (next.is_ascii_alphabetic() && (!at(keys, i + 3).is_ascii_alphanumeric() || !starts_kana(&keys[i + 2..]))),
        _ => false,
    }
}

/// 日本語の語の始まりとして読めるか。ん で始まる語は無いので、n の後に子音が来れば英字の n。
fn starts_kana(keys: &[u8]) -> bool {
    romaji::longest(keys, 0).is_some() && !(keys[0] == b'n' && !keys.get(1).is_some_and(|&c| is_vowel(c) || c == b'y'))
}

/// 位置 i の `-` の後ろが数や式か。引き算などなので、伸ばし棒とは見ない。
/// `na-1` → な-1
pub(crate) fn subtracts(keys: &[u8], i: usize) -> bool {
    keys.get(i + 1).is_some_and(|c| c.is_ascii_digit() || c.is_ascii_uppercase() || matches!(c, b'$' | b'\\'))
}
