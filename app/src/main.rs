// SPDX-License-Identifier: MIT
//! LBF Hash — fast checksums for Windows.
#![windows_subsystem = "windows"]

mod cli;
mod gui;
mod integration;
mod settings;
mod worker;

use lbf_core::{AppPaths, CommonSettings, ToolInfo, settings as cfg, single_instance};
use std::path::PathBuf;

pub const TOOL: ToolInfo = ToolInfo { id: "hash", name: "LBF Hash", version: env!("CARGO_PKG_VERSION") };
pub const WINDOW_CLASS: &str = "LBF.Hash.Main";

const FTL: &[(&str, &str)] = &[("en", include_str!("../i18n/en/lbfhash.ftl")), ("fa", include_str!("../i18n/fa/lbfhash.ftl"))];

/// Shared preferences, with developer overrides (`LBF_LANG`, `LBF_THEME`) for screenshots and tests.
fn common_settings(paths: &AppPaths) -> CommonSettings {
    let mut c: CommonSettings = cfg::load(&paths.common_file);
    if let Ok(l) = std::env::var("LBF_LANG") {
        c.language = Some(l);
    }
    match std::env::var("LBF_THEME").as_deref() {
        Ok("dark") => c.theme = lbf_core::ThemePref::Dark,
        Ok("light") => c.theme = lbf_core::ThemePref::Light,
        _ => {}
    }
    c
}

/// Makes forwarded paths absolute (the primary instance has another working directory).
fn absolutize(args: &[String]) -> Vec<String> {
    let cwd = std::env::current_dir().unwrap_or_default();
    args.iter()
        .map(|a| {
            if a.starts_with('-') {
                return a.clone();
            }
            let p = PathBuf::from(a);
            if p.is_absolute() { a.clone() } else { cwd.join(p).display().to_string() }
        })
        .collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let paths = AppPaths::new(TOOL.id);
    let common = common_settings(&paths);
    lbf_i18n::init(FTL, common.language.as_deref());
    lbf_core::crash::install(TOOL, &paths);

    if cli::is_cli(&args) {
        lbf_win::console::attach_parent_console();
        std::process::exit(cli::run(&args));
    }
    match args.first().map(String::as_str) {
        Some("--install-integration") => std::process::exit(i32::from(integration::install().is_err())),
        Some("--remove-integration") => std::process::exit(i32::from(integration::remove().is_err())),
        _ => {}
    }

    let instance = single_instance::SingleInstance::acquire(TOOL.id);
    if !instance.is_primary() && !args.is_empty() && single_instance::forward_to_primary(WINDOW_CLASS, &absolutize(&args)) {
        return;
    }
    let _com = lbf_win::com::ComGuard::sta();
    lbf_ui::init(common.theme);
    gui::run(paths, common, args);
}
