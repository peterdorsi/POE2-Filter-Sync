//! FilterBlade (or any NeverSink-derived) base filters per strictness, and
//! the pins derived from tier moves made in FilterBlade.

use crate::config::{load_toml, save_toml, sha256_hex, Categories, DerivedPins, Paths};
use crate::parse::FilterDoc;
use crate::tiering::ladder_membership;
use crate::upstream::UpstreamLock;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BaseInfo {
    pub source_file: String,
    pub imported_at: Option<chrono::DateTime<chrono::Utc>>,
    pub version: String,
    pub sha256: String,
    pub derived_pins: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Bases {
    /// strictness ("0".."6") -> active FilterBlade base
    pub active: BTreeMap<String, BaseInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportReport {
    pub strictness: u8,
    pub version: String,
    /// Tier differences vs the NeverSink release the export was built on.
    pub candidates: BTreeMap<String, String>,
    /// Candidates actually saved as pins (only when requested).
    pub derived_pins: BTreeMap<String, String>,
    pub warnings: Vec<String>,
    pub unchanged: bool,
}

fn manifest(paths: &Paths) -> PathBuf {
    paths.bases_dir().join("bases.toml")
}
pub fn active_file(paths: &Paths, n: u8) -> PathBuf {
    paths.bases_dir().join("active").join(format!("{n}.filter"))
}

pub fn load(paths: &Paths) -> Result<Bases> {
    load_toml(&manifest(paths))
}

/// Strictness from a header like `# TYPE:     2-SEMI-STRICT`, else from the file name.
pub fn detect_strictness(doc: &FilterDoc, file_name: &str) -> Option<u8> {
    doc.header_value("TYPE")
        .and_then(|t| t.chars().next().and_then(|c| c.to_digit(10)).map(|d| d as u8))
        .or_else(|| crate::upstream::strictness_from_filename(file_name))
        .filter(|n| *n <= 6)
}

/// Import a FilterBlade export as the base for its strictness. Tier differences against the
/// NeverSink release it was built on are reported as candidates; with `keep_pins` they are
/// saved as pins so price syncing never undoes them. They are not kept by default, because
/// FilterBlade exports often carry FilterBlade's own economy tiering, not only your moves.
pub async fn import(
    paths: &Paths,
    file: &Path,
    strictness: Option<u8>,
    keep_pins: bool,
    upstream: &UpstreamLock,
    cats: &Categories,
) -> Result<ImportReport> {
    let text = std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    let mut doc = FilterDoc::parse(&text);
    doc.strip_pfs_lines();
    let fname = file.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    let n = strictness
        .or_else(|| detect_strictness(&doc, &fname))
        .context("could not tell which strictness this filter is; pick one explicitly")?;
    let tagged = doc.tagged_block_count();
    if tagged < 50 {
        bail!(
            "this filter has only {tagged} NeverSink $type/$tier tags; price syncing needs an unmodified-structure \
             NeverSink/FilterBlade export"
        );
    }
    let version = doc.header_value("VERSION").unwrap_or_else(|| "unknown".into());
    let clean = doc.render();
    let sha = sha256_hex(clean.as_bytes());

    let mut bases = load(paths)?;
    let key = n.to_string();
    let unchanged = bases.active.get(&key).map(|b| b.sha256 == sha).unwrap_or(false);

    let mut warnings = Vec::new();
    let tag = crate::upstream::tag_for_version(&version);
    if tag != crate::upstream::tag_for_version(upstream.tag.trim_start_matches("local-")) {
        warnings.push(format!(
            "export is built on NeverSink {tag} but the pinned upstream is {}; re-export from FilterBlade after updating to stay current",
            upstream.tag
        ));
    }

    let mut pins = BTreeMap::new();
    {
        let compare = crate::upstream::compare_doc(paths, upstream, &version, n).await;
        if let Err(e) = &compare {
            warnings.push(format!("no pins derived: {e:#}"));
        }
        if let Ok((up, used)) = compare {
            if crate::upstream::tag_for_version(&used) != tag {
                warnings.push(format!(
                    "NeverSink {tag} has no GitHub release; derived pins compare against the nearest older release {used}, so a few may be NeverSink's own changes"
                ));
            }
            let (_, exp) = ladder_membership(&doc, &cats.managed_types);
            let (_, base) = ladder_membership(&up, &cats.managed_types);
            for (ty, names) in &exp {
                for (name, tier) in names {
                    if base.get(ty).and_then(|m| m.get(name)).is_some_and(|t| t != tier) {
                        pins.insert(name.clone(), tier.clone());
                    }
                }
            }
        }
    }

    let candidates = pins;
    let pins = if keep_pins { candidates.clone() } else { BTreeMap::new() };
    let mut dp: DerivedPins = load_toml(&paths.derived_pins())?;
    dp.by_strictness.insert(key.clone(), pins.clone());
    save_toml(&paths.derived_pins(), &dp)?;
    if let Some(info) = bases.active.get_mut(&key) {
        info.derived_pins = pins.len();
    }
    save_toml(&manifest(paths), &bases)?;

    if !unchanged {
        let active = active_file(paths, n);
        std::fs::create_dir_all(active.parent().unwrap())?;
        if active.exists() {
            let hist = paths.bases_dir().join("history");
            std::fs::create_dir_all(&hist)?;
            let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
            std::fs::copy(&active, hist.join(format!("{stamp}-{n}.filter")))?;
        }
        crate::config::write_atomic(&active, clean.as_bytes())?;
        bases.active.insert(
            key,
            BaseInfo {
                source_file: file.display().to_string(),
                imported_at: Some(chrono::Utc::now()),
                version: version.clone(),
                sha256: sha,
                derived_pins: pins.len(),
            },
        );
        save_toml(&manifest(paths), &bases)?;
    }
    Ok(ImportReport { strictness: n, version, candidates, derived_pins: pins, warnings, unchanged })
}

pub fn reset(paths: &Paths, n: u8) -> Result<bool> {
    let mut bases = load(paths)?;
    let had = bases.active.remove(&n.to_string()).is_some();
    let _ = std::fs::remove_file(active_file(paths, n));
    let mut dp: DerivedPins = load_toml(&paths.derived_pins())?;
    dp.by_strictness.remove(&n.to_string());
    save_toml(&paths.derived_pins(), &dp)?;
    save_toml(&manifest(paths), &bases)?;
    Ok(had)
}

/// The base document for a strictness: FilterBlade import if any, else upstream.
pub fn load_base(paths: &Paths, upstream: &UpstreamLock, n: u8) -> Result<(FilterDoc, String)> {
    let f = active_file(paths, n);
    if f.exists() {
        let mut d = FilterDoc::parse(&std::fs::read_to_string(&f)?);
        d.strip_pfs_lines();
        return Ok((d, "filterblade".into()));
    }
    Ok((upstream.load_doc(paths, n)?, format!("neversink {}", upstream.tag)))
}

/// Import any new exports dropped into `bases\filterblade\` (by mtime vs manifest).
pub async fn import_dropped(paths: &Paths, upstream: &UpstreamLock, cats: &Categories) -> Vec<Result<ImportReport>> {
    let drop = paths.bases_dir().join("filterblade");
    let _ = std::fs::create_dir_all(&drop);
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(&drop) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("filter") {
            continue;
        }
        let r = import(paths, &p, None, false, upstream, cats).await;
        if let Ok(rep) = &r {
            if rep.unchanged {
                continue;
            }
        }
        out.push(r);
    }
    out
}
