//! 隣の打鍵を見て決める規則。日本語とも英字とも読める所で、どちらのつもりで打ったかの手がかりにする。
//!
//! 道は消さず、コストを変えるだけ (設計書の 2 章)。ここは「当てはまるか」だけを答え、コストは weights.rs に置く。
//! 数学のモードだけの規則 (式の文字・n-・式の後ろの助詞) は math.rs にある。

/// 無い所は空白とみなす。
pub(crate) fn at(keys: &[u8], i: usize) -> u8 {
    keys.get(i).copied().unwrap_or(b' ')
}

pub(crate) fn is_vowel(c: u8) -> bool {
    matches!(c, b'a' | b'i' | b'u' | b'e' | b'o')
}

/// i の前で英数字が切れているか。
pub(crate) fn starts(keys: &[u8], i: usize) -> bool {
    i == 0 || !keys[i - 1].is_ascii_alphanumeric()
}

/// 両側が切れていて、どちらかが空白か括弧の英字。英字のまま使うつもりで打ったと見る。
/// `(ii)yori` → (ii)より、`total complex`
pub(crate) fn delimited(keys: &[u8], i: usize, j: usize) -> bool {
    starts(keys, i) && !at(keys, j).is_ascii_alphanumeric() && (i > 0 && matches!(keys[i - 1], b' ' | b'(') || matches!(keys.get(j), Some(b' ' | b')')))
}

/// 位置 i の `-` の後ろが数や式か。引き算などなので、伸ばし棒とは見ない。
/// `na-1` → な-1
pub(crate) fn subtracts(keys: &[u8], i: usize) -> bool {
    keys.get(i + 1).is_some_and(|c| c.is_ascii_digit() || c.is_ascii_uppercase() || matches!(c, b'$' | b'\\'))
}
