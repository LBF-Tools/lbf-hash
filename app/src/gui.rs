// SPDX-License-Identifier: MIT
//! The LBF Hash window.

use crate::cli::{load_sums, relative_for_sums, resolve};
use crate::settings::{Settings, WindowPos};
use crate::worker::{self, Job, JobResult, MSG_BATCH_DONE, MSG_PROGRESS, MSG_RESULT, Progress, Worker};
use crate::{TOOL, WINDOW_CLASS, integration};
use lbf_core::{AppPaths, CommonSettings, ThemePref, settings as cfg};
use lbf_digest::{Algorithm, ChecksumEntry, ChecksumFormat, Digest, checksum_file, normalize_hex};
use lbf_i18n::{Arg, count, format_size, num, tr, tr_args};
use lbf_ui::dialogs::{self, Icon};
use lbf_ui::font::FontKind;
use lbf_ui::layout::Rect;
use lbf_ui::listview::Align;
use lbf_ui::theme::TextColor;
use lbf_ui::window::{self, Placement, WindowSpec};
use lbf_ui::{Accel, Ctl, EditOpts, Flow, Handler, ListView, NMHDR, Win};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Controls::{
    CDDS_ITEMPREPAINT, CDDS_PREPAINT, CDDS_SUBITEM, CDRF_DODEFAULT, CDRF_NEWFONT, CDRF_NOTIFYITEMDRAW, CDRF_NOTIFYSUBITEMDRAW, LVN_GETDISPINFOW, LVN_KEYDOWN,
    NM_CUSTOMDRAW, NM_DBLCLK, NMLVCUSTOMDRAW, NMLVKEYDOWN,
};

const ID_ADD_FILES: u16 = 100;
const ID_ADD_FOLDER: u16 = 101;
const ID_VERIFY: u16 = 102;
const ID_SAVE: u16 = 103;
const ID_COPY: u16 = 104;
const ID_CLEAR: u16 = 105;
const ID_MORE: u16 = 106;
const ID_ALGO_BASE: u16 = 200;
const ID_LIST: u16 = 300;
const ID_COMPARE: u16 = 301;
const ID_COMPARE_RESULT: u16 = 302;
const ID_COMPARE_CAPTION: u16 = 303;
const ID_PROGRESS: u16 = 304;
const ID_STATUS: u16 = 305;

const MENU_INSTALL: u16 = 900;
const MENU_REMOVE: u16 = 901;
const MENU_UPPER: u16 = 902;
const MENU_LANG_SYS: u16 = 910;
const MENU_LANG_EN: u16 = 911;
const MENU_LANG_FA: u16 = 912;
const MENU_THEME_SYS: u16 = 920;
const MENU_THEME_LIGHT: u16 = 921;
const MENU_THEME_DARK: u16 = 922;
const MENU_ABOUT: u16 = 930;

const COL_NAME: i32 = 0;
const COL_SIZE: i32 = 1;
const COL_STATUS: i32 = 2;
const COL_FIRST_ALGO: i32 = 3;

/// Results only mark the window as out of date; it is redrawn at most this often (thousands of files a second).
const TIMER_REDRAW: usize = 1;
const REDRAW_MS: u32 = 80;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Status {
    Queued,
    Hashing(u32),
    Done,
    Ok,
    Mismatch,
    Missing,
    Error(String),
}

struct Row {
    path: PathBuf,
    display: String,
    size: Option<u64>,
    status: Status,
    digests: Vec<Digest>,
    /// Expected digest when verifying a checksum file.
    expected: Option<(Algorithm, String)>,
}

struct Ui {
    buttons: Vec<Ctl>,
    more: Ctl,
    algos: Vec<(Algorithm, Ctl)>,
    list: ListView,
    compare_caption: Ctl,
    compare: Ctl,
    compare_result: Ctl,
    progress: Ctl,
    status: Ctl,
}

struct App {
    paths: AppPaths,
    common: CommonSettings,
    settings: Settings,
    ui: Option<Ui>,
    rows: Vec<Row>,
    queue: VecDeque<usize>,
    worker: Option<Worker>,
    generation: u64,
    batch_total: usize,
    /// Files of the batch that are finished, and the one in work.
    batch_done: usize,
    now: Option<Progress>,
    /// Something changed since the last redraw.
    dirty: bool,
    /// Folders that could not be read.
    unread: usize,
    /// The hash in the compare box was found in this row.
    match_row: Option<usize>,
    initial_args: Vec<String>,
}

pub fn run(paths: AppPaths, common: CommonSettings, args: Vec<String>) {
    let settings: Settings = cfg::load(&paths.settings_file());
    let app = App {
        paths,
        common,
        settings,
        ui: None,
        rows: vec![],
        queue: VecDeque::new(),
        worker: None,
        generation: 0,
        batch_total: 0,
        batch_done: 0,
        now: None,
        dirty: false,
        unread: 0,
        match_row: None,
        initial_args: args,
    };

    let spec = WindowSpec {
        class: WINDOW_CLASS.into(),
        title: tr("app-title"),
        width: 900,
        height: 560,
        min_width: 560,
        min_height: 360,
        accept_files: true,
        main: true,
        popup: false,
    };
    let saved = app.settings.window;
    let Ok(w) = window::create(spec, Box::new(app)) else { return };
    if let Some(p) = saved {
        w.restore_placement(Placement { x: p.x, y: p.y, w: p.w, h: p.h, maximized: p.maximized });
    }
    window::show(w);
    lbf_ui::app::set_accelerators(
        w.hwnd,
        &[
            Accel { ctrl: true, shift: false, alt: false, key: b'O' as u16, cmd: ID_ADD_FILES },
            Accel { ctrl: true, shift: true, alt: false, key: b'O' as u16, cmd: ID_ADD_FOLDER },
            Accel { ctrl: true, shift: false, alt: false, key: b'S' as u16, cmd: ID_SAVE },
            Accel { ctrl: true, shift: true, alt: false, key: b'C' as u16, cmd: ID_COPY },
        ],
    );
    lbf_ui::run();
}

/// A count for a text with a singular: `count` chooses the form, `shown` has separators.
fn counted(n: usize) -> [(&'static str, Arg); 2] {
    [("count", Arg::from(n)), ("shown", Arg::Str(count(n as u64)))]
}

impl App {
    fn ui(&self) -> &Ui {
        self.ui.as_ref().expect("UI created in on_create")
    }

    fn algos(&self) -> Vec<Algorithm> {
        self.settings.algos()
    }

    fn fmt_hex(&self, s: &str) -> String {
        if self.settings.uppercase { s.to_ascii_uppercase() } else { s.to_string() }
    }

    fn rebuild_columns(&self, w: Win) {
        let ui = self.ui();
        let mut cols = vec![(tr("col-name"), w.s(220), Align::Start), (tr("col-size"), w.s(80), Align::End), (tr("col-status"), w.s(110), Align::Start)];
        for a in self.algos() {
            let width = w.s(match a.hex_len() {
                0..=16 => 140,
                17..=40 => 260,
                41..=64 => 420,
                _ => 600,
            });
            cols.push((a.name().to_string(), width, Align::Start));
        }
        ui.list.set_columns(&cols);
    }

    fn status_text(s: &Status) -> (String, TextColor) {
        match s {
            Status::Queued => (tr("status-queued"), TextColor::Muted),
            Status::Hashing(p) => (tr_args("status-hashing", &[("pct", Arg::Str(num(p)))]), TextColor::Muted),
            Status::Done => (tr("status-done"), TextColor::Normal),
            Status::Ok => (format!("✓ {}", tr("status-ok")), TextColor::Ok),
            Status::Mismatch => (format!("✗ {}", tr("status-mismatch")), TextColor::Bad),
            Status::Missing => (tr("status-missing"), TextColor::Bad),
            Status::Error(m) => (tr_args("status-error", &[("msg", Arg::from(m.clone()))]), TextColor::Bad),
        }
    }

    fn cell(&self, row: usize, col: i32) -> String {
        let Some(r) = self.rows.get(row) else { return String::new() };
        match col {
            COL_NAME => lbf_i18n::ltr(&r.display),
            COL_SIZE => r.size.map(format_size).unwrap_or_default(),
            COL_STATUS => Self::status_text(&r.status).0,
            c => {
                let algo = self.algos().get((c - COL_FIRST_ALGO) as usize).copied();
                r.digests.iter().find(|d| Some(d.algorithm) == algo).map(|d| lbf_i18n::ltr(&self.fmt_hex(&d.hex))).unwrap_or_default()
            }
        }
    }

    /// Shows the rows as they are now (the list asks for visible cells only).
    fn show_rows(&self) {
        self.ui().list.set_item_count(self.rows.len());
    }

    fn display_name(p: &Path) -> String {
        p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
    }

    fn add_paths(&mut self, w: Win, items: Vec<PathBuf>) {
        let mut files = Vec::new();
        for p in items {
            if p.is_dir() {
                self.unread += worker::walk(&p, &mut files);
            } else {
                let size = std::fs::metadata(&p).ok().map(|m| m.len());
                files.push((p, size));
            }
        }
        let mut known: HashSet<PathBuf> = self.rows.iter().filter(|r| r.expected.is_none()).map(|r| r.path.clone()).collect();
        for (path, size) in files {
            if known.insert(path.clone()) {
                self.queue.push_back(self.rows.len());
                self.rows.push(Row { display: Self::display_name(&path), path, size, status: Status::Queued, digests: vec![], expected: None });
            }
        }
        self.show_rows();
        self.pump(w);
    }

    fn verify_file(&mut self, w: Win, file: &Path) {
        let shown = lbf_i18n::ltr(&file.display().to_string());
        let entries = match load_sums(file) {
            Ok(e) => e,
            Err(e) => {
                dialogs::message(Some(w.hwnd), &format!("{shown}\n{e}"), &tr("error"), Icon::Error);
                return;
            }
        };
        if entries.is_empty() {
            // Without a word it would look as if everything were fine.
            let ui = self.ui();
            ui.status.set_text(&tr_args("no-checksums", &[("file", Arg::from(shown))]));
            ui.status.set_color(Some(TextColor::Bad));
            return;
        }
        let base = file.parent().unwrap_or(Path::new(".")).to_path_buf();
        for e in entries {
            let path = resolve(&base, &e.path);
            let size = std::fs::metadata(&path).ok().map(|m| m.len());
            self.queue.push_back(self.rows.len());
            self.rows.push(Row { display: e.path, path, size, status: Status::Queued, digests: vec![], expected: Some((e.algorithm, e.hex)) });
        }
        self.show_rows();
        self.pump(w);
    }

    /// Starts the next batch if idle.
    fn pump(&mut self, w: Win) {
        if self.worker.is_some() || self.queue.is_empty() {
            return;
        }
        let selected = self.algos();
        let jobs: Vec<Job> = self
            .queue
            .drain(..)
            .map(|row| {
                let r = &self.rows[row];
                let algos = match &r.expected {
                    Some((a, _)) => {
                        let mut v = selected.clone();
                        if !v.contains(a) {
                            v.push(*a);
                        }
                        v
                    }
                    None => selected.clone(),
                };
                Job { row, path: r.path.clone(), algos }
            })
            .collect();
        (self.batch_total, self.batch_done, self.now) = (jobs.len(), 0, None);
        self.dirty = true;
        w.set_timer(TIMER_REDRAW, REDRAW_MS);
        self.ui().progress.set_progress(0);
        self.ui().progress.show(true);
        self.worker = Some(Worker::start(w.handle(), self.generation, jobs));
    }

    fn rehash_all(&mut self, w: Win) {
        if let Some(wk) = self.worker.take() {
            wk.stop();
        }
        self.generation += 1;
        self.queue.clear();
        for (i, r) in self.rows.iter_mut().enumerate() {
            r.digests.clear();
            r.status = Status::Queued;
            self.queue.push_back(i);
        }
        self.match_row = None;
        self.rebuild_columns(w);
        self.show_rows();
        self.pump(w);
    }

    fn on_progress(&mut self, p: Progress) {
        if p.generation != self.generation || p.row >= self.rows.len() {
            return;
        }
        let pct = (p.file_done * 100).checked_div(p.file_total).unwrap_or(0) as u32;
        self.rows[p.row].status = Status::Hashing(pct);
        self.now = Some(p);
        self.dirty = true;
    }

    /// Brings list, progress bar and status line up to date.
    fn redraw(&mut self) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        self.show_rows();
        if self.worker.is_none() {
            return;
        }
        let ui = self.ui();
        let part = self.now.as_ref().filter(|p| p.index >= self.batch_done).and_then(|p| (p.file_done * 1000).checked_div(p.file_total)).unwrap_or(0);
        ui.progress.set_progress(((self.batch_done as u64 * 1000 + part) / self.batch_total.max(1) as u64) as u32);
        if let Some(row) = self.now.as_ref().and_then(|p| self.rows.get(p.row)) {
            let done = (self.batch_done + 1).min(self.batch_total);
            let args =
                [("done", Arg::Str(count(done as u64))), ("total", Arg::Str(count(self.batch_total as u64))), ("file", Arg::from(lbf_i18n::ltr(&row.display)))];
            ui.status.set_text(&tr_args("status-progress", &args));
            ui.status.set_color(None);
        }
    }

    fn on_result(&mut self, r: JobResult) {
        if r.generation != self.generation || r.row >= self.rows.len() {
            return;
        }
        let row = &mut self.rows[r.row];
        match r.result {
            Ok(d) => {
                row.status = match &row.expected {
                    Some((a, hex)) => match d.iter().find(|x| x.algorithm == *a) {
                        Some(x) if &x.hex == hex => Status::Ok,
                        _ => Status::Mismatch,
                    },
                    None => Status::Done,
                };
                row.digests = d;
            }
            Err(_) if r.missing => row.status = Status::Missing,
            Err(e) => row.status = Status::Error(e),
        }
        self.batch_done += 1;
        self.dirty = true;
        // Comparing all rows after each of thousands of files would take longer than hashing them.
        if self.match_row.is_none() {
            self.compare_row(r.row);
        }
    }

    fn on_batch_done(&mut self, w: Win, generation: u64) {
        if generation != self.generation {
            return;
        }
        self.dirty = true;
        self.redraw();
        self.worker = None;
        w.kill_timer(TIMER_REDRAW);
        let verified: Vec<&Row> = self.rows.iter().filter(|r| r.expected.is_some()).collect();
        let (text, color) = if verified.is_empty() {
            (tr_args("status-finished", &counted(self.batch_total)), None)
        } else {
            let ok = verified.iter().filter(|r| r.status == Status::Ok).count();
            let missing = verified.iter().filter(|r| r.status == Status::Missing).count();
            let bad = verified.len() - ok - missing;
            let summary = tr_args(
                "status-verify-summary",
                &[
                    ("total", Arg::Str(count(verified.len() as u64))),
                    ("ok", Arg::Str(count(ok as u64))),
                    ("bad", Arg::Str(count(bad as u64))),
                    ("missing", Arg::Str(count(missing as u64))),
                ],
            );
            (summary, Some(if bad + missing == 0 { TextColor::Ok } else { TextColor::Bad }))
        };
        let (mut text, mut color) = (text, color);
        if self.unread > 0 {
            text = format!("{text} · {}", tr_args("folders-unread", &counted(self.unread)));
            color = Some(TextColor::Bad);
        }
        let ui = self.ui();
        ui.status.set_text(&text);
        ui.status.set_color(color);
        ui.progress.show(false);
        self.update_compare();
        self.pump(w);
    }

    /// Looks for the hash of the compare box in one row.
    fn compare_row(&mut self, i: usize) -> bool {
        let ui = self.ui();
        let Some(hex) = normalize_hex(&ui.compare.text()) else { return false };
        let r = &self.rows[i];
        let Some(d) = r.digests.iter().find(|d| d.hex == hex) else { return false };
        ui.compare_result.set_text(&tr_args("compare-match", &[("algo", Arg::from(d.algorithm.name())), ("file", Arg::from(lbf_i18n::ltr(&r.display)))]));
        ui.compare_result.set_color(Some(TextColor::Ok));
        self.show_rows();
        ui.list.select_only(i as i32);
        self.match_row = Some(i);
        true
    }

    fn update_compare(&mut self) {
        let before = self.match_row.take();
        let ui = self.ui();
        let input = ui.compare.text();
        if input.trim().is_empty() {
            ui.compare_result.set_text("");
            return;
        }
        if normalize_hex(&input).is_none() {
            ui.compare_result.set_text(&tr("compare-invalid"));
            ui.compare_result.set_color(Some(TextColor::Bad));
            return;
        }
        if before.filter(|i| *i < self.rows.len()).is_some_and(|i| self.compare_row(i)) || (0..self.rows.len()).any(|i| self.compare_row(i)) {
            return;
        }
        let ui = self.ui();
        let pending = self.worker.is_some() || self.rows.iter().any(|r| r.digests.is_empty() && matches!(r.status, Status::Queued | Status::Hashing(_)));
        if pending {
            ui.compare_result.set_text(&tr("compare-pending"));
            ui.compare_result.set_color(Some(TextColor::Muted));
        } else {
            ui.compare_result.set_text(&tr("compare-nomatch"));
            ui.compare_result.set_color(Some(TextColor::Bad));
        }
    }

    /// Fills the compare box from the clipboard when it holds a plausible hash.
    fn compare_from_clipboard(&mut self, w: Win) {
        let ui = self.ui();
        if !ui.compare.text().trim().is_empty() {
            return;
        }
        if let Some(t) = lbf_win::clipboard::get_text(Some(w.hwnd))
            && t.len() <= 200
            && let Some(h) = normalize_hex(&t)
            && !lbf_digest::candidates_for_hex(&h).is_empty()
        {
            ui.compare.set_text(t.trim());
            self.update_compare();
        }
    }

    fn result_lines(&self, rows: &[usize]) -> Vec<String> {
        let mut lines = Vec::new();
        for &i in rows {
            let r = &self.rows[i];
            for d in &r.digests {
                lines.push(format!("{} ({}) = {}", d.algorithm.bsd_tag(), r.display, self.fmt_hex(&d.hex)));
            }
        }
        lines
    }

    fn copy(&self, w: Win) {
        let sel: Vec<usize> = self.ui().list.selected().into_iter().map(|i| i as usize).collect();
        let rows: Vec<usize> = if sel.is_empty() { (0..self.rows.len()).collect() } else { sel };
        let lines = self.result_lines(&rows);
        let ui = self.ui();
        if lines.is_empty() {
            ui.status.set_text(&tr("nothing-to-copy"));
            return;
        }
        lbf_win::clipboard::set_text(Some(w.hwnd), &(lines.join("\r\n") + "\r\n"));
        ui.status.set_text(&tr_args("copied", &counted(lines.len())));
        ui.status.set_color(None);
    }

    fn save(&self, w: Win) {
        let hashed: Vec<&Row> = self.rows.iter().filter(|r| !r.digests.is_empty()).collect();
        if hashed.is_empty() {
            dialogs::message(Some(w.hwnd), &tr("nothing-to-save"), &tr("app-title"), Icon::Info);
            return;
        }
        let algos = self.algos();
        let preferred = [Algorithm::Sha256, Algorithm::Sha512, Algorithm::Blake3, Algorithm::Sha1, Algorithm::Md5, Algorithm::Xxh3, Algorithm::Crc32];
        let main = preferred.iter().copied().find(|a| algos.contains(a)).unwrap_or(algos[0]);
        let filter_spec: String = algos.iter().map(|a| format!("*.{}", a.file_extension())).collect::<Vec<_>>().join(";");
        let (fc, fa) = (tr("filter-checksums"), tr("filter-all"));
        let default_name =
            if hashed.len() == 1 { format!("{}.{}", hashed[0].display, main.file_extension()) } else { format!("checksums.{}", main.file_extension()) };
        let Some(out) = dialogs::save_file(Some(w.hwnd), &tr("dialog-save"), &default_name, &[(&fc, &filter_spec), (&fa, "*.*")], main.file_extension()) else {
            return;
        };
        let ext_algo = out.file_name().and_then(|n| Algorithm::from_file_name(&n.to_string_lossy())).filter(|a| algos.contains(a));
        let base = out.parent().map(Path::to_path_buf).unwrap_or_default();
        let mut entries = Vec::new();
        let chosen: Vec<Algorithm> = match ext_algo {
            Some(a) => vec![a],
            None => algos.clone(),
        };
        for r in &hashed {
            for d in r.digests.iter().filter(|d| chosen.contains(&d.algorithm)) {
                entries.push(ChecksumEntry { algorithm: d.algorithm, hex: self.fmt_hex(&d.hex), path: relative_for_sums(&base, &r.path) });
            }
        }
        let fmt = match ext_algo {
            Some(Algorithm::Crc32) => ChecksumFormat::Sfv,
            Some(_) => ChecksumFormat::Gnu,
            None => ChecksumFormat::Bsd,
        };
        let text = checksum_file::format_entries(&entries, fmt);
        let ui = self.ui();
        match std::fs::write(&out, text) {
            Ok(()) => {
                let mut text = tr_args("saved-file", &[("path", Arg::from(lbf_i18n::ltr(&out.display().to_string())))]);
                // Files that are not hashed (yet) are missing in it.
                let without = self.rows.len() - hashed.len();
                if without > 0 {
                    text = format!("{text} · {}", tr_args("saved-without", &counted(without)));
                }
                ui.status.set_text(&text);
                ui.status.set_color(Some(if without > 0 { TextColor::Bad } else { TextColor::Ok }));
            }
            Err(e) => dialogs::message(Some(w.hwnd), &e.to_string(), &tr("error"), Icon::Error),
        }
    }

    fn clear(&mut self) {
        if let Some(wk) = self.worker.take() {
            wk.stop();
        }
        self.generation += 1;
        self.rows.clear();
        self.queue.clear();
        (self.unread, self.match_row, self.now, self.dirty) = (0, None, None, false);
        let ui = self.ui();
        ui.list.set_item_count(0);
        ui.progress.show(false);
        ui.status.set_text(&tr("status-ready"));
        ui.status.set_color(Some(TextColor::Muted));
        ui.compare_result.set_text("");
    }

    fn remove_selected(&mut self) {
        let mut sel = self.ui().list.selected();
        sel.sort_unstable_by(|a, b| b.cmp(a));
        if sel.is_empty() || self.worker.is_some() {
            return;
        }
        for i in sel {
            self.rows.remove(i as usize);
        }
        self.show_rows();
        self.update_compare();
    }

    fn save_common(&self) {
        let _ = cfg::save(&self.paths.common_file, &self.common);
    }

    fn more_menu(&mut self, w: Win) {
        let installed = integration::is_installed();
        let check = |b: bool, s: String| if b { format!("✓ {s}") } else { s };
        let lang = self.common.language.clone().unwrap_or_default();
        let items = vec![
            Some((if installed { MENU_REMOVE } else { MENU_INSTALL }, tr(if installed { "menu-integration-remove" } else { "menu-integration-install" }))),
            None,
            Some((MENU_UPPER, check(self.settings.uppercase, tr("menu-uppercase")))),
            None,
            Some((MENU_LANG_SYS, check(lang.is_empty(), tr("menu-lang-system")))),
            Some((MENU_LANG_EN, check(lang == "en", tr("menu-lang-en")))),
            Some((MENU_LANG_FA, check(lang == "fa", tr("menu-lang-fa")))),
            None,
            Some((MENU_THEME_SYS, check(self.common.theme == ThemePref::System, tr("menu-theme-system")))),
            Some((MENU_THEME_LIGHT, check(self.common.theme == ThemePref::Light, tr("menu-theme-light")))),
            Some((MENU_THEME_DARK, check(self.common.theme == ThemePref::Dark, tr("menu-theme-dark")))),
            None,
            Some((MENU_ABOUT, tr("menu-about"))),
        ];
        let refs: Vec<lbf_ui::tray::MenuItem> = items.iter().map(|i| i.as_ref().map(|(id, s)| (*id, s.as_str()))).collect();
        let Some(choice) = lbf_ui::tray::popup_menu(w.hwnd, &refs) else { return };
        let restart = || dialogs::message(Some(w.hwnd), &tr("restart-to-apply"), &tr("app-title"), Icon::Info);
        match choice {
            MENU_INSTALL => match integration::install() {
                Ok(()) => dialogs::message(Some(w.hwnd), &tr("integration-installed"), &tr("app-title"), Icon::Info),
                Err(integration::Error::MissingDll) => dialogs::message(Some(w.hwnd), &tr("integration-missing-dll"), &tr("error"), Icon::Error),
                Err(integration::Error::Registry(e)) => dialogs::message(Some(w.hwnd), &e.message(), &tr("error"), Icon::Error),
            },
            MENU_REMOVE => match integration::remove() {
                Ok(()) => dialogs::message(Some(w.hwnd), &tr("integration-removed"), &tr("app-title"), Icon::Info),
                Err(_) => dialogs::message(Some(w.hwnd), &tr("error"), &tr("error"), Icon::Error),
            },
            MENU_UPPER => {
                self.settings.uppercase = !self.settings.uppercase;
                self.show_rows();
            }
            MENU_LANG_SYS | MENU_LANG_EN | MENU_LANG_FA => {
                self.common.language = match choice {
                    MENU_LANG_EN => Some("en".into()),
                    MENU_LANG_FA => Some("fa".into()),
                    _ => None,
                };
                self.save_common();
                restart();
            }
            MENU_THEME_SYS | MENU_THEME_LIGHT | MENU_THEME_DARK => {
                self.common.theme = match choice {
                    MENU_THEME_LIGHT => ThemePref::Light,
                    MENU_THEME_DARK => ThemePref::Dark,
                    _ => ThemePref::System,
                };
                self.save_common();
                lbf_ui::theme::init(self.common.theme);
                w.retheme();
                self.ui().list.apply_theme();
            }
            MENU_ABOUT => {
                let text = tr_args("about-text", &[("name", Arg::from(TOOL.name)), ("version", Arg::from(TOOL.version))]);
                dialogs::message(Some(w.hwnd), &text, &tr("about"), Icon::Info);
            }
            _ => {}
        }
    }

    fn handle_args(&mut self, w: Win, args: Vec<String>) {
        let mut it = args.into_iter();
        let mut items = Vec::new();
        while let Some(a) = it.next() {
            if a == "--verify" {
                if let Some(f) = it.next() {
                    self.verify_file(w, Path::new(&f));
                }
            } else if !a.starts_with("--") {
                items.push(PathBuf::from(a));
            }
        }
        if !items.is_empty() {
            self.add_paths(w, items);
        }
    }
}

impl Handler for App {
    fn on_create(&mut self, w: Win) {
        let buttons = vec![
            Ctl::button(w, ID_ADD_FILES, &lbf_i18n::tr("add-files")),
            Ctl::button(w, ID_ADD_FOLDER, &tr("add-folder")),
            Ctl::button(w, ID_VERIFY, &tr("verify-file")),
            Ctl::button(w, ID_SAVE, &tr("save-checksums")),
            Ctl::button(w, ID_COPY, &tr("copy-results")),
            Ctl::button(w, ID_CLEAR, &tr("clear")),
        ];
        let more = Ctl::button(w, ID_MORE, &format!("{} ▾", tr("more")));
        let selected = self.algos();
        let algos = Algorithm::ALL.iter().enumerate().map(|(i, a)| (*a, Ctl::checkbox(w, ID_ALGO_BASE + i as u16, a.name(), selected.contains(a)))).collect();
        let list = ListView::create_virtual(w, ID_LIST);
        let compare_caption = Ctl::label(w, ID_COMPARE_CAPTION, &tr("compare-caption"));
        let compare = Ctl::edit(w, ID_COMPARE, "", EditOpts { mono: true, ..Default::default() });
        compare.set_cue(&tr("compare-cue"));
        let compare_result = Ctl::label(w, ID_COMPARE_RESULT, "");
        compare_result.set_font_kind(w.dpi(), FontKind::Bold);
        let progress = Ctl::progress(w, ID_PROGRESS);
        progress.show(false);
        let status = Ctl::label(w, ID_STATUS, &tr("status-ready"));
        status.set_color(Some(TextColor::Muted));
        self.ui = Some(Ui { buttons, more, algos, list, compare_caption, compare, compare_result, progress, status });
        self.rebuild_columns(w);
        let args = std::mem::take(&mut self.initial_args);
        self.handle_args(w, args);
    }

    fn layout(&mut self, w: Win, client: Rect) {
        let Some(ui) = &self.ui else { return };
        let mut f = Flow::new(client, w.dpi(), 12, 8);
        let lh = f.line_h();
        for b in &ui.buttons {
            f.place_auto(b);
        }
        let more_w = ui.more.preferred_width() + f.s(24);
        if f.remaining() >= more_w {
            f.x = f.right - more_w;
        }
        f.place(&ui.more, more_w, lh);
        f.newline();
        for (_, c) in &ui.algos {
            let cw = c.preferred_width() + f.s(8);
            f.place(c, cw, f.s(22));
        }
        f.newline();
        let bottom_h = lh * 2 + f.gap * 2 + f.s(12);
        let list_h = (client.h - f.y - bottom_h).max(f.s(80));
        f.place_fill(&ui.list.ctl(), list_h);
        f.newline();
        let cap_w = ui.compare_caption.preferred_width() + f.s(4);
        f.place(&ui.compare_caption, cap_w, lh);
        let edit_w = (f.remaining() * 55 / 100).max(f.s(160));
        f.place_edit(&ui.compare, edit_w);
        f.place_fill(&ui.compare_result, lh);
        f.newline();
        let pw = f.s(160);
        f.place(&ui.progress, pw, f.s(14).max(lh / 2));
        f.place_fill(&ui.status, lh);
    }

    fn on_command(&mut self, w: Win, id: u16, code: u16) {
        match id {
            ID_ADD_FILES => {
                let files = dialogs::open_files(Some(w.hwnd), &tr("dialog-add-files"), &[], true);
                self.add_paths(w, files);
            }
            ID_ADD_FOLDER => {
                if let Some(d) = dialogs::pick_folder(Some(w.hwnd), &tr("dialog-add-folder")) {
                    self.add_paths(w, vec![d]);
                }
            }
            ID_VERIFY => {
                let (fc, fa) = (tr("filter-checksums"), tr("filter-all"));
                let files = dialogs::open_files(Some(w.hwnd), &tr("dialog-verify"), &[(&fc, "*.md5;*.sha1;*.sha256;*.sha512;*.b3;*.sfv;*.xxh3;*SUMS;*.txt"), (&fa, "*.*")], false);
                if let Some(f) = files.first() {
                    self.verify_file(w, f);
                }
            }
            ID_SAVE => self.save(w),
            ID_COPY => self.copy(w),
            ID_CLEAR => self.clear(),
            ID_MORE => self.more_menu(w),
            ID_COMPARE if code == 0x0300 /*EN_CHANGE*/ => self.update_compare(),
            id if (ID_ALGO_BASE..ID_ALGO_BASE + Algorithm::ALL.len() as u16).contains(&id) => {
                let chosen: Vec<Algorithm> = self.ui().algos.iter().filter(|(_, c)| c.checked()).map(|(a, _)| *a).collect();
                if chosen.is_empty() {
                    // Keep at least one algorithm selected.
                    if let Some((_, c)) = self.ui().algos.iter().find(|(a, _)| a.id() == "sha256") {
                        c.set_checked(true);
                    }
                    self.settings.set_algos(&[Algorithm::Sha256]);
                } else {
                    self.settings.set_algos(&chosen);
                }
                self.rehash_all(w);
            }
            _ => {}
        }
    }

    fn on_notify(&mut self, w: Win, nm: &NMHDR, lparam: LPARAM) -> Option<LRESULT> {
        if nm.idFrom != ID_LIST as usize {
            return None;
        }
        match nm.code {
            LVN_GETDISPINFOW => {
                ListView::fill_dispinfo(lparam, |r, c| self.cell(r, c));
                Some(LRESULT(0))
            }
            NM_CUSTOMDRAW => {
                // SAFETY: NM_CUSTOMDRAW from a list view carries NMLVCUSTOMDRAW.
                let cd = unsafe { &mut *(lparam.0 as *mut NMLVCUSTOMDRAW) };
                let stage = cd.nmcd.dwDrawStage;
                Some(LRESULT(if stage == CDDS_PREPAINT {
                    CDRF_NOTIFYITEMDRAW as isize
                } else if stage == CDDS_ITEMPREPAINT {
                    CDRF_NOTIFYSUBITEMDRAW as isize
                } else if stage.0 == (CDDS_ITEMPREPAINT.0 | CDDS_SUBITEM.0) {
                    let status = self.rows.get(cd.nmcd.dwItemSpec).filter(|_| cd.iSubItem == COL_STATUS);
                    cd.clrText = lbf_ui::theme::color(status.map_or(TextColor::Normal, |r| Self::status_text(&r.status).1));
                    CDRF_NEWFONT as isize
                } else {
                    CDRF_DODEFAULT as isize
                }))
            }
            LVN_KEYDOWN => {
                // SAFETY: LVN_KEYDOWN carries NMLVKEYDOWN.
                let kd = unsafe { &*(lparam.0 as *const NMLVKEYDOWN) };
                let ctrl = lbf_win::windows::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL;
                // SAFETY: plain key-state query.
                let ctrl_down = unsafe { lbf_win::windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(ctrl.0 as i32) } < 0;
                match kd.wVKey {
                    0x2E => self.remove_selected(),                   // Delete
                    0x41 if ctrl_down => self.ui().list.select_all(), // Ctrl+A
                    0x43 if ctrl_down => self.copy(w),                // Ctrl+C
                    _ => {}
                }
                Some(LRESULT(0))
            }
            NM_DBLCLK => {
                self.copy(w);
                Some(LRESULT(0))
            }
            _ => None,
        }
    }

    fn on_drop_files(&mut self, w: Win, files: Vec<PathBuf>) {
        // Dropping a single checksum file verifies it; anything else is hashed.
        if files.len() == 1 && files[0].is_file() && files[0].file_name().and_then(|n| Algorithm::from_file_name(&n.to_string_lossy())).is_some() {
            self.verify_file(w, &files[0].clone());
        } else {
            self.add_paths(w, files);
        }
    }

    fn on_forwarded_args(&mut self, w: Win, args: Vec<String>) {
        w.activate();
        self.handle_args(w, args);
    }

    fn on_app(&mut self, w: Win, msg: u32, _wparam: WPARAM, lparam: LPARAM) {
        // SAFETY: each message id is posted with exactly one payload type by `worker`.
        unsafe {
            match msg {
                MSG_PROGRESS => self.on_progress(lbf_ui::post::take::<Progress>(lparam)),
                MSG_RESULT => self.on_result(lbf_ui::post::take::<JobResult>(lparam)),
                MSG_BATCH_DONE => {
                    let g = lbf_ui::post::take::<u64>(lparam);
                    self.on_batch_done(w, g)
                }
                _ => {}
            }
        }
    }

    fn on_timer(&mut self, _w: Win, id: usize) {
        if id == TIMER_REDRAW {
            self.redraw();
        }
    }

    fn on_activate(&mut self, w: Win, active: bool) {
        if active && self.ui.is_some() {
            self.compare_from_clipboard(w);
        }
    }

    fn on_close(&mut self, w: Win) -> bool {
        if let Some(wk) = self.worker.take() {
            wk.stop();
        }
        let p = w.placement();
        self.settings.window = Some(WindowPos { x: p.x, y: p.y, w: p.w, h: p.h, maximized: p.maximized });
        let _ = cfg::save(&self.paths.settings_file(), &self.settings);
        true
    }
}
