//! NeverSink PoE2 filter releases: download, pin (upstream.lock), load.

use crate::config::{load_json, save_json, sha256_hex, Paths};
use crate::parse::FilterDoc;
use anyhow::{bail, Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub const REPO: &str = "NeverSinkDev/NeverSink-Filter-for-PoE2";

static STRICT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:- (\d)-|_Strict_(\d)_|^(\d)[-_])").unwrap());

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LockedFile {
    pub name: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpstreamLock {
    pub tag: String,
    /// "default" or a style name such as "DARKMODE".
    pub style: String,
    /// "github" or "local".
    pub source: String,
    pub fetched_at: Option<chrono::DateTime<chrono::Utc>>,
    /// strictness ("0".."6") -> file
    pub files: BTreeMap<String, LockedFile>,
}

impl UpstreamLock {
    pub fn load(paths: &Paths) -> Result<Option<UpstreamLock>> {
        let l: UpstreamLock = load_json(&paths.upstream_lock())?;
        Ok(if l.tag.is_empty() { None } else { Some(l) })
    }
    pub fn dir(&self, paths: &Paths) -> PathBuf {
        paths.upstream_dir().join(sanitize(&self.tag))
    }
    pub fn file(&self, paths: &Paths, n: u8) -> PathBuf {
        self.dir(paths).join(format!("{n}.filter"))
    }
    pub fn load_doc(&self, paths: &Paths, n: u8) -> Result<FilterDoc> {
        let p = self.file(paths, n);
        let text = std::fs::read_to_string(&p).with_context(|| format!("reading upstream {}", p.display()))?;
        let mut d = FilterDoc::parse(&text);
        d.strip_pfs_lines();
        Ok(d)
    }
    pub fn available(&self) -> Vec<u8> {
        self.files.keys().filter_map(|k| k.parse().ok()).collect()
    }
}

fn sanitize(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' }).collect()
}

pub fn strictness_from_filename(name: &str) -> Option<u8> {
    let c = STRICT_RE.captures(name)?;
    (1..=3).find_map(|i| c.get(i)).and_then(|m| m.as_str().parse().ok())
}

fn github_client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .user_agent(crate::ninja::USER_AGENT)
        .timeout(std::time::Duration::from_secs(60))
        .build()?)
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Release {
    pub tag_name: String,
    pub published_at: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
}

pub async fn latest_release() -> Result<Release> {
    let c = github_client()?;
    let r = c
        .get(format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .send()
        .await?
        .error_for_status()?;
    Ok(r.json().await?)
}

#[derive(Debug, Deserialize)]
struct ContentEntry {
    name: String,
    download_url: Option<String>,
}

fn style_folder(style: &str) -> String {
    if style.is_empty() || style.eq_ignore_ascii_case("default") {
        String::new()
    } else {
        format!("(STYLE) {}", style.to_ascii_uppercase())
    }
}

fn encode_path(p: &str) -> String {
    p.replace(' ', "%20").replace('(', "%28").replace(')', "%29").replace('\'', "%27")
}

/// Download all strictness files of `tag` in `style` into `dir`; returns strictness -> file.
async fn download_into(tag: &str, style: &str, dir: &Path) -> Result<BTreeMap<String, LockedFile>> {
    let c = github_client()?;
    let folder = style_folder(style);
    let url = format!("https://api.github.com/repos/{REPO}/contents/{}?ref={}", encode_path(&folder), encode_path(tag));
    let entries: Vec<ContentEntry> = c
        .get(&url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await
        .with_context(|| format!("listing {folder} at {tag}"))?;
    std::fs::create_dir_all(dir)?;
    let mut files = BTreeMap::new();
    for e in entries.iter().filter(|e| e.name.ends_with(".filter")) {
        let Some(n) = strictness_from_filename(&e.name) else { continue };
        let Some(dl) = &e.download_url else { continue };
        let bytes = c.get(dl).send().await?.error_for_status()?.bytes().await?;
        std::fs::write(dir.join(format!("{n}.filter")), &bytes)?;
        files.insert(n.to_string(), LockedFile { name: e.name.clone(), sha256: sha256_hex(&bytes) });
    }
    if files.is_empty() {
        bail!("no .filter files found in {REPO} {folder} at {tag}");
    }
    Ok(files)
}

/// Download all strictness files of `tag` in `style` and pin them.
pub async fn download(paths: &Paths, tag: &str, style: &str) -> Result<UpstreamLock> {
    let folder = style_folder(style);
    let mut lock = UpstreamLock {
        tag: tag.to_string(),
        style: if folder.is_empty() { "default".into() } else { style.to_ascii_uppercase() },
        source: "github".into(),
        fetched_at: Some(chrono::Utc::now()),
        files: BTreeMap::new(),
    };
    lock.files = download_into(tag, style, &lock.dir(paths)).await?;
    save_json(&paths.upstream_lock(), &lock)?;
    Ok(lock)
}

/// Release tag for a filter header version like `0.10.0b.2026.152.17` -> `0.10.0b`.
pub fn tag_for_version(version: &str) -> String {
    version.split('.').take(3).collect::<Vec<_>>().join(".")
}

/// Sortable key for versions like `0.10.4a` -> [(0,""),(10,""),(4,"a")].
pub fn version_key(v: &str) -> Vec<(u64, String)> {
    v.split('.')
        .take(3)
        .map(|p| {
            let digits: String = p.chars().take_while(|c| c.is_ascii_digit()).collect();
            (digits.parse().unwrap_or(0), p[digits.len()..].to_string())
        })
        .collect()
}

#[derive(Debug, Deserialize)]
struct TagEntry {
    name: String,
}

/// Newest release tag at or before `version` (FilterBlade builds can be newer than any tag).
pub async fn nearest_tag(version: &str) -> Result<String> {
    let c = github_client()?;
    let tags: Vec<TagEntry> = c
        .get(format!("https://api.github.com/repos/{REPO}/tags?per_page=100"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let want = version_key(version);
    tags.into_iter()
        .map(|t| t.name)
        .filter(|t| version_key(t) <= want)
        .max_by_key(|t| version_key(t))
        .with_context(|| format!("no NeverSink release at or before {version}"))
}

/// A NeverSink file of the release a FilterBlade export was built on (or the nearest older one),
/// for deriving the user's own tier moves. Cached under `upstream/compare-<tag>/`; does not change the pin.
pub async fn compare_doc(paths: &Paths, lock: &UpstreamLock, version: &str, n: u8) -> Result<(FilterDoc, String)> {
    let wanted = tag_for_version(version);
    if tag_for_version(lock.tag.trim_start_matches("local-")) == wanted {
        return Ok((lock.load_doc(paths, n)?, lock.tag.clone()));
    }
    let tag = nearest_tag(&wanted).await?;
    let dir = paths.upstream_dir().join(format!("compare-{}", sanitize(&tag)));
    let file = dir.join(format!("{n}.filter"));
    if !file.exists() {
        download_into(&tag, "default", &dir).await.with_context(|| format!("downloading NeverSink {tag} to compare"))?;
    }
    let mut d = FilterDoc::parse(&std::fs::read_to_string(&file)?);
    d.strip_pfs_lines();
    Ok((d, tag))
}

/// Use NeverSink filters already in a folder (e.g. the PoE2 filter folder) as the upstream.
pub fn seed_from_dir(paths: &Paths, dir: &Path) -> Result<UpstreamLock> {
    let mut found: BTreeMap<u8, PathBuf> = BTreeMap::new();
    for e in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if !lower.ends_with(".filter") || !lower.starts_with("neversink") {
            continue;
        }
        if let Some(n) = strictness_from_filename(&name) {
            found.entry(n).or_insert(e.path());
        }
    }
    if found.is_empty() {
        bail!("no NeverSink .filter files found in {}", dir.display());
    }
    let first = std::fs::read_to_string(found.values().next().unwrap())?;
    let doc = FilterDoc::parse(&first);
    let version = doc.header_value("VERSION").unwrap_or_else(|| "unknown".into());
    let style = doc.header_value("STYLE").unwrap_or_else(|| "default".into());
    let mut lock = UpstreamLock {
        tag: format!("local-{version}"),
        style,
        source: "local".into(),
        fetched_at: Some(chrono::Utc::now()),
        files: BTreeMap::new(),
    };
    let out = lock.dir(paths);
    std::fs::create_dir_all(&out)?;
    for (n, p) in &found {
        let bytes = std::fs::read(p)?;
        std::fs::write(out.join(format!("{n}.filter")), &bytes)?;
        lock.files.insert(
            n.to_string(),
            LockedFile { name: p.file_name().unwrap().to_string_lossy().into(), sha256: sha256_hex(&bytes) },
        );
    }
    save_json(&paths.upstream_lock(), &lock)?;
    Ok(lock)
}

/// Style of NeverSink filters already installed in the filter folder, if any.
pub fn detect_style(filter_dir: &Path) -> Option<String> {
    for e in std::fs::read_dir(filter_dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        if name.starts_with("neversink") && name.ends_with(".filter") {
            let text = std::fs::read_to_string(e.path()).ok()?;
            return FilterDoc::parse(&text).header_value("STYLE");
        }
    }
    None
}

/// Resolve the configured style ("auto" -> what's installed, else default).
pub fn resolve_style(setting: &str, filter_dir: &Path) -> String {
    if setting.eq_ignore_ascii_case("auto") || setting.is_empty() {
        detect_style(filter_dir).unwrap_or_else(|| "default".into())
    } else {
        setting.to_string()
    }
}

/// Download the release if no upstream is pinned yet; fall back to local NeverSink files.
pub async fn ensure(paths: &Paths, style_setting: &str, filter_dir: &Path) -> Result<UpstreamLock> {
    if let Some(l) = UpstreamLock::load(paths)? {
        if l.dir(paths).exists() {
            return Ok(l);
        }
    }
    let style = resolve_style(style_setting, filter_dir);
    match latest_release().await {
        Ok(rel) => match download(paths, &rel.tag_name, &style).await {
            Ok(l) => return Ok(l),
            Err(e) if style != "default" => {
                if let Ok(l) = download(paths, &rel.tag_name, "default").await {
                    return Ok(l);
                }
                return Err(e);
            }
            Err(e) => {
                if let Ok(l) = seed_from_dir(paths, filter_dir) {
                    return Ok(l);
                }
                return Err(e);
            }
        },
        Err(e) => seed_from_dir(paths, filter_dir).map_err(|e2| anyhow::anyhow!("{e}; and {e2}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strictness_names() {
        assert_eq!(strictness_from_filename("NeverSink's filter 2 - 2-SEMI-STRICT (darkmode) .filter"), Some(2));
        assert_eq!(strictness_from_filename("Neversink_2_Strict_6_Uber Plus Strict.filter"), Some(6));
        assert_eq!(strictness_from_filename("PFS_3_Strict.filter"), None);
    }
    #[test]
    fn version_ordering() {
        assert!(version_key("0.10.0b") < version_key("0.10.1a"));
        assert!(version_key("0.9.5") < version_key("0.10.0"));
        assert!(version_key("0.10.0") < version_key("0.10.0b"));
    }
}
