//! 下線の付け方。打ちかけは細い線、選んでいる文節は太い線。

use crate::guard;
use std::cell::Cell;
use windows::core::{implement, Result, BSTR, GUID};
use windows::Win32::Foundation::{E_INVALIDARG, S_FALSE};
use windows::Win32::UI::TextServices::*;

pub const PLAIN: GUID = GUID::from_u128(0xfd95a665_414e_4c17_b2ce_e14ebc7ebedc);
pub const FOCUS: GUID = GUID::from_u128(0xb99d7c06_dd7d_4f11_aade_8794ab3403c5);

#[implement(ITfDisplayAttributeInfo)]
pub struct Attribute(pub GUID);

impl ITfDisplayAttributeInfo_Impl for Attribute_Impl {
    fn GetGUID(&self) -> Result<GUID> {
        Ok(self.0)
    }

    fn GetDescription(&self) -> Result<BSTR> {
        Ok("mathkeyboard".into())
    }

    fn GetAttributeInfo(&self, to: *mut TF_DISPLAYATTRIBUTE) -> Result<()> {
        if to.is_null() {
            return Err(E_INVALIDARG.into());
        }
        let focus = self.0 == FOCUS;
        let value = TF_DISPLAYATTRIBUTE {
            lsStyle: TF_LS_SOLID,
            fBoldLine: focus.into(),
            bAttr: if focus { TF_ATTR_TARGET_CONVERTED } else { TF_ATTR_INPUT },
            ..Default::default()
        };
        unsafe { to.write(value) };
        Ok(())
    }

    fn SetAttributeInfo(&self, _: *const TF_DISPLAYATTRIBUTE) -> Result<()> {
        Ok(())
    }

    fn Reset(&self) -> Result<()> {
        Ok(())
    }
}

#[implement(IEnumTfDisplayAttributeInfo)]
#[derive(Default)]
pub struct List(Cell<usize>);

impl IEnumTfDisplayAttributeInfo_Impl for List_Impl {
    fn Clone(&self) -> Result<IEnumTfDisplayAttributeInfo> {
        guard(|| Ok(List(Cell::new(self.0.get())).into()))
    }

    fn Next(&self, count: u32, to: *mut Option<ITfDisplayAttributeInfo>, got: *mut u32) -> Result<()> {
        guard(|| {
            let mut n = 0;
            while n < count as usize && self.0.get() < 2 {
                unsafe { to.add(n).write(Some(Attribute([PLAIN, FOCUS][self.0.get()]).into())) };
                self.0.set(self.0.get() + 1);
                n += 1;
            }
            if !got.is_null() {
                unsafe { got.write(n as u32) };
            }
            if n < count as usize {
                return Err(S_FALSE.into());
            }
            Ok(())
        })
    }

    fn Reset(&self) -> Result<()> {
        self.0.set(0);
        Ok(())
    }

    fn Skip(&self, count: u32) -> Result<()> {
        self.0.set(self.0.get().saturating_add(count as usize).min(2));
        Ok(())
    }
}
