//! ローマ字の打鍵をかなに読む。読み方が 2 通りある所 (konna = こんな / こんあ) は、どちらも返して探索に任せる。

use crate::kana;
use std::collections::HashMap;
use std::sync::OnceLock;

/// 打鍵を 1 つ読んだ結果。
pub struct Step {
    pub kana: &'static [u8],
    pub end: usize,
    /// 読み方としてふつうでないときに足すコスト。
    pub cost: i32,
}

const MAX_KEYS: usize = 4;

/// つづり → (かな, Habits のコストの位置)。
type Table = HashMap<&'static [u8], (Vec<u8>, usize)>;

/// 表の中身。
fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let encode = |text| kana::encode(text).expect("ローマ字の表にかなでない文字");
        pairs().enumerate().map(|(n, (keys, text))| (keys.as_bytes(), (encode(text), n))).collect()
    })
}

/// つづりとかなの組を、表に書いた順に。
fn pairs() -> impl Iterator<Item = (&'static str, &'static str)> {
    SPELLINGS.lines().flat_map(|line| {
        let mut parts = line.split_whitespace();
        std::iter::from_fn(move || Some((parts.next()?, parts.next()?)))
    })
}

/// 打つ人のつづりの癖。使わないつづりほど高くし、そこを英語と見やすくする (読めなくはしない)。
#[derive(Clone, Debug)]
pub struct Habits {
    costs: Vec<i32>,
}

impl Default for Habits {
    fn default() -> Self {
        Habits { costs: vec![0; pairs().count()] }
    }
}

impl Habits {
    /// つづりのコストを変える。表に無いつづりなら false。
    pub fn set(&mut self, spelling: &str, cost: i32) -> bool {
        let found = table().get(spelling.as_bytes());
        found.inspect(|(_, n)| self.costs[*n] = cost).is_some()
    }
}

/// かな → 打鍵 (いちばん安いつづり。同じなら先に書いたもの)。
fn spellings(habits: &Habits) -> HashMap<&'static str, &'static str> {
    let mut out: HashMap<&str, (i32, &str)> = HashMap::new();
    for ((keys, text), &cost) in pairs().zip(&habits.costs) {
        let best = out.entry(text).or_insert((cost, keys));
        if cost < best.0 {
            *best = (cost, keys);
        }
    }
    out.into_iter().map(|(text, (_, keys))| (text, keys)).collect()
}

const N: &[u8] = &[kana::N];
const SMALL_TSU: &[u8] = &[0x23]; // っ

/// 位置 i からの読み方。fin は入力の終わりまで打ち終えているか (最後の n を ん と読むか)。
pub fn steps(keys: &[u8], i: usize, fin: bool, n_alone: i32, habits: &Habits, mut f: impl FnMut(Step)) {
    let t = table();
    for len in 1..=MAX_KEYS.min(keys.len() - i) {
        if let Some((k, n)) = t.get(&keys[i..i + len]) {
            f(Step { kana: k, end: i + len, cost: habits.costs[*n] });
        }
    }
    let c = keys[i];
    let next = keys.get(i + 1).copied();
    if c == b'n' {
        match next {
            Some(b'n') => {
                f(Step { kana: N, end: i + 2, cost: 0 });
                f(Step { kana: N, end: i + 1, cost: n_alone });
            }
            Some(b'\'') => f(Step { kana: N, end: i + 2, cost: 0 }),
            Some(b'a' | b'i' | b'u' | b'e' | b'o' | b'y') => {}
            None if !fin => {}
            _ => f(Step { kana: N, end: i + 1, cost: 0 }),
        }
    } else if c.is_ascii_lowercase() && !b"aiueon".contains(&c) && (next == Some(c) || (c == b't' && keys[i + 1..].starts_with(b"ch"))) {
        f(Step { kana: SMALL_TSU, end: i + 1, cost: 0 });
    }
}

/// いちばんふつうの読み方 1 つ。長い読み方を先に選び、nn は 2 つで ん とする。
pub fn longest(keys: &[u8], i: usize) -> Option<Step> {
    static PLAIN: OnceLock<Habits> = OnceLock::new();
    let mut best: Option<Step> = None;
    steps(keys, i, true, 1, PLAIN.get_or_init(Habits::default), |s| {
        if best.as_ref().is_none_or(|b| (s.cost, b.end) < (b.cost, s.end)) {
            best = Some(s);
        }
    });
    best
}

/// 打鍵を、ひらがなに直す (単語を足すときの読み)。かなで書いてあるものは、そのままひらがなにする。読めなければ None。
pub fn reading(text: &str) -> Option<String> {
    if !text.is_ascii() {
        let plain = |c: char| if ('ァ'..='ヶ').contains(&c) { char::from_u32(c as u32 - 0x60).unwrap() } else { c };
        return Some(text.chars().map(plain).collect()).filter(|t: &String| kana::encode(t).is_some());
    }
    let keys = text.to_ascii_lowercase().into_bytes();
    let (mut kana, mut i) = (Vec::new(), 0);
    while i < keys.len() {
        let step = longest(&keys, i)?;
        kana.extend_from_slice(step.kana);
        i = step.end;
    }
    Some(kana::hiragana(&kana))
}

/// 打ちかけのローマ字 pending を打ち続けると、ちょうどかな kana (1〜2 文字、っ が付けば 3 文字) になりうるか。kk は っ と次の子音。
pub fn may_begin(pending: &[u8], kana: &[u8]) -> bool {
    let tsu = kana::code('っ');
    if let ([a, b, ..], [first, rest @ ..]) = (pending, kana) {
        if a == b && *a != b'n' && Some(*first) == tsu {
            return may_begin(&pending[1..], rest);
        }
    }
    table().iter().any(|(k, (v, _))| k.starts_with(pending) && v.as_slice() == kana)
}

/// 打ちかけのローマ字 pending を打ち続けるとなりうるかな。短いもので始まる長いもの (き に対する きゃ) は出さない。
pub fn endings(pending: &[u8]) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = table().iter().filter(|(k, _)| k.starts_with(pending)).map(|(_, (v, _))| v.clone()).collect();
    if let ([a, b, ..], Some(tsu)) = (pending, kana::code('っ')) {
        if a == b && *a != b'n' {
            out.extend(endings(&pending[1..]).into_iter().map(|rest| [vec![tsu], rest].concat()));
        }
    }
    out.sort_unstable();
    out.dedup_by(|longer, shorter| longer.starts_with(shorter));
    out
}

/// 打ちかけのローマ字 (k、sh、n …) か。
pub fn is_pending(rest: &[u8]) -> bool {
    !rest.is_empty() && rest.len() < MAX_KEYS && table().keys().any(|k| k.len() > rest.len() && k.starts_with(rest))
}

const SPELLINGS: &str = "\
a あ i い u う e え o お
ka か ki き ku く ke け ko こ
sa さ shi し si し su す se せ so そ
ta た chi ち ti ち tsu つ tu つ te て to と
na な ni に nu ぬ ne ね no の
ha は hi ひ fu ふ hu ふ he へ ho ほ
ma ま mi み mu む me め mo も
ya や yu ゆ yo よ
ra ら ri り ru る re れ ro ろ
wa わ wo を
ga が gi ぎ gu ぐ ge げ go ご
za ざ ji じ zi じ zu ず ze ぜ zo ぞ
da だ di ぢ du づ de で do ど
ba ば bi び bu ぶ be べ bo ぼ
pa ぱ pi ぴ pu ぷ pe ぺ po ぽ
kya きゃ kyu きゅ kyo きょ kye きぇ kyi きぃ
sha しゃ shu しゅ sho しょ she しぇ sya しゃ syu しゅ syo しょ sye しぇ
cha ちゃ chu ちゅ cho ちょ che ちぇ tya ちゃ tyu ちゅ tyo ちょ tye ちぇ cya ちゃ cyu ちゅ cyo ちょ
nya にゃ nyu にゅ nyo にょ nye にぇ
hya ひゃ hyu ひゅ hyo ひょ hye ひぇ
mya みゃ myu みゅ myo みょ mye みぇ
rya りゃ ryu りゅ ryo りょ rye りぇ
gya ぎゃ gyu ぎゅ gyo ぎょ gye ぎぇ
ja じゃ ju じゅ jo じょ je じぇ zya じゃ zyu じゅ zyo じょ zye じぇ jya じゃ jyu じゅ jyo じょ
bya びゃ byu びゅ byo びょ bye びぇ
pya ぴゃ pyu ぴゅ pyo ぴょ pye ぴぇ
dya ぢゃ dyu ぢゅ dyo ぢょ
fa ふぁ fi ふぃ fe ふぇ fo ふぉ fyu ふゅ
va ゔぁ vi ゔぃ vu ゔ ve ゔぇ vo ゔぉ
wi うぃ we うぇ whi うぃ whe うぇ who うぉ
thi てぃ dhi でぃ thu てゅ dhu でゅ twu とぅ dwu どぅ
tsa つぁ tsi つぃ tse つぇ tso つぉ
kwa くぁ gwa ぐぁ
xa ぁ xi ぃ xu ぅ xe ぇ xo ぉ la ぁ li ぃ lu ぅ le ぇ lo ぉ
xya ゃ xyu ゅ xyo ょ lya ゃ lyu ゅ lyo ょ
xtu っ xtsu っ ltu っ ltsu っ xwa ゎ lwa ゎ
xn ん
- ー
";

/// かなを、その人の打ち方の打鍵に直す。直せない文字があれば None。
pub fn keys_for(text: &str, habits: &Habits) -> Option<String> {
    let table = spellings(habits);
    let chars: Vec<char> = text.chars().collect();
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if matches!(chars[i], 'っ' | 'ん') {
            parts.push(chars[i].to_string());
            i += 1;
            continue;
        }
        let two: String = chars[i..chars.len().min(i + 2)].iter().collect();
        let (keys, used) = match table.get(two.as_str()) {
            Some(k) if two.chars().count() == 2 => (*k, 2),
            _ => (*table.get(chars[i].to_string().as_str())?, 1),
        };
        parts.push(keys.into());
        i += used;
    }
    for i in (0..parts.len()).rev() {
        let next = parts.get(i + 1).and_then(|p| p.bytes().next());
        match parts[i].as_str() {
            "ん" => parts[i] = if next.is_none_or(|c| b"aiueoyn".contains(&c)) { "nn" } else { "n" }.into(),
            "っ" => {
                parts[i] = match next {
                    Some(b'c') => "t".into(),
                    Some(c) if c.is_ascii_lowercase() && !b"aiueon".contains(&c) => (c as char).to_string(),
                    _ => "xtu".into(),
                }
            }
            _ => {}
        }
    }
    Some(parts.concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endings_of_a_pending_consonant() {
        let kana = |p: &str| endings(p.as_bytes()).iter().map(|k| kana::hiragana(k)).collect::<Vec<_>>();
        let k = kana("k");
        assert!(["か", "き", "く", "け", "こ"].iter().all(|c| k.contains(&c.to_string())) && !k.contains(&"きゃ".into()), "{k:?}");
        assert!(kana("ky").contains(&"きゃ".into()));
        assert!(kana("kk").contains(&"っか".into()));
        for p in ["k", "sh", "tt", "n", "ts"] {
            assert!(endings(p.as_bytes()).iter().all(|k| may_begin(p.as_bytes(), k)), "{p}");
        }
    }
}
