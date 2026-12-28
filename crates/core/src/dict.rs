//! 基本の辞書。1 つのバイト列にすべて入っていて、書き換えない。ファイルをメモリに割り付けたまま使えるので、
//! 実際に見た所だけが読み込まれ、動かしている間のメモリはほとんど増えない。
//!
//! 中身 (4 バイト境界に並べる): 見出し (u32 の列) → 日本語の木 → 英語の木 → 語の文字列 → 品詞の種類 → つながりの表 → 語の組 → 句の木。
//! 句の木は予測変換 (Tab) だけが見る、数学の文章によく出る名詞の並び (共変関手)。変換には使わない。
//! 句の木と、日本語の木・語の組だけを持つ「足す辞書」(Wikipedia から数えた data/wiki.dict) も同じ形 (DictSource::build_with)。
//! 木は幅優先の順に番号を付け、子は連続して並ぶ。だから子の範囲は「自分の最初の子」から「次の節の最初の子」まで。
//! 日本語の語のうち、表記が読みそのもの (ひらがな) か、読みをカタカナにしただけの語は、表記を持たない。
//! 語の長さの所に印を置き、表記は木を根までたどって読みから作る (語の 3 分の 1、文字列の半分ほど)。

use std::borrow::Cow;

use crate::kana;

const MAGIC: u32 = 0x3544_4B4D; // "MKD5"
/// 見出しの u32 の数。
const HEADER: usize = 34;

/// 表記を持たない語の印 (Entry の len に置く)。ひらがなだけ (link の「かなの語」に当たる)。
const HIRAGANA: u16 = u16::MAX;
/// ひらがなだが ゔ・ゕ・ゖ を含む (かなの語とはみなさない)。
const HIRAGANA_RARE: u16 = u16::MAX - 1;
const KATAKANA: u16 = u16::MAX - 2;
/// 表記を持たない語の番号は、ここから振る (文字列の位置と重ならない)。
const FIRST_SHARED: u32 = 1 << 31;
/// 足す辞書 (DictSource::build_with) だけにある語の番号には、この印を付ける (本体の番号と重ならない)。
const EXTRA: u32 = 1 << 30;
/// 見出しの中の、本体の辞書の印の場所。
const STAMP: usize = 31;
/// 見出しの中の、つながりの表の列の数の場所。
const COLUMNS: usize = 32;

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
    phrases: TrieAt,
    texts: (usize, usize),
    classes: usize,
    /// 品詞の番号から、つながりの表の行 (次の語) と列 (前の語) を引く表。
    rows: usize,
    columns: usize,
    matrix: usize,
    /// つながりの表の列の数。
    width: usize,
    pairs: (usize, usize),
    pub ids: usize,
    /// 語の組の中で、数式・数字・英字を表す番号。
    pub marks: Marks,
    /// 本体の辞書の中身から決まる印。足す辞書は、いっしょに作った本体の印を持つ。違えば、組の語の番号が合わない。
    pub stamp: u32,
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
    /// 予測変換の句。読みはかな。表記はすべて持つ。
    Phrase,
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
    /// 予測変換の句 (読み・表記・コスト)。品詞は使わない。
    pub phrases: Vec<SourceEntry>,
}

impl DictSource {
    pub fn build(&self) -> Result<Vec<u8>, String> {
        self.write(None).map(|x| x.0)
    }

    /// 本体と、それに足す辞書 (日本語の語・組・句だけ) を作る。足す方の語が本体にもある表記なら、別の語とみなす
    /// (番号が違うので、本体の組は効かない)。
    /// 品詞の番号とつながりの表は本体のものを使い、組の中の本体の語は本体の番号で書く。どちらにも無い語の組は捨てる。
    pub fn build_with(&self, extra: &DictSource) -> Result<(Vec<u8>, Vec<u8>), String> {
        let (bytes, texts, stamp) = self.write(None)?;
        Ok((bytes, extra.write(Some((&texts, stamp)))?.0))
    }

    fn write(&self, base: Option<(&Texts, u32)>) -> Result<(Vec<u8>, Texts, u32), String> {
        let ids = self.classes.len();
        if self.matrix.len() != ids * ids {
            return Err(format!("つながりの表の大きさが合いません ({} ≠ {ids}²)", self.matrix.len()));
        }
        // 表記を持たない語: どの日本語の語でも読みから作れて、英語には無い表記
        let mut keys = Vec::with_capacity(self.japanese.len());
        let mut stored = std::collections::HashSet::new();
        for e in &self.japanese {
            let key = kana::encode(&e.reading).ok_or_else(|| format!("読みがかなでない: {}", e.reading))?;
            if base.is_some() || derived(&e.text, &key).is_none() {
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
                    _ => e.reading.as_bytes().to_vec(),
                };
                if key.is_empty() || (base.is_none() && (e.lid as usize >= ids || e.rid as usize >= ids)) || e.text.len() >= KATAKANA as usize {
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
        // 足す辞書の語。組の番号を決めるときに見る (句の表記とは分ける)
        let own = if base.is_some() { texts.seen.clone() } else { Default::default() };
        // 句の表記は語の文字列に入れるので、文字列を書く前に作る。木は最後に置く
        let mut phrases = Vec::with_capacity(self.phrases.len());
        for e in &self.phrases {
            let key = kana::encode(&e.reading).filter(|k| !k.is_empty()).ok_or_else(|| format!("読みがかなでない句: {}", e.reading))?;
            if e.text.len() >= KATAKANA as usize {
                return Err(format!("入れられない句: {}", e.text));
            }
            let (text, len) = texts.add(&e.text);
            phrases.push((key, Entry { text, len, cost: e.cost, lid: 0, rid: 0 }));
        }
        phrases.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cost.cmp(&b.1.cost)));
        let marks = ["$", "0", "A", "="].map(|m| texts.id(m));
        let mut id = |text: &str| match base {
            None => Some(texts.id(text)),
            Some((base, _)) => own.get(text).map(|at| at | EXTRA).or_else(|| base.find(text)),
        };
        let mut pairs: Vec<Pair> = self.pairs.iter().filter_map(|(prev, next, bonus)| Some(Pair { next: id(next)?, prev: id(prev)?, bonus: *bonus as u32 })).collect();
        pairs.sort_by_key(|p| (p.next, p.prev));
        header.extend([body.len() as u32, texts.bytes.len() as u32]);
        body.extend(&texts.bytes);
        pad(&mut body);
        header.push(body.len() as u32);
        body.extend(&self.classes);
        pad(&mut body);
        header.push(body.len() as u32);
        let (rows, columns, cells) = self.pack_matrix();
        body.extend(bytemuck::cast_slice::<u16, u8>(&[rows, columns.clone()].concat()));
        body.extend(bytemuck::cast_slice::<i16, u8>(&cells));
        pad(&mut body);
        header.push(body.len() as u32);
        header.push(pairs.len() as u32);
        body.extend(bytemuck::cast_slice::<Pair, u8>(&pairs));
        header.extend(marks);
        pad(&mut body);
        write_trie(&phrases, &mut body, &mut header);
        header[1] = body.len() as u32;
        assert!(header.len() <= STAMP);
        header.resize(HEADER, 0);
        let stamp = base.map_or_else(|| body.iter().fold(0x811c_9dc5, |h: u32, &b| (h ^ b as u32).wrapping_mul(0x0100_0193)), |b| b.1);
        header[STAMP] = stamp;
        header[COLUMNS] = columns.iter().max().map_or(0, |&c| c as u32 + 1);
        let mut out = Vec::with_capacity(header.len() * 4 + body.len());
        for h in &header {
            out.extend(h.to_le_bytes());
        }
        out.extend(body);
        Ok((out, texts, stamp))
    }

    /// つながりの表を詰める。中身の同じ行と列を 1 つにまとめ、辞書の語にも変換にも現れない品詞は、名詞と同じ所を指す。
    /// 品詞の番号から行と列を引く表と、次の語ごとにまとめた中身を返す
    /// (探索は「次の語を決めて、前の語をいくつも試す」ので、この向きに並べる)。
    fn pack_matrix(&self) -> (Vec<u16>, Vec<u16>, Vec<i16>) {
        let ids = self.classes.len();
        let words = || self.japanese.iter().chain(&self.english);
        let used = |id: &dyn Fn(&SourceEntry) -> u16| {
            let mut used = vec![false; ids];
            for id in words().map(id).chain(crate::pos::named()).filter(|&id| (id as usize) < ids) {
                used[id as usize] = true;
            }
            used
        };
        let (rows, first_rows) = merge(&used(&|e| e.lid), |lid| (0..ids).map(|rid| self.matrix[rid * ids + lid]).collect());
        let (columns, first_columns) = merge(&used(&|e| e.rid), |rid| self.matrix[rid * ids..(rid + 1) * ids].to_vec());
        let cells = first_rows.iter().flat_map(|&lid| first_columns.iter().map(move |&rid| self.matrix[rid * ids + lid])).collect();
        (rows, columns, cells)
    }
}

/// 使う品詞のうち、中身 (cells) の同じものに同じ番号を振る。品詞ごとの番号と、番号ごとの最初の品詞を返す。
fn merge(used: &[bool], cells: impl Fn(usize) -> Vec<i16>) -> (Vec<u16>, Vec<usize>) {
    let (mut seen, mut first) = (std::collections::HashMap::new(), Vec::new());
    let mut at = vec![None; used.len()];
    for id in (0..used.len()).filter(|&id| used[id]) {
        at[id] = Some(*seen.entry(cells(id)).or_insert_with(|| {
            first.push(id);
            first.len() as u16 - 1
        }));
    }
    let noun = at.get(crate::pos::NOUN as usize).copied().flatten().unwrap_or(0);
    (at.into_iter().map(|x| x.unwrap_or(noun)).collect(), first)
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

    /// あれば、語の番号。
    fn find(&self, text: &str) -> Option<u32> {
        self.shared.get(text).or_else(|| self.seen.get(text)).copied()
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
            return Err("mathIME の辞書ではないか、古い形です".into());
        }
        if h[1] + HEADER * 4 != bytes.len() {
            return Err("辞書のファイルが途中で切れています".into());
        }
        let at = |x: usize| x + HEADER * 4;
        let rows = at(h[18]);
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
            rows,
            columns: rows + h[2] * 2,
            matrix: rows + h[2] * 4,
            width: h[COLUMNS],
            pairs: (at(h[19]), h[20]),
            marks: Marks { tex: h[21] as u32, number: h[22] as u32, english: h[23] as u32, skip: h[24] as u32 },
            phrases: trie(&h[25..31]),
            stamp: h[STAMP] as u32,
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
            Lang::Phrase => self.phrases,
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
    pub fn connections(&self, lid: u16) -> Connections<'_> {
        let numbers = |at: usize, count: usize| bytemuck::cast_slice::<u8, u16>(&self.bytes()[at..at + count * 2]);
        let at = self.matrix + numbers(self.rows, self.ids)[lid as usize] as usize * self.width * 2;
        Connections { columns: numbers(self.columns, self.ids), cells: bytemuck::cast_slice(&self.bytes()[at..at + self.width * 2]) }
    }
}

/// 次の語を決めたときの、前の語とのつながり。
#[derive(Clone, Copy)]
pub struct Connections<'a> {
    columns: &'a [u16],
    cells: &'a [i16],
}

impl Connections<'_> {
    /// 前の語の品詞が rid のときのコスト。
    #[inline]
    pub fn cost(&self, rid: u16) -> i32 {
        self.cells[self.columns[rid as usize] as usize] as i32
    }
}

/// 足す辞書の語の番号。
pub fn extra_id(e: &Entry) -> u32 {
    e.text | EXTRA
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

    /// 節 node から、文字を順にたどった先の節。
    pub fn find(&self, node: u32, labels: impl IntoIterator<Item = u8>) -> Option<u32> {
        labels.into_iter().try_fold(node, |n, c| self.child(n, c))
    }

    /// この節で終わる語の番号。コストの安い順。
    pub fn entries_at(&self, node: u32) -> std::ops::Range<u32> {
        self.entry_start[node as usize]..self.entry_start[node as usize + 1]
    }

    /// 節の範囲の、子の範囲。節は幅優先の順に並ぶので、ある節の同じ深さの子孫は続いている。
    pub fn children(&self, nodes: std::ops::Range<u32>) -> std::ops::Range<u32> {
        self.first_child[nodes.start as usize]..self.first_child[nodes.end as usize]
    }

    /// 節の範囲で終わる語の番号。節ごとにコストの安い順。
    pub fn entries_in(&self, nodes: std::ops::Range<u32>) -> std::ops::Range<u32> {
        self.entry_start[nodes.start as usize]..self.entry_start[nodes.end as usize]
    }

    pub fn label(&self, node: u32) -> u8 {
        self.labels[node as usize]
    }

    /// index 番目の語の読み (かなの番号の列)。語の始まりも子の始まりも、節の順に増えるので、二分探索で親へたどる。
    pub(crate) fn reading(&self, index: u32) -> Vec<u8> {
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
