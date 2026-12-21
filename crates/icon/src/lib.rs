//! 文字 1 つのアイコンを描く。
//! GDI で 4 倍の大きさに白く描いて縮め、その濃さを透明度にする。

use windows::core::{w, Error, Result};
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::HiDpi::{
    GetDpiForSystem, GetSystemMetricsForDpi, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_SYSTEM_AWARE,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO, SM_CXSMICON};

/// 縦横この倍率で描いてから縮める。
const SS: usize = 4;

/// 使い終わったら、受け取った側が DestroyIcon で消す。
pub fn glyph(letter: &str) -> Result<HICON> {
    let n = small_icon_size();
    let cover = coverage(letter, n)?;
    let v = if light_taskbar() { 0 } else { 255 };
    let mut color = Dib::new(n)?;
    for (px, &a) in color.bits().as_chunks_mut::<4>().0.iter_mut().zip(&cover) {
        *px = [v, v, v, a];
    }
    // 透明度を持つので、マスクは全部 0 でよい
    let zeros = vec![0u8; n.div_ceil(16) * 2 * n];
    let mask = Gdi(unsafe { CreateBitmap(n as i32, n as i32, 1, 1, Some(zeros.as_ptr().cast())) }.into());
    if mask.0.is_invalid() {
        return Err(Error::from_thread());
    }
    let info = ICONINFO {
        fIcon: true.into(),
        hbmMask: HBITMAP(mask.0 .0),
        hbmColor: HBITMAP(color.obj.0 .0),
        ..Default::default()
    };
    // CreateIconIndirect は複製を作るので、元の 2 枚は drop で消す
    unsafe { CreateIconIndirect(&info) }
}

/// 文字 1 つの .ico ファイルの中身。入力方式の一覧のアイコンにする (Windows が読むのはファイルだけ)。
/// 色は今のタスクバーに合わせる。大きさは DPI ごとの小アイコンの幅を並べる。
pub fn ico(letter: &str) -> Result<Vec<u8>> {
    const SIZES: [usize; 7] = [16, 20, 24, 32, 40, 48, 64];
    let v = if light_taskbar() { 0 } else { 255 };
    let mut images = Vec::new();
    for n in SIZES {
        let cover = coverage(letter, n)?;
        let mask_row = n.div_ceil(32) * 4;
        let mut bmp = Vec::with_capacity(40 + n * n * 4 + mask_row * n);
        // BITMAPINFOHEADER。高さは色と透過のマスクの 2 枚分
        for (x, len) in [(40u32, 4), (n as u32, 4), (2 * n as u32, 4), (1, 2), (32, 2), (0, 4), (0, 4), (0, 4), (0, 4), (0, 4), (0, 4)] {
            bmp.extend_from_slice(&x.to_le_bytes()[..len]);
        }
        // 下の行から並べる
        for row in cover.chunks(n).rev() {
            for &a in row {
                bmp.extend_from_slice(&[v, v, v, a]);
            }
        }
        bmp.resize(bmp.len() + mask_row * n, 0);
        images.push((n, bmp));
    }
    let mut out = Vec::new();
    for x in [0u16, 1, images.len() as u16] {
        out.extend_from_slice(&x.to_le_bytes());
    }
    let mut offset = 6 + 16 * images.len();
    for (n, bmp) in &images {
        out.extend_from_slice(&[*n as u8, *n as u8, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(bmp.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += bmp.len();
    }
    for (_, bmp) in &images {
        out.extend_from_slice(bmp);
    }
    Ok(out)
}

/// 文字の濃さ (0..=255) を n×n で返す。字の外接矩形の中心をアイコンの中心に合わせる。
fn coverage(letter: &str, n: usize) -> Result<Vec<u8>> {
    let big = n * SS;
    let wd = big * 2; // はみ出さないよう広めに描く
    let mut canvas = Dib::new(wd)?;
    canvas.bits().fill(0);
    let font = Gdi(unsafe {
        CreateFontW(-((big * 15 / 16) as i32), 0, 0, 0, FW_SEMIBOLD.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_TT_PRECIS,
            CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Yu Gothic UI"))
    }
    .into());
    // DC を後に作り先に消して、選択中のまま物を消さないようにする
    let dc = Dc(unsafe { CreateCompatibleDC(None) });
    if font.0.is_invalid() || dc.0.is_invalid() {
        return Err(Error::from_thread());
    }
    let mut text: Vec<u16> = letter.encode_utf16().collect();
    let mut rc = RECT { left: 0, top: 0, right: wd as i32, bottom: wd as i32 };
    unsafe {
        SelectObject(dc.0, canvas.obj.0);
        SelectObject(dc.0, font.0);
        SetTextColor(dc.0, COLORREF(0xFF_FFFF));
        SetBkMode(dc.0, TRANSPARENT);
        if !text.is_empty() {
            // 空のスライスを渡すと DrawTextW が不正な場所を読む
            DrawTextW(dc.0, &mut text, &mut rc, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        }
        let _ = GdiFlush();
    }
    let px = canvas.bits();
    let at = |x: usize, y: usize| px[(y * wd + x) * 4 + 1]; // 緑の値を濃さとする
    let (mut x0, mut y0, mut x1, mut y1) = (wd, wd, 0, 0);
    for y in 0..wd {
        for x in 0..wd {
            if at(x, y) != 0 {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
    }
    let mut out = vec![0u8; n * n];
    if x0 >= x1 {
        return Ok(out); // 空白など
    }
    let ox = (x0 + x1) as isize / 2 - big as isize / 2;
    let oy = (y0 + y1) as isize / 2 - big as isize / 2;
    for (i, o) in out.iter_mut().enumerate() {
        let mut sum = 0u32;
        for d in 0..SS * SS {
            let x = ox + ((i % n) * SS + d % SS) as isize;
            let y = oy + ((i / n) * SS + d / SS) as isize;
            if (0..wd as isize).contains(&x) && (0..wd as isize).contains(&y) {
                sum += at(x as usize, y as usize) as u32;
            }
        }
        *o = (sum / (SS * SS) as u32) as u8;
    }
    Ok(out)
}

/// システムの DPI での小アイコンの幅。DPI を意識しないアプリの中でも本当の値を取る。
fn small_icon_size() -> usize {
    unsafe {
        let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        let n = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem());
        if !old.is_invalid() {
            SetThreadDpiAwarenessContext(old);
        }
        n.clamp(16, 256) as usize
    }
}

/// タスクバーが明るい色か。読めなければ暗いとみなす。
fn light_taskbar() -> bool {
    let (mut v, mut len) = (0u32, 4u32);
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("SystemUsesLightTheme"), RRF_RT_REG_DWORD, None, Some((&mut v as *mut u32).cast()), Some(&mut len))
    };
    r.is_ok() && v != 0
}

/// 上から下へ並ぶ 32 bit の正方形 DIB。
struct Dib {
    obj: Gdi,
    bits: *mut u8,
    len: usize,
}

impl Dib {
    fn new(n: usize) -> Result<Self> {
        let bmi = BITMAPINFO {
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
        let mut bits = std::ptr::null_mut();
        let obj = Gdi(unsafe { CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) }?.into());
        if bits.is_null() {
            return Err(Error::from_thread());
        }
        Ok(Self { obj, bits: bits.cast(), len: n * n * 4 })
    }

    fn bits(&mut self) -> &mut [u8] {
        // CreateDIBSection が確保した領域で、obj が生きている間は有効
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.len) }
    }
}

struct Gdi(HGDIOBJ);

impl Drop for Gdi {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { DeleteObject(self.0) };
        }
    }
}

struct Dc(HDC);

impl Drop for Dc {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { DeleteDC(self.0) };
        }
    }
}
