use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct ScanProgress {
    pub entries_scanned: u64,
    pub total_size: u128,
    pub current_path: PathBuf,
    pub errors: u64,
    pub elapsed: Duration,
}

#[derive(Debug)]
pub(crate) struct ProgressTicker {
    interval: Duration,
    last_emit: Instant,
}

impl ProgressTicker {
    pub(crate) fn new(interval: Duration) -> Self {
        let now = Instant::now();
        let last_emit = now.checked_sub(interval).unwrap_or(now);
        Self {
            interval,
            last_emit,
        }
    }

    pub(crate) fn should_emit(&mut self, now: Instant) -> bool {
        if now.duration_since(self.last_emit) >= self.interval {
            self.last_emit = now;
            return true;
        }
        false
    }
}
