// SPDX-License-Identifier: MIT
//! `lbfhash_shell.dll` — adds a "Hashes" tab to the Properties dialog of files.
//!
//! Safety rules for code running inside explorer.exe:
//! * every exported function and COM method is wrapped in `lbf_shell::module::guard*`
//!   (the DLL is built with `panic = "unwind"`, profile `release-shellext`);
//! * hashing only starts when the tab is first shown, on a worker thread that holds
//!   a module reference so the DLL cannot unload underneath it;
//! * no settings parsing, no network, no registry writes.

mod page;
mod strings;

use lbf_shell::module::{self, ModuleRef};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_NOTIMPL, E_POINTER, HINSTANCE, LPARAM};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl, IDataObject};
use windows::Win32::System::Registry::HKEY;
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows::Win32::UI::Controls::LPFNSVADDPROPSHEETPAGE;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{IShellExtInit, IShellExtInit_Impl, IShellPropSheetExt, IShellPropSheetExt_Impl};
use windows_core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref, implement};

/// Must match `CLSID_PROPSHEET` in the app's `integration.rs`.
pub const CLSID_PROPSHEET: GUID = GUID::from_u128(0x7c6e2b4a_1f3d_4e8a_9b52_6d0a8c3f5e21);

/// Maximum number of selected files handled by one page.
const MAX_FILES: usize = 32;

static HMODULE_DLL: AtomicIsize = AtomicIsize::new(0);

pub(crate) fn dll_instance() -> HINSTANCE {
    HINSTANCE(HMODULE_DLL.load(Ordering::Relaxed) as *mut c_void)
}

/// # Safety
/// Called by the loader.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(hinst: HINSTANCE, reason: u32, _reserved: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        HMODULE_DLL.store(hinst.0 as isize, Ordering::Relaxed);
    }
    true.into()
}

/// # Safety
/// Called by COM with valid out-pointers.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(rclsid: *const GUID, riid: *const GUID, ppv: *mut *mut c_void) -> HRESULT {
    module::guard(E_FAIL, || {
        if ppv.is_null() || rclsid.is_null() || riid.is_null() {
            return E_POINTER;
        }
        // SAFETY: pointers checked above.
        unsafe {
            *ppv = std::ptr::null_mut();
            if *rclsid != CLSID_PROPSHEET {
                return CLASS_E_CLASSNOTAVAILABLE;
            }
            let factory: IClassFactory = Factory { _m: ModuleRef::new() }.into();
            factory.query(riid, ppv)
        }
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    module::can_unload()
}

#[implement(IClassFactory)]
struct Factory {
    _m: ModuleRef,
}

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, riid: *const GUID, ppv: *mut *mut c_void) -> windows_core::Result<()> {
        module::guard_result(|| {
            if ppv.is_null() {
                return Err(E_POINTER.into());
            }
            // SAFETY: ppv checked.
            unsafe { *ppv = std::ptr::null_mut() };
            if !outer.is_null() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let ext: IUnknown = PropSheetExt { files: Mutex::new(vec![]), _m: ModuleRef::new() }.into();
            // SAFETY: riid/ppv come from COM.
            unsafe { ext.query(riid, ppv).ok() }
        })
    }

    fn LockServer(&self, lock: BOOL) -> windows_core::Result<()> {
        if lock.as_bool() {
            module::add_ref()
        } else {
            module::release()
        }
        Ok(())
    }
}

#[implement(IShellExtInit, IShellPropSheetExt)]
struct PropSheetExt {
    files: Mutex<Vec<PathBuf>>,
    _m: ModuleRef,
}

impl IShellExtInit_Impl for PropSheetExt_Impl {
    fn Initialize(&self, _folder: *const ITEMIDLIST, data: Ref<IDataObject>, _progid: HKEY) -> windows_core::Result<()> {
        module::guard_result(|| {
            let obj = data.ok()?;
            let files: Vec<PathBuf> = lbf_shell::dataobject::paths(obj, MAX_FILES + 1).into_iter().filter(|p| p.is_file()).collect();
            if files.is_empty() || files.len() > MAX_FILES {
                return Err(E_FAIL.into());
            }
            *self.files.lock().unwrap_or_else(|e| e.into_inner()) = files;
            Ok(())
        })
    }
}

impl IShellPropSheetExt_Impl for PropSheetExt_Impl {
    fn AddPages(&self, add: LPFNSVADDPROPSHEETPAGE, lparam: LPARAM) -> windows_core::Result<()> {
        module::guard_result(|| {
            let files = self.files.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if files.is_empty() {
                return Err(E_FAIL.into());
            }
            page::add(files, add, lparam)
        })
    }

    fn ReplacePage(&self, _id: u32, _replace: LPFNSVADDPROPSHEETPAGE, _lparam: LPARAM) -> windows_core::Result<()> {
        Err(E_NOTIMPL.into())
    }
}
