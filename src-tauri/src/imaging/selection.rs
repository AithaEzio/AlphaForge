//! Pure-Rust interactive selection engines for Refine Studio:
//! 1. **Magic Wand:** 4-connected Heckbert scanline span-fill in perceptual Oklab with
//!    frontier-ring anti-aliasing (zero diagonal leak across 1px anime ink lines) + fast live drag preview.
//! 2. **Quick Selection:** Local ROI Oklab Gradient-Walled Geodesic Flood (256-bucket Dial queue)
//!    + edge-band Color Fast Guided Filter snap.
//! 3. **Object Selection (Smart GrabCut):** Padded ROI -> SNIC Superpixels -> 4-iteration Oklab
//!    K=5 GMM + Dinic's Max-Flow Graph-Cut -> native ROI Guided Filter snap.

use super::{
    edge_brushes::{chamfer_distance_transform, separable_gaussian_f32},
    encode::encode_png_rgba,
    guided_filter::{box_blur_f32, fast_guided_filter_edge_band},
    history::DirtyRect,
    oklab::{
        compute_dual_space_ink_protect, linear_to_srgb_u8, oklab_dist, oklab_dist_sq,
        rgb_u8_to_linear, rgb_u8_to_oklab, sample_patch_oklab, srgb_u8_to_linear,
        tolerance_to_oklab,
    },
    refine::{resize_alpha, resize_rgb},
    PngCompression,
};
use rayon::prelude::*;
use serde::Deserialize;
use std::collections::{BinaryHeap, VecDeque};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MagicWandParams {
    /// "keep" or "erase"
    pub tool: String,
    /// Normalized 0..=1 seed point
    pub x: f32,
    pub y: f32,
    /// 0..=100 perceptual Oklab tolerance
    pub tolerance: f32,
    pub contiguous: bool,
    pub anti_alias: bool,
    pub respect_cutout: bool,
    pub sample_avg: bool,
    /// Circular expand (>0) or choke (<0) in pixels (-2.0..=4.0)
    #[serde(default)]
    pub expand_px: f32,
    /// Soft Gaussian feather radius in pixels (0.0..=4.0)
    #[serde(default)]
    pub feather_px: f32,
    /// Smart Hair/Edge Unmix: computes Linear-RGB BG fraction on the 1–3 px frontier ring
    #[serde(default)]
    pub smart_unmix: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickSelectParams {
    /// "keep" or "erase"
    pub tool: String,
    /// Normalized 0..=1 stroke points
    pub points: Vec<[f32; 2]>,
    pub radius_px: f32,
    /// 0.0..=1.0 (higher = tighter edge adherence; lower = broader flood)
    pub edge_snap: f32,
    pub auto_enhance: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectSelectParams {
    /// "keep" or "erase"
    pub tool: String,
    /// "box" or "lasso"
    pub shape: String,
    /// "grabcut" or "toonout"
    pub solver: String,
    /// Normalized [x0, y0, x1, y1] for box mode
    pub box_rect: Option<[f32; 4]>,
    /// Normalized polygon points for lasso mode
    pub lasso_points: Vec<[f32; 2]>,
}

/// Applies a selection weight mask (`0.0..=1.0`) inside `rect` directly onto `brush_delta`.
pub fn apply_weights_to_delta(
    delta: &mut [i8],
    img_w: usize,
    rect: DirtyRect,
    weights: &[f32],
    erase: bool,
) -> usize {
    let sign = if erase { -1.0f32 } else { 1.0f32 };
    let mut changed = 0usize;
    for ry in 0..rect.h {
        let dst_row = (rect.y + ry) * img_w + rect.x;
        let src_row = ry * rect.w;
        for rx in 0..rect.w {
            let w = weights[src_row + rx].clamp(0.0, 1.0);
            if w <= 0.005 {
                continue;
            }
            let idx = dst_row + rx;
            let cur = delta[idx] as f32;
            let target = sign * 127.0;
            let next = (cur + (target - cur) * w).round().clamp(-127.0, 127.0) as i8;
            if next != delta[idx] {
                delta[idx] = next;
                changed += 1;
            }
        }
    }
    changed
}

// ============================================================================
// 1. MAGIC WAND (Oklab 4-Connected Scanline Flood + Frontier Anti-Aliasing)
// ============================================================================

/// Computes soft selection weights (`0.0..=1.0`) across the full image for Magic Wand.
pub fn compute_magic_wand_weights(
    rgb: &[u8],
    current_alpha: &[u8],
    w: usize,
    h: usize,
    params: &MagicWandParams,
) -> Vec<f32> {
    let n = w * h;
    if n == 0 || rgb.len() < n * 3 || current_alpha.len() < n {
        return Vec::new();
    }
    let sx = ((params.x.clamp(0.0, 1.0) * (w.saturating_sub(1)) as f32).round() as usize).min(w - 1);
    let sy = ((params.y.clamp(0.0, 1.0) * (h.saturating_sub(1)) as f32).round() as usize).min(h - 1);
    let seed = sample_patch_oklab(rgb, w, h, sx, sy, if params.sample_avg { 1 } else { 0 });
    let thresh = tolerance_to_oklab(params.tolerance);
    let thresh_sq = thresh * thresh;
    let erase = params.tool == "erase";

    let alpha_ok = |idx: usize| -> bool {
        if !params.respect_cutout {
            return true;
        }
        if erase {
            current_alpha[idx] > 4
        } else {
            current_alpha[idx] < 250
        }
    };

    if !params.contiguous {
        let aa_band = if params.anti_alias {
            (thresh * 0.25).max(0.025)
        } else {
            0.0
        };
        let outer = thresh + aa_band;
        let mut weights = vec![0.0f32; n];
        weights.par_iter_mut().enumerate().for_each(|(i, dst)| {
            if !alpha_ok(i) {
                return;
            }
            let lab = rgb_u8_to_oklab(rgb[i * 3], rgb[i * 3 + 1], rgb[i * 3 + 2]);
            let d = oklab_dist(lab, seed);
            if d <= thresh {
                *dst = 1.0;
            } else if aa_band > 0.0 && d < outer {
                let t = 1.0 - (d - thresh) / aa_band;
                *dst = t * t * (3.0 - 2.0 * t);
            }
        });
        return weights;
    }

    // Contiguous 4-connected Heckbert scanline span-fill (never leaks diagonally through 1px ink!)
    let mut visited = vec![false; n];
    let mut selected = vec![false; n];
    let seed_idx = sy * w + sx;
    if !alpha_ok(seed_idx) {
        // Still allow clicking directly on an already-semi-transparent seed if user clicks there
        if erase && current_alpha[seed_idx] == 0 {
            return vec![0.0; n];
        }
    }

    let matches = |idx: usize| -> bool {
        if !alpha_ok(idx) {
            return false;
        }
        let lab = rgb_u8_to_oklab(rgb[idx * 3], rgb[idx * 3 + 1], rgb[idx * 3 + 2]);
        oklab_dist_sq(lab, seed) <= thresh_sq
    };

    // Ensure seed pixel itself always starts the fill when user clicks it
    let mut stack: Vec<(usize, usize)> = Vec::with_capacity(1024);
    if matches(seed_idx) || oklab_dist_sq(rgb_u8_to_oklab(rgb[seed_idx * 3], rgb[seed_idx * 3 + 1], rgb[seed_idx * 3 + 2]), seed) <= (thresh + 0.05).powi(2) {
        stack.push((sx, sy));
    }

    while let Some((px, y)) = stack.pop() {
        let row = y * w;
        if visited[row + px] {
            continue;
        }
        // Scan left
        let mut x0 = px;
        while x0 > 0 && !visited[row + x0 - 1] && matches(row + x0 - 1) {
            x0 -= 1;
        }
        // Scan right
        let mut x1 = px;
        while x1 + 1 < w && !visited[row + x1 + 1] && matches(row + x1 + 1) {
            x1 += 1;
        }

        let mut in_above = false;
        let mut in_below = false;
        for x in x0..=x1 {
            let idx = row + x;
            visited[idx] = true;
            selected[idx] = true;

            if y > 0 {
                let up = idx - w;
                let ok = !visited[up] && matches(up);
                if ok && !in_above {
                    stack.push((x, y - 1));
                    in_above = true;
                } else if !ok {
                    in_above = false;
                }
            }
            if y + 1 < h {
                let dn = idx + w;
                let ok = !visited[dn] && matches(dn);
                if ok && !in_below {
                    stack.push((x, y + 1));
                    in_below = true;
                } else if !ok {
                    in_below = false;
                }
            }
        }
    }

    let mut weights: Vec<f32> = selected.iter().map(|&s| if s { 1.0 } else { 0.0 }).collect();

    // Pass 2: 1px frontier-ring anti-aliasing (softly feathers boundary without leaking!)
    if params.anti_alias && !params.smart_unmix {
        let aa_band = (thresh * 0.28).max(0.03);
        let outer = thresh + aa_band;
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let idx = row + x;
                if selected[idx] || !alpha_ok(idx) {
                    continue;
                }
                let touches = (x > 0 && selected[idx - 1])
                    || (x + 1 < w && selected[idx + 1])
                    || (y > 0 && selected[idx - w])
                    || (y + 1 < h && selected[idx + w]);
                if !touches {
                    continue;
                }
                let lab = rgb_u8_to_oklab(rgb[idx * 3], rgb[idx * 3 + 1], rgb[idx * 3 + 2]);
                let d = oklab_dist(lab, seed);
                if d < outer {
                    let t = (1.0 - (d - thresh).max(0.0) / aa_band).clamp(0.0, 1.0);
                    weights[idx] = t * t * (3.0 - 2.0 * t);
                }
            }
        }
    }

    // Pass 3: ROI-accelerated Expand/Choke + Smart Hair/Edge Unmix + Gaussian Feather
    let expand = params.expand_px.clamp(-2.0, 4.0);
    let feather = params.feather_px.clamp(0.0, 4.0);
    let run_smart = params.smart_unmix && erase;
    if run_smart || expand.abs() > 0.05 || feather > 0.05 {
        let mut min_x = w;
        let mut min_y = h;
        let mut max_x = 0usize;
        let mut max_y = 0usize;
        let mut any_sel = false;
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                if selected[row + x] {
                    any_sel = true;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
        }
        if any_sel {
            let ring_r = if run_smart {
                expand.max(1.5).clamp(1.5, 4.5)
            } else {
                expand.abs()
            };
            let pad = (ring_r + feather * 2.0 + 6.0).ceil() as usize;
            let rx0 = min_x.saturating_sub(pad);
            let ry0 = min_y.saturating_sub(pad);
            let rx1 = (max_x + pad).min(w - 1);
            let ry1 = (max_y + pad).min(h - 1);
            let rw = rx1 - rx0 + 1;
            let rh = ry1 - ry0 + 1;
            let rn = rw * rh;

            let mut roi_sel = vec![false; rn];
            let mut roi_w = vec![0.0f32; rn];
            for ry in 0..rh {
                let g_row = (ry0 + ry) * w + rx0;
                let r_row = ry * rw;
                roi_sel[r_row..(r_row + rw)].copy_from_slice(&selected[g_row..(g_row + rw)]);
                roi_w[r_row..(r_row + rw)].copy_from_slice(&weights[g_row..(g_row + rw)]);
            }

            let (d_out, d_in) = chamfer_distance_transform(&roi_sel, rw, rh);

            if run_smart {
                // Estimate pocket BG color in Linear RGB from selected pixels near the boundary
                let mut bg_sum = [0.0f32; 3];
                let mut bg_cnt = 0.0f32;
                let mut roi_lin = [vec![0.0f32; rn], vec![0.0f32; rn], vec![0.0f32; rn]];
                let mut fg_mask = vec![0.0f32; rn];
                for ry in 0..rh {
                    let g_row = (ry0 + ry) * w + rx0;
                    let r_row = ry * rw;
                    for rx in 0..rw {
                        let gi = g_row + rx;
                        let ri = r_row + rx;
                        let r_l = srgb_u8_to_linear(rgb[gi * 3]);
                        let g_l = srgb_u8_to_linear(rgb[gi * 3 + 1]);
                        let b_l = srgb_u8_to_linear(rgb[gi * 3 + 2]);
                        roi_lin[0][ri] = r_l;
                        roi_lin[1][ri] = g_l;
                        roi_lin[2][ri] = b_l;
                        if roi_sel[ri] && d_in[ri] <= 3.0 {
                            bg_sum[0] += r_l;
                            bg_sum[1] += g_l;
                            bg_sum[2] += b_l;
                            bg_cnt += 1.0;
                        } else if d_out[ri] > ring_r && current_alpha[gi] >= 240 {
                            fg_mask[ri] = 1.0;
                        }
                    }
                }
                let b_lin = if bg_cnt > 0.0 {
                    [bg_sum[0] / bg_cnt, bg_sum[1] / bg_cnt, bg_sum[2] / bg_cnt]
                } else {
                    let si = sy * w + sx;
                    rgb_u8_to_linear(rgb[si * 3], rgb[si * 3 + 1], rgb[si * 3 + 2])
                };
                let b_srgb = [
                    linear_to_srgb_u8(b_lin[0]) as f32 * (1.0 / 255.0),
                    linear_to_srgb_u8(b_lin[1]) as f32 * (1.0 / 255.0),
                    linear_to_srgb_u8(b_lin[2]) as f32 * (1.0 / 255.0),
                ];

                let r_fg = (ring_r.ceil() as usize + 3).clamp(4, 10);
                let fg_w = box_blur_f32(&fg_mask, rw, rh, r_fg);
                let mut f_loc = [vec![0.0f32; rn], vec![0.0f32; rn], vec![0.0f32; rn]];
                for c in 0..3 {
                    let num: Vec<f32> = roi_lin[c].iter().zip(fg_mask.iter()).map(|(&v, &m)| v * m).collect();
                    let blur = box_blur_f32(&num, rw, rh, r_fg);
                    for i in 0..rn {
                        f_loc[c][i] = if fg_w[i] > 1e-4 { blur[i] / fg_w[i] } else { roi_lin[c][i] };
                    }
                }

                // Auto-matte the 1–3 px dark transition frontier ring into clean fractional alpha!
                for ry in 0..rh {
                    let g_row = (ry0 + ry) * w + rx0;
                    let r_row = ry * rw;
                    for rx in 0..rw {
                        let ri = r_row + rx;
                        let gi = g_row + rx;
                        let dist = d_out[ri];
                        if dist <= 0.0 || dist > ring_r || !alpha_ok(gi) || fg_w[ri] <= 0.02 {
                            continue;
                        }
                        let fc = [f_loc[0][ri], f_loc[1][ri], f_loc[2][ri]];
                        let px = [roi_lin[0][ri], roi_lin[1][ri], roi_lin[2][ri]];
                        let i_srgb = [
                            rgb[gi * 3] as f32 * (1.0 / 255.0),
                            rgb[gi * 3 + 1] as f32 * (1.0 / 255.0),
                            rgb[gi * 3 + 2] as f32 * (1.0 / 255.0),
                        ];
                        let f_srgb = [
                            linear_to_srgb_u8(fc[0]) as f32 * (1.0 / 255.0),
                            linear_to_srgb_u8(fc[1]) as f32 * (1.0 / 255.0),
                            linear_to_srgb_u8(fc[2]) as f32 * (1.0 / 255.0),
                        ];
                        let (t_bg, ink_ok) =
                            compute_dual_space_ink_protect(px, fc, b_lin, i_srgb, f_srgb, b_srgb);
                        if t_bg > 0.12 && ink_ok > 0.05 {
                            let dist_falloff = ((ring_r + 0.5 - dist) / ring_r).clamp(0.0, 1.0);
                            let fall_s = dist_falloff * dist_falloff * (3.0 - 2.0 * dist_falloff);
                            let w_unmix = (t_bg * ink_ok * fall_s).clamp(0.0, 1.0);
                            if w_unmix > roi_w[ri] {
                                roi_w[ri] = w_unmix;
                            }
                        }
                    }
                }
            } else if expand.abs() > 0.05 {
                for ry in 0..rh {
                    let g_row = (ry0 + ry) * w + rx0;
                    let r_row = ry * rw;
                    for rx in 0..rw {
                        let ri = r_row + rx;
                        let gi = g_row + rx;
                        if !alpha_ok(gi) {
                            continue;
                        }
                        let sdf = (d_in[ri] - d_out[ri]) + expand;
                        roi_w[ri] = (sdf + 0.5).clamp(0.0, 1.0);
                    }
                }
            }

            if feather > 0.05 {
                roi_w = separable_gaussian_f32(&roi_w, rw, rh, feather * 0.65);
            }

            for ry in 0..rh {
                let g_row = (ry0 + ry) * w + rx0;
                let r_row = ry * rw;
                for rx in 0..rw {
                    let gi = g_row + rx;
                    if alpha_ok(gi) {
                        weights[gi] = roi_w[r_row + rx].clamp(0.0, 1.0);
                    }
                }
            }
        }
    }

    weights
}

/// Generates a fast downsampled (`<= 512 px`) translucent PNG overlay for Affinity-style
/// live click-and-drag Magic Wand tolerance tuning (<5 ms per update!).
pub fn preview_magic_wand_overlay_png(
    rgb: &[u8],
    current_alpha: &[u8],
    w: usize,
    h: usize,
    params: &MagicWandParams,
) -> Result<Vec<u8>, String> {
    let max_dim = 512usize;
    let (pw, ph, scale, prgb, palpha) = if w.max(h) > max_dim {
        let s = max_dim as f32 / w.max(h) as f32;
        let dw = ((w as f32 * s).round() as u32).max(1);
        let dh = ((h as f32 * s).round() as u32).max(1);
        let r = resize_rgb(rgb, w as u32, h as u32, dw, dh)?;
        let a = resize_alpha(current_alpha, w as u32, h as u32, dw, dh)?;
        (dw as usize, dh as usize, s, r, a)
    } else {
        (w, h, 1.0f32, rgb.to_vec(), current_alpha.to_vec())
    };

    let mut scaled_params = params.clone();
    scaled_params.expand_px *= scale;
    scaled_params.feather_px *= scale;
    let weights = compute_magic_wand_weights(&prgb, &palpha, pw, ph, &scaled_params);
    let erase = params.tool == "erase";
    let (fill_r, fill_g, fill_b) = if erase { (251u8, 113u8, 133u8) } else { (74u8, 222u8, 128u8) };
    let (edge_r, edge_g, edge_b) = if erase { (255u8, 228u8, 234u8) } else { (220u8, 255u8, 232u8) };

    let mut rgba = vec![0u8; pw * ph * 4];
    for y in 0..ph {
        for x in 0..pw {
            let idx = y * pw + x;
            let wt = weights[idx];
            if wt <= 0.05 {
                continue;
            }
            let is_border = x == 0
                || y == 0
                || x + 1 == pw
                || y + 1 == ph
                || weights[idx - 1] <= 0.05
                || weights[idx + 1] <= 0.05
                || weights[idx - pw] <= 0.05
                || weights[idx + pw] <= 0.05;
            let dst = idx * 4;
            if is_border {
                rgba[dst] = edge_r;
                rgba[dst + 1] = edge_g;
                rgba[dst + 2] = edge_b;
                rgba[dst + 3] = 235;
            } else {
                rgba[dst] = fill_r;
                rgba[dst + 1] = fill_g;
                rgba[dst + 2] = fill_b;
                rgba[dst + 3] = (wt * 125.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    encode_png_rgba(&rgba, pw as u32, ph as u32, PngCompression::Fast)
}

// ============================================================================
// 2. QUICK SELECTION (Local Oklab Gradient-Walled Geodesic Flood + Guided Snap)
// ============================================================================

/// Runs a local stroke-guided Oklab geodesic region-growing selection using a 256-bucket
/// Dial priority queue (O(1) push/pop) + Sobel ink-line barrier + ROI Guided Filter snap.
pub fn compute_quick_select_weights(
    rgb: &[u8],
    w: usize,
    h: usize,
    params: &QuickSelectParams,
) -> Option<(DirtyRect, Vec<f32>)> {
    if params.points.is_empty() || w == 0 || h == 0 || rgb.len() < w * h * 3 {
        return None;
    }

    let r_px = params.radius_px.clamp(3.0, 200.0);
    let pad = (r_px * 3.5).clamp(80.0, 280.0) as usize;

    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut stroke_px: Vec<(f32, f32)> = Vec::with_capacity(params.points.len());
    for &[nx, ny] in &params.points {
        let px = nx.clamp(0.0, 1.0) * (w - 1) as f32;
        let py = ny.clamp(0.0, 1.0) * (h - 1) as f32;
        stroke_px.push((px, py));
        min_x = min_x.min((px.floor() as usize).saturating_sub(pad));
        min_y = min_y.min((py.floor() as usize).saturating_sub(pad));
        max_x = max_x.max(((px.ceil() as usize) + pad).min(w - 1));
        max_y = max_y.max(((py.ceil() as usize) + pad).min(h - 1));
    }

    let rect = DirtyRect {
        x: min_x,
        y: min_y,
        w: max_x - min_x + 1,
        h: max_y - min_y + 1,
    };
    let rn = rect.w * rect.h;

    // Extract ROI RGB + Oklab
    let mut roi_rgb = vec![0u8; rn * 3];
    let mut roi_lab = vec![[0.0f32; 3]; rn];
    for ry in 0..rect.h {
        let src_row = (rect.y + ry) * w + rect.x;
        let dst_row = ry * rect.w;
        let src_bytes = &rgb[src_row * 3..(src_row + rect.w) * 3];
        roi_rgb[dst_row * 3..(dst_row + rect.w) * 3].copy_from_slice(src_bytes);
        for rx in 0..rect.w {
            let b = (dst_row + rx) * 3;
            roi_lab[dst_row + rx] = rgb_u8_to_oklab(roi_rgb[b], roi_rgb[b + 1], roi_rgb[b + 2]);
        }
    }

    // Rasterize stroke core seeds inside ROI & sample up to 3 representative Oklab clusters
    let mut seed_mask = vec![false; rn];
    let mut seed_samples: Vec<[f32; 3]> = Vec::new();
    let step = (r_px * 0.35).max(1.5);
    let r_sq = r_px * r_px;

    for seg in stroke_px.windows(2).chain(if stroke_px.len() == 1 {
        Some(&stroke_px[0..1])
    } else {
        None
    }) {
        let (x0, y0) = seg[0];
        let (x1, y1) = if seg.len() > 1 { seg[1] } else { seg[0] };
        let dist = (x1 - x0).hypot(y1 - y0).max(0.001);
        let steps = (dist / step).ceil().max(1.0) as usize;
        for s in 0..=steps {
            let t = s as f32 / steps as f32;
            let cx = x0 + (x1 - x0) * t - rect.x as f32;
            let cy = y0 + (y1 - y0) * t - rect.y as f32;
            let bx0 = (cx - r_px).floor().max(0.0) as usize;
            let bx1 = (cx + r_px).ceil().min((rect.w - 1) as f32) as usize;
            let by0 = (cy - r_px).floor().max(0.0) as usize;
            let by1 = (cy + r_px).ceil().min((rect.h - 1) as f32) as usize;
            for ry in by0..=by1 {
                let dy = ry as f32 - cy;
                for rx in bx0..=bx1 {
                    let dx = rx as f32 - cx;
                    if dx * dx + dy * dy <= r_sq {
                        let idx = ry * rect.w + rx;
                        if !seed_mask[idx] {
                            seed_mask[idx] = true;
                            if seed_samples.len() < 2048 {
                                seed_samples.push(roi_lab[idx]);
                            }
                        }
                    }
                }
            }
        }
    }
    if seed_samples.is_empty() {
        return None;
    }

    // 3-cluster farthest-point seed palette from painted stroke
    let mut palette = vec![seed_samples[0]];
    while palette.len() < 3 && palette.len() < seed_samples.len() {
        let mut best_i = 0;
        let mut best_d = -1.0f32;
        for (i, &s) in seed_samples.iter().enumerate() {
            let md = palette.iter().map(|&c| oklab_dist_sq(s, c)).fold(f32::MAX, f32::min);
            if md > best_d {
                best_d = md;
                best_i = i;
            }
        }
        if best_d < 0.001 {
            break;
        }
        palette.push(seed_samples[best_i]);
    }
    // 2 quick k-means polish iterations on stroke palette
    for _ in 0..2 {
        let mut sums = vec![[0.0f32; 3]; palette.len()];
        let mut cnts = vec![0usize; palette.len()];
        for &s in &seed_samples {
            let mut bi = 0;
            let mut bd = f32::MAX;
            for (ci, &c) in palette.iter().enumerate() {
                let d = oklab_dist_sq(s, c);
                if d < bd {
                    bd = d;
                    bi = ci;
                }
            }
            sums[bi][0] += s[0];
            sums[bi][1] += s[1];
            sums[bi][2] += s[2];
            cnts[bi] += 1;
        }
        for ci in 0..palette.len() {
            if cnts[ci] > 0 {
                let inv = 1.0 / cnts[ci] as f32;
                palette[ci] = [sums[ci][0] * inv, sums[ci][1] * inv, sums[ci][2] * inv];
            }
        }
    }

    // Compute Oklab Sobel-style edge gradient magnitude inside ROI (stops expansion dead at ink lines!)
    let mut grad = vec![0.0f32; rn];
    for ry in 1..rect.h.saturating_sub(1) {
        for rx in 1..rect.w.saturating_sub(1) {
            let idx = ry * rect.w + rx;
            let gx = oklab_dist(roi_lab[idx - 1], roi_lab[idx + 1]);
            let gy = oklab_dist(roi_lab[idx - rect.w], roi_lab[idx + rect.w]);
            grad[idx] = gx.hypot(gy);
        }
    }

    // 256-bucket Dial's priority queue geodesic flood
    // Higher edge_snap => lower max geodesic budget => tighter adherence to strong edges
    let snap = params.edge_snap.clamp(0.0, 1.0);
    let max_budget = 0.22 + (1.0 - snap) * 1.15;
    let scale_to_bucket = 254.0 / max_budget;
    let w_grad = 3.2 + snap * 3.8;
    let w_seed = 0.85 + snap * 0.8;
    let w_spatial = 0.0022 * (1.0 + snap);

    let mut dist_b = vec![255u8; rn];
    let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); 255];
    for (idx, &is_seed) in seed_mask.iter().enumerate() {
        if is_seed {
            dist_b[idx] = 0;
            buckets[0].push(idx);
        }
    }

    let rw = rect.w;
    let rh = rect.h;
    for b in 0..255usize {
        while let Some(u) = buckets[b].pop() {
            if dist_b[u] as usize != b {
                continue;
            }
            let ux = u % rw;
            let uy = u / rw;
            let u_lab = roi_lab[u];
            let base_cost = b as f32 / scale_to_bucket;

            let neighbors = [
                if ux > 0 { Some(u - 1) } else { None },
                if ux + 1 < rw { Some(u + 1) } else { None },
                if uy > 0 { Some(u - rw) } else { None },
                if uy + 1 < rh { Some(u + rw) } else { None },
            ];
            for v_opt in neighbors {
                let Some(v) = v_opt else { continue };
                let v_lab = roi_lab[v];
                let step_jump = oklab_dist(u_lab, v_lab);
                let seed_d = palette
                    .iter()
                    .map(|&c| oklab_dist(v_lab, c))
                    .fold(f32::MAX, f32::min);
                let step_cost = w_grad * (step_jump + grad[v] * 0.45) + w_seed * seed_d + w_spatial;
                let next_cost = base_cost + step_cost;
                if next_cost >= max_budget {
                    continue;
                }
                let nb = (next_cost * scale_to_bucket).floor().clamp(0.0, 254.0) as u8;
                if nb < dist_b[v] {
                    dist_b[v] = nb;
                    buckets[nb as usize].push(v);
                }
            }
        }
    }

    // Soft transition near geodesic boundary + optional ROI Guided Filter snap
    let mut weights: Vec<f32> = dist_b
        .iter()
        .map(|&d| {
            if d == 255 {
                0.0
            } else if d <= 215 {
                1.0
            } else {
                let t = (255 - d) as f32 / 40.0;
                t * t * (3.0 - 2.0 * t)
            }
        })
        .collect();

    if params.auto_enhance && rect.w >= 16 && rect.h >= 16 {
        weights = fast_guided_filter_edge_band(&roi_rgb, &weights, rect.w, rect.h, 5, 1e-4);
    }

    Some((rect, weights))
}

// ============================================================================
// 3. OBJECT SELECTION (SNIC Superpixels + Oklab GMM + Dinic's Max-Flow GrabCut)
// ============================================================================

#[derive(Clone, Copy)]
struct SnicEntry {
    dist_bits: u32, // reversed order for Min-Heap via BinaryHeap
    px: u32,
    label: u16,
}

impl PartialEq for SnicEntry {
    fn eq(&self, other: &Self) -> bool {
        self.dist_bits == other.dist_bits
    }
}
impl Eq for SnicEntry {}
impl PartialOrd for SnicEntry {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for SnicEntry {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.dist_bits.cmp(&self.dist_bits) // min-heap
    }
}

struct SuperpixelGraph {
    num_sp: usize,
    labels: Vec<u16>,
    means: Vec<[f32; 3]>,
    counts: Vec<usize>,
    /// Adjacent superpixel edges `(u, v, shared_border_len)`
    edges: Vec<(usize, usize, f32)>,
}

/// Simple Non-Iterative Clustering (SNIC — Achanta & Süsstrunk 2017) in Oklab space.
fn build_snic_superpixels(labs: &[[f32; 3]], w: usize, h: usize, target_k: usize) -> SuperpixelGraph {
    let n = w * h;
    let step = ((n as f32 / target_k.max(16) as f32).sqrt().round() as usize).max(4);
    let gx = w.div_ceil(step);
    let gy = h.div_ceil(step);
    let mut seeds = Vec::with_capacity(gx * gy);
    for sy in 0..gy {
        let cy = (sy * step + step / 2).min(h - 1);
        for sx in 0..gx {
            let cx = (sx * step + step / 2).min(w - 1);
            seeds.push((cx, cy));
        }
    }
    let num_sp = seeds.len().min(u16::MAX as usize - 1);
    let mut labels = vec![u16::MAX; n];
    let mut sums_lab = vec![[0.0f32; 3]; num_sp];
    let mut sums_xy = vec![[0.0f32; 2]; num_sp];
    let mut counts = vec![0usize; num_sp];

    let mut heap = BinaryHeap::with_capacity(n / 2);
    for (k, &(cx, cy)) in seeds.iter().take(num_sp).enumerate() {
        heap.push(SnicEntry {
            dist_bits: 0.0f32.to_bits(),
            px: (cy * w + cx) as u32,
            label: k as u16,
        });
    }

    let inv_s_sq = 1.0 / ((step * step) as f32);
    let compactness_sq = 0.06f32 * 0.06f32; // favor crisp Oklab color edges over rigid squares

    while let Some(entry) = heap.pop() {
        let p = entry.px as usize;
        if labels[p] != u16::MAX {
            continue;
        }
        let k = entry.label as usize;
        labels[p] = entry.label;
        let px = (p % w) as f32;
        let py = (p / w) as f32;
        let lab = labs[p];

        counts[k] += 1;
        sums_lab[k][0] += lab[0];
        sums_lab[k][1] += lab[1];
        sums_lab[k][2] += lab[2];
        sums_xy[k][0] += px;
        sums_xy[k][1] += py;

        let inv_c = 1.0 / counts[k] as f32;
        let m_lab = [
            sums_lab[k][0] * inv_c,
            sums_lab[k][1] * inv_c,
            sums_lab[k][2] * inv_c,
        ];
        let mx = sums_xy[k][0] * inv_c;
        let my = sums_xy[k][1] * inv_c;

        let ux = p % w;
        let uy = p / w;
        let nbrs = [
            if ux > 0 { Some(p - 1) } else { None },
            if ux + 1 < w { Some(p + 1) } else { None },
            if uy > 0 { Some(p - w) } else { None },
            if uy + 1 < h { Some(p + w) } else { None },
        ];
        for n_opt in nbrs {
            let Some(q) = n_opt else { continue };
            if labels[q] != u16::MAX {
                continue;
            }
            let qx = (q % w) as f32;
            let qy = (q / w) as f32;
            let dc = oklab_dist_sq(labs[q], m_lab);
            let ds = ((qx - mx) * (qx - mx) + (qy - my) * (qy - my)) * inv_s_sq;
            let d = dc + ds * compactness_sq;
            heap.push(SnicEntry {
                dist_bits: d.to_bits(),
                px: q as u32,
                label: entry.label,
            });
        }
    }

    let mut means = vec![[0.0f32; 3]; num_sp];
    for k in 0..num_sp {
        if counts[k] > 0 {
            let inv = 1.0 / counts[k] as f32;
            means[k] = [
                sums_lab[k][0] * inv,
                sums_lab[k][1] * inv,
                sums_lab[k][2] * inv,
            ];
        }
    }

    // Collect undirected adjacency border weights between neighboring superpixels
    let mut pair_weights: std::collections::HashMap<(usize, usize), u32> =
        std::collections::HashMap::with_capacity(num_sp * 4);
    for y in 0..h {
        for x in 0..w {
            let a = labels[y * w + x] as usize;
            if a >= num_sp {
                continue;
            }
            if x + 1 < w {
                let b = labels[y * w + x + 1] as usize;
                if b < num_sp && a != b {
                    let key = if a < b { (a, b) } else { (b, a) };
                    *pair_weights.entry(key).or_insert(0) += 1;
                }
            }
            if y + 1 < h {
                let b = labels[(y + 1) * w + x] as usize;
                if b < num_sp && a != b {
                    let key = if a < b { (a, b) } else { (b, a) };
                    *pair_weights.entry(key).or_insert(0) += 1;
                }
            }
        }
    }

    let edges = pair_weights
        .into_iter()
        .map(|((u, v), len)| (u, v, len as f32))
        .collect();

    SuperpixelGraph {
        num_sp,
        labels,
        means,
        counts,
        edges,
    }
}

/// Diagonal-covariance Oklab Gaussian Mixture Model (K=5) for fast, numerically rock-solid GrabCut.
struct OklabGmm {
    weights: Vec<f32>,
    means: Vec<[f32; 3]>,
    inv_vars: Vec<[f32; 3]>,
    log_norm: Vec<f32>,
}

impl OklabGmm {
    fn fit(points: &[([f32; 3], f32)], k: usize) -> Self {
        if points.is_empty() {
            return Self {
                weights: vec![1.0],
                means: vec![[0.5, 0.0, 0.0]],
                inv_vars: vec![[10.0, 10.0, 10.0]],
                log_norm: vec![0.0],
            };
        }
        let k = k.min(points.len()).max(1);
        let mut means = Vec::with_capacity(k);
        means.push(points[0].0);
        while means.len() < k {
            let mut bi = 0;
            let mut bd = -1.0f32;
            for (i, &(p, _)) in points.iter().enumerate() {
                let md = means.iter().map(|&c| oklab_dist_sq(p, c)).fold(f32::MAX, f32::min);
                if md > bd {
                    bd = md;
                    bi = i;
                }
            }
            if bd < 1e-6 {
                break;
            }
            means.push(points[bi].0);
        }

        let ck = means.len();
        let mut assign = vec![0usize; points.len()];
        for _ in 0..5 {
            let mut sums = vec![[0.0f32; 3]; ck];
            let mut wsum = vec![0.0f32; ck];
            for (i, &(p, w)) in points.iter().enumerate() {
                let mut bi = 0;
                let mut bd = f32::MAX;
                for (ci, &m) in means.iter().enumerate() {
                    let d = oklab_dist_sq(p, m);
                    if d < bd {
                        bd = d;
                        bi = ci;
                    }
                }
                assign[i] = bi;
                sums[bi][0] += p[0] * w;
                sums[bi][1] += p[1] * w;
                sums[bi][2] += p[2] * w;
                wsum[bi] += w;
            }
            for ci in 0..ck {
                if wsum[ci] > 1e-5 {
                    let inv = 1.0 / wsum[ci];
                    means[ci] = [sums[ci][0] * inv, sums[ci][1] * inv, sums[ci][2] * inv];
                }
            }
        }

        let total_w: f32 = points.iter().map(|&(_, w)| w).sum::<f32>().max(1e-5);
        let mut wsum = vec![0.0f32; ck];
        let mut var_sums = vec![[0.0f32; 3]; ck];
        for (i, &(p, w)) in points.iter().enumerate() {
            let ci = assign[i];
            let m = means[ci];
            wsum[ci] += w;
            var_sums[ci][0] += (p[0] - m[0]).powi(2) * w;
            var_sums[ci][1] += (p[1] - m[1]).powi(2) * w;
            var_sums[ci][2] += (p[2] - m[2]).powi(2) * w;
        }

        let mut weights = Vec::with_capacity(ck);
        let mut inv_vars = Vec::with_capacity(ck);
        let mut log_norm = Vec::with_capacity(ck);
        for ci in 0..ck {
            let w_ci = (wsum[ci] / total_w).max(1e-4);
            let denom = wsum[ci].max(1e-4);
            let v0 = (var_sums[ci][0] / denom).max(4e-4);
            let v1 = (var_sums[ci][1] / denom).max(4e-4);
            let v2 = (var_sums[ci][2] / denom).max(4e-4);
            weights.push(w_ci);
            inv_vars.push([1.0 / v0, 1.0 / v1, 1.0 / v2]);
            log_norm.push(w_ci.ln() - 0.5 * (v0 * v1 * v2).ln());
        }

        Self {
            weights,
            means,
            inv_vars,
            log_norm,
        }
    }

    /// Returns negative log-likelihood `-ln P(x | GMM)` (clamped cleanly for Graph-Cut t-links).
    fn neg_log_likelihood(&self, x: [f32; 3]) -> f32 {
        let mut max_lp = f32::NEG_INFINITY;
        let mut lps = [0.0f32; 8];
        let k = self.weights.len().min(8);
        for ci in 0..k {
            let m = self.means[ci];
            let iv = self.inv_vars[ci];
            let mah = (x[0] - m[0]).powi(2) * iv[0]
                + (x[1] - m[1]).powi(2) * iv[1]
                + (x[2] - m[2]).powi(2) * iv[2];
            let lp = self.log_norm[ci] - 0.5 * mah;
            lps[ci] = lp;
            if lp > max_lp {
                max_lp = lp;
            }
        }
        let mut sum_exp = 0.0f32;
        for &lp in lps.iter().take(k) {
            sum_exp += (lp - max_lp).exp();
        }
        let log_p = max_lp + sum_exp.max(1e-12).ln();
        (-log_p).clamp(0.0, 40.0)
    }
}

/// Pure-Rust Dinic's Max-Flow solver (~65 LoC, ~1–3 ms on 2,000 superpixels).
#[derive(Clone)]
struct DinicEdge {
    to: usize,
    rev: usize,
    cap: f32,
}

struct Dinic {
    adj: Vec<Vec<DinicEdge>>,
    level: Vec<i32>,
    ptr: Vec<usize>,
}

impl Dinic {
    fn new(n: usize) -> Self {
        Self {
            adj: vec![Vec::new(); n],
            level: vec![-1; n],
            ptr: vec![0; n],
        }
    }

    fn add_directed(&mut self, u: usize, v: usize, cap: f32) {
        if cap <= 1e-6 {
            return;
        }
        let ru = self.adj[v].len();
        let rv = self.adj[u].len();
        self.adj[u].push(DinicEdge { to: v, rev: ru, cap });
        self.adj[v].push(DinicEdge { to: u, rev: rv, cap: 0.0 });
    }

    fn add_undirected(&mut self, u: usize, v: usize, cap: f32) {
        if cap <= 1e-6 {
            return;
        }
        let ru = self.adj[v].len();
        let rv = self.adj[u].len();
        self.adj[u].push(DinicEdge { to: v, rev: ru, cap });
        self.adj[v].push(DinicEdge { to: u, rev: rv, cap });
    }

    fn bfs(&mut self, s: usize, t: usize) -> bool {
        self.level.fill(-1);
        self.level[s] = 0;
        let mut q = VecDeque::new();
        q.push_back(s);
        while let Some(u) = q.pop_front() {
            for e in &self.adj[u] {
                if e.cap > 1e-5 && self.level[e.to] == -1 {
                    self.level[e.to] = self.level[u] + 1;
                    if e.to == t {
                        return true;
                    }
                    q.push_back(e.to);
                }
            }
        }
        self.level[t] != -1
    }

    fn dfs(&mut self, u: usize, t: usize, pushed: f32) -> f32 {
        if pushed <= 1e-5 || u == t {
            return pushed;
        }
        while self.ptr[u] < self.adj[u].len() {
            let idx = self.ptr[u];
            let (to, rev, cap) = {
                let e = &self.adj[u][idx];
                (e.to, e.rev, e.cap)
            };
            if cap > 1e-5 && self.level[to] == self.level[u] + 1 {
                let tr = self.dfs(to, t, pushed.min(cap));
                if tr > 1e-5 {
                    self.adj[u][idx].cap -= tr;
                    self.adj[to][rev].cap += tr;
                    return tr;
                }
            }
            self.ptr[u] += 1;
        }
        0.0
    }

    /// Runs max-flow and returns a boolean slice `is_source_side[node]` for the min s-t cut.
    fn min_cut(&mut self, s: usize, t: usize) -> Vec<bool> {
        while self.bfs(s, t) {
            self.ptr.fill(0);
            while self.dfs(s, t, 1e9) > 1e-5 {}
        }
        let mut reachable = vec![false; self.adj.len()];
        let mut q = VecDeque::new();
        reachable[s] = true;
        q.push_back(s);
        while let Some(u) = q.pop_front() {
            for e in &self.adj[u] {
                if e.cap > 1e-5 && !reachable[e.to] {
                    reachable[e.to] = true;
                    q.push_back(e.to);
                }
            }
        }
        reachable
    }
}

/// Even-odd polygon rasterizer inside `[0..rw, 0..rh]` from normalized points in ROI coords.
pub fn rasterize_polygon_mask(poly_roi: &[(f32, f32)], rw: usize, rh: usize) -> Vec<bool> {
    let mut mask = vec![false; rw * rh];
    if poly_roi.len() < 3 {
        return mask;
    }
    let n = poly_roi.len();
    let mut xs = Vec::with_capacity(16);
    for y in 0..rh {
        let fy = y as f32 + 0.5;
        xs.clear();
        for i in 0..n {
            let (x0, y0) = poly_roi[i];
            let (x1, y1) = poly_roi[(i + 1) % n];
            if (y0 <= fy && y1 > fy) || (y1 <= fy && y0 > fy) {
                let t = (fy - y0) / (y1 - y0);
                xs.push(x0 + t * (x1 - x0));
            }
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        for pair in xs.as_chunks::<2>().0 {
            let x_start = pair[0].floor().max(0.0) as usize;
            let x_end = pair[1].ceil().min((rw - 1) as f32) as usize;
            for x in x_start..=x_end {
                mask[y * rw + x] = true;
            }
        }
    }
    mask
}

/// Computes the tight user shape bounding box in native pixel coordinates `(x0, y0, x1, y1)`.
pub fn object_shape_bounds(
    w: usize,
    h: usize,
    params: &ObjectSelectParams,
) -> Option<(usize, usize, usize, usize)> {
    if params.shape == "lasso" {
        if params.lasso_points.len() < 3 {
            return None;
        }
        let mut x0 = w;
        let mut y0 = h;
        let mut x1 = 0usize;
        let mut y1 = 0usize;
        for &[nx, ny] in &params.lasso_points {
            let px = (nx.clamp(0.0, 1.0) * (w - 1) as f32).round() as usize;
            let py = (ny.clamp(0.0, 1.0) * (h - 1) as f32).round() as usize;
            x0 = x0.min(px);
            y0 = y0.min(py);
            x1 = x1.max(px);
            y1 = y1.max(py);
        }
        if x1.saturating_sub(x0) < 4 || y1.saturating_sub(y0) < 4 {
            return None;
        }
        Some((x0, y0, x1, y1))
    } else {
        let r = params.box_rect?;
        let x0 = (r[0].min(r[2]).clamp(0.0, 1.0) * (w - 1) as f32).round() as usize;
        let y0 = (r[1].min(r[3]).clamp(0.0, 1.0) * (h - 1) as f32).round() as usize;
        let x1 = (r[0].max(r[2]).clamp(0.0, 1.0) * (w - 1) as f32).round() as usize;
        let y1 = (r[1].max(r[3]).clamp(0.0, 1.0) * (h - 1) as f32).round() as usize;
        if x1.saturating_sub(x0) < 4 || y1.saturating_sub(y0) < 4 {
            return None;
        }
        Some((x0, y0, x1, y1))
    }
}

/// Pure-Rust Superpixel GrabCut for instant Object Selection (Box or Lasso, Keep or Erase).
pub fn compute_object_grabcut_weights(
    rgb: &[u8],
    w: usize,
    h: usize,
    params: &ObjectSelectParams,
) -> Result<(DirtyRect, Vec<f32>), String> {
    let (bx0, by0, bx1, by1) =
        object_shape_bounds(w, h, params).ok_or_else(|| "Draw a slightly larger selection box or lasso.".to_owned())?;
    let bw = bx1 - bx0 + 1;
    let bh = by1 - by0 + 1;

    // Pad ROI by 25% (min 24px) so GrabCut has clean exterior background context
    let pad_x = ((bw as f32 * 0.25).round() as usize).clamp(24, 160);
    let pad_y = ((bh as f32 * 0.25).round() as usize).clamp(24, 160);
    let rx0 = bx0.saturating_sub(pad_x);
    let ry0 = by0.saturating_sub(pad_y);
    let rx1 = (bx1 + pad_x).min(w - 1);
    let ry1 = (by1 + pad_y).min(h - 1);
    let roi_rect = DirtyRect {
        x: rx0,
        y: ry0,
        w: rx1 - rx0 + 1,
        h: ry1 - ry0 + 1,
    };

    // Extract native ROI RGB
    let mut roi_rgb = vec![0u8; roi_rect.w * roi_rect.h * 3];
    for ry in 0..roi_rect.h {
        let src = ((roi_rect.y + ry) * w + roi_rect.x) * 3;
        let dst = ry * roi_rect.w * 3;
        roi_rgb[dst..dst + roi_rect.w * 3].copy_from_slice(&rgb[src..src + roi_rect.w * 3]);
    }

    // Work at max 420px for ~35–60ms CPU GrabCut speed, then snap at native ROI res
    let max_work = 420usize;
    let (ww, wh, work_rgb) = if roi_rect.w.max(roi_rect.h) > max_work {
        let s = max_work as f32 / roi_rect.w.max(roi_rect.h) as f32;
        let dw = ((roi_rect.w as f32 * s).round() as u32).max(16);
        let dh = ((roi_rect.h as f32 * s).round() as u32).max(16);
        let resized = resize_rgb(&roi_rgb, roi_rect.w as u32, roi_rect.h as u32, dw, dh)?;
        (dw as usize, dh as usize, resized)
    } else {
        (roi_rect.w, roi_rect.h, roi_rgb.clone())
    };

    let sx = ww as f32 / roi_rect.w as f32;
    let sy = wh as f32 / roi_rect.h as f32;

    // Build inside-shape mask in working coords
    let inside_work: Vec<bool> = if params.shape == "lasso" {
        let poly_work: Vec<(f32, f32)> = params
            .lasso_points
            .iter()
            .map(|&[nx, ny]| {
                let gx = nx.clamp(0.0, 1.0) * (w - 1) as f32;
                let gy = ny.clamp(0.0, 1.0) * (h - 1) as f32;
                ((gx - roi_rect.x as f32) * sx, (gy - roi_rect.y as f32) * sy)
            })
            .collect();
        rasterize_polygon_mask(&poly_work, ww, wh)
    } else {
        let ix0 = (((bx0 - roi_rect.x) as f32 * sx).floor() as usize).min(ww - 1);
        let iy0 = (((by0 - roi_rect.y) as f32 * sy).floor() as usize).min(wh - 1);
        let ix1 = (((bx1 - roi_rect.x) as f32 * sx).ceil() as usize).min(ww - 1);
        let iy1 = (((by1 - roi_rect.y) as f32 * sy).ceil() as usize).min(wh - 1);
        let mut m = vec![false; ww * wh];
        for y in iy0..=iy1 {
            for x in ix0..=ix1 {
                m[y * ww + x] = true;
            }
        }
        m
    };

    let work_labs: Vec<[f32; 3]> = work_rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| rgb_u8_to_oklab(p[0], p[1], p[2]))
        .collect();

    let sp = build_snic_superpixels(&work_labs, ww, wh, 1400);

    // Classify each superpixel: Definite BG if >65% outside user shape; else Probable FG
    let mut in_counts = vec![0usize; sp.num_sp];
    for (px, &lbl) in sp.labels.iter().enumerate() {
        if (lbl as usize) < sp.num_sp && inside_work[px] {
            in_counts[lbl as usize] += 1;
        }
    }

    let mut definite_bg = vec![false; sp.num_sp];
    let mut is_fg = vec![false; sp.num_sp];
    for k in 0..sp.num_sp {
        if sp.counts[k] == 0 {
            definite_bg[k] = true;
            continue;
        }
        let frac_in = in_counts[k] as f32 / sp.counts[k] as f32;
        if frac_in < 0.35 {
            definite_bg[k] = true;
            is_fg[k] = false;
        } else {
            is_fg[k] = true;
        }
    }

    // Compute adaptive beta for smoothness edges
    let mut mean_edge_diff = 0.0f32;
    for &(u, v, _) in &sp.edges {
        mean_edge_diff += oklab_dist_sq(sp.means[u], sp.means[v]);
    }
    let avg_diff = if sp.edges.is_empty() {
        0.02
    } else {
        (mean_edge_diff / sp.edges.len() as f32).max(1e-4)
    };
    let beta = 1.0 / (2.0 * avg_diff);
    let gamma = 2.6f32;

    // 4 GrabCut iterations (GMM fit -> Dinic s-t min-cut)
    let source = sp.num_sp;
    let sink = sp.num_sp + 1;
    let hard_cap = 1e6f32;

    for _iter in 0..4 {
        let mut fg_pts = Vec::new();
        let mut bg_pts = Vec::new();
        for k in 0..sp.num_sp {
            if sp.counts[k] == 0 {
                continue;
            }
            let w_sp = sp.counts[k] as f32;
            if is_fg[k] && !definite_bg[k] {
                fg_pts.push((sp.means[k], w_sp));
            } else {
                bg_pts.push((sp.means[k], w_sp));
            }
        }
        if fg_pts.is_empty() || bg_pts.is_empty() {
            break;
        }

        let fg_gmm = OklabGmm::fit(&fg_pts, 5);
        let bg_gmm = OklabGmm::fit(&bg_pts, 5);

        let mut dinic = Dinic::new(sp.num_sp + 2);
        for k in 0..sp.num_sp {
            if definite_bg[k] {
                dinic.add_directed(k, sink, hard_cap);
            } else {
                let area_scale = (sp.counts[k] as f32).sqrt().max(1.0);
                let d_fg = fg_gmm.neg_log_likelihood(sp.means[k]) * area_scale;
                let d_bg = bg_gmm.neg_log_likelihood(sp.means[k]) * area_scale;
                // Source = FG, Sink = BG
                dinic.add_directed(source, k, d_bg);
                dinic.add_directed(k, sink, d_fg);
            }
        }
        for &(u, v, border_len) in &sp.edges {
            let diff_sq = oklab_dist_sq(sp.means[u], sp.means[v]);
            let smooth_w = gamma * (-beta * diff_sq).exp() * border_len.max(1.0);
            dinic.add_undirected(u, v, smooth_w);
        }

        let cut = dinic.min_cut(source, sink);
        let mut any_fg = false;
        for k in 0..sp.num_sp {
            is_fg[k] = !definite_bg[k] && cut[k];
            if is_fg[k] {
                any_fg = true;
            }
        }
        if !any_fg {
            break;
        }
    }

    // Rasterize working mask strictly inside user's drawn shape
    let mut work_mask_u8 = vec![0u8; ww * wh];
    let mut any_selected = false;
    for px in 0..(ww * wh) {
        let lbl = sp.labels[px] as usize;
        if inside_work[px] && lbl < sp.num_sp && is_fg[lbl] {
            work_mask_u8[px] = 255;
            any_selected = true;
        }
    }
    // Fallback: if GrabCut converged to empty (e.g., uniform interior patch inside a solid BG),
    // select the inside-shape pixels directly so Erase/Keep never silently fails!
    if !any_selected {
        for px in 0..(ww * wh) {
            if inside_work[px] {
                work_mask_u8[px] = 255;
            }
        }
    }

    // Upsample back to native ROI and snap edges cleanly with Guided Filter!
    let native_u8 = resize_alpha(&work_mask_u8, ww as u32, wh as u32, roi_rect.w as u32, roi_rect.h as u32)?;
    let mut weights: Vec<f32> = native_u8.iter().map(|&v| v as f32 * (1.0 / 255.0)).collect();
    if roi_rect.w >= 16 && roi_rect.h >= 16 {
        weights = fast_guided_filter_edge_band(&roi_rgb, &weights, roi_rect.w, roi_rect.h, 6, 1e-4);
    }

    // Enforce strict clipping to user's Box or Lasso so outside pixels are NEVER altered
    if params.shape == "lasso" {
        let poly_native: Vec<(f32, f32)> = params
            .lasso_points
            .iter()
            .map(|&[nx, ny]| {
                (
                    nx.clamp(0.0, 1.0) * (w - 1) as f32 - roi_rect.x as f32,
                    ny.clamp(0.0, 1.0) * (h - 1) as f32 - roi_rect.y as f32,
                )
            })
            .collect();
        let clip = rasterize_polygon_mask(&poly_native, roi_rect.w, roi_rect.h);
        for (i, &inside) in clip.iter().enumerate() {
            if !inside {
                weights[i] = 0.0;
            }
        }
    } else {
        let lx0 = bx0 - roi_rect.x;
        let ly0 = by0 - roi_rect.y;
        let lx1 = bx1 - roi_rect.x;
        let ly1 = by1 - roi_rect.y;
        for ry in 0..roi_rect.h {
            for rx in 0..roi_rect.w {
                if rx < lx0 || rx > lx1 || ry < ly0 || ry > ly1 {
                    weights[ry * roi_rect.w + rx] = 0.0;
                }
            }
        }
    }

    Ok((roi_rect, weights))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magic_wand_4_connected_never_leaks_diagonally_across_1px_ink_line() {
        let w = 32;
        let h = 32;
        // Uniform blue background split diagonally by a 1px black anime ink line
        let mut rgb = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                if x == y {
                    rgb[i..i + 3].copy_from_slice(&[5, 5, 5]);
                } else {
                    rgb[i..i + 3].copy_from_slice(&[30, 80, 160]);
                }
            }
        }
        let alpha = vec![255u8; w * h];
        let weights = compute_magic_wand_weights(
            &rgb,
            &alpha,
            w,
            h,
            &MagicWandParams {
                tool: "erase".into(),
                x: 0.15, // upper-right/lower-left side (x=5, y=20)
                y: 0.80,
                tolerance: 25.0,
                contiguous: true,
                anti_alias: true,
                respect_cutout: true,
                sample_avg: false,
                expand_px: 0.0,
                feather_px: 0.0,
                smart_unmix: false,
            },
        );
        // Clicked half (x < y) is selected
        assert!(weights[25 * w + 4] > 0.99);
        // Opposite half (x > y) across 1px diagonal ink barrier MUST stay untouched!
        assert_eq!(weights[4 * w + 25], 0.0);
    }

    #[test]
    fn magic_wand_smart_unmix_and_feather_softly_mattes_dark_brown_blonde_rim() {
        let w = 48;
        let h = 48;
        let fg = [245u8, 200, 95];
        let bg = [18u8, 36, 68];
        let fg_lin = rgb_u8_to_linear(fg[0], fg[1], fg[2]);
        let bg_lin = rgb_u8_to_linear(bg[0], bg[1], bg[2]);
        let rim = [
            linear_to_srgb_u8(0.4 * fg_lin[0] + 0.6 * bg_lin[0]),
            linear_to_srgb_u8(0.4 * fg_lin[1] + 0.6 * bg_lin[1]),
            linear_to_srgb_u8(0.4 * fg_lin[2] + 0.6 * bg_lin[2]),
        ];

        let mut rgb = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                if x < 22 {
                    rgb[i..i + 3].copy_from_slice(&bg);
                } else if x < 24 {
                    rgb[i..i + 3].copy_from_slice(&rim);
                } else {
                    rgb[i..i + 3].copy_from_slice(&fg);
                }
            }
        }
        let alpha = vec![255u8; w * h];
        let weights = compute_magic_wand_weights(
            &rgb,
            &alpha,
            w,
            h,
            &MagicWandParams {
                tool: "erase".into(),
                x: 0.2,
                y: 0.5,
                tolerance: 24.0,
                contiguous: true,
                anti_alias: true,
                respect_cutout: true,
                sample_avg: true,
                expand_px: 1.5,
                feather_px: 1.0,
                smart_unmix: true,
            },
        );
        // Dark-blue pocket interior fully erased
        assert!(weights[24 * w + 10] > 0.98);
        // Muddy dark-brown 60%-BG transition pixel gets partial fractional unmix weight (NOT stuck at 0.0!)
        let w_rim = weights[24 * w + 22];
        assert!(w_rim > 0.30 && w_rim < 0.98, "expected soft unmix weight on dark-brown rim, got {w_rim}");
        // Clean golden hair interior untouched
        assert!(weights[24 * w + 32] < 0.02);
    }

    #[test]
    fn quick_select_snaps_to_sharp_ink_edge() {
        let w = 64;
        let h = 64;
        let mut rgb = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                if x < 32 {
                    rgb[i..i + 3].copy_from_slice(&[20, 45, 90]); // dark blue BG
                } else {
                    rgb[i..i + 3].copy_from_slice(&[250, 220, 170]); // bright blonde hair
                }
            }
        }
        let (rect, weights) = compute_quick_select_weights(
            &rgb,
            w,
            h,
            &QuickSelectParams {
                tool: "erase".into(),
                points: vec![[0.2, 0.5], [0.25, 0.5]],
                radius_px: 6.0,
                edge_snap: 0.7,
                auto_enhance: true,
            },
        )
        .expect("quick select should produce ROI weights");

        let sample = |gx: usize, gy: usize| -> f32 {
            weights[(gy - rect.y) * rect.w + (gx - rect.x)]
        };
        assert!(sample(16, 32) > 0.85, "should select painted dark-blue region");
        assert!(sample(48, 32) < 0.1, "must stop cleanly at sharp hair boundary");
    }

    #[test]
    fn object_grabcut_isolates_synthetic_foreground_inside_box() {
        let w = 96;
        let h = 96;
        let mut rgb = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                let dx = x as f32 - 48.0;
                let dy = y as f32 - 48.0;
                if dx * dx + dy * dy <= 18.0 * 18.0 {
                    rgb[i..i + 3].copy_from_slice(&[245, 160, 40]); // bright orange prop
                } else {
                    rgb[i..i + 3].copy_from_slice(&[18, 35, 65]); // dark navy BG
                }
            }
        }
        let (rect, weights) = compute_object_grabcut_weights(
            &rgb,
            w,
            h,
            &ObjectSelectParams {
                tool: "keep".into(),
                shape: "box".into(),
                solver: "grabcut".into(),
                box_rect: Some([0.24, 0.24, 0.76, 0.76]),
                lasso_points: vec![],
            },
        )
        .expect("grabcut should succeed");

        let at = |gx: usize, gy: usize| -> f32 {
            weights[(gy - rect.y) * rect.w + (gx - rect.x)]
        };
        assert!(at(48, 48) > 0.85, "center of orange circle must be selected");
        assert!(at(25, 25) < 0.15, "navy corner inside box must be rejected as BG");
    }
}
