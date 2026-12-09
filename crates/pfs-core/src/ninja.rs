//! poe.ninja PoE2 economy client (undocumented but stable endpoints).

use crate::tiering::Price;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

pub const BASE: &str = "https://poe.ninja/poe2/api/economy";
pub const USER_AGENT: &str = concat!("poe2-filter-sync/", env!("CARGO_PKG_VERSION"), " (personal loot filter tool)");

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct League {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Deserialize)]
struct Overview {
    core: Core,
    #[serde(default)]
    lines: Vec<Line>,
    #[serde(default)]
    items: Vec<ItemRef>,
}

#[derive(Debug, Deserialize)]
struct Core {
    #[serde(default)]
    items: Vec<ItemRef>,
    #[serde(default)]
    rates: HashMap<String, f64>,
    #[serde(default)]
    primary: String,
}

#[derive(Debug, Deserialize)]
struct ItemRef {
    id: String,
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    id: String,
    primary_value: Option<f64>,
    volume_primary_value: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceSnapshot {
    pub league: String,
    pub fetched_at: chrono::DateTime<chrono::Utc>,
    /// Exalted orbs per divine, from the Currency overview.
    pub ex_per_div: f64,
    pub prices: HashMap<String, Price>,
    /// Categories that returned no lines.
    pub empty_types: Vec<String>,
    /// Raw JSON per category, for snapshots / the advisor.
    #[serde(skip)]
    pub raw: BTreeMap<String, String>,
}

pub fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder().user_agent(USER_AGENT).timeout(Duration::from_secs(25)).build()?)
}

pub async fn leagues(c: &reqwest::Client) -> Result<Vec<League>> {
    let r = c.get(format!("{BASE}/leagues")).send().await?.error_for_status()?;
    Ok(r.json().await?)
}

/// "auto" -> first league that is not Standard/Hardcore/HC/SSF, else Standard.
pub fn pick_league(setting: &str, leagues: &[League]) -> String {
    if setting.trim().is_empty() || setting.eq_ignore_ascii_case("auto") {
        let challenge = leagues.iter().find(|l| {
            let n = l.name.to_ascii_lowercase();
            !(n == "standard" || n.contains("hardcore") || n.starts_with("hc ") || n.contains("ssf") || n.contains("ruthless"))
        });
        return challenge.map(|l| l.name.clone()).unwrap_or_else(|| "Standard".into());
    }
    setting.trim().to_string()
}

pub async fn fetch_prices(c: &reqwest::Client, league: &str, types: &[String]) -> Result<PriceSnapshot> {
    let mut prices: HashMap<String, Price> = HashMap::new();
    let mut raw = BTreeMap::new();
    let mut empty_types = Vec::new();
    let mut ex_per_div = 0.0;
    for (i, ty) in types.iter().enumerate() {
        if i > 0 {
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        let resp = c
            .get(format!("{BASE}/exchange/current/overview"))
            .query(&[("league", league), ("type", ty.as_str())])
            .send()
            .await
            .with_context(|| format!("fetching {ty}"))?;
        let status = resp.status();
        if !status.is_success() {
            bail!("poe.ninja returned {status} for {ty} ({league})");
        }
        let text = resp.text().await?;
        let ov: Overview = serde_json::from_str(&text).with_context(|| format!("parsing {ty} response"))?;
        if ov.lines.is_empty() {
            empty_types.push(ty.clone());
        }
        // `core.rates[x]` = units of x per 1 unit of the primary currency.
        let to_div = if ov.core.primary == "divine" || ov.core.primary.is_empty() {
            1.0
        } else {
            match ov.core.rates.get("divine") {
                Some(r) if *r > 0.0 => *r,
                _ => bail!("{ty}: unknown primary currency '{}'", ov.core.primary),
            }
        };
        if ty == "Currency" {
            let ex_per_primary =
                if ov.core.primary == "exalted" { Some(1.0) } else { ov.core.rates.get("exalted").copied() };
            if let Some(ex) = ex_per_primary {
                ex_per_div = ex / to_div;
            }
        }
        let names: HashMap<&str, &str> =
            ov.items.iter().chain(ov.core.items.iter()).map(|i| (i.id.as_str(), i.name.as_str())).collect();
        for l in &ov.lines {
            let Some(v) = l.primary_value else { continue };
            let name = names.get(l.id.as_str()).copied().unwrap_or(l.id.as_str()).to_string();
            prices.insert(
                name,
                Price { div: v * to_div, volume: l.volume_primary_value.unwrap_or(0.0) * to_div, category: ty.clone() },
            );
        }
        raw.insert(ty.clone(), text);
    }
    if types.iter().any(|t| t == "Currency") && empty_types.iter().any(|t| t == "Currency") {
        bail!("poe.ninja returned no Currency prices for {league}; refusing to sync");
    }
    if prices.is_empty() {
        bail!("poe.ninja returned no prices for {league}");
    }
    Ok(PriceSnapshot { league: league.to_string(), fetched_at: chrono::Utc::now(), ex_per_div, prices, empty_types, raw })
}

/// Save a snapshot folder and prune old ones.
pub fn save_snapshot(dir: &std::path::Path, snap: &PriceSnapshot, keep_days: i64) -> Result<std::path::PathBuf> {
    let folder = dir.join(snap.fetched_at.format("%Y%m%d-%H%M%S").to_string());
    std::fs::create_dir_all(&folder)?;
    for (ty, text) in &snap.raw {
        std::fs::write(folder.join(format!("{ty}.json")), text)?;
    }
    crate::config::save_json(&folder.join("prices.json"), snap)?;
    let cutoff = chrono::Utc::now() - chrono::Duration::days(keep_days);
    let cutoff_name = cutoff.format("%Y%m%d-%H%M%S").to_string();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.len() == 15 && n < cutoff_name {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    Ok(folder)
}

pub fn load_latest_snapshot(dir: &std::path::Path) -> Option<PriceSnapshot> {
    let mut names: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    names.sort();
    let last = names.pop()?;
    let text = std::fs::read_to_string(last.join("prices.json")).ok()?;
    serde_json::from_str(&text).ok()
}
