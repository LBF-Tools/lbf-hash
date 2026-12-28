// SPDX-License-Identifier: MIT
//! LBF Hash settings (`%APPDATA%\LBF\hash\settings.toml`).

use lbf_digest::Algorithm;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPos {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub maximized: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Algorithm ids (`sha256`, `md5`, ...).
    pub algorithms: Vec<String>,
    pub uppercase: bool,
    pub window: Option<WindowPos>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { algorithms: vec!["md5".into(), "sha1".into(), "sha256".into()], uppercase: false, window: None }
    }
}

impl Settings {
    pub fn algos(&self) -> Vec<Algorithm> {
        let mut v: Vec<Algorithm> = self.algorithms.iter().filter_map(|s| Algorithm::parse(s)).collect();
        v.sort();
        v.dedup();
        if v.is_empty() { vec![Algorithm::Sha256] } else { v }
    }
    pub fn set_algos(&mut self, a: &[Algorithm]) {
        self.algorithms = a.iter().map(|x| x.id().to_string()).collect();
    }
}
