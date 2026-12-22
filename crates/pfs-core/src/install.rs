//! Write generated filters atomically, keep backups, roll back.

use crate::config::{write_atomic, Paths, STRICTNESS_NAMES};
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};

/// File name of the player's own rules, imported by every generated filter.
pub fn custom_rules_name(prefix: &str) -> String {
    format!("{prefix}_custom.filter")
}

/// The SSF filter's file name; it has no strictness level.
pub fn ssf_output_name(prefix: &str) -> String {
    format!("{prefix}_SSF.filter")
}

/// The SSF filter has its own rules file, so trade-league rules never reach it.
pub fn ssf_custom_rules_name(prefix: &str) -> String {
    format!("{prefix}_SSF_custom.filter")
}

/// What a new custom rules file starts with: comments only, so it changes nothing.
pub const CUSTOM_STARTER: &str = "\
# Your own PoE2 filter rules. Every PoE2 Filter Sync filter imports this file
# ahead of all of its other rules, so a rule here wins over NeverSink's and
# the price tiers. Syncs never change this file.
# After editing, type /reloaditemfilter in chat (or press the app's reload key).
#
# Lines starting with # are ignored. Remove the # from a rule's lines to use it.
#
# Always show a base, big and loud:
#Show
#\tBaseType == \"Stellar Amulet\"
#\tSetFontSize 45
#\tPlayAlertSound 1 300
#
# Hide something you never pick up:
#Hide
#\tBaseType == \"Scroll of Wisdom\"
#
# Syntax: https://www.pathofexile.com/item-filter/about
";

/// Creates the custom rules file if it doesn't exist yet; never overwrites it.
pub fn ensure_custom_rules(filter_dir: &Path, prefix: &str) -> Result<PathBuf> {
    ensure_rules_file(filter_dir.join(custom_rules_name(prefix)), CUSTOM_STARTER)
}

/// Same, for the SSF filter's own rules file.
pub fn ensure_ssf_custom_rules(filter_dir: &Path, prefix: &str) -> Result<PathBuf> {
    let text = CUSTOM_STARTER
        .replace("Every PoE2 Filter Sync filter imports", "Only the SSF filter imports")
        .replace("the price tiers", "the SSF layers");
    ensure_rules_file(filter_dir.join(ssf_custom_rules_name(prefix)), &text)
}

fn ensure_rules_file(p: PathBuf, starter: &str) -> Result<PathBuf> {
    if !p.exists() {
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&p, starter.replace('\n', "\r\n")).with_context(|| format!("writing {}", p.display()))?;
    }
    Ok(p)
}

pub fn output_name(prefix: &str, n: u8) -> String {
    format!("{prefix}_{n}_{}.filter", STRICTNESS_NAMES.get(n as usize).copied().unwrap_or("Custom"))
}

/// Back up whatever PFS files currently exist, then atomically write the new ones.
/// `outputs` are (file name, text).
pub fn install(paths: &Paths, filter_dir: &Path, outputs: &[(String, String)], keep: usize) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(filter_dir).with_context(|| format!("creating {}", filter_dir.display()))?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let backup = paths.backups_dir().join(&stamp);
    let mut backed_up = false;
    for (name, _) in outputs {
        let target = filter_dir.join(name);
        if target.exists() {
            std::fs::create_dir_all(&backup)?;
            std::fs::copy(&target, backup.join(name))?;
            backed_up = true;
        }
    }
    let mut written = Vec::new();
    for (name, text) in outputs {
        let target = filter_dir.join(name);
        write_atomic(&target, text.as_bytes())?;
        written.push(target);
    }
    if backed_up {
        prune(&paths.backups_dir(), keep)?;
    }
    Ok(written)
}

pub fn list_backups(paths: &Paths) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(paths.backups_dir())
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();
    v.sort();
    v.reverse();
    v
}

fn prune(dir: &Path, keep: usize) -> Result<()> {
    let mut v: Vec<PathBuf> =
        std::fs::read_dir(dir)?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    v.sort();
    while v.len() > keep {
        let old = v.remove(0);
        let _ = std::fs::remove_dir_all(old);
    }
    Ok(())
}

/// Restore the `nth` most recent backup (1 = the files as they were before the last sync).
pub fn rollback(paths: &Paths, filter_dir: &Path, nth: usize) -> Result<Vec<PathBuf>> {
    let backups = list_backups(paths);
    let Some(src) = backups.get(nth.saturating_sub(1)) else {
        bail!("no backup #{nth} (have {})", backups.len());
    };
    let mut restored = Vec::new();
    for e in std::fs::read_dir(src)?.flatten() {
        let target = filter_dir.join(e.file_name());
        write_atomic(&target, &std::fs::read(e.path())?)?;
        restored.push(target);
    }
    Ok(restored)
}
