//! Sync history (jsonl, for the app) and a human-readable changelog.

use crate::config::Paths;
use crate::ninja::Rates;
use crate::summary::{self, Summary};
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
    /// Missing in records written before 0.1.7; `recent` fills it in from the moves.
    #[serde(default)]
    pub summary: Option<Summary>,
    /// Exchange rates at the time of the sync. Missing in records written before 0.1.10.
    #[serde(default)]
    pub rates: Option<Rates>,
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
        if let Some(s) = &rec.summary {
            writeln!(md, "\n**{}**", s.headline)?;
            for l in &s.lines {
                writeln!(md, "- **{}:** {}", l.label, l.text)?;
            }
            if !rec.moves.is_empty() {
                writeln!(md, "\nAll changes:\n")?;
            }
        }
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
    for r in v.iter_mut().filter(|r| r.ok && r.summary.is_none()) {
        r.summary = Some(summary::build(&r.moves, None));
    }
    v
}
