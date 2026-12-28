//! 数学のモードだけの規則。日常のモード (`Engine::math` が None) では、どれも使わない。
//!
//! - `$…$` と `\命令` を TeX の 1 語にする。数を表す式は、数の後ろとしてもつなぐ (`$1$つ目`、`$n$個`)。
//!   日常のモードでは、`$` と `\` はただの記号。
//! - 1 字だけの小文字を、数の後ろとしてもつなぐ (`p進`、`n個`)。
//! - 記号の隣の 1 字だけの母音を、式の文字と見る (`a=b`)。
//! - `n-` の n を英字と見る (`n-次元`)。式の後ろに空白を置いた助詞を、英単語と見ない (`$x$ to $y$`)。
//! - 式のすぐ後ろの ka を、化 でなく か と読む (`$0$か$1$`)。
//! - 修飾付きの語 (`etale` → étale、settings/accents.tsv)。
//!
//! ほかの規則 (日本語と英語を混ぜる格子、記号、伸ばし棒) は、どちらのモードでも同じ。
//! 係数は weights.rs の `MathWeights`。

use crate::accents::Accents;
use crate::engine::{Engine, Kind};
use crate::names::Names;
use crate::near::{at, is_vowel, starts};
use crate::pos::{NOUN, NUMBER, SYMBOL};
use crate::romaji;
use crate::tex::{command_end, math_end};
use crate::weights::MathWeights;
use crate::words::{Arc, Note, Surface};
use std::sync::LazyLock;

/// 数学のモードの規則に要るもの。
#[derive(Default)]
pub struct Math {
    pub weights: MathWeights,
    pub accents: Accents,
    /// 予測で先に出す名前。
    pub names: Names,
}

/// 日常のモードの、修飾付きの語の表 (空)。
static NO_ACCENTS: LazyLock<Accents> = LazyLock::new(Accents::default);

static NO_NAMES: LazyLock<Names> = LazyLock::new(Names::default);

/// 英単語にも見える助詞。
const PARTICLES: &[&[u8]] = &[b"to", b"no", b"ni", b"ga", b"ha", b"wo", b"de", b"ka", b"mo", b"ya"];

/// 隣にあれば、1 字だけの母音を式の文字と見る記号 (a=b、x_i、[a,b])。
const OPERATORS: &[u8] = b"=<>+*/^_&|'[]{}:";

impl Engine {
    /// 修飾付きの語の表。日常のモードでは空。
    pub fn accents(&self) -> &Accents {
        self.math.as_ref().map_or(&NO_ACCENTS, |m| &m.accents)
    }

    /// 予測で先に出す名前。日常のモードでは空。
    pub(crate) fn names(&self) -> &Names {
        self.math.as_ref().map_or(&NO_NAMES, |m| &m.names)
    }

    /// 位置 i の `$` か `\` から始まる TeX を並べる。TeX でなければ false (ほかの記号と同じに読む)。
    pub(crate) fn tex(&self, math: &Math, keys: &[u8], i: usize, limit: usize, out: &mut Vec<Arc>) -> bool {
        let mut push = |end: usize, cost: i32, lid: u16, rid: u16, kind: Kind, surface: Surface, note: Note| {
            if end <= limit {
                out.push(Arc { end: end as u32, cost, lid, rid, kind, surface, id: 0, note });
            }
        };
        match keys[i] {
            b'$' => {
                let (end, closed) = math_end(keys, i);
                // 数を表す式の後ろは、数の後ろと同じにもつなぐ ($1$つ目、$n$個)。前は、ほかの式と同じ
                if let Some(cost) = count(&math.weights, &keys[i..end]) {
                    push(end, cost, NOUN, NUMBER, Kind::Tex, Surface::Raw, Note::Count);
                }
                push(end, 0, NOUN, NOUN, Kind::Tex, Surface::Raw, Note::Math);
                if !closed {
                    push(i + 1, math.weights.open_math, SYMBOL, SYMBOL, Kind::Symbol, Surface::Symbol, Note::Symbol);
                }
                true
            }
            b'\\' => {
                push(command_end(keys, i), 0, NOUN, NOUN, Kind::Tex, Surface::Raw, Note::Math);
                true
            }
            _ => false,
        }
    }
}

/// 式を数と見るコスト。等式や関係の式は、数ではない。
fn count(w: &MathWeights, math: &[u8]) -> Option<i32> {
    let inner = math.strip_prefix(b"$")?.strip_suffix(b"$").unwrap_or(&math[1..]);
    if !inner.is_empty() && inner.iter().all(|c| c.is_ascii_digit() || *c == b'.') {
        return Some(w.digits);
    }
    let plain = !inner.is_empty() && inner.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"+-^_{}() ".contains(c));
    plain.then_some(w.letters)
}

impl Math {
    /// 式のすぐ後ろに置くときに足すコスト。`$0$ka$1$` は $0$化$1$ でなく $0$か$1$ (文章では、式の後ろの 化 は見つからなかった)。
    pub(crate) fn after_math(&self, arc: &Arc, typed: &[u8], text: impl Fn() -> String) -> i32 {
        if arc.kind == Kind::Japanese && typed == b"ka" && text() == "化" { self.weights.math_ka } else { 0 }
    }

    /// 隣の打鍵から、英字のつもりで打ったと見るか (`n-`)。
    pub(crate) fn favours(&self, keys: &[u8], i: usize, j: usize) -> bool {
        self.weights.lone_n && lone_n(keys, i, j)
    }

    /// 英字のつもりで打ったとは見ないか (式の後ろの助詞)。
    pub(crate) fn disfavours(&self, keys: &[u8], i: usize, j: usize) -> bool {
        self.weights.particles && particle(keys, i, j)
    }
}

/// `-` の前の、1 字だけの n。ん ではなく英字。
/// `n-zigenn` → n-次元
fn lone_n(keys: &[u8], i: usize, j: usize) -> bool {
    starts(keys, i) && &keys[i..j] == b"n" && keys.get(j) == Some(&b'-')
}

/// 数式の後ろに、空白で区切って打った助詞。英単語とは見ない。
/// `$x$ to $y$` → $x$ と $y$
fn particle(keys: &[u8], i: usize, j: usize) -> bool {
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
