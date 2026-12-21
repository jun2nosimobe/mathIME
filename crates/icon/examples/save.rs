//! glyph の結果を PNG に書き出して確かめる。
//! cargo run --release -p mk-icon --example save -- <出力先>

use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

fn main() -> windows::core::Result<()> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    // 入力方式の一覧に使う .ico
    std::fs::write(dir.join("suu.ico"), mk_icon::ico("数")?).unwrap();
    for (name, letter) in [("a", "あ"), ("latin", "A"), ("suu", "数")] {
        let icon = mk_icon::glyph(letter)?;
        let (n, bgra) = read(icon)?;
        unsafe { DestroyIcon(icon)? };
        let alpha: Vec<u8> = bgra.chunks(4).map(|p| p[3]).collect();
        println!("{letter}: {n}x{n}, alpha {}..{}, corner {}", alpha.iter().min().unwrap(), alpha.iter().max().unwrap(), alpha[0]);
        // 実寸の RGBA
        let rgba: Vec<u8> = bgra.chunks(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
        png(&dir.join(format!("{name}.png")), n, n, 4, &rgba);
        // 白と #202020 に重ねて 8 倍に拡大し、横に並べる。3 枚目は明るいタスクバー用の黒い字を白に重ねたもの
        let k = 8;
        let (w, h) = (n * k * 3, n * k);
        let mut img = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let (bg, sx, panel) = (if x / (n * k) == 1 { 32.0 } else { 255.0 }, x / k % n, x / (n * k));
                let p = &bgra[((y / k) * n + sx) * 4..][..4];
                let a = p[3] as f32 / 255.0;
                for c in 0..3 {
                    let fg = if panel == 2 { 0.0 } else { p[2 - c] as f32 };
                    img[(y * w + x) * 3 + c] = (fg * a + bg * (1.0 - a)).round() as u8;
                }
            }
        }
        png(&dir.join(format!("{name}_bg.png")), w, h, 3, &img);
    }
    Ok(())
}

/// アイコンの色のビットマップを上から下の BGRA で読む。
fn read(icon: windows::Win32::UI::WindowsAndMessaging::HICON) -> windows::core::Result<(usize, Vec<u8>)> {
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(icon, &mut info)? };
    let mut bm = BITMAP::default();
    unsafe { GetObjectW(info.hbmColor.into(), size_of::<BITMAP>() as i32, Some((&mut bm as *mut BITMAP).cast())) };
    let n = bm.bmWidth as usize;
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: n as i32,
        biHeight: -(n as i32),
        biPlanes: 1,
        biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut buf = vec![0u8; n * n * 4];
    unsafe {
        let dc = CreateCompatibleDC(None);
        GetDIBits(dc, info.hbmColor, 0, n as u32, Some(buf.as_mut_ptr().cast()), &mut bmi, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
    }
    Ok((n, buf))
}

/// 無圧縮 (stored) の deflate で PNG を書く。
fn png(path: &std::path::Path, w: usize, h: usize, ch: usize, px: &[u8]) {
    let mut raw = Vec::new();
    for row in px.chunks(w * ch) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, b) in blocks.iter().enumerate() {
        z.push((i + 1 == blocks.len()) as u8);
        let l = b.len() as u16;
        z.extend_from_slice(&l.to_le_bytes());
        z.extend_from_slice(&(!l).to_le_bytes());
        z.extend_from_slice(b);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, if ch == 4 { 6 } else { 2 }, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (ty, data) in [(b"IHDR", &ihdr), (b"IDAT", &z), (b"IEND", &Vec::new())] {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(ty);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    std::fs::write(path, out).unwrap();
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &x in data {
        c ^= x as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}
