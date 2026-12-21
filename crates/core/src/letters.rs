//! 英語らしい文字の並びか。辞書に無い英字の列に、直前の 3 文字から見た起こりやすさでコストを付ける。

/// 文字の種類: a〜z と、語の切れ目。
const KINDS: usize = 27;
const EDGE: usize = 26;

/// −500·ln p (直前の 3 文字 → 次の文字)。
pub struct Letters {
    costs: Vec<u16>,
}

/// 直前の 3 文字。
#[derive(Clone, Copy)]
pub struct Before(usize);

pub const START: Before = Before((EDGE * KINDS + EDGE) * KINDS + EDGE);

fn kind(c: u8) -> usize {
    if c.is_ascii_alphabetic() { (c.to_ascii_lowercase() - b'a') as usize } else { EDGE }
}

impl Letters {
    /// 英語の辞書の語から数える。長い並びほど重く、見たことの無い並びは短い並びで補う。
    pub fn new<'a>(words: impl Iterator<Item = &'a str>) -> Letters {
        // 直前の n 文字 (n = 0〜3) ごとの数
        let mut counts: Vec<Vec<f32>> = (1..=4).map(|n| vec![0.0; KINDS.pow(n)]).collect();
        for word in words {
            let mut before = START.0;
            for k in word.bytes().map(kind).chain([EDGE]) {
                let at = before * KINDS + k;
                counts.iter_mut().for_each(|c| {
                    let n = c.len();
                    c[at % n] += 1.0;
                });
                before = at % KINDS.pow(3);
            }
        }
        let mut lower = vec![1.0 / KINDS as f32; KINDS];
        for c in &counts {
            // 直前の文字の並びを見た回数が多いほど、その数を信じる (Witten–Bell)
            let mut p = vec![0.0; c.len()];
            for (row, (from, to)) in c.chunks(KINDS).zip(p.chunks_mut(KINDS)).enumerate() {
                let (sum, kinds) = (from.iter().sum::<f32>(), from.iter().filter(|x| **x > 0.0).count().max(1) as f32);
                for k in 0..KINDS {
                    to[k] = (from[k] + kinds * lower[(row * KINDS + k) % lower.len()]) / (sum + kinds);
                }
            }
            lower = p;
        }
        Letters { costs: lower.iter().map(|p| (-500.0 * p.max(1e-9).ln()) as u16).collect() }
    }

    /// 次の文字のコストと、そこまで進んだ状態。
    pub fn next(&self, before: Before, c: u8) -> (i32, Before) {
        let at = before.0 * KINDS + kind(c);
        (self.costs[at] as i32, Before(at % KINDS.pow(3)))
    }

    /// そこで語が終わるコスト。
    pub fn end(&self, before: Before) -> i32 {
        self.costs[before.0 * KINDS + EDGE] as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unseen_english_is_cheaper_than_romaji() {
        let letters = Letters::new(["gather", "other", "rather", "mother", "strong", "longer"].into_iter());
        let cost = |word: &str| {
            let (sum, last) = word.bytes().fold((0, START), |(sum, before), c| {
                let (cost, next) = letters.next(before, c);
                (sum + cost, next)
            });
            sum + letters.end(last)
        };
        assert!(cost("together") < cost("tokuseru"));
        assert_eq!(cost("Mother"), cost("mother"));
    }
}
