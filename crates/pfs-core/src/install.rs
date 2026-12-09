//! Write generated filters atomically, keep backups, roll back.

use crate::config::{write_atomic, Paths, STRICTNESS_NAMES};
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};

pub fn output_name(prefix: &str, n: u8) -> String {
    format!("{prefix}_{n}_{}.filter", STRICTNESS_NAMES.get(n as usize).copied().unwrap_or("Custom"))
}

/// Back up whatever PFS files currently exist, then atomically write the new ones.
pub fn install(paths: &Paths, filter_dir: &Path, prefix: &str, outputs: &[(u8, String)], keep: usize) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(filter_dir).with_context(|| format!("creating {}", filter_dir.display()))?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let backup = paths.backups_dir().join(&stamp);
    let mut backed_up = false;
    for (n, _) in outputs {
        let target = filter_dir.join(output_name(prefix, *n));
        if target.exists() {
            std::fs::create_dir_all(&backup)?;
            std::fs::copy(&target, backup.join(output_name(prefix, *n)))?;
            backed_up = true;
        }
    }
    let mut written = Vec::new();
    for (n, text) in outputs {
        let target = filter_dir.join(output_name(prefix, *n));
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
