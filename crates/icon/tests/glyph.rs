use windows::Win32::Graphics::Gdi::{DeleteObject, GetObjectW, BITMAP};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

/// 作れて、正方形で、色のビットマップが 32 bit であること。空や長い文字列でも落ちないこと。
#[test]
fn makes_icons() {
    for letter in ["あ", "A", "数", "", " ", "とても長い文字列です"] {
        let icon = mk_icon::glyph(letter).unwrap();
        let mut info = ICONINFO::default();
        let mut bm = BITMAP::default();
        unsafe {
            GetIconInfo(icon, &mut info).unwrap();
            GetObjectW(info.hbmColor.into(), size_of::<BITMAP>() as i32, Some((&mut bm as *mut BITMAP).cast()));
            let _ = DeleteObject(info.hbmColor.into());
            let _ = DeleteObject(info.hbmMask.into());
            DestroyIcon(icon).unwrap();
        }
        assert!(bm.bmWidth >= 16 && bm.bmWidth == bm.bmHeight && bm.bmBitsPixel == 32, "{letter}");
    }
}
