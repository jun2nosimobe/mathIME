//! 小さな辞書で、変換の決まりを確かめる。精度は `mk eval` で見る。

mod common;

use common::{engine, source, NOUN};
use mk_core::{Context, Dict, Engine, Kind, Word};

fn texts(words: &[Word]) -> String {
    words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join("|")
}

fn convert(keys: &str) -> String {
    texts(&engine().decode(keys.as_bytes(), Context::default(), &[], true))
}

#[test]
fn mixes_languages() {
    assert_eq!(convert("derivedkennnoteigi"), "derived|圏|の|定義");
    assert_eq!(convert("konna"), "こんな");
    assert_eq!(convert("$x^2$nokenn"), "$x^2$|の|圏");
    assert_eq!(convert("\\frac{a}{b}noteigi"), "\\frac{a}{b}|の|定義");
    assert_eq!(convert("kyouto,kenn."), "京都|,|圏|.");
}

/// 内訳は、選ばれた変換と同じ語の並びになり、ほかの文より安い。作れない文は、どこまで作れたかを返す。
#[test]
fn explanations_agree_with_the_search() {
    let e = engine();
    let total = |keys: &str, want: &str| e.explain(keys.as_bytes(), Context::default(), want).map(|p| p.iter().map(|p| p.cost.total()).sum::<i32>());
    for keys in ["kennnoteigi", "derivedkenn", "$x^2$nokenn", "na-no", "kyouto,kenn."] {
        let words = e.decode(keys.as_bytes(), Context::default(), &[], true);
        let parts = e.explain(keys.as_bytes(), Context::default(), &texts(&words).replace('|', "")).unwrap();
        let texts_of: Vec<&str> = parts.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(texts_of.join("|"), texts(&words), "{keys}");
    }
    assert!(total("kennnoteigi", "圏の定義") < total("kennnoteigi", "県の定義"));
    assert_eq!(total("kennnoteigi", "圏の京都"), Err("圏の".len()));
}

/// 母音の前の n 1 つは、すぐ後に辞書の英単語が続くときだけ ん と読む。
#[test]
fn single_n_before_english() {
    let e = engine();
    // 読めない並びは、explain では極めて高いコストになる
    let reads = |keys: &str, want: &str| e.explain(keys.as_bytes(), Context::default(), want).is_ok_and(|p| p.iter().map(|p| p.cost.total()).sum::<i32>() < 100_000);
    assert!(reads("kenorder", "圏order"));
    assert!(!reads("kenote", "圏ote"));
    assert!(!reads("kenoteigi", "圏o定義"));
    assert!(!reads("kenoteigi", "圏お定義"));
}

#[test]
fn compound_english_is_one_word() {
    assert_eq!(convert("welldefinednakenn"), "welldefined|な|圏");
    assert_eq!(convert("well-definednakenn"), "well-defined|な|圏");
}

#[test]
fn spelling_habits_only_shift_the_balance() {
    let mut e = engine();
    e.user.add("し", "死", 3000);
    let convert = |e: &Engine, k: &str| texts(&e.decode(k.as_bytes(), Context::default(), &[], true));
    assert_eq!(convert(&e, "shinokenn"), "死|の|圏");
    assert!(e.habits.set("shi", 4000));
    assert!(!e.habits.set("ci", 4000));
    // 使わないつづりでも、日本語としてふつうに読める
    assert_eq!(convert(&e, "shinokenn"), "死|の|圏");
    assert_eq!(mk_core::romaji::keys_for("しのけん", &e.habits).unwrap(), "sinokenn");
}

#[test]
fn symbols_follow_the_setting() {
    assert_eq!(convert("(kenn)"), "(|圏|)");
    assert_eq!(convert("kenn!"), "圏|！");
}

#[test]
fn unfinished_input_is_kept_as_typed() {
    let e = engine();
    let live = |k: &str| texts(&e.decode(k.as_bytes(), Context::default(), &[], false));
    assert_eq!(live("kennnot"), "圏|の|t");
    assert_eq!(live("$x^2"), "$x^2");
    let words = e.decode(b"kennnot", Context::default(), &[], false);
    assert_eq!(words.last().unwrap().kind, Kind::Pending);
}

#[test]
fn chosen_words_stay_fixed() {
    let e = engine();
    let chosen = Word { start: 0, end: 4, text: "県".into(), kind: Kind::Japanese, lid: NOUN, rid: NOUN, id: 0 };
    for keys in ["kenn", "kennno", "kennnoteigi"] {
        let words = e.decode(keys.as_bytes(), Context::default(), std::slice::from_ref(&chosen), true);
        assert_eq!(words[0], chosen, "{keys}");
    }
}

#[test]
fn user_words_work_at_once() {
    let mut e = engine();
    assert!(e.user.add("けんけん", "圏圏", 1000));
    assert!(!e.user.add("kenn", "圏", 1000));
    assert_eq!(texts(&e.decode(b"kennkenn", Context::default(), &[], true)), "圏圏");
}

#[test]
fn user_english_words_work_at_once() {
    let mut e = engine();
    assert!(e.user.add("Ken", "Ken", 0));
    assert_eq!(texts(&e.decode(b"kennokenn", Context::default(), &[], true)), "ken|の|圏");
    assert_eq!(e.user.english, [("ken".to_string(), 0)]);
}

#[test]
fn word_lists_report_what_they_cannot_read() {
    // 先頭の印 (BOM) は、ソフトによっては勝手に付く
    let (user, errors) = mk_core::UserDict::parse("\u{feff}けん\t圏\t100\r\n# 覚え書き\n圏\tけん\nけん\t県\tabc\n");
    assert_eq!((user.words.len(), errors.len()), (1, 2));
}

/// 日本語の後の `-` は伸ばし棒、英語・式の後ろや数の前ではハイフン。
#[test]
fn hyphens_after_kana_stretch() {
    let mut e = engine();
    e.half_width.push('-');
    let convert = |k: &str| texts(&e.decode(k.as_bytes(), Context::default(), &[], true)).replace('|', "");
    for (keys, want) in [("na-", "なー"), ("na-no", "なーの"), ("na--", "なーー"), ("n-teigi", "n-定義"), ("derived-kenn", "derived-圏"), ("$x$-kenn", "$x$-圏"), ("na-1", "な-1")] {
        assert_eq!(convert(keys), want, "{keys}");
    }
}

/// 記号の隣の 1 字だけの母音は式の文字。日本語の語の一部や、文の中の `,` の隣はかなのまま。
#[test]
fn single_vowels_next_to_operators_are_letters() {
    let mut source = source();
    for text in ["あ", "い", "う", "え", "お", "あの"] {
        source.japanese.push(mk_core::dict::SourceEntry { reading: text.into(), text: text.into(), cost: 1000, lid: NOUN, rid: NOUN });
    }
    let mut e = Engine::new(Dict::from_bytes(&source.build().unwrap()).unwrap());
    e.half_width = ".,()[]=+-".into();
    let convert = |k: &str| texts(&e.decode(k.as_bytes(), Context::default(), &[], true)).replace('|', "");
    for keys in ["a=b", "u+v", "x=e", "[a,i]", "a,b", "i,a", "a-1", "1-a", "u(x)"] {
        assert_eq!(convert(keys), keys);
    }
    for (keys, want) in [("a", "あ"), ("a,", "あ,"), ("a,kenn", "あ,圏"), ("kenn,a", "圏,あ"), ("a-", "あー"), ("o-i", "おーい"), ("=ano", "=あの")] {
        assert_eq!(convert(keys), want, "{keys}");
    }
}

/// 分け方がいくつもある語を長くつないでも、計算が終わる。
#[test]
fn long_english_compounds_end() {
    let mut source = source();
    let entry = |text: &str| mk_core::dict::SourceEntry { reading: text.into(), text: text.into(), cost: 4000, lid: NOUN, rid: NOUN };
    source.english.push(entry("well-defined"));
    let e = Engine::new(Dict::from_bytes(&source.build().unwrap()).unwrap());
    for unit in ["well-defined-", "welldefined"] {
        let keys = unit.repeat(40) + "well";
        assert_eq!(texts(&e.decode(keys.as_bytes(), Context::default(), &[], true)), keys);
    }
}

/// 同じ読みの語を、前の語との組で選ぶ。間の助詞は飛ばし、数式も 1 つの語とみなす。
#[test]
fn pairs_choose_between_homophones() {
    let mut source = source();
    source.pairs = vec![("定義".into(), "県".into(), 2000), ("$".into(), "県".into(), 2000)];
    let mut e = Engine::new(Dict::from_bytes(&source.build().unwrap()).unwrap());
    e.half_width = "$".into();
    let convert = |k: &str| texts(&e.decode(k.as_bytes(), Context::default(), &[], true));
    assert_eq!(convert("kenn"), "圏");
    assert_eq!(convert("teiginokenn"), "定義|の|県");
    assert_eq!(convert("$x$nokenn"), "$x$|の|県");
    // 候補も同じ順に並ぶ
    let keys = b"teiginokenn";
    let words = e.decode(keys, Context::default(), &[], true);
    let clauses = e.clauses(&words);
    let list = e.clause_candidates(keys, &words, &clauses[1], Context::default());
    assert_eq!(list[0].text, "県");
}

#[test]
fn clauses_and_candidates() {
    let e = engine();
    let keys = b"kennnoteigi";
    let words = e.decode(keys, Context::default(), &[], true);
    let clauses = e.clauses(&words);
    assert_eq!(clauses.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["圏の", "定義"]);
    let list = e.clause_candidates(keys, &words, &clauses[0], Context::default());
    let list: Vec<&str> = list.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(&list[..2], ["圏の", "県の"]);
    for must in ["けんの", "ケンノ", "kennno"] {
        assert!(list.contains(&must), "{must} が候補に無い: {list:?}");
    }
}

/// でたらめな打鍵でも、語の範囲が隙間なく並び、打った文字がどこかに残る。途中の変換も同じ。
#[test]
fn never_loses_keys() {
    let e = engine();
    let alphabet = b"aiueonkstyhrgdb-$\\{}()., 19XzQ'";
    let mut seed = 1u64;
    let mut random = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for _ in 0..3000 {
        let keys: Vec<u8> = (0..1 + random(24)).map(|_| alphabet[random(alphabet.len())]).collect();
        let mut shown: Vec<Word> = Vec::new();
        for end in 1..=keys.len() {
            shown = e.live(&keys[..end], Context::default(), &[], &shown, end == keys.len());
            let mut at = 0;
            for w in &shown {
                assert_eq!(w.start, at, "{}", String::from_utf8_lossy(&keys));
                assert!(w.end > w.start && !w.text.is_empty());
                at = w.end;
            }
            assert_eq!(at, end);
        }
    }
}

#[test]
fn rejects_broken_dictionaries() {
    assert!(Dict::from_bytes(b"").is_err());
    assert!(Dict::from_bytes(&[0; 400]).is_err());
}

#[test]
fn readings_can_be_written_in_romaji_or_kana() {
    let reading = |t| mk_core::romaji::reading(t);
    for (from, to) in [("hatatayoutai", "はたたようたい"), ("kenn", "けん"), ("ken", "けん"), ("a-beru", "あーべる"), ("gakkou", "がっこう"), ("ホモロジー", "ほもろじー"), ("けん", "けん")] {
        assert_eq!(reading(from).as_deref(), Some(to), "{from}");
    }
    assert_eq!(reading("圏"), None);
    assert_eq!(reading("xq"), None);
}

/// 日常のモードでは、数学だけの規則を使わない。`$` と `\` はただの記号で、. , [ ] / は 。、「」・ になる。
#[test]
fn daily_mode_skips_the_math_rules() {
    let mut e = engine();
    e.half_width = mk_core::symbols::DAILY_HALF_WIDTH.into();
    e.math = None;
    assert_eq!(e.mode(), mk_core::Mode::Daily);
    let convert = |k: &str| texts(&e.decode(k.as_bytes(), Context::default(), &[], true));
    assert_eq!(convert("$x$nokenn"), "$|x|$|の|圏");
    assert_eq!(convert("kenn.[kenn]/kenn,"), "圏|。|「|圏|」|・|圏|、");
    assert!(e.decode(b"\\frac{a}{b}", Context::default(), &[], true).iter().all(|w| w.kind != Kind::Tex));
    // 数学のモードでは、今までどおり
    let math = engine();
    assert_eq!(texts(&math.decode(b"$x$nokenn", Context::default(), &[], true)), "$x$|の|圏");
    assert_eq!(texts(&math.decode(b"\\frac{a}{b}", Context::default(), &[], true)), "\\frac{a}{b}");
}
