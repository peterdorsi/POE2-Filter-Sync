//! Reads a screenshot of the Currency stash tab: which item is in each slot, and how many.
//! Everything runs on this computer; only item art is downloaded (once, then cached).
//!
//! Most slots of the tab always hold the same currency, so their position names the item.
//! The 14 free slots at the bottom are matched against item art.

mod digits;
mod layout;

use crate::art;
use crate::config::Paths;
use crate::ninja::{self, PriceSnapshot, Rates};
use anyhow::{bail, Context, Result};
use digits::DIGITS;
use image::imageops::{crop_imm, resize, FilterType};
use image::RgbaImage;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Slots are scaled to this many pixels (their size on a 1440p screen).
const SLOT: usize = 72;
/// Largest screenshot side accepted.
const MAX_SIDE: u32 = 8000;

/// Lowest match for something to count as a digit at all.
const DIGIT_MIN: f32 = 0.72;
/// A count is only trusted when every digit is at least this good, this far ahead of the
/// next best digit, and nothing digit-like follows it.
const DIGIT_SURE: f32 = 0.80;
const DIGIT_LEAD: f32 = 0.12;
const DIGIT_REST: f32 = 0.62;

/// Same for item art. Right matches score 0.88 or more on real screenshots; the best wrong
/// one, for an item poe.ninja doesn't list, reached 0.77. Below ART_MIN no name is offered.
const ART_MIN: f32 = 0.78;
const ART_SURE: f32 = 0.80;
const ART_LEAD: f32 = 0.03;

/// One occupied slot, before prices.
pub struct RawSlot {
    /// Known from the position; None for the free slots.
    pub name: Option<&'static str>,
    pub qty: u32,
    pub qty_sure: bool,
    /// Slot picture, scaled to SLOT x SLOT.
    pub patch: RgbaImage,
    /// First column right of the count.
    count_end: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct SlotItem {
    /// None when the item couldn't be recognised.
    pub name: Option<String>,
    pub qty: u32,
    pub qty_sure: bool,
    pub name_sure: bool,
    /// Price of one, in divines.
    pub div: Option<f64>,
    /// PNG of the slot, for checking the result by eye.
    #[serde(skip)]
    pub thumb: Vec<u8>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StashRead {
    pub items: Vec<SlotItem>,
    pub league: String,
    pub prices_at: chrono::DateTime<chrono::Utc>,
    pub rates: Option<Rates>,
    pub warnings: Vec<String>,
}

fn whiteness(slot: &RgbaImage) -> Vec<f32> {
    slot.pixels().map(|p| (p.0[0].min(p.0[1]).min(p.0[2]) as f32 - 70.0).max(0.0)).collect()
}

/// The map moved by half a pixel, so digits drawn between two pixels still match.
fn half_step(m: &[f32], dx: usize, dy: usize) -> Vec<f32> {
    let at = |x: usize, y: usize| m[y.min(SLOT - 1) * SLOT + x.min(SLOT - 1)];
    (0..SLOT * SLOT)
        .map(|i| {
            let (x, y) = (i % SLOT, i / SLOT);
            (at(x, y) + at(x + dx, y) + at(x, y + dy) + at(x + dx, y + dy)) / 4.0
        })
        .collect()
}

/// Correlation of a digit shape with the map at (x, y): 1 is identical.
fn digit_score(m: &[f32], d: &digits::Digit, x: i32, y: i32) -> f32 {
    let h = d.px.len() as i32 / d.w;
    if x < 0 || y < 0 || x + d.w > SLOT as i32 || y + h > SLOT as i32 {
        return -1.0;
    }
    let n = d.px.len() as f32;
    let (mut a, mut b, mut aa, mut bb, mut ab) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for j in 0..h {
        for i in 0..d.w {
            let p = m[(y + j) as usize * SLOT + (x + i) as usize];
            let q = d.px[(j * d.w + i) as usize] as f32;
            a += p;
            b += q;
            aa += p * p;
            bb += q * q;
            ab += p * q;
        }
    }
    let (va, vb) = (aa - a * a / n, bb - b * b / n);
    if va < n * 300.0 {
        return -1.0; // flat background
    }
    (ab - a * b / n) / (va * vb).sqrt()
}

/// The stack count in the top left corner: (count, trusted, first column after it).
fn read_count(slot: &RgbaImage) -> (u32, bool, usize) {
    let m = whiteness(slot);
    let maps = [half_step(&m, 1, 0), half_step(&m, 0, 1), half_step(&m, 1, 1), m];
    let (mut lo, mut hi) = (5i32, 10i32);
    let mut row: Option<i32> = None;
    let (mut value, mut count, mut sure, mut end, mut start) = (0u32, 0, true, 0i32, 0i32);
    loop {
        // (score, digit, x, dy) of the best place for each digit, best digit first.
        let mut found: Vec<(f32, &digits::Digit, i32, i32)> = DIGITS
            .iter()
            .map(|d| {
                let mut best = (-1.0f32, d, 0, 0);
                for dy in -3..=2 {
                    if row.is_some_and(|r: i32| (r - dy).abs() > 1) {
                        continue;
                    }
                    for x in lo..=hi {
                        // Prefer the nearest digit, so none is skipped.
                        let far = if row.is_some() { 0.015 * (x - lo - 3).max(0) as f32 } else { 0.0 };
                        for m in &maps {
                            let s = digit_score(m, d, x, d.y + dy) - far;
                            if s > best.0 {
                                best = (s, d, x, dy);
                            }
                        }
                    }
                }
                best
            })
            .collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (score, d, x, dy) = found[0];
        if score < DIGIT_MIN || count == 5 {
            sure &= score < DIGIT_REST && count > 0;
            break;
        }
        sure &= score >= DIGIT_SURE && score - found[1].0 >= DIGIT_LEAD;
        if count == 0 {
            start = x;
        }
        value = value * 10 + d.value;
        count += 1;
        row.get_or_insert(dy);
        end = x + d.w - 1;
        (lo, hi) = (end - 2, end + 4);
    }
    // White left of the first digit: a digit was probably missed.
    let m = &maps[3];
    sure &= !(9..19).any(|y| (5..start).any(|x| m[y * SLOT + x as usize] > 110.0));
    // A leading zero or an empty reading can't be right.
    sure &= value > 0 && value.checked_ilog10().map_or(0, |l| l + 1) == count;
    (value.max(1), sure, end.max(0) as usize + 1)
}

/// Every occupied slot of a Currency tab screenshot.
pub fn read_slots(image: &[u8]) -> Result<Vec<RawSlot>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(image)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    reader.limits(limits);
    let img = reader.decode().context("couldn't open the image (use PNG, JPG or WebP)")?.into_rgba8();
    let canvas = layout::crop_canvas(img);
    let (w, h) = (canvas.width(), canvas.height());
    let grid = layout::align_poe2_currency_grid(&canvas);
    if grid.fit_fraction < 0.75 || grid.mean_contrast < 0.40 {
        bail!("couldn't find the Currency tab in this picture. Open the tab in game, take a screenshot of the whole screen or just the Stash window, and paste that.");
    }
    let fixed = layout::POE2_CURRENCY_DEDICATED_SLOTS.iter().map(|&(n, x, y)| (Some(n), x, y));
    let free = layout::POE2_CURRENCY_GENERIC_SLOTS.iter().map(|&(x, y)| (None, x, y));
    let mut out = Vec::new();
    for (name, x, y) in fixed.chain(free) {
        let Some((x0, y0, x1, y1)) = grid.slot_bounds(x, y, layout::POE2_CURRENCY_SLOT_SIZE, w, h) else { continue };
        let raw = crop_imm(&canvas, x0, y0, x1 - x0, y1 - y0).to_image();
        if !layout::is_currency_slot_occupied(&raw) {
            continue;
        }
        // The grid can sit a few pixels too far right and clip the count, so an unclear one
        // is read again from further left. Never from further right: that could cut off a digit.
        let step = ((x1 - x0) as f32 * 3.0 / SLOT as f32).round().max(1.0) as u32;
        let mut first: Option<RawSlot> = None;
        for shift in 0..3 {
            let left = x0.saturating_sub(shift * step);
            let view = crop_imm(&canvas, left, y0, x1 - x0, y1 - y0).to_image();
            let patch = resize(&view, SLOT as u32, SLOT as u32, FilterType::Triangle);
            let (qty, qty_sure, count_end) = read_count(&patch);
            let slot = RawSlot { name, qty, qty_sure, patch, count_end };
            if qty_sure {
                first = Some(slot);
                break;
            }
            first.get_or_insert(slot);
        }
        out.extend(first);
    }
    Ok(out)
}

/// Art of one item that could be in a free slot.
pub struct Art {
    pub name: String,
    image: RgbaImage,
    /// A slot picture the player named before, rather than plain art.
    learned: bool,
}

impl Art {
    pub fn decode(name: &str, bytes: &[u8], learned: bool) -> Option<Art> {
        let image = image::load_from_memory(bytes).ok()?.into_rgba8();
        Some(Art { name: name.to_string(), image, learned })
    }
}

/// `art` drawn on an empty slot of n x n pixels, filling `fill` of it.
fn on_slot(art: &Art, n: u32, fill: f32) -> RgbaImage {
    if art.learned {
        return resize(&art.image, n, n, FilterType::Triangle);
    }
    let mut bg = RgbaImage::from_pixel(n, n, image::Rgba([8, 8, 40, 255]));
    let (w, h) = (art.image.width().max(1) as f32, art.image.height().max(1) as f32);
    let s = n as f32 * fill / w.max(h);
    let (w, h) = (((w * s) as u32).max(1), ((h * s) as u32).max(1));
    let small = resize(&art.image, w, h, FilterType::Triangle);
    image::imageops::overlay(&mut bg, &small, (n as i64 - w as i64) / 2, (n as i64 - h as i64) / 2);
    bg
}

/// Best colour correlation over one-pixel shifts, leaving out the count's corner.
fn art_score(slot: &RgbaImage, art: &RgbaImage, skip_x: u32, skip_y: u32) -> f32 {
    let n = slot.width() as i32;
    let mut best = -1.0f32;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (mut a, mut b, mut aa, mut bb, mut ab, mut c) = (0f32, 0f32, 0f32, 0f32, 0f32, 0f32);
            for y in 1..n - 1 {
                for x in 1..n - 1 {
                    if (x as u32) < skip_x && (y as u32) < skip_y {
                        continue;
                    }
                    let p = slot.get_pixel(x as u32, y as u32).0;
                    let q = art.get_pixel((x + dx) as u32, (y + dy) as u32).0;
                    for k in 0..3 {
                        let (p, q) = (p[k] as f32, q[k] as f32);
                        a += p;
                        b += q;
                        aa += p * p;
                        bb += q * q;
                        ab += p * q;
                        c += 1.0;
                    }
                }
            }
            let v = (aa - a * a / c) * (bb - b * b / c);
            if v > 0.0 {
                best = best.max((ab - a * b / c) / v.sqrt());
            }
        }
    }
    best
}

/// Small and full-size versions of each piece of art, ready to compare.
pub struct ArtBank(Vec<(String, bool, Vec<RgbaImage>, Vec<RgbaImage>)>);

const FILLS: [f32; 3] = [0.84, 0.92, 1.0];
const COARSE: u32 = 18;
const FINE: u32 = 48;

impl ArtBank {
    pub fn new(arts: &[Art]) -> ArtBank {
        let sizes = |a: &Art, n: u32| -> Vec<RgbaImage> {
            let fills = if a.learned { &FILLS[..1] } else { &FILLS[..] };
            fills.iter().map(|f| on_slot(a, n, *f)).collect()
        };
        ArtBank(arts.iter().map(|a| (a.name.clone(), a.learned, sizes(a, COARSE), sizes(a, FINE))).collect())
    }

    /// Name of the item in a slot, and whether the match is clear.
    pub fn identify(&self, slot: &RawSlot) -> Option<(String, bool)> {
        let score = |n: u32, small: &RgbaImage, learned: bool, arts: &[RgbaImage]| {
            // Learned pictures have a count of their own, of any width.
            let cols = if learned { SLOT / 2 } else { slot.count_end + 1 };
            let to = |px: usize| (px * n as usize).div_ceil(SLOT) as u32;
            arts.iter().map(|a| art_score(small, a, to(cols), to(27))).fold(-1.0, f32::max)
        };
        let small = resize(&slot.patch, COARSE, COARSE, FilterType::Triangle);
        let mut rank: Vec<(f32, usize)> =
            self.0.iter().enumerate().map(|(i, a)| (score(COARSE, &small, a.1, &a.2), i)).collect();
        rank.sort_by(|a, b| b.0.total_cmp(&a.0));
        let full = resize(&slot.patch, FINE, FINE, FilterType::Triangle);
        let mut best: BTreeMap<&str, f32> = BTreeMap::new();
        for &(_, i) in rank.iter().take(12) {
            let a = &self.0[i];
            let s = score(FINE, &full, a.1, &a.3);
            let e = best.entry(&a.0).or_insert(-1.0);
            *e = e.max(s);
        }
        let mut best: Vec<(&str, f32)> = best.into_iter().collect();
        best.sort_by(|a, b| b.1.total_cmp(&a.1));
        let &(name, top) = best.first()?;
        let second = best.get(1).map_or(-1.0, |b| b.1);
        (top >= ART_MIN).then(|| (name.to_string(), top >= ART_SURE && top - second >= ART_LEAD))
    }
}

fn learned_dir(paths: &Paths) -> PathBuf {
    paths.wealth_dir().join("learned")
}

/// Remember what the item in a free slot is called, from the player's correction.
pub fn learn(paths: &Paths, name: &str, slot_png: &[u8]) -> Result<()> {
    if name.is_empty() || name.len() > 80 || slot_png.len() > 256 * 1024 || Art::decode(name, slot_png, true).is_none() {
        bail!("not a usable slot picture");
    }
    let dir = learned_dir(paths);
    std::fs::create_dir_all(&dir)?;
    crate::config::write_atomic(&dir.join(format!("{}.png", hex::encode(name))), slot_png)
}

fn learned(paths: &Paths) -> Vec<Art> {
    let Ok(rd) = std::fs::read_dir(learned_dir(paths)) else { return Vec::new() };
    rd.flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = String::from_utf8(hex::decode(p.file_stem()?.to_str()?).ok()?).ok()?;
            Art::decode(&name, &std::fs::read(&p).ok()?, true)
        })
        .collect()
}

/// Art of everything poe.ninja prices that stacks, from the cache or downloaded.
/// Also returns how many pictures couldn't be loaded.
async fn load_art(paths: &Paths, snap: &PriceSnapshot) -> Result<(Vec<Art>, usize)> {
    let mut want: Vec<(String, String)> = snap
        .prices
        .iter()
        .filter(|(_, p)| p.category != "LineageSupportGems")
        .filter_map(|(n, p)| Some((n.clone(), p.icon.clone()?)))
        .collect();
    want.sort();
    let client = ninja::client()?;
    let dir = paths.art_dir();
    let (mut arts, mut failed) = (Vec::new(), 0);
    // A few at a time, to go easy on the image host.
    for batch in want.chunks(6) {
        let mut set = tokio::task::JoinSet::new();
        for (name, url) in batch.iter().cloned() {
            let (client, dir) = (client.clone(), dir.clone());
            set.spawn(async move { (name, art::get(&client, &dir, &url).await) });
        }
        while let Some(r) = set.join_next().await {
            match r {
                Ok((name, Ok((bytes, _)))) => match Art::decode(&name, &bytes, false) {
                    Some(a) => arts.push(a),
                    None => failed += 1,
                },
                _ => failed += 1,
            }
        }
    }
    arts.sort_by(|a, b| a.name.cmp(&b.name));
    Ok((arts, failed))
}

fn png(img: &RgbaImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    match img.write_to(&mut out, image::ImageFormat::Png) {
        Ok(()) => out.into_inner(),
        Err(_) => Vec::new(),
    }
}

/// Read a screenshot and price it with the latest synced prices.
pub async fn read(paths: &Paths, image: Vec<u8>) -> Result<StashRead> {
    let snap = ninja::load_latest_snapshot(&paths.snapshots_dir()).context("no prices yet: run a sync first")?;
    let slots = tokio::task::spawn_blocking(move || read_slots(&image)).await??;
    let mut warnings = Vec::new();
    let missing = snap.missing_types(&crate::config::Categories::load(paths)?.ninja_types);
    if !missing.is_empty() {
        warnings.push(format!(
            "The last sync has no {} prices yet, so some items can't be recognised. Press \"Refresh now\", then paste the screenshot again.",
            missing.join(" or ")
        ));
    }
    let mut bank = ArtBank(Vec::new());
    if slots.iter().any(|s| s.name.is_none()) {
        let (mut arts, failed) = load_art(paths, &snap).await?;
        if failed > 0 {
            warnings.push(format!("{failed} item pictures couldn't be loaded, so check the names of the bottom slots"));
        }
        arts.extend(learned(paths));
        bank = ArtBank::new(&arts);
    }
    let named: Vec<(RawSlot, Option<(String, bool)>)> = tokio::task::spawn_blocking(move || {
        slots
            .into_iter()
            .map(|s| {
                let n = match s.name {
                    Some(n) => Some((n.to_string(), true)),
                    None => bank.identify(&s),
                };
                (s, n)
            })
            .collect()
    })
    .await?;
    let items = named
        .into_iter()
        .map(|(s, n)| SlotItem {
            div: n.as_ref().and_then(|(n, _)| snap.prices.get(n)).map(|p| p.div),
            name_sure: n.as_ref().is_some_and(|(_, sure)| *sure),
            name: n.map(|(n, _)| n),
            qty: s.qty,
            qty_sure: s.qty_sure,
            thumb: png(&s.patch),
        })
        .collect();
    Ok(StashRead { items, league: snap.league.clone(), prices_at: snap.fetched_at, rates: snap.rates(), warnings })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A slot with `text` drawn from the digit shapes, on a busy background.
    fn slot(text: &str) -> RgbaImage {
        let mut img = RgbaImage::from_fn(72, 72, |x, y| {
            if x > 40 { image::Rgba([(x * 3) as u8, (y * 3) as u8, 90, 255]) } else { image::Rgba([8, 8, 40, 255]) }
        });
        let mut x0 = 8;
        for c in text.chars() {
            let d = DIGITS.iter().find(|d| d.value == c.to_digit(10).unwrap()).unwrap();
            for (i, v) in d.px.iter().enumerate() {
                let v = if *v == 0 { 0 } else { v + 70 };
                img.put_pixel((x0 + i as i32 % d.w) as u32, (d.y + i as i32 / d.w) as u32, image::Rgba([v, v, v, 255]));
            }
            x0 += d.w;
        }
        img
    }

    #[test]
    fn counts_are_read() {
        for n in ["1", "7", "10", "11", "16", "18", "48", "62", "110", "111", "239", "705", "1846"] {
            let (v, sure, _) = read_count(&slot(n));
            assert_eq!((v.to_string().as_str(), sure), (n, true));
        }
    }

    #[test]
    fn an_unreadable_count_is_not_trusted() {
        assert!(!read_count(&slot("")).1);
        assert!(!read_count(&slot("05")).1);
    }

    #[test]
    fn a_picture_without_the_tab_is_refused() {
        let img = RgbaImage::from_fn(800, 900, |x, y| image::Rgba([(x % 251) as u8, (y % 241) as u8, 120, 255]));
        assert!(read_slots(&png(&img)).is_err());
        assert!(read_slots(b"not an image").is_err());
    }

    #[test]
    fn learned_names_round_trip() {
        let dir = std::env::temp_dir().join(format!("pfs-learn-{}", std::process::id()));
        let paths = Paths::at(&dir);
        learn(&paths, "Mark of Silas", &png(&slot("3"))).unwrap();
        assert!(learn(&paths, "Mark of Silas", b"junk").is_err());
        let got = learned(&paths);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].name, "Mark of Silas");
        let raw = RawSlot { name: None, qty: 12, qty_sure: true, patch: slot("12"), count_end: 28 };
        assert_eq!(ArtBank::new(&got).identify(&raw).unwrap().0, "Mark of Silas");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
