//! Paths, user config, overrides and category mapping.

use anyhow::{Context, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const STRICTNESS_NAMES: [&str; 7] =
    ["Soft", "Regular", "Semi-Strict", "Strict", "Very Strict", "Uber Strict", "Uber Plus Strict"];

/// All on-disk locations. Root is `%APPDATA%\pfs` unless `PFS_HOME` is set.
#[derive(Debug, Clone)]
pub struct Paths {
    pub root: PathBuf,
}

impl Paths {
    pub fn from_env() -> Result<Paths> {
        if let Ok(h) = std::env::var("PFS_HOME") {
            return Ok(Paths { root: PathBuf::from(h) });
        }
        let base = directories::BaseDirs::new().context("cannot locate %APPDATA%")?;
        Ok(Paths { root: base.config_dir().join("pfs") })
    }
    pub fn at(root: impl Into<PathBuf>) -> Paths {
        Paths { root: root.into() }
    }
    pub fn config(&self) -> PathBuf { self.root.join("config.toml") }
    pub fn overrides(&self) -> PathBuf { self.root.join("overrides.toml") }
    pub fn derived_pins(&self) -> PathBuf { self.root.join("derived_pins.toml") }
    pub fn categories(&self) -> PathBuf { self.root.join("categories.toml") }
    pub fn stack_limits(&self) -> PathBuf { self.root.join("stack_limits.toml") }
    pub fn state(&self) -> PathBuf { self.root.join("state.json") }
    pub fn upstream_lock(&self) -> PathBuf { self.root.join("upstream.lock") }
    pub fn upstream_dir(&self) -> PathBuf { self.root.join("upstream") }
    pub fn bases_dir(&self) -> PathBuf { self.root.join("bases") }
    pub fn snapshots_dir(&self) -> PathBuf { self.root.join("snapshots") }
    pub fn backups_dir(&self) -> PathBuf { self.root.join("backups") }
    pub fn history(&self) -> PathBuf { self.root.join("history.jsonl") }
    pub fn changelog(&self) -> PathBuf { self.root.join("changelog.md") }
    pub fn advice_dir(&self) -> PathBuf { self.root.join("advice") }
    /// poe.ninja responses with their ETags, for conditional requests.
    pub fn cache_dir(&self) -> PathBuf { self.root.join("cache").join("ninja") }
    /// The player's own SSF lists (`core.toml`, `builds\*.toml`), used instead of the bundled ones.
    pub fn ssf_dir(&self) -> PathBuf { self.root.join("ssf") }
    pub fn wealth_dir(&self) -> PathBuf { self.root.join("wealth") }
    pub fn wealth_history(&self) -> PathBuf { self.wealth_dir().join("history.jsonl") }
    pub fn art_dir(&self) -> PathBuf { self.root.join("cache").join("art") }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Toasts {
    pub high_tier: bool,
    pub failure: bool,
    pub upstream: bool,
    pub updated: bool,
}
impl Default for Toasts {
    fn default() -> Self {
        Toasts { high_tier: true, failure: true, upstream: true, updated: false }
    }
}

/// The optional extra filter for solo self-found characters (`<prefix>_SSF.filter`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SsfConfig {
    pub enabled: bool,
    /// Strictness level whose base it starts from.
    pub base_strictness: u8,
    /// Build profile id. Empty: no build layer.
    pub build: String,
}
impl Default for SsfConfig {
    fn default() -> Self {
        SsfConfig { enabled: false, base_strictness: 2, build: "titan-slam".into() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// "auto" = current challenge league (falls back to Standard), or an exact league name.
    pub league: String,
    /// Strictness levels (0-6) to generate.
    pub strictness: Vec<u8>,
    pub interval_hours: f64,
    pub start_at_login: bool,
    pub paused: bool,
    /// Output filter folder. Empty = Documents\My Games\Path of Exile 2.
    pub filter_dir: String,
    pub output_prefix: String,
    /// NeverSink style folder: "auto", "default", or e.g. "DARKMODE".
    pub upstream_style: String,
    /// Items with less trade volume than this (in divines traded) keep their current tier.
    pub min_volume: f64,
    /// Uniques: minimum poe.ninja listings before a price moves a base type.
    pub min_listings: u32,
    pub hysteresis_margin: f64,
    pub hysteresis_runs: u32,
    pub max_step: usize,
    /// How many tiers below NeverSink's own tier an item may fall (protects basics like Exalted Orb).
    pub max_below_upstream: usize,
    pub league_start_hours: f64,
    pub price_comments: bool,
    /// Show stacks of cheaper currency in a higher tier once the stack is worth it.
    pub stack_tiers: bool,
    /// Stack sizes that get their own rule.
    pub stack_sizes: Vec<u32>,
    /// Key that types /reloaditemfilter into PoE2's chat, only while the game
    /// is the window in front (e.g. "F9", "Ctrl+Shift+R"). Empty: off.
    pub reload_hotkey: String,
    /// Import the player's own rules (`<prefix>_custom.filter` in the filter
    /// folder) ahead of every rule in the generated filters.
    pub custom_rules: bool,
    pub keep_backups: usize,
    pub keep_snapshot_days: i64,
    /// Minimum value in divines for each tier; anything lower is tier `e`.
    pub thresholds: BTreeMap<String, f64>,
    /// Per-group threshold overrides, e.g. `[thresholds_by_type."currency->omen"]`.
    pub thresholds_by_type: BTreeMap<String, BTreeMap<String, f64>>,
    pub toasts: Toasts,
    pub ssf: SsfConfig,
}

impl Default for Config {
    fn default() -> Self {
        let thresholds = [("s", 0.5), ("a", 0.1), ("b", 0.02), ("c", 0.005), ("d", 0.001)]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        Config {
            league: "auto".into(),
            strictness: (0..7).collect(),
            interval_hours: 3.0,
            start_at_login: true,
            paused: false,
            filter_dir: String::new(),
            output_prefix: "PFS".into(),
            upstream_style: "auto".into(),
            min_volume: 1.0,
            min_listings: 5,
            hysteresis_margin: 0.15,
            hysteresis_runs: 2,
            max_step: 2,
            max_below_upstream: 1,
            league_start_hours: 48.0,
            price_comments: true,
            stack_tiers: true,
            stack_sizes: vec![3, 5, 10, 20],
            reload_hotkey: "F9".into(),
            custom_rules: true,
            keep_backups: 20,
            keep_snapshot_days: 14,
            thresholds,
            thresholds_by_type: BTreeMap::new(),
            toasts: Toasts::default(),
            ssf: SsfConfig::default(),
        }
    }
}

impl Config {
    /// The settings in `config.toml`. Defaults only when there is no file: a
    /// file that can't be read is an error, so defaults never stand in for it.
    pub fn load(paths: &Paths) -> Result<Config> {
        let p = paths.config();
        let read = || -> Result<Config> {
            match std::fs::read_to_string(&p) {
                Ok(text) => Ok(toml::from_str(&text)?),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
                Err(e) => Err(e.into()),
            }
        };
        read().with_context(|| format!("Your settings file can't be read. Fix {} and try again", p.display()))
    }

    /// Writes `config.toml`, unless the file there now can't be read: saving
    /// over it would lose whatever the player had set.
    pub fn save(&self, paths: &Paths) -> Result<()> {
        Config::load(paths)?;
        save_toml(&paths.config(), self)
    }

    pub fn filter_dir(&self) -> Result<PathBuf> {
        if !self.filter_dir.trim().is_empty() {
            return Ok(PathBuf::from(self.filter_dir.trim()));
        }
        let ud = directories::UserDirs::new().context("cannot locate user folders")?;
        let docs = ud.document_dir().context("cannot locate Documents")?;
        Ok(docs.join("My Games").join("Path of Exile 2"))
    }

    pub fn thresholds_for(&self, ty: &str) -> BTreeMap<String, f64> {
        let mut t = builtin_thresholds(ty).unwrap_or_else(|| self.thresholds.clone());
        if let Some(o) = self.thresholds_by_type.get(ty) {
            t.extend(o.iter().map(|(k, v)| (k.clone(), *v)));
        }
        t
    }
}

/// Manual pins: item name -> tier letter. Highest priority.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Overrides {
    pub pins: BTreeMap<String, String>,
}

/// Pins derived from FilterBlade imports, per strictness ("0".."6").
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DerivedPins {
    pub by_strictness: BTreeMap<String, BTreeMap<String, String>>,
}

impl DerivedPins {
    pub fn merged(&self) -> BTreeMap<String, String> {
        let mut m = BTreeMap::new();
        for pins in self.by_strictness.values() {
            m.extend(pins.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        m
    }
}

/// Groups whose price scale differs from the general defaults. Uniques are tiered by
/// their best unique per base: t1 (S) 5+ div, t2 (A) 1+, t3 (B) 0.1+, otherwise hideable (C).
pub fn builtin_thresholds(ty: &str) -> Option<BTreeMap<String, f64>> {
    match ty {
        "uniques" => Some([("s", 5.0), ("a", 1.0), ("b", 0.1), ("c", 0.0)].iter().map(|(k, v)| (k.to_string(), *v)).collect()),
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Categories {
    pub ninja_types: Vec<String>,
    pub managed_types: Vec<String>,
    /// Tier group -> poe.ninja stash item overview types priced by base type.
    #[serde(default)]
    pub stash: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub adopt: BTreeMap<String, String>,
    /// NeverSink groups whose items drop in stacks -> the tier group whose looks
    /// their stack rules use. Only these items get stack rules.
    #[serde(default = "default_stack_styles")]
    pub stack_styles: BTreeMap<String, String>,
}

fn default_stack_styles() -> BTreeMap<String, String> {
    [("currency->splinter", "fragments->generic"), ("verisium", "xenotiering")]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

pub const DEFAULT_CATEGORIES: &str = include_str!("../../../mapping/categories.toml");
pub const DEFAULT_STACK_LIMITS: &str = include_str!("../../../mapping/stack_limits.toml");

/// Largest stack each item can drop in (item name -> limit). Bundled; no runtime source.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StackLimits {
    pub limits: BTreeMap<String, u32>,
}

impl StackLimits {
    pub fn load(paths: &Paths) -> Result<StackLimits> {
        let p = paths.stack_limits();
        let text = if p.exists() { std::fs::read_to_string(&p)? } else { DEFAULT_STACK_LIMITS.to_string() };
        toml::from_str(&text).with_context(|| format!("parsing {}", p.display()))
    }
}

impl Categories {
    pub fn load(paths: &Paths) -> Result<Categories> {
        let p = paths.categories();
        let text = if p.exists() { std::fs::read_to_string(&p)? } else { DEFAULT_CATEGORIES.to_string() };
        toml::from_str(&text).with_context(|| format!("parsing {}", p.display()))
    }
}

pub fn load_toml<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    if !path.exists() {
        return Ok(T::default());
    }
    let text = std::fs::read_to_string(path)?;
    toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

pub fn save_toml<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    write_atomic(path, toml::to_string_pretty(value)?.as_bytes())
}

pub fn load_json<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    if !path.exists() {
        return Ok(T::default());
    }
    let text = std::fs::read_to_string(path)?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

pub fn save_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    write_atomic(path, serde_json::to_string_pretty(value)?.as_bytes())
}

/// Write to `<path>.tmp` then rename over the target, so readers never see a half-written file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("")
    ));
    std::fs::write(&tmp, bytes).with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(bytes))
}

#[cfg(test)]
mod stack_limit_tests {
    use super::*;

    #[test]
    fn bundled_stack_limits_parse() {
        let l: StackLimits = toml::from_str(DEFAULT_STACK_LIMITS).unwrap();
        assert!(l.limits.len() > 500);
        assert_eq!(l.limits.get("Divine Orb"), Some(&10));
        assert_eq!(l.limits.get("Omen of the Liege"), Some(&10));
    }
}

#[cfg(test)]
mod config_file_tests {
    use super::*;

    fn scratch(name: &str) -> Paths {
        let dir = std::env::temp_dir().join(format!("pfs-config-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Paths::at(dir)
    }

    #[test]
    fn missing_file_gives_defaults_and_can_be_saved() {
        let paths = scratch("missing");
        let cfg = Config::load(&paths).unwrap();
        assert_eq!(cfg.output_prefix, "PFS");
        cfg.save(&paths).unwrap();
        assert!(paths.config().exists());
    }

    #[test]
    fn unreadable_file_is_reported_and_never_overwritten() {
        let paths = scratch("unreadable");
        // A typo, and bytes that aren't text.
        for bad in [&b"output_prefix = \"MINE\"\npaused = ture\n"[..], &[0xff, 0xfe, 0x00]] {
            std::fs::write(paths.config(), bad).unwrap();
            let e = format!("{:#}", Config::load(&paths).unwrap_err());
            assert!(e.contains(&paths.config().display().to_string()), "{e}");
            assert!(Config::default().save(&paths).is_err());
            assert_eq!(std::fs::read(paths.config()).unwrap(), bad);
        }

        // Once fixed, it is used again.
        std::fs::write(paths.config(), "output_prefix = \"MINE\"\n").unwrap();
        let cfg = Config::load(&paths).unwrap();
        assert_eq!(cfg.output_prefix, "MINE");
        cfg.save(&paths).unwrap();
    }
}
