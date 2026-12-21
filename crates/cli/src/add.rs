//! mk add。足し方は mk-data にあり、ここでは結果を書くだけ。

use crate::Result;
use mk_core::Engine;
use mk_data::add::{add, Added};

pub fn run(engine: &mut Engine, args: &[String]) -> Result<()> {
    let (reading, text) = (&args[0], &args[1]);
    let show = |changes: &[String]| changes.iter().for_each(|t| println!("    {t}"));
    match add(engine, reading, text, args.get(2).map(|c| c.parse()).transpose()?)? {
        Added::Needless => println!("「{reading}」は、足さなくても「{text}」になります。"),
        Added::Done { cost, before, guarded, changes } => {
            println!("コスト {cost} にしました (正しかった {guarded} 文は変わりません)。");
            show(&changes);
            println!("足しました: {reading} → {text} (前は {before})");
        }
        Added::Breaks { cost, changes } => {
            println!("「{text}」が 1 位になるコスト ({cost}) では、次が変わります:");
            show(&changes);
            println!("足していません。よければ、コストを書いて足してください: mk add {reading} {text} {cost}");
        }
    }
    Ok(())
}

/// 一覧の語を、短いものから順に足す。短い語を足すだけで出るようになった長い語は、足さない。
pub fn list(engine: &mut Engine, path: &str) -> Result<()> {
    let text = std::fs::read_to_string(path)?;
    let lines = text.lines().filter(|l| !l.starts_with('#'));
    let mut words: Vec<(&str, &str)> = lines.filter_map(|l| l.split_once([' ', '\t'])).collect();
    words.sort_by_key(|w| w.0.chars().count());
    for (reading, text) in words {
        match add(engine, reading, text, None) {
            Ok(Added::Needless) => println!("不要\t{reading}\t{text}"),
            Ok(Added::Done { cost, before, changes, .. }) => println!("追加\t{reading}\t{text}\t{cost}\t{before}\t{}", changes.join("、")),
            Ok(Added::Breaks { cost, changes }) => println!("保留\t{reading}\t{text}\t{cost}\t{}", changes.join("、")),
            Err(e) => println!("失敗\t{reading}\t{text}\t{e}"),
        }
    }
    Ok(())
}
