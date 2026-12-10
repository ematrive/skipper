//! Long-running jobs (dump, restore, export, copy): cancellation and progress events.
use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum JobEvent {
    #[serde(rename_all = "camelCase")]
    Progress { bytes: u64, rows: u64, total: Option<u64>, elapsed_ms: u64, message: Option<String> },
    #[serde(rename_all = "camelCase")]
    Done { bytes: u64, rows: u64, elapsed_ms: u64, path: Option<String>, warnings: String },
    #[serde(rename_all = "camelCase")]
    Failed { message: String },
}

pub type Emit = Arc<dyn Fn(JobEvent) + Send + Sync>;

/// Running jobs by id, so the UI can cancel them.
#[derive(Default)]
pub struct Jobs {
    map: StdMutex<HashMap<String, CancellationToken>>,
}

impl Jobs {
    pub fn start(&self, id: &str) -> CancellationToken {
        let t = CancellationToken::new();
        self.map.lock().unwrap().insert(id.to_string(), t.clone());
        t
    }
    pub fn cancel(&self, id: &str) -> bool {
        match self.map.lock().unwrap().get(id) {
            Some(t) => {
                t.cancel();
                true
            }
            None => false,
        }
    }
    pub fn finish(&self, id: &str) {
        self.map.lock().unwrap().remove(id);
    }
}

/// Throttled progress reporter (at most ~4 events/s).
pub struct Progress {
    emit: Emit,
    start: Instant,
    last: Instant,
    pub bytes: u64,
    pub rows: u64,
    pub total: Option<u64>,
}

impl Progress {
    pub fn new(emit: Emit) -> Self {
        let now = Instant::now();
        Self { emit, start: now, last: now - Duration::from_secs(1), bytes: 0, rows: 0, total: None }
    }
    pub fn elapsed_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
    pub fn tick(&mut self) {
        if self.last.elapsed() >= Duration::from_millis(250) {
            self.last = Instant::now();
            self.send(None);
        }
    }
    pub fn send(&self, message: Option<String>) {
        (self.emit)(JobEvent::Progress {
            bytes: self.bytes,
            rows: self.rows,
            total: self.total,
            elapsed_ms: self.elapsed_ms(),
            message,
        });
    }
    pub fn done(&self, path: Option<String>, warnings: String) {
        (self.emit)(JobEvent::Done { bytes: self.bytes, rows: self.rows, elapsed_ms: self.elapsed_ms(), path, warnings });
    }
}
