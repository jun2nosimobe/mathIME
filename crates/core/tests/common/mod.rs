//! テスト用の小さな辞書。
#![allow(dead_code)]

use mk_core::dict::{DictSource, SourceEntry};
use mk_core::pos::class::{ATTACH, CONTENT};
pub use mk_core::pos::NOUN;
use mk_core::{Dict, Engine};

const IDS: usize = 2672;
const PARTICLE: u16 = 374;

fn entry(reading: &str, text: &str, cost: i16, id: u16) -> SourceEntry {
    SourceEntry { reading: reading.into(), text: text.into(), cost, lid: id, rid: id }
}

pub fn source() -> DictSource {
    let mut classes = vec![CONTENT; IDS];
    classes[PARTICLE as usize] = ATTACH;
    DictSource {
        japanese: vec![
            entry("けん", "圏", 3000, NOUN),
            entry("けん", "県", 3500, NOUN),
            entry("の", "の", 0, PARTICLE),
            entry("な", "な", 100, PARTICLE),
            entry("こんな", "こんな", 2000, NOUN),
            entry("ていぎ", "定義", 3000, NOUN),
            entry("て", "て", 100, PARTICLE),
            entry("きょう", "今日", 3000, NOUN),
            entry("きょ", "きょ", 3000, NOUN),
            entry("っ", "っ", 1000, NOUN),
            entry("ん", "ん", 4000, PARTICLE),
            entry("きょうと", "京都", 3000, NOUN),
            entry("しぇあ", "シェア", 2000, NOUN),
            entry("けんろん", "圏論", 3500, NOUN),
            entry("けんろんてき", "圏論的", 4000, NOUN),
            entry("きょうへん", "共変", 3500, NOUN),
        ],
        english: vec![entry("derived", "derived", 4000, NOUN), entry("note", "note", 4000, NOUN), entry("take", "take", 4000, NOUN), entry("well", "well", 3800, NOUN), entry("defined", "defined", 4000, NOUN), entry("order", "order", 4000, NOUN), entry("sheaf", "sheaf", 5000, NOUN), entry("konna", "konna", 3000, NOUN)],
        classes,
        matrix: vec![0; IDS * IDS],
        pairs: vec![],
        phrases: vec![
            entry("きょうへんかんしゅ", "共変関手", 4500, NOUN),
            entry("けんろん", "圏論", 3500, NOUN),
            entry("けんろんてき", "圏論的", 4000, NOUN),
        ],
    }
}

pub fn engine() -> Engine {
    let source = source();
    let mut e = Engine::new(Dict::from_bytes(&source.build().unwrap()).unwrap());
    e.half_width = ".,()$\\".into();
    e
}

