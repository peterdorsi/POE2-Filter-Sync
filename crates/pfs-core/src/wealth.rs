//! Saved stash values over time (`wealth\history.jsonl`), one line per saved screenshot.

use crate::config::Paths;
use crate::ninja::{PriceSnapshot, Rates};
use anyhow::{bail, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WealthItem {
    pub name: String,
    pub qty: u32,
    /// Price of one in divines when it was saved. None: poe.ninja had no price.
    pub div: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WealthRecord {
    pub at: DateTime<Utc>,
    pub league: String,
    /// Stash tab type. Only "Currency" so far.
    pub tab: String,
    pub total_div: f64,
    pub rates: Option<Rates>,
    pub items: Vec<WealthItem>,
}

/// Price the checked counts and add them to the history. Slots with the same item are added up.
pub fn save(paths: &Paths, counts: &[(String, u32)], snap: &PriceSnapshot) -> Result<WealthRecord> {
    let mut merged: BTreeMap<String, u32> = BTreeMap::new();
    for (name, qty) in counts {
        let name = name.trim();
        if name.is_empty() || name.len() > 80 || *qty == 0 {
            continue;
        }
        let q = merged.entry(name.to_string()).or_default();
        *q = q.saturating_add(*qty);
    }
    if merged.is_empty() {
        bail!("nothing to save: every item is empty");
    }
    let mut items: Vec<WealthItem> = merged
        .into_iter()
        .map(|(name, qty)| WealthItem { div: snap.prices.get(&name).map(|p| p.div), name, qty })
        .collect();
    let value = |i: &WealthItem| i.div.unwrap_or(0.0) * i.qty as f64;
    items.sort_by(|a, b| value(b).total_cmp(&value(a)));
    let rec = WealthRecord {
        at: Utc::now(),
        league: snap.league.clone(),
        tab: "Currency".into(),
        total_div: items.iter().map(value).sum(),
        rates: snap.rates(),
        items,
    };
    let mut all = history(paths);
    all.push(rec.clone());
    write(paths, &all)?;
    Ok(rec)
}

/// Every saved value, oldest first.
pub fn history(paths: &Paths) -> Vec<WealthRecord> {
    let Ok(text) = std::fs::read_to_string(paths.wealth_history()) else { return Vec::new() };
    let mut v: Vec<WealthRecord> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    v.sort_by_key(|r| r.at);
    v
}

/// Remove one saved value. Returns whether it was there.
pub fn remove(paths: &Paths, at: DateTime<Utc>) -> Result<bool> {
    let mut all = history(paths);
    let n = all.len();
    all.retain(|r| r.at != at);
    if all.len() == n {
        return Ok(false);
    }
    write(paths, &all)?;
    Ok(true)
}

fn write(paths: &Paths, all: &[WealthRecord]) -> Result<()> {
    std::fs::create_dir_all(paths.wealth_dir())?;
    let mut out = String::new();
    for r in all {
        out.push_str(&serde_json::to_string(r)?);
        out.push('\n');
    }
    crate::config::write_atomic(&paths.wealth_history(), out.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_merge_price_and_can_be_removed() {
        let dir = std::env::temp_dir().join(format!("pfs-wealth-{}", std::process::id()));
        let paths = Paths::at(&dir);
        let snap: PriceSnapshot = serde_json::from_str(
            r#"{"league":"L","fetched_at":"2026-12-22T13:00:00Z","ex_per_div":300.0,"empty_types":[],
                "prices":{"Divine Orb":{"div":1.0,"volume":1.0,"category":"Currency"},
                          "Chaos Orb":{"div":0.04,"volume":1.0,"category":"Currency"}}}"#,
        )
        .unwrap();
        let row = |n: &str, q| (n.to_string(), q);
        let r = save(&paths, &[row("Chaos Orb", 20), row("Divine Orb", 2), row("Chaos Orb", 5), row("Odd Ring", 1), row("", 9)], &snap).unwrap();
        assert!((r.total_div - 3.0).abs() < 1e-9);
        assert_eq!(r.items[0].name, "Divine Orb");
        assert_eq!(r.items[1].qty, 25);
        assert_eq!(r.items[2].div, None);
        assert!(save(&paths, &[row("Chaos Orb", 0)], &snap).is_err());
        assert_eq!(history(&paths), vec![r.clone()]);
        assert!(remove(&paths, r.at).unwrap());
        assert!(!remove(&paths, r.at).unwrap());
        assert!(history(&paths).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
