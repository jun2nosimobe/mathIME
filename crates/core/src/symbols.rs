//! 記号の表記と品詞。

/// 数学のモードで半角にする記号。残りの `!` `?` `~` は全角になる。
pub const HALF_WIDTH: &str = ".,(){}[]\\$*=^&_+-/\"%;:#'<>@|`";

/// 日常のモードで半角にする記号。`.` `,` `[` `]` `/` は 。、「」・ になる。
pub const DAILY_HALF_WIDTH: &str = "(){}\\$*=^&_+-\"%;:#'<>@|`";

use crate::pos::SYMBOL;

/// 記号の品詞 (id.def の番号) と、そのコスト。
pub(crate) fn symbol_id(c: u8) -> (u16, i32) {
    match c {
        b'.' => (2652, 0),
        b',' => (2658, 0),
        b'!' => (2645, 0),
        b'?' => (2648, 0),
        b'(' | b'[' => (2656, 0),
        b')' | b']' => (2655, 0),
        b'/' => (SYMBOL, 0),
        _ => (SYMBOL, 500),
    }
}

/// 記号 1 つの表記。half_width に入っていれば半角のまま。
pub fn symbol(c: u8, half_width: &str) -> char {
    let c = c as char;
    if half_width.contains(c) {
        return c;
    }
    match c {
        '.' => '。',
        ',' => '、',
        '[' => '「',
        ']' => '」',
        '/' => '・',
        '!'..='~' => char::from_u32(c as u32 + 0xFEE0).unwrap(),
        _ => c,
    }
}
