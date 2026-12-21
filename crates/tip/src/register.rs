//! Windows への登録と取り消し (管理者で動かす)。人ごとの一覧への追加は tools/install.ps1 でする。

use crate::{CLSID, LANGUAGE, PROFILE};
use windows::core::{w, Result, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, HINSTANCE};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Registry::{RegDeleteTreeW, RegSetKeyValueW, HKEY_LOCAL_MACHINE, REG_SZ};
use windows::Win32::UI::Input::KeyboardAndMouse::HKL;
use windows::Win32::UI::TextServices::*;

const CATEGORIES: [GUID; 4] = [GUID_TFCAT_TIP_KEYBOARD, GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER, GUID_TFCAT_TIPCAP_IMMERSIVESUPPORT, GUID_TFCAT_TIPCAP_SYSTRAYSUPPORT];

fn class_key() -> String {
    format!("Software\\Classes\\CLSID\\{{{CLSID:?}}}")
}

fn set(key: &str, name: PCWSTR, value: &HSTRING) -> Result<()> {
    let bytes = (value.len() as u32 + 1) * 2;
    unsafe { RegSetKeyValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), name, REG_SZ.0, Some(value.as_ptr().cast()), bytes).ok() }
}

pub fn register(module: HINSTANCE) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut path = [0; 1024];
        let len = GetModuleFileNameW(Some(module.into()), &mut path) as usize;
        let path = HSTRING::from_wide(&path[..len]);
        set(&class_key(), PCWSTR::null(), &"mathkeyboard".into())?;
        let server = class_key() + "\\InprocServer32";
        set(&server, PCWSTR::null(), &path)?;
        set(&server, w!("ThreadingModel"), &"Apartment".into())?;
        let name: Vec<u16> = "mathkeyboard (試作)".encode_utf16().collect();
        // 入力方式の一覧とタスクバーのアイコン。無いと Windows は言語の名前 (日本) を出す。作れなければアイコン無しで登録する
        let icon = icon_path(&path.to_string_lossy());
        let icon: Vec<u16> = match mk_icon::ico("数").map(|bytes| std::fs::write(&icon, bytes)) {
            Ok(Ok(())) => icon.encode_utf16().collect(),
            _ => Vec::new(),
        };
        let profiles: ITfInputProcessorProfileMgr = CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)?;
        // 既定では、どの人の一覧にも出さない
        profiles.RegisterProfile(&CLSID, LANGUAGE, &PROFILE, &name, &icon, 0, HKL::default(), 0, false, 0)?;
        let categories: ITfCategoryMgr = CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)?;
        for category in &CATEGORIES {
            categories.RegisterCategory(&CLSID, category, &CLSID)?;
        }
        Ok(())
    }
}

/// DLL の隣の mathkeyboard.ico。
fn icon_path(dll: &str) -> String {
    std::path::Path::new(dll).with_file_name("mathkeyboard.ico").to_string_lossy().into_owned()
}

/// 一部が残っていても、消せるものはすべて消す。
pub fn unregister(module: HINSTANCE) -> Result<()> {
    unsafe {
        let mut path = [0; 1024];
        let len = GetModuleFileNameW(Some(module.into()), &mut path) as usize;
        let _ = std::fs::remove_file(icon_path(&String::from_utf16_lossy(&path[..len])));
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let categories: ITfCategoryMgr = CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)?;
        for category in &CATEGORIES {
            let _ = categories.UnregisterCategory(&CLSID, category, &CLSID);
        }
        let profiles: ITfInputProcessorProfileMgr = CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)?;
        let _ = profiles.UnregisterProfile(&CLSID, LANGUAGE, &PROFILE, 0);
        for key in [class_key(), "Software\\mathkeyboard".into()] {
            let result = RegDeleteTreeW(HKEY_LOCAL_MACHINE, &HSTRING::from(key));
            if result != ERROR_FILE_NOT_FOUND {
                result.ok()?;
            }
        }
        Ok(())
    }
}
