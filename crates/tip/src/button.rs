//! タスクバーの入力の表示。入なら「あ」(数学のモード) か「日」(日常のモード)、切なら「A」。押すと入切が切り替わる。

use crate::guard;
use crate::service::Core;
use std::rc::Rc;
use windows::core::{implement, IUnknown, Interface, Ref, Result, BOOL, BSTR, GUID};
use windows::Win32::Foundation::{E_INVALIDARG, E_NOTIMPL, POINT, RECT};
use windows::Win32::System::Ole::CONNECT_E_CANNOTCONNECT;
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::HICON;

#[implement(ITfLangBarItemButton, ITfSource)]
pub struct Button(pub Rc<Core>);

impl ITfLangBarItem_Impl for Button_Impl {
    fn GetInfo(&self, to: *mut TF_LANGBARITEMINFO) -> Result<()> {
        if to.is_null() {
            return Err(E_INVALIDARG.into());
        }
        let mut info = TF_LANGBARITEMINFO {
            clsidService: crate::CLSID,
            // Windows 8 からは、この番号のものだけがタスクバーに出る
            guidItem: GUID_LBI_INPUTMODE,
            dwStyle: TF_LBI_STYLE_BTN_BUTTON | TF_LBI_STYLE_SHOWNINTRAY,
            ..Default::default()
        };
        for (to, from) in info.szDescription.iter_mut().zip("mathIME".encode_utf16()) {
            *to = from;
        }
        unsafe { to.write(info) };
        Ok(())
    }

    fn GetStatus(&self) -> Result<u32> {
        Ok(0)
    }

    fn Show(&self, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetTooltipString(&self) -> Result<BSTR> {
        Ok(if crate::link::is_elevated() {
            "mathIME: 管理者のアプリでは使えません (英数)"
        } else if self.0.is_off() {
            "mathIME: 切 (英数)"
        } else if self.0.is_daily() {
            "mathIME: 入 (日常のモード)"
        } else {
            "mathIME: 入 (数学のモード: 日本語・英語・TeX)"
        }
        .into())
    }
}

impl ITfLangBarItemButton_Impl for Button_Impl {
    fn OnClick(&self, click: TfLBIClick, _: &POINT, _: *const RECT) -> Result<()> {
        guard(|| {
            if click == TF_LBI_CLK_LEFT {
                self.0.switch(self.0.is_off());
            }
            Ok(())
        })
    }

    fn InitMenu(&self, _: Ref<ITfMenu>) -> Result<()> {
        Ok(())
    }

    fn OnMenuSelect(&self, _: u32) -> Result<()> {
        Ok(())
    }

    fn GetIcon(&self) -> Result<HICON> {
        guard(|| mk_icon::glyph(self.0.mark()))
    }

    fn GetText(&self) -> Result<BSTR> {
        Ok(self.0.mark().into())
    }
}

impl ITfSource_Impl for Button_Impl {
    fn AdviseSink(&self, id: *const GUID, sink: Ref<IUnknown>) -> Result<u32> {
        guard(|| {
            if unsafe { id.as_ref() } != Some(&ITfLangBarItemSink::IID) {
                return Err(CONNECT_E_CANNOTCONNECT.into());
            }
            self.0.set_bar(Some(sink.ok()?.cast()?));
            Ok(1)
        })
    }

    fn UnadviseSink(&self, _: u32) -> Result<()> {
        guard(|| {
            self.0.set_bar(None);
            Ok(())
        })
    }
}
