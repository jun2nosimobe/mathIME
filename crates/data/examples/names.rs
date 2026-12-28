//! 名前 (settings/names.tsv) が、途中まで打ったときに予測に出るか。none を付けると、名前の表を使わないとき。
//!   cargo run --release -p mk-data --example names [none]
//! 後ろに打鍵を書くと、その打鍵で窓に出るものと、Tab の候補を見せる。
use mk_core::{Engine, Key, Session};

/// 窓に出る予測と、Tab を押したときの候補。
fn typed(engine: &Engine, keys: &str) -> (String, Vec<String>) {
    let mut s = Session::default();
    keys.bytes().for_each(|c| drop(s.press(engine, Key::Char(c))));
    let ahead = s.preview(engine, 4).ahead;
    let list = s.press(engine, Key::Predict).candidates.map_or(Vec::new(), |c| c.0);
    (ahead, list)
}

fn main() {
    let mut engine = mk_data::load(&mk_data::root(), mk_core::Mode::Math).unwrap().0;
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let names = std::mem::take(&mut engine.math.as_mut().unwrap().names);
    if args.first().map(String::as_str) == Some("none") {
        args.remove(0);
    } else {
        engine.math.as_mut().unwrap().names = mk_data::load(&mk_data::root(), mk_core::Mode::Math).unwrap().0.math.unwrap().names;
    }
    if !args.is_empty() {
        for keys in &args {
            let (ahead, list) = typed(&engine, keys);
            println!("{keys}\t窓: {ahead}\tTab: {}", list.join(" "));
        }
        return;
    }
    for (title, list) in [("英語", &names.english), ("日本語", &names.japanese)] {
        for count in [3, 4, 5, 6] {
            let (mut window, mut first, mut third, mut all) = (0, 0, 0, 0);
            for n in list.iter().filter(|n| !n.text.contains('-')) {
                let keys = if title == "英語" { String::from_utf8(n.key.clone()).unwrap() } else { mk_core::romaji::keys_for(&mk_core::kana::hiragana(&n.key), &engine.habits).unwrap_or_default() };
                if keys.len() <= count {
                    continue;
                }
                let (ahead, tab) = typed(&engine, &keys[..count]);
                let same = |t: &String| mk_core::accents::unaccented(t).unwrap_or(t.clone()) == n.text;
                all += 1;
                window += same(&ahead) as u32;
                first += tab.first().is_some_and(same) as u32;
                third += tab.iter().take(3).any(same) as u32;
            }
            let share = |n: u32| 100.0 * f64::from(n) / f64::from(all);
            println!("{title} {count} 打鍵 ({all} 個): 窓 {:.0}%  Tab の 1 番目 {:.0}%  3 番目まで {:.0}%", share(window), share(first), share(third));
        }
    }
}
