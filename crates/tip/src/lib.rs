//! アプリの中で動く部分 (TSF の TIP)。キーを mathkeyboard.exe に渡し、返ってきた文字をアプリに入れる。
//! 変換はしない。ここで落ちるとアプリごと落ちるので、外から呼ばれる所はすべて guard で包む。

mod attribute;
mod button;
mod keys;
mod link;
mod register;
mod service;

#[doc(hidden)]
pub use {link::SHIFT, service::new_parts};
pub use service::new_service;

use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::core::{implement, IUnknown, Interface, Ref, Result, BOOL, GUID, HRESULT};
use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, HINSTANCE, S_FALSE, S_OK};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;

pub const CLSID: GUID = GUID::from_u128(0xf6038cd2_4739_4a9c_9ce9_f96b69a5c8f0);
pub const PROFILE: GUID = GUID::from_u128(0xf2c84b94_359e_449e_84cf_7eda93f5abeb);
/// 日本語。
pub const LANGUAGE: u16 = 0x0411;

static MODULE: AtomicIsize = AtomicIsize::new(0);

/// 中で panic しても、アプリを巻き込まない。
pub(crate) fn guard<T>(body: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(body)).unwrap_or_else(|_| Err(E_FAIL.into()))
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, id: *const GUID, object: *mut *mut c_void) -> Result<()> {
        guard(|| {
            if !outer.is_null() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            unsafe { new_service().query(id, object).ok() }
        })
    }

    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}

#[no_mangle]
extern "system" fn DllMain(module: HINSTANCE, reason: u32, _: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        MODULE.store(module.0 as isize, Ordering::Relaxed);
    }
    true.into()
}

#[no_mangle]
unsafe extern "system" fn DllGetClassObject(class: *const GUID, id: *const GUID, object: *mut *mut c_void) -> HRESULT {
    if *class != CLSID {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    guard(|| {
        let factory: IClassFactory = Factory.into();
        unsafe { factory.query(id, object).ok() }
    })
    .into()
}

/// 途中で外されると危ないので、アプリが終わるまで居続ける。
#[no_mangle]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

#[no_mangle]
extern "system" fn DllRegisterServer() -> HRESULT {
    guard(|| register::register(HINSTANCE(MODULE.load(Ordering::Relaxed) as _))).map_or_else(|e| e.code(), |_| S_OK)
}

#[no_mangle]
extern "system" fn DllUnregisterServer() -> HRESULT {
    guard(|| register::unregister(HINSTANCE(MODULE.load(Ordering::Relaxed) as _))).map_or_else(|e| e.code(), |_| S_OK)
}
