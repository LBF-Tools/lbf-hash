// SPDX-License-Identifier: MIT
//! Background hashing: one worker thread processes a batch of jobs sequentially
//! (disk-bound) and reports to the window through typed posted messages.

use lbf_digest::{Algorithm, Digest, hash_file};
use lbf_ui::UiHandle;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub const MSG_PROGRESS: u32 = lbf_ui::WM_TOOL + 1;
pub const MSG_RESULT: u32 = lbf_ui::WM_TOOL + 2;
pub const MSG_BATCH_DONE: u32 = lbf_ui::WM_TOOL + 3;

pub struct Job {
    pub row: usize,
    pub path: PathBuf,
    pub algos: Vec<Algorithm>,
}

pub struct Progress {
    pub generation: u64,
    pub row: usize,
    pub index: usize,
    pub file_done: u64,
    pub file_total: u64,
}

pub struct JobResult {
    pub generation: u64,
    pub row: usize,
    pub result: Result<Vec<Digest>, String>,
    pub missing: bool,
}

pub struct Worker {
    pub cancel: Arc<AtomicBool>,
}

impl Worker {
    pub fn start(ui: UiHandle, generation: u64, jobs: Vec<Job>) -> Worker {
        let cancel = Arc::new(AtomicBool::new(false));
        let c = Arc::clone(&cancel);
        std::thread::spawn(move || {
            let started = Instant::now();
            let last = AtomicU64::new(0);
            for (index, job) in jobs.into_iter().enumerate() {
                if c.load(Ordering::Relaxed) {
                    break;
                }
                let total = std::fs::metadata(&job.path).map(|m| m.len()).unwrap_or(0);
                let missing = !job.path.exists();
                let progress = |done: u64| {
                    // ~10 updates per second for the whole batch, not for each file.
                    let now = started.elapsed().as_millis() as u64;
                    if now.saturating_sub(last.load(Ordering::Relaxed)) >= 100 {
                        last.store(now, Ordering::Relaxed);
                        ui.post(MSG_PROGRESS, Progress { generation, row: job.row, index, file_done: done, file_total: total });
                    }
                };
                progress(0);
                let result = hash_file(&job.path, &job.algos, Some(&progress), Some(&c)).map_err(|e| e.to_string());
                if c.load(Ordering::Relaxed) {
                    break;
                }
                ui.post(MSG_RESULT, JobResult { generation, row: job.row, result, missing });
            }
            // Give the UI a moment to drain progress before the batch-done marker.
            std::thread::sleep(Duration::from_millis(1));
            ui.post(MSG_BATCH_DONE, generation);
        });
        Worker { cancel }
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Recursively lists files under `dir` with their sizes (sorted naturally per folder). Returns how many folders could
/// not be read.
pub fn walk(dir: &Path, out: &mut Vec<(PathBuf, Option<u64>)>) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else { return 1 };
    let mut unread = 0;
    let mut entries: Vec<_> = rd.filter_map(|e| e.map_err(|_| unread = 1).ok()).collect();
    entries.sort_by(|a, b| lbf_text::natural_cmp(&a.file_name().to_string_lossy(), &b.file_name().to_string_lossy()));
    for e in entries {
        match e.file_type() {
            Ok(t) if t.is_dir() => unread += walk(&e.path(), out),
            Ok(t) if t.is_file() => out.push((e.path(), e.metadata().ok().map(|m| m.len()))),
            _ => {}
        }
    }
    unread
}
