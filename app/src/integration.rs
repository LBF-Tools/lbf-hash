// SPDX-License-Identifier: MIT
//! Per-user Explorer integration: the "Hashes" property tab (COM DLL) and
//! static context-menu verbs. Everything is under HKCU and fully removable.

use lbf_i18n::tr;
use lbf_shell::GUID;
use lbf_shell::register::{self, Verb};

/// CLSID of the property-sheet handler in `lbfhash_shell.dll` (must match the DLL).
pub const CLSID_PROPSHEET: GUID = GUID::from_u128(0x7c6e2b4a_1f3d_4e8a_9b52_6d0a8c3f5e21);
const HANDLER_NAME: &str = "LBF.Hash";
const VERB_HASH: &str = "LBF.Hash";
const VERB_VERIFY: &str = "LBF.Hash.Verify";
const CHECKSUM_EXTS: &[&str] = &[".md5", ".sha1", ".sha256", ".sha512", ".b3", ".sfv", ".xxh3"];

#[derive(Debug)]
pub enum Error {
    MissingDll,
    Registry(windows_core::Error),
}

impl From<windows_core::Error> for Error {
    fn from(e: windows_core::Error) -> Self {
        Error::Registry(e)
    }
}

fn dll_path() -> std::path::PathBuf {
    lbf_win::process::exe_dir().join("lbfhash_shell.dll")
}

/// True if the property-sheet handler is registered for the current user.
pub fn is_installed() -> bool {
    lbf_win::registry::read_string(lbf_win::registry::HKEY_CURRENT_USER, &format!(r"Software\Classes\*\shellex\PropertySheetHandlers\{HANDLER_NAME}"), "")
        .is_some()
}

pub fn install() -> Result<(), Error> {
    let dll = dll_path();
    if !dll.exists() {
        return Err(Error::MissingDll);
    }
    let exe = lbf_win::process::current_exe().display().to_string();
    let icon = format!("{exe},0");
    register::register_inproc_server(&CLSID_PROPSHEET, &dll, "LBF Hash property sheet")?;
    register::register_property_sheet("*", HANDLER_NAME, &CLSID_PROPSHEET)?;
    let hash_label = tr("verb-hash");
    let cmd = format!("\"{exe}\" \"%1\"");
    for progid in ["*", "Directory"] {
        register::register_verb(
            progid,
            &Verb { key: VERB_HASH, label: &hash_label, command: &cmd, icon: Some(&icon), multi_select_player: true, extended: false },
        )?;
    }
    let verify_label = tr("verb-verify");
    let vcmd = format!("\"{exe}\" --verify \"%1\"");
    for ext in CHECKSUM_EXTS {
        register::register_verb(
            &format!(r"SystemFileAssociations\{ext}"),
            &Verb { key: VERB_VERIFY, label: &verify_label, command: &vcmd, icon: Some(&icon), multi_select_player: false, extended: false },
        )?;
    }
    register::notify_assoc_changed();
    Ok(())
}

pub fn remove() -> Result<(), Error> {
    register::unregister_property_sheet("*", HANDLER_NAME)?;
    register::unregister_inproc_server(&CLSID_PROPSHEET)?;
    for progid in ["*", "Directory"] {
        register::unregister_verb(progid, VERB_HASH)?;
    }
    for ext in CHECKSUM_EXTS {
        register::unregister_verb(&format!(r"SystemFileAssociations\{ext}"), VERB_VERIFY)?;
    }
    register::notify_assoc_changed();
    Ok(())
}
