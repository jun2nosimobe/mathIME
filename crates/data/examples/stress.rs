//! 本物の辞書で、でたらめなキーと長い打鍵を流す。
use mk_core::{Key, Session};
use std::time::Instant;
fn main() {
    let engine = mk_data::load(&mk_data::root(), mk_data::env_mode()).unwrap().0;
    let mode = std::env::args().nth(1).unwrap_or_default();
    if mode == "hold" {
        // 押し続け・確定せずに打ち続けたとき。打鍵数ごとの、キー 1 つの時間 (窓の候補を含む)
        let text = "derivedkennnotaishoutekinakouzouwomotsukotowoshimesutamenikonojoukennwokateishite";
        let tex = "$\\sum_{i=1}^{n}\\alpha_i\\otimes\\mathcal{O}_X(U_i)\\to";
        std::thread::scope(|scope| {
            for unit in ["a", "n", "k", "w", "-", "ka", "nn", "1", "(", "$", "$a", "A", "kansuu", "well-defined-", "thequickbrownfox", text, tex] {
                let engine = &engine;
                scope.spawn(move || {
                    let mut s = Session::default();
                    let mut slow = [0f64; 10];
                    for (i, c) in unit.bytes().cycle().take(1000).enumerate() {
                        let c = if unit == "$a" && i > 0 { b'a' } else if unit == tex && i >= tex.len() && c == b'$' { b' ' } else { c };
                        let t = Instant::now();
                        s.press(engine, Key::Char(c));
                        s.preview(engine, 4);
                        let ms = t.elapsed().as_secs_f64() * 1e3;
                        slow[i / 100] = slow[i / 100].max(ms);
                        if ms > 1000.0 { break; }
                    }
                    let mut after = String::new();
                    for (name, key) in [("Space", Key::Space), ("Space", Key::Space), ("Esc", Key::Esc), ("Backspace", Key::Backspace), ("Left", Key::Left)] {
                        let t = Instant::now();
                        s.press(engine, key);
                        s.preview(engine, 4);
                        after += &format!(" {name} {:.0}", t.elapsed().as_secs_f64() * 1e3);
                    }
                    println!("{:<18} 100 打鍵ごとの最長 ms: {}  その後{after}", unit.chars().take(18).collect::<String>(), slow.map(|v| format!("{v:.0}")).join(" "));
                });
            }
        });
        return;
    }
    if mode == "long" {
        for (unit, max) in [("overtime", 12), ("overtimework", 10), ("kansuu", 60), ("nn", 150), ("n", 300), ("a", 300), ("$", 300), ("\\{", 100), ("$x$no", 60), ("well-defined-", 20), ("kanrenkeinoatai", 30), ("thequickbrownfox", 15)] {
            let mut s = Session::default();
            let (mut worst, mut total, mut n) = (0f64, 0f64, 0);
            for c in unit.repeat(max).bytes() {
                let t = Instant::now();
                s.press(&engine, Key::Char(c));
                s.preview(&engine, 4);
                let ms = t.elapsed().as_secs_f64() * 1e3;
                worst = worst.max(ms); total += ms; n += 1;
            }
            let t = Instant::now();
            s.press(&engine, Key::Left);
            println!("{unit} x{max} ({n} keys): mean {:.2} worst {:.1} ms, Left {:.1} ms", total / n as f64, worst, t.elapsed().as_secs_f64() * 1e3);
        }
        return;
    }
    let mut seed: u64 = mode.parse().unwrap_or(88172645463325252);
    let mut random = |n: usize| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed % n as u64) as usize };
    let special = [Key::Space, Key::Space, Key::Space, Key::ShiftSpace, Key::Backspace, Key::Backspace, Key::Esc, Key::Left, Key::Right, Key::ShiftLeft, Key::ShiftLeft,
        Key::ShiftRight, Key::Up, Key::Down, Key::Hiragana, Key::Katakana, Key::Raw, Key::Cycle, Key::Cycle, Key::CommitRaw, Key::Enter, Key::Other, Key::Predict, Key::Predict, Key::Predict, Key::Predict];
    let (t, mut worst, mut count) = (Instant::now(), 0f64, 0u64);
    while t.elapsed().as_secs() < 60 {
        let mut s = Session::default();
        let mut log: Vec<Key> = Vec::new();
        let mut shown = String::new();
        let odd = random(3);
        for _ in 0..80 {
            let key = if random(6) > 0 {
                let set: &[u8] = if odd == 0 { b"!\"#$%&'()*+,-./0123456789:;<=>?@ABCXYZ[\\]^_`abcnxyz{|}~" } else { b"aiueoaiueoaiueonnkkssttyyhhrmgdbpzjwxlfcv-'$\\{}.,1" };
                Key::Char(set[random(set.len())])
            } else { special[random(special.len())] };
            log.push(key);
            let composing = s.is_composing();
            let at = Instant::now();
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| { let o = s.press(&engine, key); s.preview(&engine, 4); o }));
            let ms = at.elapsed().as_secs_f64() * 1e3;
            if ms > 200.0 {
                // もう一度流して、打鍵のせいか、PC がほかのことをしていたのかを見分ける
                let (mut again, mut slowest) = (Session::default(), 0f64);
                for &key in &log {
                    let at = Instant::now();
                    again.press(&engine, key);
                    again.preview(&engine, 4);
                    slowest = slowest.max(at.elapsed().as_secs_f64() * 1e3);
                }
                println!("SLOW {ms:.0} ms at {:.1} s, again {slowest:.1} ms {log:?}", t.elapsed().as_secs_f64());
            }
            worst = worst.max(ms);
            count += 1;
            let Ok(out) = r else { println!("PANIC {log:?}"); return };
            let now: String = out.preedit.iter().map(|p| p.text.as_str()).collect();
            if composing && matches!(key, Key::Enter | Key::Other) && out.commit != shown { println!("MISMATCH {log:?} {shown} {}", out.commit); return; }
            if s.is_composing() == now.is_empty() { println!("EMPTY {log:?}"); return; }
            shown = now;
        }
    }
    println!("{count} keys, worst {worst:.1} ms");
}
