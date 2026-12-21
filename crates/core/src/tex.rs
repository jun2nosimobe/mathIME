//! 打鍵の中の TeX の範囲。

/// `$` から数式の終わりまで。閉じていなければ残り全部。
pub(crate) fn math_end(keys: &[u8], i: usize) -> (usize, bool) {
    let mark = if keys[i..].starts_with(b"$$") { 2 } else { 1 };
    let mut j = i + mark;
    while j < keys.len() {
        match keys[j] {
            b'\\' => j += 2,
            b'$' if mark == 1 => return (j + 1, true),
            b'$' if keys[j..].starts_with(b"$$") => return (j + 2, true),
            _ => j += 1,
        }
    }
    (keys.len(), false)
}

/// `\frac{a}{b}` のように、命令と続く波括弧の終わりまで。波括弧が閉じていなければ残り全部。
pub(crate) fn command_end(keys: &[u8], i: usize) -> usize {
    let mut j = i + 1;
    while keys.get(j).is_some_and(u8::is_ascii_alphabetic) {
        j += 1;
    }
    if j == i + 1 {
        return (i + 2).min(keys.len());
    }
    while keys.get(j) == Some(&b'{') {
        let mut depth = 0;
        loop {
            match keys.get(j) {
                None => return keys.len(),
                // \{ と \} は、文字としての波括弧
                Some(b'\\') => j += 1,
                Some(b'{') => depth += 1,
                Some(b'}') => depth -= 1,
                _ => {}
            }
            j += 1;
            if depth == 0 {
                break;
            }
        }
    }
    j
}

/// 打ちかけの数式 (閉じていない `$` や波括弧) か。この中の空白は、数式の一部。
pub(crate) fn is_open(text: &str) -> bool {
    if !text.starts_with('$') {
        // \{ と \} は、文字としての波括弧
        let plain = text.replace("\\{", "").replace("\\}", "");
        return plain.matches('{').count() > plain.matches('}').count();
    }
    let mark = if text.starts_with("$$") { "$$" } else { "$" };
    text.len() < mark.len() * 2 || !text.ends_with(mark) || text.ends_with("\\$")
}
