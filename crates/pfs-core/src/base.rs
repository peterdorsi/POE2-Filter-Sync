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

/// A FilterBlade export read from disk and checked, before anything is written.
struct Export {
    doc: FilterDoc,
    strictness: u8,
    version: String,
    /// The export without `# pfs` lines, as it would be stored.
    clean: String,
    sha256: String,
}

fn read_export(file: &Path, strictness: Option<u8>) -> Result<Export> {
    let text = std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    let mut doc = FilterDoc::parse(&text);
    doc.strip_pfs_lines();
    let fname = file.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    let strictness = strictness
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
    let sha256 = sha256_hex(clean.as_bytes());
    Ok(Export { doc, strictness, version, clean, sha256 })
}

/// Whether this export is already the active base for its strictness.
fn is_active(bases: &Bases, export: &Export) -> bool {
    bases.active.get(&export.strictness.to_string()).is_some_and(|b| b.sha256 == export.sha256)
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
    let export = read_export(file, strictness)?;
    let mut bases = load(paths)?;
    let unchanged = is_active(&bases, &export);
    let Export { doc, strictness: n, version, clean, sha256: sha } = export;
    let key = n.to_string();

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

fn drop_dir(paths: &Paths) -> PathBuf {
    paths.bases_dir().join("filterblade")
}

/// The exports sitting in `bases\filterblade\`. Creates nothing.
fn dropped_files(paths: &Paths) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(drop_dir(paths)) else { return Vec::new() };
    rd.flatten().map(|e| e.path()).filter(|p| p.extension().and_then(|x| x.to_str()) == Some("filter")).collect()
}

/// Import any new exports dropped into `bases\filterblade\` (by content hash vs manifest).
pub async fn import_dropped(paths: &Paths, upstream: &UpstreamLock, cats: &Categories) -> Vec<Result<ImportReport>> {
    let _ = std::fs::create_dir_all(drop_dir(paths));
    let mut out = Vec::new();
    for p in dropped_files(paths) {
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

/// The dropped exports a sync would import, as (file name, strictness). Writes nothing.
fn pending_dropped(paths: &Paths) -> Vec<Result<(String, u8)>> {
    let mut out = Vec::new();
    for p in dropped_files(paths) {
        match read_export(&p, None).and_then(|e| Ok((is_active(&load(paths)?, &e), e.strictness))) {
            Ok((true, _)) => {}
            Ok((false, n)) => out.push(Ok((p.file_name().unwrap_or_default().to_string_lossy().into_owned(), n))),
            Err(e) => out.push(Err(e)),
        }
    }
    out
}

/// The drop folder step of a sync; returns warnings to show. A dry run only says what is waiting.
pub async fn check_dropped(paths: &Paths, upstream: &UpstreamLock, cats: &Categories, dry_run: bool) -> Vec<String> {
    let failed = |e: anyhow::Error| format!("FilterBlade import failed: {e:#}");
    if dry_run {
        return pending_dropped(paths)
            .into_iter()
            .map(|r| match r {
                Ok((file, n)) => format!(
                    "a new FilterBlade export for strictness {n} is waiting ({file}); this preview doesn't include it, \
                     and the next sync imports it"
                ),
                Err(e) => failed(e),
            })
            .collect();
    }
    import_dropped(paths, upstream, cats)
        .await
        .into_iter()
        .map(|r| match r {
            Ok(rep) => format!(
                "imported FilterBlade base for strictness {} ({} tier differences vs NeverSink not pinned)",
                rep.strictness,
                rep.candidates.len()
            ),
            Err(e) => failed(e),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn export_text() -> String {
        let blocks: String = (0..60)
            .map(|i| format!("Show # $type->currency $tier->s\n\tBaseType == \"Item {i}\"\n\n"))
            .collect();
        format!("# TYPE:     2-SEMI-STRICT\n# VERSION:  0.10.0.2026.1.1\n\n{blocks}")
    }

    /// Every file under `dir` with its contents, to see that nothing changed.
    fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut out = BTreeMap::new();
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                out.insert(p.clone(), Vec::new());
                out.extend(tree(&p));
            } else {
                out.insert(p.clone(), std::fs::read(&p).unwrap());
            }
        }
        out
    }

    #[tokio::test]
    async fn dry_run_leaves_bases_and_pins_alone() {
        let root = std::env::temp_dir().join(format!("pfs-base-dry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths::at(&root);
        // Same version as the export, so the import compares against it without a download.
        let up = UpstreamLock { tag: "0.10.0".into(), ..Default::default() };
        std::fs::create_dir_all(up.dir(&paths)).unwrap();
        std::fs::write(up.file(&paths, 2), export_text()).unwrap();
        std::fs::create_dir_all(drop_dir(&paths)).unwrap();
        std::fs::write(drop_dir(&paths).join("mine.filter"), export_text()).unwrap();
        // Pins kept from an earlier import of the same strictness.
        let mut pins = DerivedPins::default();
        pins.by_strictness.insert("2".into(), BTreeMap::from([("Item 1".to_string(), "a".to_string())]));
        save_toml(&paths.derived_pins(), &pins).unwrap();
        let cats = Categories::load(&paths).unwrap();

        let before = tree(&root);
        let said = check_dropped(&paths, &up, &cats, true).await;
        assert_eq!(tree(&root), before);
        assert!(said.len() == 1 && said[0].contains("mine.filter") && said[0].contains("waiting"), "{said:?}");

        let said = check_dropped(&paths, &up, &cats, false).await;
        assert!(said.len() == 1 && said[0].starts_with("imported"), "{said:?}");
        assert!(active_file(&paths, 2).exists());
        assert!(load_toml::<DerivedPins>(&paths.derived_pins()).unwrap().merged().is_empty());

        // Once imported, it is no longer new.
        assert!(check_dropped(&paths, &up, &cats, true).await.is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
