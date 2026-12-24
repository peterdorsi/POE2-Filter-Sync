//! Finds the Currency stash tab and its slots in a screenshot.
//!
//! Adapted from PoE Wealth (https://github.com/dwea0935/PoE-Wealth, commit f06d4f6),
//! `crates/poe-backend/src/poe2_screenshot/slots.rs`, trimmed to the Currency tab.
//!
//! MIT License
//!
//! Copyright (c) 2026 Dwea (dwea0935)
//!
//! Permission is hereby granted, free of charge, to any person obtaining a copy
//! of this software and associated documentation files (the "Software"), to deal
//! in the Software without restriction, including without limitation the rights
//! to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
//! copies of the Software, and to permit persons to whom the Software is
//! furnished to do so, subject to the following conditions:
//!
//! The above copyright notice and this permission notice shall be included in all
//! copies or substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
//! IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
//! FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
//! AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
//! LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
//! OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
//! SOFTWARE.

use image::RgbaImage;

/// Computes the inner stash crop box `(x0, y0, side, side)` when the image needs cropping,
/// returning `None` when the image is already a tight square stash canvas.
fn detect_poe2_stash_crop_rect(img: &RgbaImage) -> Option<(u32, u32, u32, u32)> {
    let w = img.width();
    let h = img.height();
    if w == 0 || h == 0 {
        return None;
    }
    let aspect = w as f32 / h as f32;
    if aspect >= 1.35 {
        // Verified across 16:9, 16:10, and 21:9 PoE 2 viewports: the stash canvas is a
        // 1:1 square anchored at left = 0.014*H, top = 0.114*H, side = 0.5865*H.
        let x0 = ((0.014 * h as f32).round() as u32).min(w.saturating_sub(1));
        let y0 = ((0.114 * h as f32).round() as u32).min(h.saturating_sub(1));
        let side = ((0.5865 * h as f32).round() as u32)
            .min(w.saturating_sub(x0))
            .min(h.saturating_sub(y0))
            .max(1);
        return Some((x0, y0, side, side));
    }

    // Detect crisp outer stash frame borders inside Stash-window cutouts:
    // - Snips that include the top tab strip (`Currency | Fragments | Maps`, aspect ~0.86..0.97),
    //   the full "STASH" header bar (aspect < 0.93), or the right-hand tab list sidebar
    //   (which can even land near 1:1 aspect, e.g. 1024x981 = 1.044, when both top header and
    //   right sidebar are included).
    // - Tight inner stash cutouts (`0.975 <= aspect <= 1.06`) must NOT be sub-cropped on ornate
    //   inner borders or Normal 12x12 internal grid lines, so inside that near-square band we only
    //   accept a crop when all 4 borders are ultra-crisp AND a clear header + right sidebar exist.
    let near_square_guard = (0.975..=1.06).contains(&aspect);
    if w >= 240 && h >= 240 {
        let wu = w as usize;
        let hu = h as usize;
        let raw = img.as_raw();
        let mut lum = Vec::with_capacity(wu * hu);
        for px in raw.as_chunks::<4>().0 {
            lum.push(0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32);
        }

        let ya = ((hu as f32 * 0.22).round() as usize).min(hu.saturating_sub(2));
        let yb = ((hu as f32 * 0.96).round() as usize).clamp(ya + 1, hu);
        let y_span = (yb - ya) as f32;

        // Row-major vertical edge accumulation (cache-friendly across wide cutouts)
        let mut v_hits = vec![0u32; wu];
        let x_end = wu.saturating_sub(2);
        for y in ya..yb {
            let row = &lum[y * wu..(y + 1) * wu];
            for x in 2..x_end {
                let adj_min = row[x - 2].min(row[x + 2]);
                if adj_min < 42.0 && (row[x] - adj_min) > 22.0 {
                    v_hits[x] += 1;
                }
            }
        }
        let inv_y_span = 1.0 / y_span;
        let v_scores: Vec<f32> = v_hits.iter().map(|&c| c as f32 * inv_y_span).collect();

        let lx_hi = ((wu as f32 * 0.15).round() as usize).clamp(4, wu.saturating_sub(2));
        let (mut left_x, mut left_s) = (2usize, -1.0_f32);
        for (x, &sc) in v_scores.iter().enumerate().take(lx_hi).skip(2) {
            if sc > left_s {
                left_s = sc;
                left_x = x;
            }
        }

        let rx_lo = ((wu as f32 * 0.55).round() as usize).clamp(lx_hi, wu.saturating_sub(2));
        let min_side = (wu.min(hu) as f32 * 0.55).round() as usize;

        // Collect up to 8 separated right-border peaks so right-hand tab-list scrollbars
        // (e.g. x=1013 on a 1024x981 STASH+sidebar snip) do not shadow the true inner right
        // stash border (e.g. x=786).
        let mut right_cands: Vec<(usize, f32)> = v_scores
            .iter()
            .enumerate()
            .take(wu - 2)
            .skip(rx_lo)
            .filter_map(|(x, &sc)| {
                let side = x.saturating_sub(left_x);
                (sc >= 0.45 && side >= min_side && side <= hu && x > left_x + 24)
                    .then_some((x, sc))
            })
            .collect();
        right_cands.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut right_peaks: Vec<(usize, f32)> = Vec::new();
        for (rx, sc) in right_cands {
            if !right_peaks
                .iter()
                .any(|&(px, _)| (px as isize - rx as isize).abs() < 12)
            {
                right_peaks.push((rx, sc));
                if right_peaks.len() >= 8 {
                    break;
                }
            }
        }

        if left_s >= 0.45 && !right_peaks.is_empty() {
            let mut best_choice: Option<(usize, usize, usize, f32, f32, f32, f32)> = None;

            for &(right_x, right_s) in &right_peaks {
                let side = right_x.saturating_sub(left_x);
                let est_y0 = hu.saturating_sub(side);
                let y_lo = 2usize;
                let y_hi = (est_y0 + (hu as f32 * 0.04).round() as usize).min(hu.saturating_sub(3));
                let xa = left_x + 10;
                let xb = right_x - 10;
                if xb <= xa + 12 {
                    continue;
                }
                let x_span = (xb - xa) as f32;

                let horiz_edge = |y: usize| -> (f32, f32) {
                    let row_m2 = &lum[(y - 2) * wu..(y - 1) * wu];
                    let row_0 = &lum[y * wu..(y + 1) * wu];
                    let row_p2 = &lum[(y + 2) * wu..(y + 3) * wu];
                    let mut hits = 0u32;
                    let mut bright = 0u32;
                    for x in xa..xb {
                        let adj_min = row_m2[x].min(row_p2[x]);
                        if (row_0[x] - adj_min) > 22.0 {
                            hits += 1;
                        }
                        if row_0[x] >= 90.0 {
                            bright += 1;
                        }
                    }
                    (hits as f32 / x_span, bright as f32 / x_span)
                };

                let (mut best_y, mut best_rank, mut best_top_sc, mut best_bot_sc) =
                    (est_y0, -1.0_f32, -1.0_f32, 0.0_f32);
                for y in y_lo..=y_hi {
                    let (top_sc, top_br) = horiz_edge(y);
                    if top_sc < 0.45 {
                        continue;
                    }
                    let bot_y = y + side;
                    let (bot_sc, bot_bonus) = if bot_y >= 2 && bot_y + 2 < hu {
                        let by_lo = bot_y.saturating_sub(2).max(2);
                        let by_hi = (bot_y + 2).min(hu - 3);
                        let mut bs = 0.0_f32;
                        for by in by_lo..=by_hi {
                            bs = bs.max(horiz_edge(by).0);
                        }
                        (bs, bs * 0.65)
                    } else if bot_y + 2 >= hu && bot_y <= hu + (hu as f32 * 0.02).round() as usize {
                        // Bottom border sits flush with the bottom edge of the snip
                        (0.75, 0.35)
                    } else {
                        (0.0, 0.0)
                    };
                    let rank = right_s * 0.40 + top_sc + bot_bonus + top_br * 0.15;
                    if rank > best_rank {
                        best_rank = rank;
                        best_y = y;
                        best_top_sc = top_sc;
                        best_bot_sc = bot_sc;
                    }
                }

                if best_top_sc < 0.45 {
                    continue;
                }
                let is_tight_crop = best_y <= (hu as f32 * 0.03).round() as usize
                    && left_x <= (wu as f32 * 0.03).round() as usize
                    && right_x >= (wu as f32 * 0.97).round() as usize
                    && (best_y + side) >= (hu as f32 * 0.96).round() as usize;
                if is_tight_crop {
                    continue;
                }
                if near_square_guard {
                    // Inside near-square aspect ratios, only crop genuine "STASH header + right
                    // tab-list sidebar" captures where the stash square sits below the header,
                    // fills most of the height down toward the bottom edge, and all 4 frame borders
                    // are unmistakably crisp (never sub-crop tight Normal 12x12 / Quad 24x24 grids).
                    let has_header_and_sidebar = best_y >= (hu as f32 * 0.10).round() as usize
                        && right_x <= (wu as f32 * 0.88).round() as usize
                        && side >= (hu as f32 * 0.65).round() as usize
                        && (best_y + side) >= (hu as f32 * 0.82).round() as usize;
                    let ultra_crisp = (left_s >= 0.70
                        && right_s >= 0.70
                        && best_top_sc >= 0.75
                        && best_bot_sc >= 0.75)
                        || (left_s >= 0.85
                            && right_s >= 0.85
                            && best_top_sc >= 0.85
                            && best_bot_sc >= 0.45);
                    if !(has_header_and_sidebar && ultra_crisp) {
                        continue;
                    }
                }
                if best_choice.is_none_or(|(_, _, _, _, _, _, r)| best_rank > r) {
                    best_choice = Some((
                        right_x,
                        best_y,
                        side,
                        right_s,
                        best_top_sc,
                        best_bot_sc,
                        best_rank,
                    ));
                }
            }

            if let Some((_, best_y, side, _, _, _, _)) = best_choice {
                let side_u32 = (side as u32)
                    .min(w.saturating_sub(left_x as u32))
                    .min(h.saturating_sub(best_y as u32))
                    .max(1);
                return Some((left_x as u32, best_y as u32, side_u32, side_u32));
            }
        }
    }

    None
}

/// Height of the Stash window on a 1440p screen. The border search compares pixels a fixed
/// distance apart, so it only works at about this size.
const WINDOW_HEIGHT: u32 = 1040;

/// The stash square in full-size pixels. Bigger cutouts are searched at 1440p size: at their
/// own size a border is too wide for the search, which then settles on another line.
fn find_canvas(img: &RgbaImage) -> Option<(u32, u32, u32, u32)> {
    let (w, h) = (img.width(), img.height());
    let full_screen = w as f32 / h.max(1) as f32 >= 1.35;
    if full_screen || h <= WINDOW_HEIGHT * 11 / 10 {
        return detect_poe2_stash_crop_rect(img);
    }
    let k = h as f32 / WINDOW_HEIGHT as f32;
    let small_w = ((w as f32 / k).round() as u32).max(1);
    let small = image::imageops::resize(img, small_w, WINDOW_HEIGHT, image::imageops::FilterType::Triangle);
    let (x, y, side, _) = detect_poe2_stash_crop_rect(&small)?;
    let up = |v: u32| (v as f32 * k).round() as u32;
    let (x, y) = (up(x).min(w - 1), up(y).min(h - 1));
    let side = up(side).min(w - x).min(h - y).max(1);
    Some((x, y, side, side))
}

/// The square stash canvas of a full-screen capture or a cutout of the Stash window.
pub(super) fn crop_canvas(img: RgbaImage) -> RgbaImage {
    match find_canvas(&img) {
        Some((x, y, w, h)) => image::imageops::crop_imm(&img, x, y, w, h).to_image(),
        None => img,
    }
}

/// 2D summed-area table for O(1) rectangle sums with clamped bounds.
struct IntegralImage {
    w: usize,
    h: usize,
    stride: usize,
    data: Vec<f32>,
}

impl IntegralImage {
    fn from_rgba(img: &RgbaImage, mut pixel_val: impl FnMut([u8; 4]) -> f32) -> Self {
        let w = img.width() as usize;
        let h = img.height() as usize;
        let stride = w + 1;
        let mut data = vec![0.0_f32; (h + 1) * stride];
        let raw = img.as_raw();
        for y in 0..h {
            let mut row_acc = 0.0_f32;
            let prev = y * stride;
            let cur = (y + 1) * stride;
            let px_row = &raw[y * w * 4..(y + 1) * w * 4];
            for (x, &p) in px_row.as_chunks::<4>().0.iter().enumerate() {
                row_acc += pixel_val(p);
                data[cur + x + 1] = data[prev + x + 1] + row_acc;
            }
        }
        Self { w, h, stride, data }
    }

    #[inline]
    fn rect_sum_signed(&self, x0: isize, y0: isize, x1: isize, y1: isize) -> f32 {
        let xa = x0.clamp(0, self.w as isize) as usize;
        let xb = x1.clamp(0, self.w as isize) as usize;
        let ya = y0.clamp(0, self.h as isize) as usize;
        let yb = y1.clamp(0, self.h as isize) as usize;
        if xb <= xa || yb <= ya {
            return 0.0;
        }
        self.data[yb * self.stride + xb]
            - self.data[ya * self.stride + xb]
            - self.data[yb * self.stride + xa]
            + self.data[ya * self.stride + xa]
    }
}

pub(super) const POE2_CURRENCY_SLOT_SIZE: f32 = 0.0855;

/// Exact normalized `(x0, y0)` coordinates for all 37 dedicated slots on the PoE 2 Currency Tab,
/// cleanly separating Normal / Greater (`II`) / Perfect (`III`) orb tiers and low-saturation metallic items.
pub(super) const POE2_CURRENCY_DEDICATED_SLOTS: &[(&str, f32, f32)] = &[
    ("Orb of Transmutation", 0.029, 0.049),
    ("Greater Orb of Transmutation", 0.127, 0.049),
    ("Perfect Orb of Transmutation", 0.225, 0.049),
    ("Orb of Augmentation", 0.029, 0.156),
    ("Greater Orb of Augmentation", 0.127, 0.156),
    ("Perfect Orb of Augmentation", 0.225, 0.156),
    ("Regal Orb", 0.029, 0.263),
    ("Greater Regal Orb", 0.127, 0.263),
    ("Perfect Regal Orb", 0.225, 0.263),
    ("Exalted Orb", 0.029, 0.370),
    ("Greater Exalted Orb", 0.127, 0.370),
    ("Perfect Exalted Orb", 0.225, 0.370),
    ("Chaos Orb", 0.029, 0.477),
    ("Greater Chaos Orb", 0.127, 0.477),
    ("Perfect Chaos Orb", 0.225, 0.477),
    ("Orb of Alchemy", 0.353, 0.049),
    ("Vaal Orb", 0.460, 0.049),
    ("Orb of Annulment", 0.568, 0.049),
    ("Orb of Chance", 0.353, 0.156),
    ("Fracturing Orb", 0.460, 0.156),
    ("Divine Orb", 0.568, 0.156),
    ("Mirror of Kalandra", 0.406, 0.263),
    ("Hinekora's Lock", 0.514, 0.263),
    ("Lesser Jeweller's Orb", 0.699, 0.049),
    ("Greater Jeweller's Orb", 0.797, 0.049),
    ("Perfect Jeweller's Orb", 0.894, 0.049),
    ("Artificer's Orb", 0.894, 0.156),
    ("Arcanist's Etcher", 0.677, 0.294),
    ("Armourer's Scrap", 0.785, 0.294),
    ("Blacksmith's Whetstone", 0.894, 0.294),
    ("Glassblower's Bauble", 0.785, 0.402),
    ("Gemcutter's Prism", 0.894, 0.402),
    ("Scroll of Wisdom", 0.894, 0.540),
    ("Transmutation Shard", 0.300, 0.679),
    ("Regal Shard", 0.408, 0.679),
    ("Chance Shard", 0.515, 0.679),
    ("Artificer's Shard", 0.623, 0.679),
];

/// Exact normalized `(x0, y0)` coordinates for the 14 bottom 2x7 generic free-form Currency Tab slots.
pub(super) const POE2_CURRENCY_GENERIC_SLOTS: &[(f32, f32)] = &[
    (0.169, 0.796),
    (0.266, 0.796),
    (0.363, 0.796),
    (0.460, 0.796),
    (0.557, 0.796),
    (0.654, 0.796),
    (0.751, 0.796),
    (0.169, 0.893),
    (0.266, 0.893),
    (0.363, 0.893),
    (0.460, 0.893),
    (0.557, 0.893),
    (0.654, 0.893),
    (0.751, 0.893),
];

/// Sub-pixel alignment offset, 2D scale, and structural fit metrics for fixed specialty grids
/// (51-slot Currency Tab, 86-slot Essence Tab, and 21-slot Abyss Tab).
#[derive(Debug, Clone, Copy)]
pub(super) struct FixedGridAlignment {
    pub dx: f32,
    pub dy: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    /// Fraction (`0.0..=1.0`) of fixed slots whose interior is darker/navier than its border ring.
    pub fit_fraction: f32,
    /// Mean `(inner_mean - ring_mean)` across all fixed slots.
    pub mean_contrast: f32,
}

impl FixedGridAlignment {
    #[inline]
    pub(super) fn slot_bounds(
        &self,
        sx: f32,
        sy: f32,
        slot_size: f32,
        cw: u32,
        ch: u32,
    ) -> Option<(u32, u32, u32, u32)> {
        let x0 = ((sx * self.scale_x + self.dx) * cw as f32).round().max(0.0) as u32;
        let y0 = ((sy * self.scale_y + self.dy) * ch as f32).round().max(0.0) as u32;
        let x1 = (((sx + slot_size) * self.scale_x + self.dx) * cw as f32)
            .round()
            .min(cw as f32) as u32;
        let y1 = (((sy + slot_size) * self.scale_y + self.dy) * ch as f32)
            .round()
            .min(ch as f32) as u32;
        (x1 > x0 + 6 && y1 > y0 + 6).then_some((x0, y0, x1, y1))
    }
}

fn align_fixed_slot_grid(
    canvas: &RgbaImage,
    dedicated: &[(&str, f32, f32)],
    generic: &[(f32, f32)],
    slot_size: f32,
    ring_pad_frac: f32,
    search_scale: bool,
) -> FixedGridAlignment {
    let w = canvas.width() as usize;
    let h = canvas.height() as usize;
    if w < 64 || h < 64 {
        return FixedGridAlignment {
            dx: 0.0,
            dy: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            fit_fraction: 0.0,
            mean_contrast: 0.0,
        };
    }

    let ii = IntegralImage::from_rgba(canvas, |p| {
        let lum = 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
        let dark = if lum < 32.0 { 1.0_f32 } else { 0.0_f32 };
        let navy = if p[0] < 50 && p[1] < 60 && p[2] < 105 && p[2] as i32 - p[0] as i32 >= 6 {
            2.0_f32
        } else {
            0.0_f32
        };
        dark + navy
    });

    let pad = ((ring_pad_frac * w as f32).round() as isize).max(2);
    let score_offset = |dx: f32, dy: f32, scale_x: f32, scale_y: f32| -> f32 {
        let eval_one = |sx: f32, sy: f32| -> f32 {
            let x0 = ((sx * scale_x + dx) * w as f32).round() as isize;
            let y0 = ((sy * scale_y + dy) * h as f32).round() as isize;
            let x1 = (((sx + slot_size) * scale_x + dx) * w as f32).round() as isize;
            let y1 = (((sy + slot_size) * scale_y + dy) * h as f32).round() as isize;
            let inner = ii.rect_sum_signed(x0 + pad, y0 + pad, x1 - pad, y1 - pad);
            let outer = ii.rect_sum_signed(x0 - pad, y0 - pad, x1 + pad, y1 + pad);
            let full = ii.rect_sum_signed(x0, y0, x1, y1);
            inner - 1.4 * (outer - full)
        };
        let mut sc = 0.0_f32;
        for &(_, sx, sy) in dedicated {
            sc += eval_one(sx, sy);
        }
        for &(sx, sy) in generic {
            sc += eval_one(sx, sy);
        }
        sc
    };

    let search = |cx: f32, cy: f32, half: i32, step: f32, scale_x: f32, scale_y: f32| -> (f32, f32, f32) {
        let mut best_sc = f32::NEG_INFINITY;
        let mut best = (cx, cy);
        for dy_i in -half..=half {
            let dy = cy + dy_i as f32 * step;
            for dx_i in -half..=half {
                let dx = cx + dx_i as f32 * step;
                let sc = score_offset(dx, dy, scale_x, scale_y);
                if sc > best_sc {
                    best_sc = sc;
                    best = (dx, dy);
                }
            }
        }
        (best.0, best.1, best_sc)
    };

    let (cdx, cdy, _) = search(0.0, 0.0, 10, 0.003, 1.0, 1.0);
    let mut best_scale_x = 1.0_f32;
    let mut best_scale_y = 1.0_f32;
    let (mut dx, mut dy, mut best_sc) = search(cdx, cdy, 4, 0.0008, 1.0, 1.0);
    if search_scale {
        // Pass 1: isotropic scale sweep (handles outer-frame padding vs tight inner cutouts cleanly)
        for &cand_s in &[
            0.935_f32, 0.945, 0.955, 0.965, 0.975, 0.985, 0.992, 1.008, 1.016, 1.024,
        ] {
            let init_dx = dx + 0.5 * (best_scale_x - cand_s);
            let init_dy = dy + 0.5 * (best_scale_y - cand_s);
            let (tx, ty, sc) = search(init_dx, init_dy, 4, 0.0014, cand_s, cand_s);
            if sc > best_sc {
                best_sc = sc;
                dx = tx;
                dy = ty;
                best_scale_x = cand_s;
                best_scale_y = cand_s;
            }
        }
        // Pass 2: fine decoupled X and Y scale refinement for slightly non-square cutouts
        let base_sx = best_scale_x;
        for &delta in &[-0.016_f32, -0.008, -0.004, 0.004, 0.008, 0.016] {
            let cand_sx = (base_sx + delta).clamp(0.925, 1.035);
            let init_dx = dx + 0.5 * (best_scale_x - cand_sx);
            let (tx, ty, sc) = search(init_dx, dy, 3, 0.0010, cand_sx, best_scale_y);
            if sc > best_sc {
                best_sc = sc;
                dx = tx;
                dy = ty;
                best_scale_x = cand_sx;
            }
        }
        let base_sy = best_scale_y;
        for &delta in &[-0.016_f32, -0.008, -0.004, 0.004, 0.008, 0.016] {
            let cand_sy = (base_sy + delta).clamp(0.925, 1.035);
            let init_dy = dy + 0.5 * (best_scale_y - cand_sy);
            let (tx, ty, sc) = search(dx, init_dy, 3, 0.0010, best_scale_x, cand_sy);
            if sc > best_sc {
                best_sc = sc;
                dx = tx;
                dy = ty;
                best_scale_y = cand_sy;
            }
        }
        let (rx, ry, _) = search(dx, dy, 3, 0.0006, best_scale_x, best_scale_y);
        dx = rx;
        dy = ry;
    }

    // Measure area-normalized interior-vs-ring fit across all fixed slots
    let mut fitting = 0usize;
    let mut total_slots = 0usize;
    let mut contrast_sum = 0.0_f32;
    let mut eval_fit = |sx: f32, sy: f32| {
        let x0 = ((sx * best_scale_x + dx) * w as f32).round() as isize;
        let y0 = ((sy * best_scale_y + dy) * h as f32).round() as isize;
        let x1 = (((sx + slot_size) * best_scale_x + dx) * w as f32).round() as isize;
        let y1 = (((sy + slot_size) * best_scale_y + dy) * h as f32).round() as isize;
        let in_w = ((x1 - pad) - (x0 + pad)).max(0);
        let in_h = ((y1 - pad) - (y0 + pad)).max(0);
        let full_w = (x1 - x0).max(0);
        let full_h = (y1 - y0).max(0);
        let out_w = ((x1 + pad) - (x0 - pad)).max(0);
        let out_h = ((y1 + pad) - (y0 - pad)).max(0);
        let in_area = (in_w * in_h) as f32;
        let ring_area = (out_w * out_h - full_w * full_h).max(1) as f32;
        if in_area <= 4.0 {
            return;
        }
        let inner_mean = ii.rect_sum_signed(x0 + pad, y0 + pad, x1 - pad, y1 - pad) / in_area;
        let outer = ii.rect_sum_signed(x0 - pad, y0 - pad, x1 + pad, y1 + pad);
        let full = ii.rect_sum_signed(x0, y0, x1, y1);
        let ring_mean = (outer - full) / ring_area;
        let contrast = inner_mean - ring_mean;
        total_slots += 1;
        contrast_sum += contrast;
        if inner_mean >= 0.35 && contrast >= 0.16 {
            fitting += 1;
        }
    };
    for &(_, sx, sy) in dedicated {
        eval_fit(sx, sy);
    }
    for &(sx, sy) in generic {
        eval_fit(sx, sy);
    }

    let denom = total_slots.max(1) as f32;
    FixedGridAlignment {
        dx,
        dy,
        scale_x: best_scale_x,
        scale_y: best_scale_y,
        fit_fraction: fitting as f32 / denom,
        mean_contrast: contrast_sum / denom,
    }
}

/// Snaps the 51-slot PoE 2 Currency Tab grid to sub-pixel alignment across full-screen and
/// region-snipped captures using a 2D integral image over dark/navy slot interiors.
pub(super) fn align_poe2_currency_grid(canvas: &RgbaImage) -> FixedGridAlignment {
    align_fixed_slot_grid(
        canvas,
        POE2_CURRENCY_DEDICATED_SLOTS,
        POE2_CURRENCY_GENERIC_SLOTS,
        POE2_CURRENCY_SLOT_SIZE,
        0.007,
        true,
    )
}

/// Classifies whether a cropped PoE 2 dedicated tab slot (Currency / Essence) is occupied vs
/// showing an empty ghost silhouette or a hover tooltip overlay (`ALT INSPECT / USE / CTRL`).
pub(super) fn is_currency_slot_occupied(patch: &RgbaImage) -> bool {
    let pw = patch.width() as usize;
    let ph = patch.height() as usize;
    let total = pw * ph;
    if total == 0 {
        return false;
    }

    let mut navy_cnt = 0usize;
    let mut hover_green_cnt = 0usize;
    let mut bright_cnt = 0usize;
    let mut tl_white = 0usize;
    let tl_w = ((pw as f32 * 0.75).round() as usize).max(4).min(pw);
    let tl_h = ((ph as f32 * 0.40).round() as usize).max(4).min(ph);

    let raw = patch.as_raw();
    for (idx, p) in raw.as_chunks::<4>().0.iter().take(total).enumerate() {
        let vmax = p[0].max(p[1]).max(p[2]);
        let vmin = p[0].min(p[1]).min(p[2]);
        if p[0] < 48 && p[1] < 58 && p[2] > 20 && (p[2] as i32 - p[0] as i32) >= 7 {
            navy_cnt += 1;
        }
        // Cursor-hovered occupied slot uses a dark forest-green highlight interior
        if p[0] < 44 && (24..=92).contains(&p[1]) && p[2] < 52 && (p[1] as i32 - p[0] as i32) >= 8 {
            hover_green_cnt += 1;
        }
        if vmax > 105 {
            bright_cnt += 1;
        }
        if idx / pw < tl_h
            && idx % pw < tl_w
            && vmax >= 175
            && u32::from(vmax - vmin) * 100 <= u32::from(vmax) * 35
        {
            tl_white += 1;
        }
    }

    let navy_frac = navy_cnt as f32 / total as f32;
    let green_frac = hover_green_cnt as f32 / total as f32;
    let bright_frac = bright_cnt as f32 / total as f32;
    (navy_frac >= 0.06 || green_frac >= 0.06) && (bright_frac >= 0.035 || tl_white >= 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dark window whose stash square (20, 167, 846) has a soft border, drawn `k` times as big.
    /// The border is about 7 pixels wide, so the search may settle anywhere on it.
    fn window(k: f32) -> RgbaImage {
        RgbaImage::from_fn((879.0 * k) as u32, (1042.0 * k) as u32, |x, y| {
            let (x, y) = (x as f32 / k, y as f32 / k);
            let (dx, dy) = ((x - 443.0).abs(), (y - 590.0).abs());
            let v = (60.0 - 12.0 * (dx.max(dy) - 423.0).abs()).max(0.0) as u8;
            image::Rgba([v, v, v, 255])
        })
    }

    #[test]
    fn the_stash_square_is_found_at_any_size() {
        for k in [1.0f32, 1.3, 1.5, 2.0, 3.0] {
            let (x, y, side, _) = find_canvas(&window(k)).unwrap_or_else(|| panic!("nothing found at {k}x"));
            for (got, want) in [(x, 20.0), (y, 167.0), (side, 846.0)] {
                assert!((got as f32 / k - want).abs() <= 5.0, "{got} at {k}x, expected {want}x{k}");
            }
        }
    }

    #[test]
    fn etchers_are_left_of_scraps_and_whetstones_right() {
        let mut row: Vec<_> = POE2_CURRENCY_DEDICATED_SLOTS.iter().filter(|s| s.2 == 0.294).collect();
        row.sort_by(|a, b| a.1.total_cmp(&b.1));
        let names: Vec<_> = row.iter().map(|s| s.0).collect();
        assert_eq!(names, ["Arcanist's Etcher", "Armourer's Scrap", "Blacksmith's Whetstone"]);
    }
}
