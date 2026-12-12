//! Automated and one-click background-remnant cleanup algorithms:
//! - 2-pass Rosenfeld-Pfaltz Connected-Component Labeling (Remove Stray Islands / Keep Main Subject)
//! - Deterministic Oklab k-means exterior Background Swatch Sampler
//! - Edge-band & pocket Background Color Eraser (Color-to-Alpha unmix + Oklab match)

use super::{
    oklab::{oklab_dist, oklab_dist_sq, oklab_to_rgb_u8, rgb_to_hex, rgb_u8_to_oklab, tolerance_to_oklab},
    refine::morph_pass,
};
use rayon::prelude::*;
use serde::Deserialize;
use std::collections::VecDeque;

struct DisjointSet {
    parent: Vec<u32>,
}

impl DisjointSet {
    fn new() -> Self {
        Self { parent: vec![0] } // label 0 = background
    }

    fn make_label(&mut self) -> u32 {
        let id = self.parent.len() as u32;
        self.parent.push(id);
        id
    }

    #[inline]
    fn find(&mut self, mut x: u32) -> u32 {
        while self.parent[x as usize] != x {
            let p = self.parent[x as usize];
            self.parent[x as usize] = self.parent[p as usize];
            x = self.parent[x as usize];
        }
        x
    }

    #[inline]
    fn union(&mut self, a: u32, b: u32) -> u32 {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return ra;
        }
        if ra < rb {
            self.parent[rb as usize] = ra;
            ra
        } else {
            self.parent[ra as usize] = rb;
            rb
        }
    }
}

/// Runs 4-connected Rosenfeld-Pfaltz CCL on pixels with `fg_mask[i] == true`.
/// Returns `(labels, root_areas)` where label 0 is background.
fn label_components(fg_mask: &[bool], w: usize, h: usize) -> (Vec<u32>, Vec<u64>) {
    let n = w * h;
    let mut labels = vec![0u32; n];
    let mut dsu = DisjointSet::new();

    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let idx = row + x;
            if !fg_mask[idx] {
                continue;
            }
            let left = if x > 0 { labels[idx - 1] } else { 0 };
            let up = if y > 0 { labels[idx - w] } else { 0 };
            labels[idx] = match (left, up) {
                (0, 0) => dsu.make_label(),
                (l, 0) => l,
                (0, u) => u,
                (l, u) => dsu.union(l, u),
            };
        }
    }

    let mut areas = vec![0u64; dsu.parent.len()];
    for lbl in &mut labels {
        if *lbl != 0 {
            let r = dsu.find(*lbl);
            *lbl = r;
            areas[r as usize] += 1;
        }
    }
    (labels, areas)
}

/// Removes small disconnected foreground islands whose area is below `min_area_percent`
/// of the total foreground area (always preserving the largest component!).
/// Dilates the kept component mask by `2 px` before multiplying `alpha` so anti-aliased
/// hair edges around kept subjects stay 100% smooth and untouched.
pub fn remove_small_islands_f32(alpha: &mut [f32], w: usize, h: usize, min_area_percent: f32) {
    let pct = min_area_percent.clamp(0.0, 20.0);
    if pct <= 0.001 || w == 0 || h == 0 {
        return;
    }
    let n = w * h;
    let fg_mask: Vec<bool> = alpha.iter().map(|&a| a >= 0.06).collect();
    let (labels, areas) = label_components(&fg_mask, w, h);

    let mut total_fg = 0u64;
    let mut largest_label = 0u32;
    let mut largest_area = 0u64;
    for (lbl, &area) in areas.iter().enumerate().skip(1) {
        total_fg += area;
        if area > largest_area {
            largest_area = area;
            largest_label = lbl as u32;
        }
    }
    if total_fg == 0 || largest_label == 0 {
        return;
    }

    let min_px = ((total_fg as f64) * (pct as f64 / 100.0)).round() as u64;
    let mut has_removed = false;
    let mut keep_bin = vec![0.0f32; n];
    for i in 0..n {
        let lbl = labels[i];
        if lbl != 0 {
            if lbl == largest_label || areas[lbl as usize] >= min_px {
                keep_bin[i] = 1.0;
            } else {
                has_removed = true;
            }
        }
    }
    if !has_removed {
        return;
    }

    // Dilate kept components by 2px so soft anti-aliased borders around the subject are preserved
    let keep_dilated = morph_pass(&keep_bin, w, h, 2, true);
    alpha
        .par_iter_mut()
        .zip(keep_dilated.par_iter())
        .for_each(|(a, &k)| {
            *a *= k;
        });
}

/// Computes a boolean mask of the single largest connected foreground subject (dilated 2px
/// to protect anti-aliased boundaries). Used by the one-click "Keep Main Subject" action.
pub fn compute_main_subject_mask(alpha: &[u8], w: usize, h: usize) -> Vec<bool> {
    let n = w * h;
    if n == 0 {
        return Vec::new();
    }
    let fg_mask: Vec<bool> = alpha.iter().map(|&a| a >= 16).collect();
    let (labels, areas) = label_components(&fg_mask, w, h);

    let mut largest_label = 0u32;
    let mut largest_area = 0u64;
    for (lbl, &area) in areas.iter().enumerate().skip(1) {
        if area > largest_area {
            largest_area = area;
            largest_label = lbl as u32;
        }
    }
    if largest_label == 0 {
        return vec![false; n];
    }

    let keep_bin: Vec<f32> = labels
        .iter()
        .map(|&lbl| if lbl == largest_label { 1.0 } else { 0.0 })
        .collect();
    let keep_dilated = morph_pass(&keep_bin, w, h, 2, true);
    keep_dilated.into_iter().map(|v| v > 0.5).collect()
}

/// Detects up to `max_swatches` dominant background colors (`#rrggbb`) from the exterior
/// `28 px` ring surrounding the subject using deterministic Oklab k-means (zero RNG deps).
pub fn detect_bg_swatches(
    rgb: &[u8],
    alpha: &[u8],
    w: usize,
    h: usize,
    max_swatches: usize,
) -> Vec<String> {
    let n = w * h;
    if n == 0 || rgb.len() < n * 3 || alpha.len() < n || max_swatches == 0 {
        return Vec::new();
    }

    // Build an exterior ring near the subject so we prioritize halo-causing local BG colors
    let fg_bin: Vec<f32> = alpha.iter().map(|&a| if a >= 24 { 1.0 } else { 0.0 }).collect();
    let near_fg = morph_pass(&fg_bin, w, h, 24.min(w.min(h) / 4).max(4), true);

    let mut samples: Vec<[f32; 3]> = Vec::with_capacity(4096);
    let stride = (n / 3600).max(1);
    for i in (0..n).step_by(stride) {
        if alpha[i] < 12 && near_fg[i] > 0.5 {
            samples.push(rgb_u8_to_oklab(rgb[i * 3], rgb[i * 3 + 1], rgb[i * 3 + 2]));
        }
    }
    // Fallback to any transparent BG pixels if ring was too sparse
    if samples.len() < 32 {
        samples.clear();
        for i in (0..n).step_by(stride) {
            if alpha[i] < 16 {
                samples.push(rgb_u8_to_oklab(rgb[i * 3], rgb[i * 3 + 1], rgb[i * 3 + 2]));
            }
        }
    }
    if samples.is_empty() {
        return Vec::new();
    }

    let k = max_swatches.min(samples.len());
    // Deterministic farthest-point seeding
    let mut centers: Vec<[f32; 3]> = Vec::with_capacity(k);
    centers.push(samples[0]);
    while centers.len() < k {
        let mut best_idx = 0usize;
        let mut best_d = -1.0f32;
        for (idx, &s) in samples.iter().enumerate() {
            let min_d = centers
                .iter()
                .map(|&c| oklab_dist_sq(s, c))
                .fold(f32::MAX, f32::min);
            if min_d > best_d {
                best_d = min_d;
                best_idx = idx;
            }
        }
        if best_d < 1e-4 {
            break;
        }
        centers.push(samples[best_idx]);
    }

    let actual_k = centers.len();
    let mut counts = vec![0usize; actual_k];
    for _ in 0..6 {
        let mut sums = vec![[0.0f32; 3]; actual_k];
        counts.fill(0);
        for &s in &samples {
            let mut best_c = 0usize;
            let mut best_d = f32::MAX;
            for (ci, &c) in centers.iter().enumerate() {
                let d = oklab_dist_sq(s, c);
                if d < best_d {
                    best_d = d;
                    best_c = ci;
                }
            }
            sums[best_c][0] += s[0];
            sums[best_c][1] += s[1];
            sums[best_c][2] += s[2];
            counts[best_c] += 1;
        }
        for ci in 0..actual_k {
            if counts[ci] > 0 {
                let inv = 1.0 / counts[ci] as f32;
                centers[ci] = [sums[ci][0] * inv, sums[ci][1] * inv, sums[ci][2] * inv];
            }
        }
    }

    let mut ranked: Vec<(usize, [f32; 3])> = counts
        .into_iter()
        .zip(centers)
        .filter(|(c, _)| *c > 0)
        .collect();
    ranked.sort_by_key(|a| std::cmp::Reverse(a.0));

    let mut out_labs: Vec<[f32; 3]> = Vec::new();
    let mut out_hex = Vec::new();
    for (_, lab) in ranked {
        if out_labs.iter().all(|&prev| oklab_dist(prev, lab) >= 0.055) {
            out_labs.push(lab);
            out_hex.push(rgb_to_hex(oklab_to_rgb_u8(lab)));
            if out_hex.len() >= max_swatches {
                break;
            }
        }
    }
    out_hex
}

pub struct EraseBgColorOpts {
    pub target_rgb: [u8; 3],
    pub tolerance: f32,
    pub edge_only: bool,
}

/// Erases residual background pixels matching `opts.target_rgb` (within Oklab `opts.tolerance` 0..=100)
/// inside a dilated band around existing transparent borders (and optional global pockets when
/// `opts.edge_only == false`), writing undoable negative deltas into `brush_delta`.
pub fn erase_bg_color_into_delta(
    rgb: &[u8],
    current_alpha: &[u8],
    delta: &mut [i8],
    w: usize,
    h: usize,
    opts: EraseBgColorOpts,
) -> usize {
    let EraseBgColorOpts {
        target_rgb,
        tolerance,
        edge_only,
    } = opts;
    let n = w * h;
    if n == 0 || rgb.len() < n * 3 || current_alpha.len() < n || delta.len() < n {
        return 0;
    }
    let target_lab = rgb_u8_to_oklab(target_rgb[0], target_rgb[1], target_rgb[2]);
    let thresh = tolerance_to_oklab(tolerance);
    let soft_band = (thresh * 0.35).max(0.02);
    let outer = thresh + soft_band;

    let allowed: Option<Vec<f32>> = if edge_only {
        let bg_seed: Vec<f32> = current_alpha
            .iter()
            .map(|&a| if a < 245 { 1.0 } else { 0.0 })
            .collect();
        let radius = ((w.max(h) as f32 / 1024.0) * 14.0).round().clamp(8.0, 28.0) as usize;
        Some(morph_pass(&bg_seed, w, h, radius, true))
    } else {
        None
    };

    let bg_f = [
        target_rgb[0] as f32 * (1.0 / 255.0),
        target_rgb[1] as f32 * (1.0 / 255.0),
        target_rgb[2] as f32 * (1.0 / 255.0),
    ];

    let changed = std::sync::atomic::AtomicUsize::new(0);
    delta.par_iter_mut().enumerate().for_each(|(i, d_slot)| {
        if current_alpha[i] == 0 {
            return;
        }
        if let Some(ref mask) = allowed {
            if mask[i] < 0.5 {
                return;
            }
        }
        let r = rgb[i * 3];
        let g = rgb[i * 3 + 1];
        let b = rgb[i * 3 + 2];
        let lab = rgb_u8_to_oklab(r, g, b);
        let dist = oklab_dist(lab, target_lab);
        if dist >= outer {
            return;
        }
        let match_w = if dist <= thresh {
            1.0
        } else {
            let t = 1.0 - (dist - thresh) / soft_band;
            t * t * (3.0 - 2.0 * t)
        };
        // Color-to-Alpha minimal residual opacity so anti-aliased edges stay smooth
        let px_f = [
            r as f32 * (1.0 / 255.0),
            g as f32 * (1.0 / 255.0),
            b as f32 * (1.0 / 255.0),
        ];
        let mut min_res = 0.0f32;
        for c in 0..3 {
            let ch = if px_f[c] > bg_f[c] {
                let denom = (1.0 - bg_f[c]).max(1e-4);
                (px_f[c] - bg_f[c]) / denom
            } else if px_f[c] < bg_f[c] {
                let denom = bg_f[c].max(1e-4);
                (bg_f[c] - px_f[c]) / denom
            } else {
                0.0
            };
            min_res = min_res.max(ch);
        }
        let erase_strength = (match_w * (1.0 - min_res * 0.5)).clamp(0.0, 1.0);
        if erase_strength > 0.02 {
            let cur = *d_slot as f32;
            let step = -erase_strength * 127.0;
            let next = (cur + step).round().clamp(-127.0, 127.0) as i8;
            if next != *d_slot {
                *d_slot = next;
                changed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
    });
    changed.load(std::sync::atomic::Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ObjectPickMode {
    KeepOnly,
    AddFromBase,
    Remove,
}

/// 1-Click Connected-Component Subject Picker (adapted from AlphaCut-maxxing onto AlphaForge's
/// non-destructive `brush_delta` + `MaskHistory` undo/redo layer):
/// - Nearest core pixel (`alpha >= 26`, ~10%) within 12 px of the click seeds an 8-connected flood.
/// - Multi-source 10 px frontier attaches soft anti-aliased halos cleanly to their object.
/// - Supports `KeepOnly` (isolate object), `Remove` (delete object), and `AddFromBase` (`Shift+Click`).
#[allow(clippy::too_many_arguments)]
pub fn pick_object_into_delta(
    base_alpha: &[u8],
    cur_alpha: &[u8],
    delta: &mut [i8],
    w: usize,
    h: usize,
    norm_x: f32,
    norm_y: f32,
    mode: ObjectPickMode,
) -> bool {
    const CORE_THRESHOLD: u8 = 26;
    const SEED_SEARCH_RADIUS: isize = 12;
    const HALO_RADIUS: u8 = 10;

    let n = w * h;
    if n == 0
        || base_alpha.len() != n
        || cur_alpha.len() != n
        || delta.len() != n
        || !norm_x.is_finite()
        || !norm_y.is_finite()
    {
        return false;
    }

    let source: &[u8] = if mode == ObjectPickMode::AddFromBase {
        base_alpha
    } else {
        cur_alpha
    };

    let cx = (norm_x.clamp(0.0, 1.0) * (w - 1) as f32).round() as isize;
    let cy = (norm_y.clamp(0.0, 1.0) * (h - 1) as f32).round() as isize;

    let mut seed = None;
    if source[cy as usize * w + cx as usize] >= CORE_THRESHOLD {
        seed = Some((cx as usize, cy as usize));
    } else {
        let mut best_dist = i64::MAX;
        for dy in -SEED_SEARCH_RADIUS..=SEED_SEARCH_RADIUS {
            let sy = cy + dy;
            if sy < 0 || sy >= h as isize {
                continue;
            }
            for dx in -SEED_SEARCH_RADIUS..=SEED_SEARCH_RADIUS {
                let sx = cx + dx;
                if sx < 0 || sx >= w as isize {
                    continue;
                }
                if source[sy as usize * w + sx as usize] < CORE_THRESHOLD {
                    continue;
                }
                let d2 = (dx * dx + dy * dy) as i64;
                if d2 < best_dist {
                    best_dist = d2;
                    seed = Some((sx as usize, sy as usize));
                }
            }
        }
    }
    let Some((sx, sy)) = seed else {
        return false;
    };

    let mut labels = vec![0u8; n];
    let mut queue = VecDeque::new();
    let seed_idx = sy * w + sx;
    labels[seed_idx] = 1;
    queue.push_back(seed_idx);

    while let Some(cur) = queue.pop_front() {
        let x = (cur % w) as isize;
        let y = (cur / w) as isize;
        for dy in -1isize..=1 {
            let ny = y + dy;
            if ny < 0 || ny >= h as isize {
                continue;
            }
            for dx in -1isize..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let nx = x + dx;
                if nx < 0 || nx >= w as isize {
                    continue;
                }
                let ni = ny as usize * w + nx as usize;
                if labels[ni] == 0 && source[ni] >= CORE_THRESHOLD {
                    labels[ni] = 1;
                    queue.push_back(ni);
                }
            }
        }
    }

    for (i, &v) in source.iter().enumerate() {
        if v >= CORE_THRESHOLD {
            if labels[i] == 0 {
                labels[i] = 2;
            }
            queue.push_back(i);
        }
    }

    for _ in 0..HALO_RADIUS {
        let wave = queue.len();
        for _ in 0..wave {
            let Some(cur) = queue.pop_front() else {
                break;
            };
            let lbl = labels[cur];
            let x = (cur % w) as isize;
            let y = (cur / w) as isize;
            for dy in -1isize..=1 {
                let ny = y + dy;
                if ny < 0 || ny >= h as isize {
                    continue;
                }
                for dx in -1isize..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = x + dx;
                    if nx < 0 || nx >= w as isize {
                        continue;
                    }
                    let ni = ny as usize * w + nx as usize;
                    if labels[ni] == 0 && source[ni] > 0 {
                        labels[ni] = lbl;
                        queue.push_back(ni);
                    }
                }
            }
        }
    }

    let mut modified = false;
    for i in 0..n {
        let next_delta = match mode {
            ObjectPickMode::KeepOnly => {
                if labels[i] != 1 && cur_alpha[i] > 0 {
                    -127
                } else {
                    continue;
                }
            }
            ObjectPickMode::Remove => {
                if labels[i] == 1 && cur_alpha[i] > 0 {
                    -127
                } else {
                    continue;
                }
            }
            ObjectPickMode::AddFromBase => {
                if labels[i] == 1 && base_alpha[i] > cur_alpha[i] {
                    0 // clears negative erase delta so underlying object returns cleanly!
                } else {
                    continue;
                }
            }
        };
        if delta[i] != next_delta {
            delta[i] = next_delta;
            modified = true;
        }
    }
    modified
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_tiny_stray_speck_while_preserving_main_subject() {
        let w = 60;
        let h = 60;
        let mut alpha = vec![0.0f32; w * h];
        // Main subject: 20x20 = 400 px
        for y in 20..40 {
            for x in 20..40 {
                alpha[y * w + x] = 1.0;
            }
        }
        // Stray 2x2 = 4 px speck in top-left (~1% of total)
        alpha[2 * w + 2] = 0.8;
        alpha[2 * w + 3] = 0.8;
        alpha[3 * w + 2] = 0.8;
        alpha[3 * w + 3] = 0.8;

        remove_small_islands_f32(&mut alpha, w, h, 2.0);
        assert_eq!(alpha[2 * w + 2], 0.0);
        assert_eq!(alpha[30 * w + 30], 1.0);
    }

    #[test]
    fn detects_dominant_dark_blue_bg_swatch() {
        let w = 40;
        let h = 40;
        let mut rgb = vec![0u8; w * h * 3];
        let mut alpha = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if (12..28).contains(&x) && (12..28).contains(&y) {
                    rgb[i * 3..i * 3 + 3].copy_from_slice(&[250, 210, 160]);
                    alpha[i] = 255;
                } else {
                    rgb[i * 3..i * 3 + 3].copy_from_slice(&[15, 36, 59]);
                    alpha[i] = 0;
                }
            }
        }
        let swatches = detect_bg_swatches(&rgb, &alpha, w, h, 3);
        assert_eq!(swatches.len(), 1);
        assert_eq!(swatches[0], "#0f243b");
    }

    #[test]
    fn pick_object_isolates_removes_and_restores_separate_subjects() {
        let w = 40usize;
        let h = 40usize;
        let mut base = vec![0u8; w * h];
        // Subject A at x=4..12, y=10..25 with 1px soft halo
        for y in 10..25 {
            for x in 4..12 {
                base[y * w + x] = 255;
            }
        }
        base[15 * w + 12] = 18; // sub-threshold halo px on A
        // Subject B at x=24..34, y=10..25
        for y in 10..25 {
            for x in 24..34 {
                base[y * w + x] = 255;
            }
        }
        let mut cur = base.clone();
        let mut delta = vec![0i8; w * h];
        // KeepOnly clicking Subject A (x=8, y=17) removes Subject B and preserves A's halo!
        assert!(pick_object_into_delta(
            &base,
            &cur,
            &mut delta,
            w,
            h,
            8.0 / 39.0,
            17.0 / 39.0,
            ObjectPickMode::KeepOnly
        ));
        assert_ne!(delta[15 * w + 12], -127);
        assert_eq!(delta[17 * w + 28], -127);
        cur[17 * w + 28] = 0;

        // AddFromBase clicking Subject B restores it!
        assert!(pick_object_into_delta(
            &base,
            &cur,
            &mut delta,
            w,
            h,
            28.0 / 39.0,
            17.0 / 39.0,
            ObjectPickMode::AddFromBase
        ));
        assert_eq!(delta[17 * w + 28], 0);
    }
}
