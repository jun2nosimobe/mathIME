//! かなと、辞書の中で使う 1 バイトの番号 (ぁ = 1 … ゖ = 86、ー = 87) の変換。

pub const LONG: u8 = 87;
/// ん
pub const N: u8 = 0x53;

pub fn code(c: char) -> Option<u8> {
    match c {
        'ぁ'..='ゖ' => Some((c as u32 - 0x3040) as u8),
        'ー' => Some(LONG),
        _ => None,
    }
}

pub fn encode(text: &str) -> Option<Vec<u8>> {
    text.chars().map(code).collect()
}

pub fn hiragana(codes: &[u8]) -> String {
    codes.iter().map(|&c| if c == LONG { 'ー' } else { char::from_u32(0x3040 + c as u32).unwrap() }).collect()
}

pub fn katakana(codes: &[u8]) -> String {
    codes.iter().map(|&c| if c == LONG { 'ー' } else { char::from_u32(0x30A0 + c as u32).unwrap() }).collect()
}
