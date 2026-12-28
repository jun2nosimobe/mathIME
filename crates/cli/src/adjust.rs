//! 基本の辞書のコストを、数学の文章と自分の表記に合わせる。

use std::collections::{BTreeMap, BTreeSet, HashMap};

/// 読み・表記・lid・rid → コスト
pub type Words = BTreeMap<(String, String, u16, u16), i64>;

/// 数学の文章に多い同音の語があるとき、出ない語を高くする上限。
const DEMOTE_MAX: f64 = 3000.0;
/// 比べる相手が、これだけ出ていなければ何もしない。
const DEMOTE_MIN: f64 = 5.0;
/// 回数の差がこれ倍までなら、同じくらい出るとみなして何もしない (解 と 開、極 と 曲)。
const DEMOTE_RATIO: f64 = 1.5;
/// 避ける表記を、好む表記よりこれだけ高くする。
const NOTATION_GAP: i64 = 500;

fn is_kanji(c: char) -> bool {
    matches!(c, '一'..='龥' | '々')
}

/// id.def の 1 行 (番号 品詞,…) の品詞の欄。
pub fn features(line: &str) -> Vec<String> {
    line.split_once(' ').map_or("", |x| x.1).split(',').map(str::to_string).collect()
}

fn major(feature: &str) -> &str {
    if feature == "接頭詞" { "名詞" } else { feature }
}

/// 数学の文章に出ない語を下げる (血 → 値 の後ろへ)。counts は「読み・表記・品詞・回数」の TSV。
pub fn demote(words: &mut Words, features: &[Vec<String>], counts: &str) -> usize {
    let mut total: HashMap<&str, f64> = HashMap::new();
    let mut same: HashMap<(&str, &str), Vec<(&str, f64)>> = HashMap::new();
    for line in counts.lines() {
        let p: Vec<&str> = line.split('\t').collect();
        let &[reading, text, pos, n] = p.as_slice() else { continue };
        let n: f64 = n.parse().unwrap_or(0.0);
        *total.entry(text).or_default() += n;
        let list = same.entry((reading, major(pos))).or_default();
        match list.iter_mut().find(|x| x.0 == text) {
            Some(x) => x.1 += n,
            None => list.push((text, n)),
        }
    }
    let mut changed = 0;
    for ((reading, text, lid, _), cost) in words.iter_mut() {
        if !text.contains(is_kanji) {
            continue;
        }
        let Some(rivals) = same.get(&(reading.as_str(), major(&features[*lid as usize][0]))) else { continue };
        let top = rivals.iter().filter(|x| x.0 != text).map(|x| x.1).fold(0.0, f64::max);
        let mine = total.get(text.as_str()).copied().unwrap_or(0.0);
        let ratio = (top + 1.0) / (mine + 1.0) / DEMOTE_RATIO;
        if top >= DEMOTE_MIN && ratio > 1.0 {
            *cost += (500.0 * ratio.ln()).min(DEMOTE_MAX) as i64;
            changed += 1;
        }
    }
    changed
}

/// 手で決めた、下げる語。「読み・表記・足すコスト」の TSV。コストの代わりに「消す」なら、候補にも出さない。
pub fn lower(words: &mut Words, rules: &str) -> Result<usize, String> {
    let mut changed = 0;
    for line in rules.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let p: Vec<&str> = line.split('\t').map(str::trim).collect();
        let error = || line.to_string();
        let &[reading, text, add] = p.as_slice() else { return Err(error()) };
        let key = |id| (reading.to_string(), text.to_string(), id, id);
        if add == "消す" {
            let before = words.len();
            words.retain(|(r, t, ..), _| (r.as_str(), t.as_str()) != (reading, text));
            changed += before - words.len();
            continue;
        }
        let add: i64 = add.parse().map_err(|_| error())?;
        words.range_mut(key(0)..=key(u16::MAX)).for_each(|(_, cost)| {
            *cost += add;
            changed += 1;
        });
    }
    Ok(changed)
}

/// 漢字で始まり、残りがかなの語を分ける (取って → 取, って)。
fn split_kanji(text: &str) -> Option<(&str, &str)> {
    let at = text.find(|c| !is_kanji(c) && c != 'ヶ').unwrap_or(text.len());
    (at > 0 && text[at..].chars().all(|c| matches!(c, 'ぁ'..='ん'))).then(|| text.split_at(at))
}

/// 表記の好み。好む表記と避ける表記は、品詞の番号もつながりのコストも違う (全て と すべて) ので、
/// 両方の項目を好む表記に持たせ、避ける表記はそれより必ず高くする。
pub fn prefer(words: &mut Words, features: &[Vec<String>], rules: &str) -> Result<usize, String> {
    // 漢字の部分 → (読み, 表記)
    let mut by_kanji: HashMap<String, BTreeSet<(String, String)>> = HashMap::new();
    for (reading, text, ..) in words.keys() {
        if let Some((kanji, _)) = split_kanji(text) {
            by_kanji.entry(kanji.into()).or_default().insert((reading.clone(), text.clone()));
        }
    }
    let ids = |words: &Words, reading: &str, text: &str| -> Vec<(u16, u16, i64)> {
        let key = |id| (reading.to_string(), text.to_string(), id, id);
        words.range(key(0)..=key(u16::MAX)).map(|((_, _, l, r), c)| (*l, *r, *c)).collect()
    };
    let mut changed = 0;
    for line in rules.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let p: Vec<&str> = line.split('\t').map(str::trim).collect();
        let &[good, bad, base, pos] = p.as_slice() else { return Err(format!("notation.tsv: {line}")) };
        let kanji_is_good = good != base;
        let word = if kanji_is_good { good } else { bad };
        let (kanji, tail) = split_kanji(word).ok_or_else(|| format!("notation.tsv: {line}"))?;
        let stem = base.strip_suffix(tail).ok_or_else(|| format!("notation.tsv: {line}"))?;
        let inflects = matches!(pos, "動詞" | "形容詞");
        // 活用する語は、最後のかな (取る の る) が変わる
        let fixed = if inflects { tail.char_indices().last().map_or("", |(i, _)| &tail[..i]) } else { tail };
        let kinds: BTreeSet<&str> = ids(words, base, word).iter().map(|x| features[x.0 as usize][4].as_str()).collect();
        let fits = |lid: u16| {
            let f = &features[lid as usize];
            if inflects { f[0] == pos && kinds.contains(f[4].as_str()) } else { matches!(f[0].as_str(), "名詞" | "副詞" | "接続詞") }
        };
        let class = |lid: u16| features[lid as usize][..6].to_vec();
        for (reading, text) in by_kanji.get(kanji).into_iter().flatten() {
            let end = &text[kanji.len()..];
            if !end.starts_with(fixed) || (!inflects && end != tail) || reading.strip_prefix(stem) != Some(end) {
                continue;
            }
            let mut sides = [ids(words, reading, text), ids(words, reading, reading)];
            sides.iter_mut().for_each(|s| s.retain(|x| fits(x.0)));
            let classes = sides.clone().map(|s| s.iter().map(|x| class(x.0)).collect::<BTreeSet<_>>());
            for c in classes[0].intersection(&classes[1]) {
                let mut both: BTreeMap<(u16, u16), i64> = BTreeMap::new();
                for &(l, r, cost) in sides.iter().flatten().filter(|x| class(x.0) == *c) {
                    let slot = both.entry((l, r)).or_insert(cost);
                    *slot = cost.min(*slot);
                }
                for (t, is_good) in [(text, kanji_is_good), (reading, !kanji_is_good)] {
                    for (&(l, r), &cost) in &both {
                        words.insert((reading.clone(), t.clone(), l, r), cost + if is_good { 0 } else { NOTATION_GAP });
                    }
                }
                changed += 1;
            }
        }
    }
    Ok(changed)
}

/// 漢字だけの形よりこれを超えて高い交ぜ書きは、辞書に入れない。小さければ、どちらもよく使う (子供・子ども)。3 割に当たる。
const PARTLY_KANA: i64 = 420;
/// 難しい漢字を避けたのではなく、ふだんからかなで書くもの。交ぜ書きとは見ない (先ほど・男女とも・ご覧・元気そう)。
const PLAIN_KANA: [&str; 21] = ["お", "ご", "ひと", "ほど", "ごろ", "ごと", "とも", "たち", "さま", "しだい", "じゅう", "ひとり", "いちばん", "たくさん", "いろいろ", "けっこう", "いったん", "いったい", "いっそう", "ふだん", "そう"];

/// 交ぜ書きの形でも残す語 (これを含む語も)。同じ読みの漢字は別の語で、元の漢字 (当籤・対癌) は辞書に無いものと、わざとかなで書くもの。
const KEPT: [&str; 3] = ["当せん", "対がん", "障がい"];

/// text が、漢字だけの full の 1 か所を ひらがなにした形なら、(ひらがな, 元の漢字)。漢字が残っていなければ None。
fn partly_kana<'a>(text: &'a str, full: &'a str) -> Option<(&'a str, &'a str)> {
    let kana = text.trim_matches(is_kanji);
    let (head, tail) = text.split_once(kana).filter(|_| !kana.is_empty() && kana.len() < text.len())?;
    let kanji = full.strip_prefix(head)?.strip_suffix(tail)?;
    (kana.chars().all(|c| matches!(c, 'ぁ'..='ん')) && full.chars().all(is_kanji)).then_some((kana, kanji))
}

/// 熟語の一部をひらがなにした交ぜ書き (急きょ・破たん) を消す。漢字だけの形 (急遽) の方がはっきり多く使われるときだけで、
/// 玉ねぎ・車いす のように交ぜ書きがふつうの語は残る。消した語と、漢字だけの形を返す。
pub fn drop_partly_kana(words: &mut Words, features: &[Vec<String>]) -> Vec<(String, String)> {
    let compound = |lid: u16| match &features[lid as usize][..2] {
        [major, minor] => major == "副詞" || major == "名詞" && !matches!(minor.as_str(), "固有名詞" | "接尾" | "非自立" | "代名詞" | "数"),
        _ => false,
    };
    // かなの所が、元の漢字の読みか (上の と 上野 を同じ語とみなさない)
    let reads = |kana: &str, kanji: &str| {
        let key = |id| (kana.to_string(), kanji.to_string(), id, id);
        !PLAIN_KANA.contains(&kana) && words.range(key(0)..=key(u16::MAX)).next().is_some()
    };
    let all: Vec<_> = words.iter().filter(|(k, _)| compound(k.2) && k.1.contains(is_kanji) && !KEPT.iter().any(|w| k.1.contains(w))).collect();
    let mut dropped = Vec::new();
    for same in all.chunk_by(|a, b| a.0 .0 == b.0 .0) {
        for (key, cost) in same {
            let full = same.iter().find(|(f, c)| *c + PARTLY_KANA < **cost && partly_kana(&key.1, &f.1).is_some_and(|(kana, kanji)| reads(kana, kanji)));
            dropped.extend(full.map(|f| ((*key).clone(), f.0 .1.clone())));
        }
    }
    for (key, _) in &dropped {
        words.remove(key);
    }
    dropped.into_iter().map(|(key, full)| (key.1, full)).collect()
}

/// 形容詞の語尾や「こ」に接尾が付いただけの、語でないもの (く見・な方・こ君) を消す。元の辞書に紛れていて、組 の候補に く見 が出ていた。
pub fn drop_endings(words: &mut Words, features: &[Vec<String>]) -> usize {
    let before = words.len();
    words.retain(|(_, text, lid, rid), _| {
        let (left, right) = (&features[*lid as usize], &features[*rid as usize]);
        let mut chars = text.chars();
        let (first, second) = (chars.next(), chars.next());
        let ending = left.get(5).is_some_and(|f| f == "ガル接続") && first.is_some_and(|c| "くすなう".contains(c)) || left[0] == "名詞" && left.last().is_some_and(|f| f == "こ") && first == Some('こ');
        !(ending && second.is_some_and(is_kanji) && right.get(1).is_some_and(|f| f == "接尾"))
    });
    before - words.len()
}

/// 同じ読みに名詞が無い記号のコスト (同じ読みの語の中でいちばん安いものとの差)。
const SYMBOL_ALONE: i64 = 4000;
/// 同じ読みの語がまったく無い記号のコスト。
const SYMBOL_NEW: i64 = 6000;

/// 記号 (α や →) を、同じ読みの名詞のすぐ後ろの候補として足す。rules は「読み・記号・下げ幅」の TSV。
/// 記号はその名詞と同じ品詞で、コストは名詞より 下げ幅 (書かなければ 1) と並び順だけ高い。
/// 変換の一番は変わらず、候補の中で名詞の後ろに並ぶ。名詞が無ければ名詞の品詞で、ほかの語より高くする。
pub fn symbols(words: &mut Words, features: &[Vec<String>], noun: u16, rules: &str) -> Result<usize, String> {
    let mut order: HashMap<String, i64> = HashMap::new();
    let mut added: BTreeSet<(String, String)> = BTreeSet::new();
    for line in rules.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let p: Vec<&str> = line.split('\t').map(str::trim).collect();
        let (reading, symbol, offset) = match p[..] {
            [reading, symbol] => (reading, symbol, 1),
            [reading, symbol, offset] => (reading, symbol, offset.parse().map_err(|_| format!("symbols.tsv: {line}"))?),
            _ => return Err(format!("symbols.tsv: {line}")),
        };
        let same = words.range((reading.to_string(), String::new(), 0, 0)..).take_while(|(k, _)| k.0 == reading);
        let (mut cheapest, mut nominal) = (None::<i64>, None::<(i64, u16, u16)>);
        for ((_, text, lid, rid), &cost) in same {
            if added.contains(&(reading.to_string(), text.clone())) {
                continue;
            }
            cheapest = Some(cheapest.map_or(cost, |c| c.min(cost)));
            if features[*lid as usize][0] == "名詞" && nominal.is_none_or(|n| cost < n.0) {
                nominal = Some((cost, *lid, *rid));
            }
        }
        let (base, lid, rid) = match (nominal, cheapest) {
            (Some(n), _) => n,
            (None, Some(c)) => (c + SYMBOL_ALONE, noun, noun),
            (None, None) => (SYMBOL_NEW, noun, noun),
        };
        let n = order.entry(reading.to_string()).or_default();
        *n += 1;
        words.insert((reading.into(), symbol.into(), lid, rid), base + offset + *n - 1);
        added.insert((reading.into(), symbol.into()));
    }
    Ok(added.len())
}

/// かなの読みから出る数字 (に → 2、いちじ → 1次) に足すコストと、漢数字 1 字 (二・五) から引くコスト。
/// 元の辞書では 2 が 二 よりずっと安く、助詞の に や 後 が数字になり (カテゴリー5、変数2つ|いて)、二回 も 2回 になっていた。
/// 数学のモードでは、数字は数字のキーで打つ (評価の文の 55 件すべて) ので、かなからは漢数字を先に出す。数字も候補には残る。
const DIGIT: i64 = 5000;
const KANJI_DIGIT: i64 = 2500;
/// 漢数字の品詞 (名詞,数)。
const NUMERAL: u16 = 2046;

pub fn digits(best: &mut Words) -> usize {
    let mut count = 0;
    for ((_, text, lid, _), cost) in best.iter_mut() {
        if text.bytes().any(|c| c.is_ascii_digit()) {
            *cost = (*cost + DIGIT).min(i16::MAX as i64);
            count += 1;
        } else if *lid == NUMERAL && text.chars().count() == 1 && "一二三四五六七八九".contains(text.as_str()) {
            *cost = (*cost - KANJI_DIGIT).max(0);
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_bare_endings() {
        let features: Vec<Vec<String>> = ["形容詞,自立,*,*,形容詞・アウオ段,ガル接続,*", "名詞,接尾,一般,*,*,*,*", "名詞,一般,*,*,*,*,こ"].map(|f| f.split(',').map(str::to_string).collect()).to_vec();
        let mut words: Words = [("くみ", "く見", 0, 1), ("こくん", "こ君", 2, 1), ("かよわ", "か弱", 0, 0), ("くろ", "黒", 0, 0), ("ひろめ", "広め", 0, 1)]
            .map(|(r, t, lid, rid)| ((r.to_string(), t.to_string(), lid, rid), 100))
            .into();
        assert_eq!(drop_endings(&mut words, &features), 2);
        assert!(!words.keys().any(|k| k.1 == "く見" || k.1 == "こ君"));
    }

    #[test]
    fn drops_partly_kana_compounds() {
        let features: Vec<Vec<String>> = ["名詞,一般", "名詞,固有名詞", "副詞,一般"].map(|f| f.split(',').map(str::to_string).collect()).to_vec();
        let mut words: Words = [
            ("きゅうきょ", "急遽", 2, 3500), ("きゅうきょ", "急きょ", 2, 4300), ("きょ", "遽", 0, 9000),
            // どちらもよく使う・交ぜ書きの方がふつう
            ("こども", "子供", 0, 3260), ("こども", "子ども", 0, 3228), ("ども", "供", 0, 5000),
            ("たまねぎ", "玉葱", 0, 6000), ("たまねぎ", "玉ねぎ", 0, 4500), ("ねぎ", "葱", 0, 5700),
            // 残すと決めた語
            ("とうせん", "当選", 0, 4125), ("とうせん", "当せん", 0, 6095), ("せん", "選", 0, 5000),
            // 元の漢字の読みでない・人名・ふだんからかなで書くもの
            ("うえの", "上野", 0, 100), ("うえの", "上の", 0, 2000),
            ("あきこ", "亜紀子", 1, 100), ("あきこ", "あき子", 1, 2000), ("あき", "亜紀", 1, 100),
            ("さきほど", "先程", 0, 100), ("さきほど", "先ほど", 0, 2000), ("ほど", "程", 0, 100),
        ]
        .into_iter()
        .map(|(r, t, id, cost)| ((r.to_string(), t.to_string(), id, id), cost))
        .collect();
        let before = words.len();
        assert_eq!(drop_partly_kana(&mut words, &features), [("急きょ".to_string(), "急遽".to_string())]);
        assert_eq!(words.len(), before - 1);
    }
}
