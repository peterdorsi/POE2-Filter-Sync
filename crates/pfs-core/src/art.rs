//! Item art from the PoE CDN, downloaded once and kept on disk.

use crate::ninja::{PriceSnapshot, ART_HOST};
use anyhow::{bail, Result};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Largest image accepted (item art is a few KB).
const MAX_BYTES: usize = 512 * 1024;

/// Art URL for an item of a tier group, from a price snapshot.
pub fn icon_url<'a>(snap: &'a PriceSnapshot, ty: &str, name: &str) -> Option<&'a str> {
    let p = match snap.group_prices.get(ty) {
        Some(m) => m.get(name),
        None => snap.prices.get(name),
    }?;
    p.icon.as_deref()
}

fn cache_file(dir: &Path, url: &str) -> PathBuf {
    let h = hex::encode(Sha256::digest(url.as_bytes()));
    dir.join(format!("{}.png", &h[..16]))
}

/// PNG bytes for `url`, from the cache or downloaded (only from the PoE CDN).
/// The flag says whether it was downloaded just now.
pub async fn get(c: &reqwest::Client, dir: &Path, url: &str) -> Result<(Vec<u8>, bool)> {
    if !url.starts_with(&format!("{ART_HOST}/")) {
        bail!("not a PoE CDN image: {url}");
    }
    let file = cache_file(dir, url);
    if let Ok(bytes) = std::fs::read(&file) {
        return Ok((bytes, false));
    }
    let resp = c.get(url).send().await?.error_for_status()?;
    let png = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("image/png"));
    if !png {
        bail!("{url} is not a PNG");
    }
    let bytes = resp.bytes().await?.to_vec();
    if bytes.len() > MAX_BYTES || !bytes.starts_with(b"\x89PNG") {
        bail!("{url}: unexpected image");
    }
    std::fs::create_dir_all(dir)?;
    let tmp = file.with_extension("tmp");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, &file)?;
    Ok((bytes, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_the_poe_cdn_is_used() {
        let c = reqwest::Client::new();
        let dir = std::env::temp_dir();
        assert!(get(&c, &dir, "https://example.com/x.png").await.is_err());
        assert!(get(&c, &dir, "https://web.poecdn.com.evil.test/x.png").await.is_err());
    }
}
