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

/// 英単語と空白の後は、4 文字以上の英単語に寄せる (etale site)。短い語 (of) は寄せない (nef とは)。
#[test]
fn english_after_english_and_space() {
    assert_eq!(after("konna"), "|こんな");
    assert_eq!(after("derived konna"), "derived |konna");
    assert_eq!(after("of konna"), "of |こんな");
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
    // やり直しても見えているものが変わらないので、すぐ 2 位になる
    let app = run("kennnoteigi ");
    assert_eq!((app.preedit().as_str(), app.focus()), ("県の定義", "県の"));
    let (list, at) = app.last.candidates.unwrap();
    assert_eq!((list[0].as_str(), at), ("圏の", 1));
    assert_eq!(after("kennnoteigi <enter>"), "県の定義|");
    assert_eq!(after("kennnoteigi 2<enter>"), "県の定義|");
    assert_eq!(after("kennnoteigi <s-space><enter>"), "圏の定義|");
    assert_eq!(run("kennnoteigi <right>").focus(), "定義");
    // → なら、何も変えずに最初の文節を選ぶ
    assert_eq!((run("kennnoteigi<right>").focus(), after("kennnoteigi<right>").as_str()), ("圏の", "|圏の定義"));
    // 手で選んだ文節は変えずに、次の文節を選ぶ
    assert_eq!(after("kennno teigi"), "|県の定義");
    let app = run("kennno teigi ");
    assert!(app.preedit().starts_with("県の") && app.focus() != "県の" && app.focus() != "定義", "{}", app.preedit());
    assert_eq!(run("kennnoteigi<left>").focus(), "定義");
}

#[test]
fn chosen_clauses_survive_more_typing() {
    assert_eq!(after("kennno teigi"), "|県の定義");
    assert_eq!(after("kennno teigi<bs><bs><bs>"), "|県の");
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
    let texts: Vec<String> = engine.predict(b"kenn", 0, Default::default(), 9).into_iter().map(|g| g.candidate.text).collect();
    assert_eq!(before.iter().map(|g| g.candidate.text.as_str()).collect::<Vec<_>>(), ["圏論", "圏論的"]);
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
    assert_eq!(engine.predict(b"derrive", 0, Default::default(), 9)[0].candidate.text, "derived");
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

/// 確度の高い予測は、打っている間に見せる。Tab で入るのは、見せたもの。
#[test]
fn foresees_only_what_is_sure() {
    let ahead = |keys: &str| run(keys).session.preview(&engine(), 4).ahead;
    assert_eq!(ahead("deriv"), "derived");
    assert_eq!(after("deriv<tab><enter>"), "derived|");
    // 前の語の続きからも。大文字は大文字のまま
    assert_eq!(ahead("kennnoDeriv"), "Derived");
    assert_eq!(after("kennnoDeriv<tab><enter>"), "圏のDerived|");
    // 打ち始め・打ち終えた語・ほかの語 (京都・共変) と決まらないとき・変換中は出さない
    for keys in ["der", "derived", "kyou", "deriv<tab>", "kennno "] {
        assert_eq!(ahead(keys), "", "{keys}");
    }
    let mut daily = engine();
    daily.math = None;
    let mut app = App::default();
    "deriv".bytes().for_each(|c| app.press(&daily, Key::Char(c)));
    assert_eq!(app.session.preview(&daily, 4).ahead, "");
}

/// Tab で入れた語は、続けて打って、もう一度 Tab を押しても残る。
#[test]
fn predicts_again_after_a_prediction() {
    assert_eq!(after("kyouhenka<tab>kenro<tab>"), "|共変関手圏論");
    assert_eq!(after("kyouhenka<tab>noderi<tab><enter>"), "共変関手のderived|");
    // 入れた語の打鍵と合わせると、けんろんてき で始まる
    assert_eq!(after("kenro<tab>nte<tab>").chars().take(3).collect::<String>(), "|圏論");
    assert_eq!(after("kenro<tab>n<tab><tab>").chars().take(3).collect::<String>(), "|圏論");
}

/// 予測を選んでいる途中の Space は、確定して空白を入れる。次の候補は Tab と ↓。
#[test]
fn space_after_a_prediction_commits_with_a_space() {
    assert_eq!(after("teiginokenn<tab> "), "定義の圏論 |");
    assert_eq!(after("teiginokenn<tab><tab> "), "定義の圏論的 |");
    // 英単語なら、次の英単語にも寄せる
    assert_eq!(after("deriv<tab> konna"), "derived |konna");
    // 続けて打った後と、ほかの文節へ移った後は、ふつうの変換
    assert!(after("kyouhe<tab>no ").starts_with('|'));
    assert!(after("kennnokyouhe<tab><left> ").starts_with('|'));
}

/// Tab で入れた語は、全体を打ったのと同じになる。
#[test]
fn predictions_complete_the_keys_too() {
    let raw = |script: &str| run(script).session.preview(&engine(), 4).raw;
    assert_eq!(raw("kyouhe<tab>"), "kyouhenkanshu");
    assert_eq!(raw("kyouhenk<tab>"), "kyouhenkanshu");
    // ん の n 1 つの後に母音が続いても、読みが変わらない・候補を替えると打鍵も替わる
    assert_eq!((after("kennr<tab>").as_str(), raw("kennr<tab>").as_str()), ("|圏論", "kennronn"));
    assert_eq!((after("kennr<tab><tab>").as_str(), raw("kennr<tab><tab>").as_str()), ("|圏論的", "kennronteki"));
    assert_eq!(raw("derivd<tab>"), "");
    // 続けて打っても、1 字消しても、カタカナにしても、全体の読みから
    assert_eq!(after("kyouhe<tab><f7>"), "|キョウヘンカンシュ");
    assert_eq!(after("kyouhe<tab>no<enter>"), "共変関手の|");
    assert_eq!(after("kennr<tab><tab>n<bs><bs><f6>"), "|けんろんて");
    // Backspace と Esc は、予測の前の打鍵に戻す
    for back in ["kyouhe<tab><bs>", "kyouhe<tab><tab><esc>"] {
        assert_eq!((after(back), raw(back).as_str()), (after("kyouhe"), "kyouhe"), "{back}");
    }
    // ほかの文節へ移って戻ると、ふつうの候補
    assert_eq!(after("kennnokyouhe<tab><left><right><enter>"), "圏の共変関手|");
    assert_eq!(raw("kennnokyouhe<tab><left><esc>"), "kennnokyouhenkanshu");
}

/// 頭に + を付けた修飾付きの語は、打つだけで付く。Space で、そのまま確定して空白が入る。
#[test]
fn some_accented_words_need_no_choice() {
    let mut engine = engine();
    engine.math.as_mut().unwrap().accents = mk_core::Accents::parse("+étale\nČech").0;
    let press = |keys: &str, then: &[Key]| {
        let mut app = App::default();
        for key in keys.bytes().map(Key::Char).chain(then.iter().copied()) {
            app.press(&engine, key);
        }
        (app.session.preview(&engine, 4).list, app.text + "|" + &app.last.preedit.iter().map(|p| p.text.as_str()).collect::<String>())
    };
    assert_eq!(press("etale", &[Key::Space]).1, "étale |");
    assert_eq!(press("kennnoEtale", &[Key::Enter]).1, "圏のÉtale|");
    assert_eq!(press("etale", &[]).0[..2], ["étale", "etale"]);
    assert_eq!(press("etale", &[Key::Down, Key::Enter]).1, "etale|");
    assert_eq!(press("etale", &[Key::Raw, Key::Enter]).1, "etale|");
    assert_eq!(press("\\'etale", &[Key::Enter]).1, "\\'etale|");
    // 印の無い語は、これまでどおり候補に出るだけ
    assert_eq!(press("Cech", &[Key::Space]).1, "Cech |");
}

/// かな 1 文字だけなら、ひらがなが 1 番目。漢字の後ろに送り仮名だけを打ち足しても、漢字にならない。
#[test]
fn a_single_kana_stays_hiragana() {
    let engine = engine();
    let typed = |left: &str, keys: &str| {
        let mut s = Session::default();
        s.read_before(&engine, left);
        let mut out = Output::default();
        for c in keys.bytes() {
            out = s.press(&engine, Key::Char(c));
        }
        let shown: String = out.preedit.iter().map(|p| p.text.as_str()).collect();
        // 変換を始めても、1 番目はそのまま
        let (list, _) = s.press(&engine, Key::Space).candidates.unwrap();
        assert_eq!(list[0], shown, "{left}+{keys}");
        shown
    };
    for (left, keys, want) in [("", "ku", "く"), ("書", "ku", "く"), ("読", "mu", "む"), ("選", "bi", "び"), ("ので,", "ha", "は"), ("$x$", "ka", "か")] {
        assert_eq!(typed(left, keys), want, "{left}+{keys}");
    }
}

/// Shift+Space は、読み直しても見えているものが変わらなければ 2 位を、変われば 1 位を見せる。続けて押すと次へ進む。
#[test]
fn shift_space_goes_to_the_next_candidate() {
    let list = run("ken ").last.candidates.unwrap().0;
    let shown = |script: &str| run(script).focus().to_string();
    assert_eq!(shown("ken"), "");
    assert_eq!(after("ken"), format!("|{}", list[0]));
    assert_eq!(shown("ken<s-space>"), list[1]);
    assert_eq!(shown("ken<s-space><s-space>"), list[2]);
    // 英語と見えていたものは、日本語として読んだ 1 位
    assert_eq!(after("take"), "|take");
    assert_eq!(after("take<s-space>"), "|たけ");
    // 見えているものは一覧の 1 位に置く。途中にあると、上位の候補を飛ばしてしまう
    assert_eq!(run("take<s-space>").last.candidates.unwrap().1, 0);
    // 前に数式があれば、日本語の最初の文節を選ぶ
    assert_eq!(after("$x$ken<s-space>"), format!("|$x${}", list[1]));
    // ↑ は戻る。戻った後も、Shift+Space は進む
    assert_eq!(shown("ken<s-space><up>"), list[0]);
    assert_eq!(shown("ken<s-space><up><s-space>"), list[1]);
    // Space で進めた後と、Space で始めた変換では、戻る
    assert_eq!(shown("ken<s-space> <s-space>"), list[1]);
    assert_eq!(shown("ken  <s-space>"), list[1]);
}

/// 見えていた語に続きの付いた長い語も、見えていた語と同じだけ優先する。発見 を保とうとして、発見者 が 発見 + 射 に負けない。
#[test]
fn a_shown_word_may_grow() {
    let entry = |reading: &str, text: &str, cost| SourceEntry { reading: reading.into(), text: text.into(), cost, lid: 1, rid: 1 };
    let japanese = vec![entry("はっけん", "発見", 100), entry("しゃ", "射", 100), entry("はっけんしゃ", "発見者", 150)];
    let source = DictSource { japanese, english: vec![], classes: vec![0; 2645], matrix: vec![0; 2645 * 2645], pairs: vec![], phrases: vec![] };
    let engine = Engine::new(Dict::from_bytes(&source.build().unwrap()).unwrap());
    let mut app = App::default();
    "hakkennsha".bytes().for_each(|c| app.press(&engine, Key::Char(c)));
    assert_eq!(app.preedit(), "発見者");
}

#[test]
fn a_stuck_key_stops_at_the_limit() {
    let engine = engine();
    let mut app = run(&"a".repeat(299));
    assert!(!app.session.preview(&engine, 4).full);
    app.press(&engine, Key::Char(b'a'));
    assert!(app.session.preview(&engine, 4).full);
    // 超えた文字は、アプリにも渡さず、見えているものも変えない
    let shown = app.preedit();
    for c in *b"ka1$ " {
        app.press(&engine, Key::Char(c));
        assert!(app.last.handled);
        assert_eq!((app.preedit(), app.text.as_str()), (shown.clone(), ""));
    }
    // 消せば、また打てる
    app.press(&engine, Key::Backspace);
    assert!(!app.session.preview(&engine, 4).full);
    app.press(&engine, Key::Char(b'a'));
    assert_eq!(app.preedit(), shown);
    // Esc で全部消え、Enter で全部入る
    let mut other = run(&"a".repeat(400));
    other.press(&engine, Key::Esc);
    assert_eq!((other.preedit(), other.text.as_str(), other.session.is_composing()), (String::new(), "", false));
    app.press(&engine, Key::Enter);
    assert_eq!(app.text, shown);
}

#[test]
fn long_formulas_do_not_count() {
    let engine = engine();
    let formula = format!("${}$", "x+".repeat(200));
    let mut app = run(&formula);
    app.press(&engine, Key::Char(b'a'));
    assert!(!app.session.preview(&engine, 4).full);
    app.press(&engine, Key::Enter);
    assert!(app.text.starts_with(&formula) && app.text.len() > formula.len(), "{}", app.text);
    assert_eq!(run(&format!("${}", "x".repeat(1200))).preedit().len(), 1000);
}

/// 名前は、それで始まる派生語 (Riemannian) より先に出す。
#[test]
fn names_come_before_their_derivatives() {
    let mut engine = engine();
    engine.user.add("riemannian", "riemannian", 3500);
    let ahead = |engine: &Engine, keys: &str| {
        let mut s = Session::default();
        keys.bytes().for_each(|c| drop(s.press(engine, Key::Char(c))));
        let ahead = s.preview(engine, 4).ahead;
        (ahead, s.press(engine, Key::Predict).candidates.map_or(Vec::new(), |c| c.0))
    };
    assert_eq!(ahead(&engine, "riema").0, "riemannian");
    let (names, errors) = mk_core::Names::parse("Riemann\t4500\tリーマン\nGalois\t4500\tガロア\nPoincare\t4700\nTate\t5100");
    assert!(errors.is_empty());
    let math = engine.math.as_mut().unwrap();
    math.names = names;
    math.accents = mk_core::Accents::parse("+Poincaré").0;
    for keys in ["riem", "riema", "rieman"] {
        let (window, list) = ahead(&engine, keys);
        assert_eq!((window.as_str(), &list[..2]), ("Riemann", &["Riemann".to_string(), "riemannian".to_string()][..]), "{keys}");
    }
    // もう見えているものは出さない
    assert_eq!(ahead(&engine, "Riemann").0, "");
    assert_eq!(ahead(&engine, "gar").1[0], "ガロア");
    // かなに読めるつづりは、全体を打っても名前が出る
    assert_eq!(ahead(&engine, "tate").1[0], "Tate");
    // 修飾は付けて出し、続けて打っても残る
    assert_eq!(ahead(&engine, "poinc").0, "Poincaré");
    let mut app = App::default();
    for key in [Key::Char(b'p'), Key::Char(b'o'), Key::Char(b'i'), Key::Char(b'n'), Key::Predict, Key::Char(b'n'), Key::Char(b'o'), Key::Enter] {
        app.press(&engine, key);
    }
    assert_eq!(app.text, "Poincaréの");
}

/// 漢字でもひらがなでも書く語は、打っている間はひらがなで見せ、Space を押すと、いつもの順の候補から選ぶ。
#[test]
fn shows_kana_until_converted() {
    let mut source = common::source();
    source.japanese.extend([("いう", "言う", 100), ("いう", "いう", 600), ("いう", "云う", 900), ("とり", "取り", 100), ("なおす", "直す", 100), ("いっ", "言っ", 100)].map(|(r, t, cost)| SourceEntry {
        reading: r.into(),
        text: t.into(),
        cost,
        lid: common::NOUN,
        rid: common::NOUN,
    }));
    let mut engine = Engine::new(Dict::from_bytes(&source.build().unwrap()).unwrap());
    let (table, errors) = mk_core::KanaFirst::parse("# 説明\n言う\tいう\t五段\n取る\tとる\t五段\n圏\tほか\t名詞\n");
    assert!(errors.is_empty());
    engine.kana_first = table;
    let run = |keys: &[Key]| {
        let mut app = App::default();
        keys.iter().for_each(|&k| app.press(&engine, k));
        app
    };
    let typed = |keys: &str| keys.bytes().map(Key::Char).collect::<Vec<_>>();
    let with = |keys: &str, more: &[Key]| run(&[typed(keys), more.to_vec()].concat());
    assert_eq!(with("iu", &[]).preedit(), "いう");
    assert_eq!(with("iu", &[Key::Enter]).text, "いう");
    // 活用した形も。っ は後ろの子音で決まる。読みが違えば (圏 = ほか) 変えない
    assert_eq!(with("itte", &[]).preedit(), "いって");
    assert_eq!(with("kenn", &[]).preedit(), "圏");
    // Space の 1 回目で漢字、続けて押すと次の候補。Esc で打つのに戻れば、またひらがな
    assert_eq!(with("iu", &[Key::Space]).preedit(), "言う");
    assert_eq!(with("iu", &[Key::Space, Key::Space]).preedit(), "いう");
    assert_eq!(with("iu", &[Key::Space, Key::Esc]).preedit(), "いう");
    // Space で漢字にしたものは、続けて打っても変わらない
    let mut keys = typed("iu");
    keys.push(Key::Space);
    keys.extend(typed("noiu"));
    assert_eq!(run(&keys).preedit(), "言うのいう");
    // ↓ は、見えている形の次から
    let app = with("iu", &[Key::Down]);
    assert_eq!((app.preedit().as_str(), app.last.candidates.unwrap().0[0].as_str()), ("言う", "いう"));
    // 別の漢字の動詞とつながるときは、交ぜ書き (とり直す) にしない
    assert_eq!(with("torinaosu", &[]).preedit(), "取り直す");
    assert_eq!(with("tori", &[]).preedit(), "とり");
    // 読めない行は知らせる
    assert_eq!(mk_core::KanaFirst::parse("言う\tいう\n見る\tみる\t五十段").1.len(), 2);
}

/// 助詞などでないかなの切れ端と、漢字の語をつないだもの (きょ圏) は、候補に出さない。
#[test]
fn leaves_out_patched_candidates() {
    let mut source = common::source();
    source.japanese.extend([("きょけん", "許圏", 100), ("かけん", "可圏", 100), ("か", "か", 100), ("なけん", "名圏", 100)].map(|(r, t, cost)| SourceEntry { reading: r.into(), text: t.into(), cost, lid: common::NOUN, rid: common::NOUN }));
    let engine = Engine::new(Dict::from_bytes(&source.build().unwrap()).unwrap());
    let candidates = |keys: &str| {
        let mut app = App::default();
        keys.bytes().for_each(|c| app.press(&engine, Key::Char(c)));
        app.press(&engine, Key::Space);
        app.last.candidates.unwrap().0
    };
    let has = |keys: &str, text: &str| candidates(keys).iter().any(|c| c == text);
    assert!(has("kyokenn", "許圏") && has("kyokenn", "きょけん") && !has("kyokenn", "きょ圏"));
    // 頭の 1 文字のかなは、コストの差が小さくても出さない。助詞は残す
    assert!(has("kakenn", "可圏") && !has("kakenn", "か圏"));
    assert!(has("nakenn", "な圏"));
}
