//! 1 打鍵の時間の内訳。評価の文を 1 字ずつ打ち、変換と、窓に出す候補の時間を分けて測る。
use mk_core::{Context, Key, Session};
use std::time::Instant;
fn main() {
    let t = Instant::now();
    let e = mk_data::load(&mk_data::root(), mk_data::env_mode()).unwrap().0;
    println!("読み込み {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let cases = mk_data::check::cases().unwrap();
    let (mut press, mut preview, mut plain) = (vec![], vec![], vec![]);
    let mut ahead = vec![];
    for c in cases.iter().filter(|c| matches!(c.kind.as_str(), "tex" | "mixed" | "sentence")).step_by(3) {
        let mut s = Session::default();
        for (i, b) in c.keys.bytes().enumerate() {
            let time = |v: &mut Vec<f64>, f: &mut dyn FnMut()| { let t = Instant::now(); f(); v.push(t.elapsed().as_secs_f64() * 1e3) };
            time(&mut plain, &mut || { std::hint::black_box(e.decode(&c.keys.as_bytes()[..=i], Context::default(), &[], false)); });
            time(&mut press, &mut || { s.press(&e, if b == b' ' { Key::Space } else { Key::Char(b) }); });
            time(&mut preview, &mut || { std::hint::black_box(s.preview(&e, 4)); });
            time(&mut ahead, &mut || { std::hint::black_box(s.prospects(&e).count()); });
        }
    }
    for (name, v) in [("全体の変換だけ", &mut plain), ("キーを押す", &mut press), ("窓の候補", &mut preview), ("窓の予測", &mut ahead)] {
        v.sort_by(f64::total_cmp);
        let at = |q: f64| v[((v.len() - 1) as f64 * q) as usize];
        println!("{name}: 平均 {:.3}  中央値 {:.3}  95% {:.3}  99% {:.3}  最長 {:.1} ms ({})", v.iter().sum::<f64>() / v.len() as f64, at(0.5), at(0.95), at(0.99), at(1.0), v.len());
    }
}
