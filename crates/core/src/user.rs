//! 自分で足した語。いつでも足せて、足した瞬間から変換に効く。

use crate::kana;

#[derive(Clone, Debug, PartialEq)]
pub struct UserWord {
    pub reading: String,
    pub text: String,
    pub cost: i32,
}

#[derive(Default)]
struct Node {
    children: Vec<(u8, u32)>,
    words: Vec<u32>,
}

pub struct UserDict {
    nodes: Vec<Node>,
    pub words: Vec<UserWord>,
    /// 英単語 (小文字) とコスト。
    pub english: Vec<(String, i32)>,
}

impl Default for UserDict {
    fn default() -> Self {
        UserDict { nodes: vec![Node::default()], words: Vec::new(), english: Vec::new() }
    }
}

/// コストを書かなかったときの値。
pub const DEFAULT_COST: i32 = 5000;

impl UserDict {
    /// 「読み<TAB>表記<TAB>コスト」の行から作る。英単語は、読みと表記に同じものを書く。# の行と空の行は飛ばす。読めない行は、行番号つきで返す。
    pub fn parse(text: &str) -> (UserDict, Vec<String>) {
        let (mut dict, mut errors) = (UserDict::default(), Vec::new());
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.trim_end_matches('\r');
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let mut p = line.split('\t').map(str::trim);
            let (reading, word) = (p.next().unwrap_or(""), p.next().unwrap_or(""));
            let cost = match p.next().filter(|c| !c.is_empty()).map(str::parse) {
                None => Ok(DEFAULT_COST),
                Some(c) => c,
            };
            match cost {
                Ok(cost) if dict.add(reading, word, cost) => {}
                _ => errors.push(format!("{} 行目が読めません: {line}", i + 1)),
            }
        }
        (dict, errors)
    }

    /// 足す。同じ読みと表記があればコストを置き換える。読みがかなでも英単語でもなければ false。
    pub fn add(&mut self, reading: &str, text: &str, cost: i32) -> bool {
        if reading == text && reading.len() >= 2 && reading.bytes().all(|c| c.is_ascii_alphabetic() || c == b'-') {
            let word = reading.to_ascii_lowercase();
            match self.english.iter_mut().find(|w| w.0 == word) {
                Some(w) => w.1 = cost,
                None => self.english.push((word, cost)),
            }
            return true;
        }
        let Some(key) = kana::encode(reading).filter(|k| !k.is_empty() && !text.is_empty()) else { return false };
        if let Some(w) = self.words.iter_mut().find(|w| w.reading == reading && w.text == text) {
            w.cost = cost;
            return true;
        }
        let mut node = 0;
        for label in key {
            node = match self.child(node, label) {
                Some(n) => n,
                None => {
                    let n = self.nodes.len() as u32;
                    self.nodes.push(Node::default());
                    self.nodes[node as usize].children.push((label, n));
                    n
                }
            };
        }
        self.nodes[node as usize].words.push(self.words.len() as u32);
        self.words.push(UserWord { reading: reading.into(), text: text.into(), cost });
        true
    }

    pub fn child(&self, node: u32, label: u8) -> Option<u32> {
        self.nodes[node as usize].children.iter().find(|c| c.0 == label).map(|c| c.1)
    }

    pub fn words_at(&self, node: u32) -> &[u32] {
        &self.nodes[node as usize].words
    }
}
