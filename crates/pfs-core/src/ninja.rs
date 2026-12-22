//! poe.ninja PoE2 economy client, using the documented economy endpoints
//! (https://poe.ninja/docs/api): exchange overview and stash item overview.

use crate::tiering::Price;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Duration;

pub const BASE: &str = "https://poe.ninja/poe2/api/economy";
pub const USER_AGENT: &str =
    concat!("poe2-filter-sync/", env!("CARGO_PKG_VERSION"), " (+https://github.com/peterdorsi/POE2-Filter-Sync)");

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
    /// Art path, e.g. `/gen/image/.../CurrencyRerollRare.png`.
    #[serde(default)]
    image: Option<String>,
}

/// A line of the stash item overview (uniques).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StashLine {
    name: String,
    base_type: Option<String>,
    primary_value: Option<f64>,
    #[serde(default)]
    listing_count: u32,
    #[serde(default)]
    corrupted: bool,
    #[serde(default, alias = "image")]
    icon: Option<String>,
}

#[derive(Debug, Deserialize)]
struct StashOverview {
    /// Omitted by poe.ninja when there are no lines.
    core: Option<Core>,
    #[serde(default)]
    lines: Vec<StashLine>,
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
    /// Prices for one tier group only, e.g. `uniques` -> base type -> price of its best unique.
    #[serde(default)]
    pub group_prices: BTreeMap<String, HashMap<String, Price>>,
    /// Categories that returned no lines.
    pub empty_types: Vec<String>,
    /// Raw JSON per category, for snapshots / the advisor.
    #[serde(skip)]
    pub raw: BTreeMap<String, String>,
}

/// What one divine is worth in the other currencies prices are shown in.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rates {
    pub ex: f64,
    pub chaos: f64,
}

impl PriceSnapshot {
    /// Every item name poe.ninja lists.
    pub fn item_names(&self) -> std::collections::HashSet<String> {
        self.prices.keys().chain(self.group_prices.values().flat_map(|m| m.keys())).cloned().collect()
    }

    /// Types in `wanted` that this snapshot was never asked for, because an older version
    /// of PFS fetched it. Types poe.ninja had nothing for don't count.
    pub fn missing_types(&self, wanted: &[String]) -> Vec<String> {
        let have: std::collections::HashSet<&str> = self.prices.values().map(|p| p.category.as_str()).collect();
        wanted.iter().filter(|t| !have.contains(t.as_str()) && !self.empty_types.contains(t)).cloned().collect()
    }

    /// None when this snapshot has no usable price for either currency.
    pub fn rates(&self) -> Option<Rates> {
        let chaos = self.prices.get("Chaos Orb").map(|p| p.div).filter(|d| *d > 0.0)?;
        (self.ex_per_div > 0.0).then_some(Rates { ex: self.ex_per_div, chaos: 1.0 / chaos })
    }
}

/// Host of poe.ninja's relative image paths.
pub const ART_HOST: &str = "https://web.poecdn.com";
/// poe.ninja's own image host, used for everything but uniques since December 2026.
pub const NINJA_ART_HOST: &str = "https://assets.poe.ninja";

/// Full URL for a poe.ninja image path (they are relative to the PoE CDN).
fn art_url(p: &str) -> String {
    if p.starts_with("http") { p.to_string() } else { format!("{ART_HOST}{p}") }
}

pub fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder().user_agent(USER_AGENT).timeout(Duration::from_secs(25)).build()?)
}

pub async fn leagues(c: &reqwest::Client) -> Result<Vec<League>> {
    let r = c.get(format!("{BASE}/leagues")).send().await?.error_for_status()?;
    Ok(r.json().await?)
}

fn no_prices_yet(league: &str) -> String {
    format!(
        "poe.ninja has no prices for {league} right now (a new league usually gets them within a few hours). \
         Nothing was written; your filters keep their last prices."
    )
}

/// "auto" -> first softcore trade league that is not a permanent one (Standard, Early Access)
/// or a variant (Hardcore/HC/SSF/Ruthless), else Standard.
pub fn pick_league(setting: &str, leagues: &[League]) -> String {
    if setting.trim().is_empty() || setting.eq_ignore_ascii_case("auto") {
        let challenge = leagues.iter().find(|l| {
            let n = l.name.to_ascii_lowercase();
            !(n == "standard"
                || n == "early access"
                || n.contains("hardcore")
                || n.starts_with("hc ")
                || n.contains("ssf")
                || n.contains("ruthless"))
        });
        return challenge.map(|l| l.name.clone()).unwrap_or_else(|| "Standard".into());
    }
    setting.trim().to_string()
}

/// GET with ETag revalidation: poe.ninja asks clients to use conditional requests.
/// Responses are kept in `cache_dir` (one file per URL) and reused on `304 Not Modified`.
async fn get_text(c: &reqwest::Client, cache_dir: Option<&Path>, path: &str, query: &[(&str, &str)]) -> Result<String> {
    let url = reqwest::Url::parse_with_params(&format!("{BASE}/{path}"), query)?;
    let cache = cache_dir.map(|d| d.join(format!("{}.json", &crate::config::sha256_hex(url.as_str().as_bytes())[..16])));
    let cached: Option<(String, String)> = cache.as_ref().and_then(|p| {
        let text = std::fs::read_to_string(p).ok()?;
        let (etag, body) = text.split_once('\n')?;
        Some((etag.to_string(), body.to_string()))
    });
    let mut req = c.get(url.clone());
    if let Some((etag, _)) = &cached {
        req = req.header(reqwest::header::IF_NONE_MATCH, etag.as_str());
    }
    let resp = req.send().await.with_context(|| format!("fetching {url}"))?;
    let status = resp.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        if let Some((_, body)) = cached {
            return Ok(body);
        }
    }
    if !status.is_success() {
        bail!("poe.ninja returned {status} for {url}");
    }
    let etag = resp.headers().get(reqwest::header::ETAG).and_then(|v| v.to_str().ok()).map(str::to_string);
    let text = resp.text().await?;
    if let (Some(p), Some(etag)) = (cache, etag) {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = crate::config::write_atomic(&p, format!("{etag}\n{text}").as_bytes());
    }
    Ok(text)
}

/// Divines per unit of the response's primary currency.
/// `core.rates[x]` = units of x per 1 unit of the primary currency.
/// Early in a league some responses have prices but no rates; `known` (currency -> divines,
/// from this run's earlier responses) covers those.
fn divines_per_primary(core: &Core, known: &HashMap<String, f64>, what: &str) -> Result<f64> {
    if core.primary == "divine" || core.primary.is_empty() {
        return Ok(1.0);
    }
    match core.rates.get("divine").or_else(|| known.get(&core.primary)) {
        Some(r) if *r > 0.0 => Ok(*r),
        _ => bail!("{what}: prices are in '{}' but poe.ninja gave no divine rate for it", core.primary),
    }
}

/// What to fetch: exchange categories, plus stash categories per tier group.
pub struct FetchPlan<'a> {
    pub exchange: &'a [String],
    /// Tier group -> stash item overview types, e.g. `uniques` -> [UniqueWeapons, ...].
    pub stash: &'a BTreeMap<String, Vec<String>>,
    pub min_listings: u32,
    pub cache_dir: Option<&'a Path>,
}

pub async fn fetch_prices(c: &reqwest::Client, league: &str, plan: &FetchPlan<'_>) -> Result<PriceSnapshot> {
    let types = plan.exchange;
    let mut prices: HashMap<String, Price> = HashMap::new();
    let mut raw = BTreeMap::new();
    let mut empty_types = Vec::new();
    let mut ex_per_div = 0.0;
    let mut known_rates: HashMap<String, f64> = HashMap::new();
    for (i, ty) in types.iter().enumerate() {
        if i > 0 {
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        let text = get_text(c, plan.cache_dir, "exchange/current/overview", &[("league", league), ("type", ty.as_str())])
            .await
            .with_context(|| format!("fetching {ty} ({league})"))?;
        let ov: Overview = serde_json::from_str(&text).with_context(|| format!("parsing {ty} response"))?;
        if ov.lines.is_empty() {
            // An empty category has no currency rates to convert with; skip it.
            empty_types.push(ty.clone());
            raw.insert(ty.clone(), text);
            continue;
        }
        let to_div = divines_per_primary(&ov.core, &known_rates, ty)?;
        known_rates.entry(ov.core.primary.clone()).or_insert(to_div);
        if ty == "Currency" {
            let ex_per_primary =
                if ov.core.primary == "exalted" { Some(1.0) } else { ov.core.rates.get("exalted").copied() };
            if let Some(ex) = ex_per_primary {
                ex_per_div = ex / to_div;
            }
        }
        let names: HashMap<&str, &str> =
            ov.items.iter().chain(ov.core.items.iter()).map(|i| (i.id.as_str(), i.name.as_str())).collect();
        let images: HashMap<&str, &str> = ov
            .items
            .iter()
            .chain(ov.core.items.iter())
            .filter_map(|i| Some((i.id.as_str(), i.image.as_deref()?)))
            .collect();
        for l in &ov.lines {
            let Some(v) = l.primary_value else { continue };
            let name = names.get(l.id.as_str()).copied().unwrap_or(l.id.as_str()).to_string();
            prices.insert(
                name,
                Price {
                    div: v * to_div,
                    volume: l.volume_primary_value.unwrap_or(0.0) * to_div,
                    category: ty.clone(),
                    listings: None,
                    source: None,
                    icon: images.get(l.id.as_str()).map(|p| art_url(p)),
                },
            );
        }
        raw.insert(ty.clone(), text);
    }

    // Uniques: NeverSink tiers them by base type, so each base gets the price of its most
    // valuable unique that has enough listings (corrupted copies are ignored). A base whose
    // uniques are all thinly listed keeps its best-listed price, which tiering then ignores.
    let mut group_prices: BTreeMap<String, HashMap<String, Price>> = BTreeMap::new();
    for (group, stypes) in plan.stash {
        let mut bases: HashMap<String, Price> = HashMap::new();
        let mut empty = Vec::new();
        for ty in stypes {
            tokio::time::sleep(Duration::from_millis(400)).await;
            let text = get_text(c, plan.cache_dir, "stash/current/item/overview", &[("league", league), ("type", ty.as_str())])
                .await
                .with_context(|| format!("fetching {ty} ({league})"))?;
            let ov: StashOverview = serde_json::from_str(&text).with_context(|| format!("parsing {ty} response"))?;
            raw.insert(ty.clone(), text);
            if ov.lines.is_empty() {
                empty.push(ty.clone());
                continue;
            }
            let Some(core) = &ov.core else { bail!("{ty}: response has prices but no currency rates") };
            let to_div = divines_per_primary(core, &known_rates, ty)?;
            for l in ov.lines.iter().filter(|l| !l.corrupted) {
                let (Some(base), Some(v)) = (l.base_type.as_ref(), l.primary_value) else { continue };
                let cand = Price {
                    div: v * to_div,
                    volume: 0.0,
                    category: ty.clone(),
                    listings: Some(l.listing_count),
                    source: Some(l.name.clone()),
                    icon: l.icon.as_deref().map(art_url),
                };
                let ok = |p: &Price| p.listings.unwrap_or(0) >= plan.min_listings;
                match bases.get(base) {
                    Some(cur) if (ok(cur), cur.div) >= (ok(&cand), cand.div) => {}
                    _ => {
                        bases.insert(base.clone(), cand);
                    }
                }
            }
        }
        if !stypes.is_empty() && empty.len() == stypes.len() {
            empty_types.push(format!("{group} (all {} categories)", stypes.len()));
        } else {
            empty_types.extend(empty);
        }
        group_prices.insert(group.clone(), bases);
    }
    if types.iter().any(|t| t == "Currency") && empty_types.iter().any(|t| t == "Currency") {
        bail!("{}", no_prices_yet(league));
    }
    if prices.is_empty() {
        bail!("{}", no_prices_yet(league));
    }
    Ok(PriceSnapshot {
        league: league.to_string(),
        fetched_at: chrono::Utc::now(),
        ex_per_div,
        prices,
        group_prices,
        empty_types,
        raw,
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_league_skips_permanent_leagues() {
        let l = |n: &str| League { id: n.to_string(), name: n.to_string() };
        let list = [l("Early Access"), l("HC Early Access"), l("Standard"), l("Hardcore"), l("HC Conquerors of Wraeclast"), l("Conquerors of Wraeclast")];
        assert_eq!(pick_league("auto", &list), "Conquerors of Wraeclast");
        assert_eq!(pick_league("auto", &list[..4]), "Standard");
        assert_eq!(pick_league(" Standard ", &list), "Standard");
    }

    #[test]
    fn rates_come_from_the_snapshot_prices() {
        let mut snap: PriceSnapshot = serde_json::from_str(
            r#"{"league":"L","fetched_at":"2026-12-17T13:00:00Z","ex_per_div":200.0,"empty_types":[],
                "prices":{"Chaos Orb":{"div":0.04,"volume":1.0,"category":"Currency"}}}"#,
        )
        .unwrap();
        assert_eq!(snap.rates(), Some(Rates { ex: 200.0, chaos: 25.0 }));
        snap.prices.clear();
        assert_eq!(snap.rates(), None);
    }

    #[test]
    fn missing_rates_fall_back_to_known_ones() {
        let core: Core = serde_json::from_str(r#"{"primary":"exalted","secondary":"divine","rates":{},"items":[]}"#).unwrap();
        let known = HashMap::from([("exalted".to_string(), 0.025)]);
        assert_eq!(divines_per_primary(&core, &known, "UniqueWeapons").unwrap(), 0.025);
        assert!(divines_per_primary(&core, &HashMap::new(), "UniqueWeapons").is_err());
    }
}
