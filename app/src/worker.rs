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
    pub count: usize,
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
            let count = jobs.len();
            for (index, job) in jobs.into_iter().enumerate() {
                if c.load(Ordering::Relaxed) {
                    break;
                }
                let total = std::fs::metadata(&job.path).map(|m| m.len()).unwrap_or(0);
                let missing = !job.path.exists();
                let last = AtomicU64::new(0);
                let started = Instant::now();
                let progress = |done: u64| {
                    // Throttle to ~10 updates per second.
                    let now = started.elapsed().as_millis() as u64;
                    if now.saturating_sub(last.load(Ordering::Relaxed)) >= 100 {
                        last.store(now, Ordering::Relaxed);
                        ui.post(MSG_PROGRESS, Progress { generation, row: job.row, index, count, file_done: done, file_total: total });
                    }
                };
                ui.post(MSG_PROGRESS, Progress { generation, row: job.row, index, count, file_done: 0, file_total: total });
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

/// Recursively lists files under `dir` (sorted naturally per folder).
pub fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by(|a, b| lbf_text::natural_cmp(&a.file_name().to_string_lossy(), &b.file_name().to_string_lossy()));
    for e in entries {
        let p = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&p, out),
            Ok(t) if t.is_file() => out.push(p),
            _ => {}
        }
    }
}
