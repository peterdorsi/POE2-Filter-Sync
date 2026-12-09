//! Sync history (jsonl, for the app) and a human-readable changelog.

use crate::config::Paths;
use crate::tiering::Move;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::io::Write;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncRecord {
    pub at: chrono::DateTime<chrono::Utc>,
    pub ok: bool,
    pub error: Option<String>,
    pub league: Option<String>,
    pub upstream: Option<String>,
    pub moves: Vec<Move>,
    pub written: Vec<String>,
    pub warnings: Vec<String>,
}

pub fn append(paths: &Paths, rec: &SyncRecord) -> Result<()> {
    std::fs::create_dir_all(&paths.root)?;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(paths.history())?;
    writeln!(f, "{}", serde_json::to_string(rec)?)?;

    let mut md = std::fs::OpenOptions::new().create(true).append(true).open(paths.changelog())?;
    let local = rec.at.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M");
    if rec.ok {
        writeln!(md, "\n## {local} · {} · {} moves", rec.league.as_deref().unwrap_or("?"), rec.moves.len())?;
        for m in &rec.moves {
            let price = m.div.map(|d| format!(" ({d:.4} div)")).unwrap_or_default();
            writeln!(md, "- {} [{}] {} → {}{} — {}", m.name, m.ty, m.from, m.to, price, m.reason)?;
        }
    } else {
        writeln!(md, "\n## {local} · FAILED · {}", rec.error.as_deref().unwrap_or(""))?;
    }
    for w in &rec.warnings {
        writeln!(md, "- ⚠ {w}")?;
    }
    Ok(())
}

pub fn recent(paths: &Paths, n: usize) -> Vec<SyncRecord> {
    let Ok(text) = std::fs::read_to_string(paths.history()) else { return Vec::new() };
    let mut v: Vec<SyncRecord> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    v.reverse();
    v.truncate(n);
    v
}
