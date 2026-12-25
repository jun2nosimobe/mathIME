//! キーを順に流して、入力の状態の移り変わりを確かめる。

mod common;

use common::engine;
use mk_core::dict::{Dict, DictSource, SourceEntry};
use mk_core::{Engine, Key, Output, Session};

/// アプリの側。確定した文字と、下線付きの文字を持つ。
#[derive(Default)]
struct App {
    session: Session,
    text: String,
    last: Output,
}

impl App {
    fn press(&mut self, engine: &Engine, key: Key) {
        self.last = self.session.press(engine, key);
        self.text += &self.last.commit;
        if !self.last.handled && key == Key::Space {
            self.text.push(' ');
        }
    }

    fn preedit(&self) -> String {
        self.last.preedit.iter().map(|p| p.text.as_str()).collect()
    }

    fn focus(&self) -> &str {
        self.last.preedit.iter().find(|p| p.focus).map_or("", |p| &p.text)
    }
}

/// `<enter>` のような書き方のキーを流す。
fn run(script: &str) -> App {
    let engine = engine();
    let mut app = App::default();
    let mut rest = script;
    while let Some(c) = rest.chars().next() {
        let key = match rest.strip_prefix('<').and_then(|r| r.split_once('>')) {
            Some((name, after)) => {
                rest = after;
                match name {
                    "enter" => Key::Enter,
                    "bs" => Key::Backspace,
                    "esc" => Key::Esc,
                    "left" => Key::Left,
                    "right" => Key::Right,
                    "s-left" => Key::ShiftLeft,
                    "s-right" => Key::ShiftRight,
                    "s-space" => Key::ShiftSpace,
                    "down" => Key::Down,
                    "up" => Key::Up,
                    "f6" => Key::Hiragana,
                    "f7" => Key::Katakana,
                    "f10" => Key::Raw,
                    "raw" => Key::CommitRaw,
                    "cycle" => Key::Cycle,
                    "other" => Key::Other,
                    "tab" => Key::Predict,
                    _ => panic!("{name}"),
                }
            }
            None => {
                rest = &rest[c.len_utf8()..];
                if c == ' ' { Key::Space } else { Key::Char(c as u8) }
            }
        };
        app.press(&engine, key);
    }
    app
}

/// 確定した文字 | 下線付きの文字
fn after(script: &str) -> String {
    let app = run(script);
    format!("{}|{}", app.text, app.preedit())
}

#[test]
fn enter_commits_what_is_shown() {
    assert_eq!(after("derivedkennno"), "|derived圏の");
    assert_eq!(after("derivedkennno<enter>"), "derived圏の|");
    assert_eq!(after("ken"), "|圏");
    assert_eq!(after("ken<enter>"), "圏|");
    assert_eq!(after("kennt<enter>"), "圏t|");
}

#[test]
fn committed_text_never_changes() {
    assert_eq!(after("no<enter>derived"), "の|derived");
    assert_eq!(after("no<enter>te"), "の|て");
}

#[test]
fn space_after_english_commits_with_a_space() {
    assert_eq!(after("derived "), "derived |");
    assert_eq!(after("derived kenn<enter>"), "derived 圏|");
    assert_eq!(after("$x$ "), "$x$ |");
    // 数式の中の空白は、数式の一部
    assert_eq!(after("$a b$"), "|$a b$");
    assert_eq!(after("\\frac{a b}"), "|\\frac{a b}");
    // \{ は、閉じていない波括弧ではない
    assert_eq!(after("\\{ "), "\\{ |");
    assert_eq!(after("\\frac{\\{ "), "|\\frac{\\{ ");
    assert_eq!(after("\\frac{\\{}kenn"), "|\\frac{\\{}圏");
    assert_eq!(after("\\frac{\\{\\}}kenn"), "|\\frac{\\{\\}}圏");
    // 打ちかけが無ければ、アプリに任せる
    assert!(!run(" ").last.handled);
}

/// 英単語と空白の後は、4 文字以上の英単語に寄せる (etale site)。短い語 (to) は寄せない (nef とは)。
#[test]
fn english_after_english_and_space() {
    assert_eq!(after("konna"), "|こんな");
    assert_eq!(after("derived konna"), "derived |konna");
    assert_eq!(after("de konna"), "de |こんな");
}

/// 打ちかけのローマ字で終わる英単語 (sheaf の f) は、かなと打ちかけのままにしない。
#[test]
fn english_ending_in_unfinished_romaji() {
    assert_eq!(after("shea"), "|シェア");
    assert_eq!(after("sheaf"), "|sheaf");
    assert_eq!(after("sheaf "), "sheaf |");
}

#[test]
fn space_after_japanese_converts() {
    let app = run("kennnoteigi ");
    assert_eq!((app.preedit().as_str(), app.focus()), ("圏の定義", "圏の"));
    let (list, at) = app.last.candidates.unwrap();
    assert_eq!((list[0].as_str(), at), ("圏の", 0));
    assert_eq!(after("kennnoteigi  <enter>"), "県の定義|");
    assert_eq!(after("kennnoteigi 2<enter>"), "県の定義|");
    assert_eq!(after("kennnoteigi  <s-space><enter>"), "圏の定義|");
    assert_eq!(run("kennnoteigi <right>").focus(), "定義");
    assert_eq!(run("kennnoteigi<left>").focus(), "定義");
}

#[test]
fn chosen_clauses_survive_more_typing() {
    assert_eq!(after("kennno  teigi"), "|県の定義");
    assert_eq!(after("kennno  teigi<bs><bs><bs>"), "|県の");
    assert_eq!(after("kennno <esc>"), "|圏の");
    assert_eq!(after("kennno<esc>"), "|");
}

#[test]
fn clauses_can_be_resized() {
    let app = run("kennno <s-left>");
    assert_eq!((app.focus(), app.preedit().as_str()), ("圏", "圏の"));
    let app = run("kennno <s-left><s-right>");
    assert_eq!(app.focus(), "圏の");
}

#[test]
fn function_keys_rewrite() {
    assert_eq!(after("kennno<f7><enter>"), "ケンノ|");
    assert_eq!(after("kennno<f6><enter>"), "けんの|");
    assert_eq!(after("kennno<f10><enter>"), "kennno|");
    assert_eq!(after("derivedkenn<f7><enter>"), "derivedケン|");
    assert_eq!(after("kennnoteigi<left><f7><enter>"), "圏のテイギ|");
    assert_eq!(after("kennno<f7>teigi"), "|ケンノ定義");
    assert_eq!(after("take<f6><enter>"), "たけ|");
}

#[test]
fn romaji_can_be_committed_at_once() {
    assert_eq!(after("kennno<raw>"), "kennno|");
    assert_eq!(after("kennno  <raw>"), "kennno|");
    assert_eq!(after("derivedkenn<raw>no<enter>"), "derivedkennの|");
    assert_eq!(after("kennno<raw>derived"), "kennno|derived");
    assert_eq!(after("derived<enter>take"), "derived|take");
    assert!(!run("<raw>").last.handled);
}

#[test]
fn cycle_turns_through_kana_and_romaji() {
    assert_eq!(after("kennno<cycle>"), "|けんの");
    assert_eq!(after("kennno<cycle><cycle>"), "|ケンノ");
    assert_eq!(after("kennno<cycle><cycle><cycle>"), "|kennno");
    assert_eq!(after("kennno<cycle><cycle><cycle><cycle><enter>"), "けんの|");
    // 見えている形と同じものは飛ばす
    assert_eq!(after("no<cycle>"), "|ノ");
    // 英語は、かなでは残る。何周しても同じ
    assert_eq!(after("derivedkenn<cycle>"), "|derivedけん");
    assert_eq!(after("derivedkenn<cycle><cycle><cycle><cycle><cycle>"), "|derivedケン");
    // 変換中は、選んでいる文節だけ
    assert_eq!(after("kennnoteigi<left><cycle><cycle>"), "|圏のテイギ");
    // 続けて打てる
    assert_eq!(after("kennno<cycle>teigi"), "|けんの定義");
}

#[test]
fn preview_stays_while_typing_a_consonant() {
    let list = |script: &str| run(script).session.preview(&engine(), 5).list;
    assert!(list("ken").is_empty(), "打ち始めは出さない");
    let before = list("kennno");
    assert_eq!(before[0], "圏の");
    assert_eq!(list("kennnot"), before);
    assert_eq!(list("teigi"), list("teigin"));
    assert_eq!(after("teigin"), "|定義ん");
    assert_eq!(list("teigiken")[0], "圏");
    assert_eq!(after("kennnot<down><enter>"), format!("{}t|", before[1]));
    assert_eq!(after("kennnot<down>eigi"), format!("|{}定義", before[1]));
}

#[test]
fn preview_shows_what_the_down_key_chooses() {
    let preview = |script: &str| run(script).session.preview(&engine(), 5);
    let seen = preview("kennnoteigi");
    assert_eq!((seen.list[0].as_str(), seen.raw.as_str()), ("定義", "kennnoteigi"));
    let seen = preview("kenn");
    assert_eq!(seen.list[..2], ["圏", "県"]);
    assert_eq!(after("kenn<down><enter>"), "県|");
    assert_eq!(after("kennnokenn<down><enter>"), "圏の県|");
    // 見えている形と同じものは、見せない
    assert_eq!(preview("derived"), Default::default());
    assert_eq!(preview(""), Default::default());
    // 変換中は、候補は別に出ている
    assert_eq!((preview("kenn ").list.len(), preview("kenn ").raw.as_str()), (0, "kenn"));
}

#[test]
fn accented_words_are_offered() {
    let mut engine = engine();
    engine.math.as_mut().unwrap().accents = mk_core::Accents::parse("étale\nČech").0;
    let press = |keys: &str, then: &[Key]| {
        let mut app = App::default();
        for key in keys.bytes().map(Key::Char).chain(then.iter().copied()) {
            app.press(&engine, key);
        }
        (app.session.preview(&engine, 4).list, app.text + "|" + &app.last.preedit.iter().map(|p| p.text.as_str()).collect::<String>())
    };
    assert_eq!(press("etale", &[]), (["etale", "étale", "えたぇ", "エタェ"].map(String::from).to_vec(), "|etale".into()));
    assert_eq!(press("etale", &[Key::Down, Key::Enter]).1, "étale|");
    assert_eq!(press("etale", &[Key::Space]).1, "etale |");
    assert_eq!(press("kennnoCech", &[Key::Down, Key::Char(b'n'), Key::Char(b'o')]).1, "|圏のČechの");
}

#[test]
fn backspace_removes_one_kana() {
    assert_eq!(after("kennno<bs>"), "|圏");
    assert_eq!(after("kenn<bs><f6>"), "|け");
    assert_eq!(after("kyouto<bs><f6>"), "|きょう");
    assert_eq!(after("kyo<bs><f6>"), "|き");
    assert_eq!(after("tte<bs><f6>"), "|っ");
    assert_eq!(after("derived<bs>"), "|derive");
    // 縮めた後に母音を打っても、ん は な行 にならない
    assert_eq!(after("kenno<bs><bs>nna<f6>"), "|けんあ");
    assert_eq!(after("a<bs>"), "|");
}

#[test]
fn other_keys_commit_first() {
    let app = run("kennno<other>");
    assert_eq!((app.text.as_str(), app.preedit().as_str(), app.last.handled), ("圏の", "", false));
}

#[test]
fn shift_space_reads_everything_as_japanese() {
    assert_eq!(after("take"), "|take");
    assert_eq!(after("take<s-space><enter>"), "たけ|");
}

/// でたらめなキーでも、確定した文字は変わらず、Enter では見えているものがそのまま入る。
#[test]
fn random_keys_keep_the_promises() {
    let engine = engine();
    let mut seed = 88172645463325252u64;
    let mut random = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let chars = b"aiueonnkstyhr-$\\{}., 1dew";
    let special = [
        Key::Space, Key::Space, Key::Space, Key::ShiftSpace, Key::Backspace, Key::Backspace, Key::Esc, Key::Left, Key::Right, Key::ShiftLeft,
        Key::ShiftRight, Key::Up, Key::Down, Key::Hiragana, Key::Katakana, Key::Raw, Key::Cycle, Key::Cycle, Key::CommitRaw, Key::Enter, Key::Other,
    ];
    for _ in 0..400 {
        let mut app = App::default();
        for _ in 0..60 {
            let key = if random(3) > 0 {
                match chars[random(chars.len())] {
                    b' ' => Key::Space,
                    c => Key::Char(c),
                }
            } else {
                special[random(special.len())]
            };
            let (shown, text, composing) = (app.preedit(), app.text.clone(), app.session.is_composing());
            app.press(&engine, key);
            assert!(app.text.starts_with(&text));
            assert_eq!(app.session.is_composing(), !app.preedit().is_empty(), "{key:?}");
            assert_eq!(app.last.handled, matches!(key, Key::Char(_)) || (composing && key != Key::Other), "{key:?}");
            if matches!(key, Key::Enter | Key::Other) && composing {
                assert_eq!(app.text, text + &shown);
            } else if key != Key::Space && key != Key::CommitRaw {
                assert_eq!(app.text, text);
            }
            if let Some((list, at)) = &app.last.candidates {
                assert_eq!(list[*at], app.focus());
            }
        }
    }
}

/// Tab は、最後の語を長い語に予測する。もう一度押すと次の候補、Backspace と Esc で予測の前に戻る。
#[test]
fn tab_predicts_longer_words() {
    assert_eq!(after("teiginokenn<tab>"), "|定義の圏論");
    assert_eq!(after("teiginokenn<tab><tab>"), "|定義の圏論的");
    assert_eq!(after("teiginokenn<tab><enter>"), "定義の圏論|");
    // 打ちかけのローマ字も含めて予測する
    assert_eq!(after("kennr<tab>"), "|圏論");
    // 予測を選んだまま、続けて打てる
    assert_eq!(after("kennr<tab>no<enter>"), "圏論の|");
    assert_eq!(after("teiginokenn<tab><bs>"), "|定義の圏");
    assert_eq!(after("teiginokenn<tab><esc>"), "|定義の圏");
    // 予測が無ければ何もしない
    assert_eq!(after("teigi<tab>"), "|定義");
    // 辞書の句の木から、語をまたいだ名詞の並びも出す (共変 → 共変関手)
    assert_eq!(after("kyouhenn<tab>"), "|共変関手");
    assert_eq!(after("teiginokyouhenn<tab><enter>"), "定義の共変関手|");
}

/// 句だけの別の辞書 (data/wiki.dict) の句は、コストの順に混ざる。変換は変わらない。
#[test]
fn tab_predicts_from_the_other_dictionary() {
    let mut engine = engine();
    let phrases = [("けんろんきそろん", "圏論基礎論", 100), ("けんろん", "圏論", 9000)];
    let phrases = phrases.map(|(reading, text, cost)| SourceEntry { reading: reading.into(), text: text.into(), cost, lid: 0, rid: 0 }).into();
    let source = DictSource { japanese: vec![], english: vec![], classes: vec![], matrix: vec![], pairs: vec![], phrases };
    let before = engine.predict(b"kenn", 0, Default::default(), 9);
    engine.extra = Some(Dict::from_bytes(&source.build().unwrap()).unwrap());
    let texts: Vec<String> = engine.predict(b"kenn", 0, Default::default(), 9).into_iter().map(|c| c.text).collect();
    assert_eq!(before.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["圏論", "圏論的"]);
    assert_eq!(texts, ["圏論基礎論", "圏論", "圏論的"]);
    let words = engine.decode(b"kennronnkisoronn", Default::default(), &[], true);
    assert_ne!(words.iter().map(|w| w.text.as_str()).collect::<String>(), "圏論基礎論");
}

/// 足す辞書の語と組は変換に使う。組の中の本体の語は、本体の番号で引ける。
#[test]
fn converts_with_the_extra_dictionary() {
    let entry = |reading: &str, text: &str, cost| SourceEntry { reading: reading.into(), text: text.into(), cost, lid: 1, rid: 1 };
    let source = |japanese, pairs, size: usize| DictSource { japanese, english: vec![], classes: vec![0; size], matrix: vec![0; size * size], pairs, phrases: vec![] };
    let base = source(vec![entry("かい", "回", 100), entry("かい", "階", 300), entry("せんけい", "線型", 100)], vec![], 2645); // 変換が名指しで使う品詞 (pos.rs) が収まる大きさ
    let pair = |a: &str, b: &str, n| (a.to_string(), b.to_string(), n);
    let extra = source(vec![entry("せんぽ", "選点", 100)], vec![pair("線型", "階", 400), pair("選点", "階", 400), pair("無い語", "階", 400)], 0);
    let (base, extra) = base.build_with(&extra).unwrap();
    let mut engine = Engine::new(Dict::from_bytes(&base).unwrap());
    let extra = Dict::from_bytes(&extra).unwrap();
    assert_eq!(extra.stamp, engine.dict.stamp);
    let text = |engine: &Engine, keys: &[u8]| engine.decode(keys, Default::default(), &[], true).iter().map(|w| w.text.as_str()).collect::<String>();
    assert_eq!(text(&engine, b"sennkeikai"), "線型回");
    engine.extra = Some(extra);
    assert_eq!(text(&engine, b"kai"), "回");
    assert_eq!(text(&engine, b"sennkeikai"), "線型階");
    assert_eq!(text(&engine, b"sennpokai"), "選点階");
}

/// つづりを間違えた英単語。勝手には変えず、候補と Tab で直した形を出す。
#[test]
fn suggests_spellings() {
    let engine = engine();
    assert_eq!(engine.spellings("derivd", 3), ["derived"]);
    assert_eq!(engine.spellings("Defind", 3), ["Defined"]);
    assert_eq!(engine.spellings("well-defind", 3), ["well-defined"]);
    // 辞書にある語・短い語・遠い語には出さない
    for typed in ["derived", "shef", "kernel"] {
        assert!(engine.spellings(typed, 3).is_empty(), "{typed}");
    }
    let shown = |keys: &str| engine.decode(keys.as_bytes(), Default::default(), &[], true).iter().map(|w| w.text.as_str()).collect::<String>();
    assert_eq!(shown("derivd"), "derivd");
    let list: Vec<String> = engine.candidates(b"derivd", 0, 6, Default::default(), None).into_iter().map(|c| c.text).collect();
    let at = |text: &str| list.iter().position(|t| t == text).unwrap();
    assert!(at("derived") <= 3, "{list:?}");
    // 途中まででも、Tab なら補う
    assert_eq!(engine.predict(b"derrive", 0, Default::default(), 9)[0].text, "derived");
}

/// 日常のモードでは、Tab はこれまでどおり、確定してアプリに渡す。
#[test]
fn tab_passes_through_in_daily_mode() {
    let mut engine = engine();
    engine.math = None;
    let mut app = App::default();
    for c in "kenn".bytes() {
        app.press(&engine, Key::Char(c));
    }
    app.press(&engine, Key::Predict);
    assert!(!app.last.handled);
    assert_eq!(app.text, "圏");
}
