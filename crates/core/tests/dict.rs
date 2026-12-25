//! 表記を持たない語 (読みそのもの・読みのカタカナ) が、読みから正しく戻ること。

use mk_core::dict::{DictSource, Lang, SourceEntry, Trie};
use mk_core::pos::class::CONTENT;
use mk_core::{kana, Dict};

const IDS: usize = 4;

fn entry(reading: &str, text: &str) -> SourceEntry {
    SourceEntry { reading: reading.into(), text: text.into(), cost: 100, lid: 1, rid: 1 }
}

/// 読みをたどって着く節に、その語があるか。
fn reaches(trie: &Trie, key: &[u8], index: u32) -> bool {
    key.iter().try_fold(Trie::ROOT, |n, &c| trie.child(n, c)).is_some_and(|n| trie.entries_at(n).contains(&index))
}

#[test]
fn derived_texts_round_trip() {
    let words = [
        ("なんとなく", "なんとなく"),
        ("てんそる", "テンソル"),
        ("ゔぁ", "ゔぁ"),
        ("きょう", "今日"),
        ("きょう", "キョウ"),
        // 同じ表記が、読みから作れる語と作れない語の両方にあれば、表記を持つ
        ("あ", "ア"),
        ("えー", "ア"),
        ("こーひー", "コーヒー"),
    ];
    let source = DictSource {
        japanese: words.iter().map(|(r, t)| entry(r, t)).collect(),
        english: vec![SourceEntry { reading: "tensor".into(), text: "tensor".into(), cost: 100, lid: 1, rid: 1 }],
        classes: vec![CONTENT; IDS],
        matrix: vec![0; IDS * IDS],
        pairs: vec![("今日".into(), "テンソル".into(), 500), ("テンソル".into(), "コーヒー".into(), 700)],
        phrases: vec![SourceEntry { reading: "きょうへんかんしゅ".into(), text: "共変関手".into(), cost: 4000, lid: 0, rid: 0 }],
    };
    let dict = Dict::from_bytes(&source.build().unwrap()).unwrap();
    let trie = dict.trie(Lang::Japanese);
    let mut ids = std::collections::HashMap::new();
    for i in 0..trie.entries.len() as u32 {
        let text = dict.japanese_text(i).into_owned();
        assert!(words.iter().any(|(_, t)| *t == text), "{text}");
        let e = &trie.entries[i as usize];
        if let Some(plain) = e.hiragana_only() {
            assert_eq!(plain, text.chars().all(|c| matches!(c, 'ぁ'..='ん' | 'ー')), "{text}");
        }
        // 同じ表記なら同じ番号
        assert_eq!(*ids.entry(text.clone()).or_insert(e.id()), e.id(), "{text}");
    }
    let id = |t: &str| ids[t];
    assert_eq!(mk_core::dict::bonus(dict.pairs(id("テンソル")), id("今日")), 500);
    assert_eq!(mk_core::dict::bonus(dict.pairs(id("コーヒー")), id("テンソル")), 700);
    assert_eq!(dict.text(&dict.trie(Lang::English).entries[0]), "tensor");
    let phrases = dict.trie(Lang::Phrase);
    assert_eq!(phrases.entries.len(), 1);
    assert!(reaches(&phrases, &mk_core::kana::encode("きょうへんかんしゅ").unwrap(), 0));
    assert_eq!((dict.text(&phrases.entries[0]), phrases.entries[0].cost), ("共変関手", 4000));
}

/// 作り直した基本の辞書で、表記を持たないすべての語が、作った表記の読みから元の語に戻る。
#[test]
fn base_dictionary_round_trips() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/base.dict");
    let Ok(bytes) = std::fs::read(&path) else {
        eprintln!("{} が無いので飛ばす", path.display());
        return;
    };
    let dict = Dict::from_bytes(&bytes).unwrap();
    let trie = dict.trie(Lang::Japanese);
    let mut derived = 0;
    for i in 0..trie.entries.len() as u32 {
        if trie.entries[i as usize].hiragana_only().is_none() {
            continue;
        }
        let text = dict.japanese_text(i);
        let hira: String = text.chars().map(|c| if ('ァ'..='ヶ').contains(&c) { char::from_u32(c as u32 - 0x60).unwrap() } else { c }).collect();
        let key = kana::encode(&hira).unwrap_or_else(|| panic!("かなでない: {text}"));
        assert!(reaches(&trie, &key, i), "{text}");
        derived += 1;
    }
    assert!(derived > 0);
}
