// SPDX-License-Identifier: MIT
//! The page's few strings in English and Persian. (Kept as a table instead of
//! Fluent to keep the DLL small; the language follows `common.toml` or Windows.)

use std::sync::OnceLock;

pub struct S {
    pub rtl: bool,
    pub title: &'static str,
    pub col_algo: &'static str,
    pub col_value: &'static str,
    pub calculating: &'static str,
    pub compare: &'static str,
    pub matches: &'static str,
    pub no_match: &'static str,
    pub invalid: &'static str,
    pub copy_all: &'static str,
    pub open_app: &'static str,
    pub copied: &'static str,
    pub error: &'static str,
}

const EN: S = S {
    rtl: false,
    title: "Hashes",
    col_algo: "Algorithm",
    col_value: "Value",
    calculating: "Calculating…",
    compare: "Paste a hash to compare:",
    matches: "✓ Matches",
    no_match: "✗ No match",
    invalid: "Not a valid hexadecimal hash",
    copy_all: "Copy all",
    open_app: "Open in LBF Hash",
    copied: "Copied to the clipboard",
    error: "Error",
};

const FA: S = S {
    rtl: true,
    title: "چکیده‌ها",
    col_algo: "الگوریتم",
    col_value: "مقدار",
    calculating: "در حال محاسبه…",
    compare: "برای مقایسه، یک چکیده بچسبانید:",
    matches: "✓ مطابقت دارد",
    no_match: "✗ مطابقت ندارد",
    invalid: "این یک چکیدهٔ شانزده‌شانزدهی معتبر نیست",
    copy_all: "رونوشت همه",
    open_app: "باز کردن در LBF Hash",
    copied: "در حافظهٔ موقت رونوشت شد",
    error: "خطا",
};

fn configured_language() -> Option<String> {
    let path = std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("LBF").join("common.toml");
    let text = std::fs::read_to_string(path).ok()?;
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == "language").then(|| v.trim().trim_matches('"').to_string())
    })
}

pub fn get() -> &'static S {
    static PICK: OnceLock<bool> = OnceLock::new();
    let fa = *PICK.get_or_init(|| match configured_language().as_deref() {
        Some(l) => l.starts_with("fa"),
        None => lbf_win::locale::preferred_ui_languages().first().is_some_and(|l| l.starts_with("fa")),
    });
    if fa { &FA } else { &EN }
}
