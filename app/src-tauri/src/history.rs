//! The last 50 results, kept as JSON in the app's local data folder
//! (`%LOCALAPPDATA%\dev.b0se.bail` on Windows), so the portable exe keeps them too.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::test::TestResult;

const KEEP: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    /// Seconds since 1970, UTC.
    pub at: u64,
    pub target: String,
    pub fine: bool,
    pub cause: Option<String>,
    pub you_ms: f64,
    pub best_ms: Option<f64>,
}

impl Entry {
    pub fn from_result(r: &TestResult) -> Self {
        Self {
            at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            target: r.target.clone(),
            fine: r.cause.is_none(),
            cause: r.cause.map(str::to_string),
            you_ms: r.lanes.you.rtt_ms,
            best_ms: r.lanes.best.map(|b| b.rtt_ms),
        }
    }
}

pub fn load(dir: &Path) -> Vec<Entry> {
    std::fs::read(dir.join("history.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Adds an entry at the top and keeps the newest 50. Errors are ignored:
/// losing history must never break a test.
pub fn push(dir: &Path, entry: Entry) -> Vec<Entry> {
    let mut all = load(dir);
    all.insert(0, entry);
    all.truncate(KEEP);
    if std::fs::create_dir_all(dir).is_ok()
        && let Ok(json) = serde_json::to_vec_pretty(&all)
    {
        let _ = std::fs::write(dir.join("history.json"), json);
    }
    all
}
