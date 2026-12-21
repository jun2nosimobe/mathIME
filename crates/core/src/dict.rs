//! 基本の辞書。1 つのバイト列にすべて入っていて、書き換えない。ファイルをメモリに割り付けたまま使えるので、
//! 実際に見た所だけが読み込まれ、動かしている間のメモリはほとんど増えない。
//!
//! 中身 (4 バイト境界に並べる): 見出し (u32 の列) → 日本語の木 → 英語の木 → 語の文字列 → 品詞の種類 → つながりの表 → 語の組。
//! 木は幅優先の順に番号を付け、子は連続して並ぶ。だから子の範囲は「自分の最初の子」から「次の節の最初の子」まで。
//! 日本語の語のうち、表記が読みそのもの (ひらがな) か、読みをカタカナにしただけの語は、表記を持たない。
//! 語の長さの所に印を置き、表記は木を根までたどって読みから作る (語の 3 分の 1、文字列の半分ほど)。

use std::borrow::Cow;

use crate::kana;

const MAGIC: u32 = 0x3344_4B4D; // "MKD3"
/// 見出しの u32 の数。
const HEADER: usize = 28;


/// 表記を持たない語の印 (Entry の len に置く)。ひらがなだけ (link の「かなの語」に当たる)。
const HIRAGANA: u16 = u16::MAX;
/// ひらがなだが ゔ・ゕ・ゖ を含む (かなの語とはみなさない)。
const HIRAGANA_RARE: u16 = u16::MAX - 1;
const KATAKANA: u16 = u16::MAX - 2;
/// 表記を持たない語の番号は、ここから振る (文字列の位置と重ならない)。
const FIRST_SHARED: u32 = 1 << 31;

/// 表記が読みから作れるなら、その印。
fn derived(text: &str, key: &[u8]) -> Option<u16> {
    if text == kana::hiragana(key) {
        Some(if key.iter().all(|&c| c <= kana::N || c == kana::LONG) { HIRAGANA } else { HIRAGANA_RARE })
    } else if text == kana::katakana(key) {
        Some(KATAKANA)
    } else {
        None
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Entry {
    text: u32,
    len: u16,
    pub cost: i16,
    pub lid: u16,
    pub rid: u16,
}

#[derive(Clone, Copy)]
struct TrieAt {
    nodes: usize,
    first_child: usize,
    entry_start: usize,
    labels: usize,
    entries: usize,
    entry_count: usize,
}

pub struct Dict {
    data: Box<dyn AsRef<[u8]> + Send + Sync>,
    japanese: TrieAt,
    english: TrieAt,
    texts: (usize, usize),
    classes: usize,
    matrix: usize,
    pairs: (usize, usize),
    pub ids: usize,
    /// 語の組の中で、数式・数字・英字を表す番号。
    pub marks: Marks,
}

/// 数式・数字・英字を、1 つの語とみなしたときの番号。
#[derive(Clone, Copy, Debug, Default)]
pub struct Marks {
    pub tex: u32,
    pub number: u32,
    pub english: u32,
    /// 前の語がこれの組がある語は、組を見るときに飛ばす。
    pub skip: u32,
}

/// 続きやすい語の組。番号の順に並べる。
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Pair {
    next: u32,
    prev: u32,
    /// 安くする分。
    bonus: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Japanese,
    English,
}

/// 辞書を作るときの 1 語。日本語の読みはかな、英語の読みは小文字の英字。
pub struct SourceEntry {
    pub reading: String,
    pub text: String,
    pub cost: i16,
    pub lid: u16,
    pub rid: u16,
}

pub struct DictSource {
    pub japanese: Vec<SourceEntry>,
    pub english: Vec<SourceEntry>,
    /// 品詞の番号ごとの種類。
    pub classes: Vec<u8>,
    /// つながりのコスト。前の語の rid × ids + 次の語の lid。
    pub matrix: Vec<i16>,
    /// 続きやすい語の組 (前の語、次の語、安くする分)。前の語が数式・数字・英字なら $・0・A。
    /// 前の語を = にすると、その語は飛ばして見る (事 のように、かなでも書く語)。
    pub pairs: Vec<(String, String, u16)>,
}

impl DictSource {
    pub fn build(&self) -> Result<Vec<u8>, String> {
        let ids = self.classes.len();
        if self.matrix.len() != ids * ids {
            return Err(format!("つながりの表の大きさが合いません ({} ≠ {ids}²)", self.matrix.len()));
        }
        // 表記を持たない語: どの日本語の語でも読みから作れて、英語には無い表記
        let mut keys = Vec::with_capacity(self.japanese.len());
        let mut stored = std::collections::HashSet::new();
        for e in &self.japanese {
            let key = kana::encode(&e.reading).ok_or_else(|| format!("読みがかなでない: {}", e.reading))?;
            if derived(&e.text, &key).is_none() {
                stored.insert(e.text.as_str());
            }
            keys.push(key);
        }
        stored.extend(self.english.iter().map(|e| e.text.as_str()));
        let mut texts = Texts::default();
        for e in self.japanese.iter().filter(|e| !stored.contains(e.text.as_str())) {
            let next = FIRST_SHARED + texts.shared.len() as u32;
            texts.shared.entry(e.text.clone()).or_insert(next);
        }
        let mut body = Vec::new();
        let mut header = vec![MAGIC, 0, ids as u32];
        for (lang, source) in [(Lang::Japanese, &self.japanese), (Lang::English, &self.english)] {
            let mut items = Vec::with_capacity(source.len());
            for (n, e) in source.iter().enumerate() {
                let key = match lang {
                    Lang::Japanese => keys[n].clone(),
                    Lang::English => e.reading.as_bytes().to_vec(),
                };
                if key.is_empty() || e.lid as usize >= ids || e.rid as usize >= ids || e.text.len() >= KATAKANA as usize {
                    return Err(format!("入れられない語: {} {}", e.reading, e.text));
                }
                let (text, len) = match texts.shared.get(&e.text) {
                    Some(&id) => (id, derived(&e.text, &key).unwrap()),
                    None => texts.add(&e.text),
                };
                items.push((key, Entry { text, len, cost: e.cost, lid: e.lid, rid: e.rid }));
            }
            items.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cost.cmp(&b.1.cost)));
            write_trie(&items, &mut body, &mut header);
        }
        let marks = ["$", "0", "A", "="].map(|m| texts.id(m));
        let mut pairs: Vec<Pair> = self.pairs.iter().map(|(prev, next, bonus)| Pair { next: texts.id(next), prev: texts.id(prev), bonus: *bonus as u32 }).collect();
        pairs.sort_by_key(|p| (p.next, p.prev));
        header.extend([body.len() as u32, texts.bytes.len() as u32]);
        body.extend(&texts.bytes);
        pad(&mut body);
        header.push(body.len() as u32);
        body.extend(&self.classes);
        pad(&mut body);
        header.push(body.len() as u32);
        // 探索は「次の語を決めて、前の語をいくつも試す」ので、次の語ごとにまとめて並べる
        for lid in 0..ids {
            for rid in 0..ids {
                body.extend(self.matrix[rid * ids + lid].to_le_bytes());
            }
        }
        pad(&mut body);
        header.push(body.len() as u32);
        header.push(pairs.len() as u32);
        body.extend(bytemuck::cast_slice::<Pair, u8>(&pairs));
        header.extend(marks);
        header[1] = body.len() as u32;
        assert!(header.len() <= HEADER);
        header.resize(HEADER, 0);
        let mut out = Vec::with_capacity(header.len() * 4 + body.len());
        for h in &header {
            out.extend(h.to_le_bytes());
        }
        out.extend(body);
        Ok(out)
    }
}

/// 語の文字列。始まりの位置を、その語の番号としても使う (0 は「無い」)。表記を持たない語の番号は shared に置く。
struct Texts {
    bytes: Vec<u8>,
    seen: std::collections::HashMap<String, u32>,
    shared: std::collections::HashMap<String, u32>,
}

impl Default for Texts {
    fn default() -> Self {
        Texts { bytes: vec![0], seen: Default::default(), shared: Default::default() }
    }
}

impl Texts {
    /// 語の番号。同じ表記なら同じ。
    fn id(&mut self, text: &str) -> u32 {
        match self.shared.get(text) {
            Some(&id) => id,
            None => self.add(text).0,
        }
    }

    fn add(&mut self, text: &str) -> (u32, u16) {
        let at = *self.seen.entry(text.to_string()).or_insert_with(|| {
            let at = self.bytes.len() as u32;
            self.bytes.extend(text.as_bytes());
            at
        });
        (at, text.len() as u16)
    }
}

fn pad(body: &mut Vec<u8>) {
    while !body.len().is_multiple_of(4) {
        body.push(0);
    }
}

fn write_trie(items: &[(Vec<u8>, Entry)], body: &mut Vec<u8>, header: &mut Vec<u32>) {
    let (mut first_child, mut entry_start, mut labels) = (Vec::new(), Vec::new(), vec![0u8]);
    let mut entries: Vec<Entry> = Vec::with_capacity(items.len());
    let mut queue = vec![(0usize, items.len(), 0usize)];
    let mut at = 0;
    while at < queue.len() {
        let (mut lo, hi, depth) = queue[at];
        entry_start.push(entries.len() as u32);
        while lo < hi && items[lo].0.len() == depth {
            entries.push(items[lo].1);
            lo += 1;
        }
        first_child.push(queue.len() as u32);
        while lo < hi {
            let label = items[lo].0[depth];
            let end = lo + items[lo..hi].partition_point(|x| x.0[depth] == label);
            labels.push(label);
            queue.push((lo, end, depth + 1));
            lo = end;
        }
        at += 1;
    }
    first_child.push(queue.len() as u32);
    entry_start.push(entries.len() as u32);
    header.push(queue.len() as u32);
    header.push(body.len() as u32);
    body.extend(bytemuck::cast_slice::<u32, u8>(&first_child));
    header.push(body.len() as u32);
    body.extend(bytemuck::cast_slice::<u32, u8>(&entry_start));
    header.push(body.len() as u32);
    body.extend(&labels);
    pad(body);
    header.push(body.len() as u32);
    header.push(entries.len() as u32);
    body.extend(bytemuck::cast_slice::<Entry, u8>(&entries));
}

impl Dict {
    /// バイト列を写して使う。
    pub fn from_bytes(bytes: &[u8]) -> Result<Dict, String> {
        struct Copied(Vec<u32>, usize);
        impl AsRef<[u8]> for Copied {
            fn as_ref(&self) -> &[u8] {
                &bytemuck::cast_slice(&self.0)[..self.1]
            }
        }
        let mut data = vec![0u32; bytes.len().div_ceil(4)];
        bytemuck::cast_slice_mut::<u32, u8>(&mut data)[..bytes.len()].copy_from_slice(bytes);
        Dict::new(Copied(data, bytes.len()))
    }

    /// バイト列を写さずに使う。4 バイト境界から始まっていること。
    pub fn new(data: impl AsRef<[u8]> + Send + Sync + 'static) -> Result<Dict, String> {
        let bytes = data.as_ref();
        if bytes.len() < HEADER * 4 || bytes.len() % 4 != 0 {
            return Err("辞書のファイルが短すぎます".into());
        }
        let h: &[u32] = bytemuck::try_cast_slice(&bytes[..HEADER * 4]).map_err(|_| "辞書の置き場所が 4 バイト境界から始まっていません")?;
        let h: Vec<usize> = h.iter().map(|&x| x as usize).collect();
        if h[0] != MAGIC as usize {
            return Err("mathkeyboard の辞書ではないか、古い形です".into());
        }
        if h[1] + HEADER * 4 != bytes.len() {
            return Err("辞書のファイルが途中で切れています".into());
        }
        let at = |x: usize| x + HEADER * 4;
        let trie = |h: &[usize]| TrieAt {
            nodes: h[0],
            first_child: at(h[1]),
            entry_start: at(h[2]),
            labels: at(h[3]),
            entries: at(h[4]),
            entry_count: h[5],
        };
        Ok(Dict {
            ids: h[2],
            japanese: trie(&h[3..9]),
            english: trie(&h[9..15]),
            texts: (at(h[15]), h[16]),
            classes: at(h[17]),
            matrix: at(h[18]),
            pairs: (at(h[19]), h[20]),
            marks: Marks { tex: h[21] as u32, number: h[22] as u32, english: h[23] as u32, skip: h[24] as u32 },
            data: Box::new(data),
        })
    }

    fn bytes(&self) -> &[u8] {
        (*self.data).as_ref()
    }

    fn words(&self, at: usize, count: usize) -> &[u32] {
        bytemuck::cast_slice(&self.bytes()[at..at + count * 4])
    }

    pub fn trie(&self, lang: Lang) -> Trie<'_> {
        let t = match lang {
            Lang::Japanese => self.japanese,
            Lang::English => self.english,
        };
        Trie {
            first_child: self.words(t.first_child, t.nodes + 1),
            entry_start: self.words(t.entry_start, t.nodes + 1),
            labels: &self.bytes()[t.labels..t.labels + t.nodes],
            entries: bytemuck::cast_slice(&self.bytes()[t.entries..t.entries + t.entry_count * size_of::<Entry>()]),
        }
    }

    /// 表記を持つ語 (英語の語はすべて) の表記。日本語の語は japanese_text を使う。
    pub fn text(&self, e: &Entry) -> &str {
        if e.hiragana_only().is_some() {
            return "";
        }
        let at = self.texts.0 + e.text as usize;
        std::str::from_utf8(&self.bytes()[at..at + e.len as usize]).unwrap_or("")
    }

    /// 日本語の index 番目の語の表記。表記を持たない語は、木を根までたどって読みから作る。
    pub fn japanese_text(&self, index: u32) -> Cow<'_, str> {
        let trie = self.trie(Lang::Japanese);
        let e = &trie.entries[index as usize];
        let Some(_) = e.hiragana_only() else {
            return Cow::Borrowed(self.text(e));
        };
        let key = trie.reading(index);
        Cow::Owned(if e.len == KATAKANA { kana::katakana(&key) } else { kana::hiragana(&key) })
    }

    /// この語が次に来ると安くなる組。
    pub fn pairs(&self, next: u32) -> &[Pair] {
        let all: &[Pair] = bytemuck::cast_slice(&self.bytes()[self.pairs.0..self.pairs.0 + self.pairs.1 * size_of::<Pair>()]);
        let from = all.partition_point(|p| p.next < next);
        &all[from..from + all[from..].partition_point(|p| p.next == next)]
    }

    pub fn class(&self, id: u16) -> u8 {
        self.bytes()[self.classes + id as usize]
    }

    /// 次の語が lid のときの、前の語の rid ごとのコスト。
    pub fn connections(&self, lid: u16) -> &[i16] {
        let at = self.matrix + lid as usize * self.ids * 2;
        bytemuck::cast_slice(&self.bytes()[at..at + self.ids * 2])
    }
}

/// 前の語が prev のときに安くする分。
pub fn bonus(pairs: &[Pair], prev: u32) -> i32 {
    pairs.binary_search_by_key(&prev, |p| p.prev).map_or(0, |i| pairs[i].bonus as i32)
}

pub fn has(pairs: &[Pair], prev: u32) -> bool {
    pairs.binary_search_by_key(&prev, |p| p.prev).is_ok()
}

impl Entry {
    /// 語の番号。同じ表記なら、読みや品詞が違っても同じ。
    pub fn id(&self) -> u32 {
        self.text
    }

    /// 表記を持たない語なら、表記がひらがなだけ (ぁ〜ん・ー) か。表記を持つ語は None。
    pub fn hiragana_only(&self) -> Option<bool> {
        match self.len {
            HIRAGANA => Some(true),
            HIRAGANA_RARE | KATAKANA => Some(false),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Trie<'a> {
    first_child: &'a [u32],
    entry_start: &'a [u32],
    labels: &'a [u8],
    pub entries: &'a [Entry],
}

impl Trie<'_> {
    pub const ROOT: u32 = 0;

    pub fn child(&self, node: u32, label: u8) -> Option<u32> {
        let (lo, hi) = (self.first_child[node as usize], self.first_child[node as usize + 1]);
        let labels = &self.labels[lo as usize..hi as usize];
        labels.binary_search(&label).ok().map(|i| lo + i as u32)
    }

    /// この節で終わる語の番号。コストの安い順。
    pub fn entries_at(&self, node: u32) -> std::ops::Range<u32> {
        self.entry_start[node as usize]..self.entry_start[node as usize + 1]
    }

    /// index 番目の語の読み (かなの番号の列)。語の始まりも子の始まりも、節の順に増えるので、二分探索で親へたどる。
    fn reading(&self, index: u32) -> Vec<u8> {
        // 同じ始まりの節が続くとき、語を持つのはその最後の節
        let mut node = self.entry_start.partition_point(|&s| s <= index) - 1;
        let mut key = Vec::new();
        while node != Self::ROOT as usize {
            key.push(self.labels[node]);
            node = self.first_child.partition_point(|&c| c as usize <= node) - 1;
        }
        key.reverse();
        key
    }
}
