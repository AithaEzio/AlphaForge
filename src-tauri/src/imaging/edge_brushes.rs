//! Pure-Rust Refine Studio finishing brushes & shared ROI geometry primitives:
//! 1. **Edge Blur / Soften Brush (`apply_soften_edge_brush`)**: Boundary-targeted separable
//!    Gaussian softener (solid interior stays 100% bit-exact!) + optional SDF Staircase AA.
//! 2. **Refine Edge / Hair Matte Brush (`apply_refine_edge_brush`)**: Photoshop Select & Mask–style
//!    8-ray Linear-RGB Shared Local Sampling Matting + 5×5 neighborhood consensus + ROI Guided Filter.
//! 3. **Defringe / Halo Killer Brush (`apply_defringe_brush`)**: Local Linear-RGB background
//!    unmix eraser with Auto / Seed / Swatch BG sampling + Discontiguous pocket support + Dark-Ink guard.
//! 4. **One-Click `apply_soften_cut_edges_global`**: Boundary-targeted AA on crisp manual-edit edges.

use super::{
    guided_filter::{box_blur_f32, fast_guided_filter_edge_band},
    history::DirtyRect,
    oklab::{
        compute_dual_space_ink_protect, linear_luma, linear_to_srgb_u8, rgb_u8_to_linear,
        srgb_u8_to_linear,
    },
    parse_hex_rgb,
    refine::morph_pass,
};
use rayon::prelude::*;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoftenEdgeParams {
    pub points: Vec<[f32; 2]>,
    pub radius_px: f32,
    pub softness_px: f32, // 0.6..=4.0 sigma
    pub strength: f32,    // 0.1..=1.0
    pub hardness: f32,    // 0.0..=1.0
    pub edge_only: bool,
    pub smooth_staircase: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefineEdgeParams {
    pub points: Vec<[f32; 2]>,
    pub radius_px: f32,
    pub strength: f32,      // 0.2..=1.0
    pub search_radius: u32, // 16..=64 px
    pub protect_ink: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DefringeBrushParams {
    pub points: Vec<[f32; 2]>,
    pub radius_px: f32,
    pub strength: f32,       // 0.1..=1.0
    pub sample_mode: String, // "auto" | "seed" | "swatch"
    pub target_hex: Option<String>,
    pub discontiguous: bool,
    pub protect_ink: bool,
}

/// Fast separable 1D Gaussian blur (`sigma` in pixels, kernel radius = `ceil(2.5 * sigma)`).
pub(crate) fn separable_gaussian_f32(src: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    let s = sigma.clamp(0.0, 12.0);
    if s < 0.25 || w == 0 || h == 0 {
        return src.to_vec();
    }
    let r = (s * 2.5).ceil().clamp(1.0, 24.0) as usize;
    let mut kernel = vec![0.0f32; r * 2 + 1];
    let inv_2s2 = 1.0 / (2.0 * s * s);
    let mut ksum = 0.0f32;
    for k in 0..=r {
        let v = (-((k * k) as f32) * inv_2s2).exp();
        kernel[r + k] = v;
        kernel[r - k] = v;
        ksum += if k == 0 { v } else { 2.0 * v };
    }
    for v in &mut kernel {
        *v /= ksum;
    }

    let mut tmp = vec![0.0f32; w * h];
    tmp.par_chunks_mut(w).enumerate().for_each(|(y, out_row)| {
        let row = &src[y * w..(y + 1) * w];
        for (x, dst) in out_row.iter_mut().enumerate() {
            let mut acc = 0.0f32;
            for (ki, &kv) in kernel.iter().enumerate() {
                let sx = (x as isize + ki as isize - r as isize).clamp(0, (w - 1) as isize) as usize;
                acc += row[sx] * kv;
            }
            *dst = acc;
        }
    });

    let mut dst = vec![0.0f32; w * h];
    dst.par_chunks_mut(w).enumerate().for_each(|(y, out_row)| {
        for (x, out_px) in out_row.iter_mut().enumerate() {
            let mut acc = 0.0f32;
            for (ki, &kv) in kernel.iter().enumerate() {
                let sy = (y as isize + ki as isize - r as isize).clamp(0, (h - 1) as isize) as usize;
                acc += tmp[sy * w + x] * kv;
            }
            *out_px = acc;
        }
    });
    dst
}

/// 2-pass Chamfer `(1.0, 1.4142)` Euclidean-approximating distance transform on an ROI.
/// Returns `(d_out, d_in)` where `d_out[i] == 0` inside `mask` and `d_in[i] == 0` outside `mask`.
pub(crate) fn chamfer_distance_transform(mask: &[bool], w: usize, h: usize) -> (Vec<f32>, Vec<f32>) {
    let run = |inside_is_zero: bool| -> Vec<f32> {
        let inf = (w + h) as f32 + 16.0;
        let mut d: Vec<f32> = mask
            .iter()
            .map(|&m| if m == inside_is_zero { 0.0 } else { inf })
            .collect();
        const DIAG: f32 = std::f32::consts::SQRT_2;
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let idx = row + x;
                let mut v = d[idx];
                if v == 0.0 {
                    continue;
                }
                if x > 0 {
                    v = v.min(d[idx - 1] + 1.0);
                }
                if y > 0 {
                    v = v.min(d[idx - w] + 1.0);
                    if x > 0 {
                        v = v.min(d[idx - w - 1] + DIAG);
                    }
                    if x + 1 < w {
                        v = v.min(d[idx - w + 1] + DIAG);
                    }
                }
                d[idx] = v;
            }
        }
        for y in (0..h).rev() {
            let row = y * w;
            for x in (0..w).rev() {
                let idx = row + x;
                let mut v = d[idx];
                if x + 1 < w {
                    v = v.min(d[idx + 1] + 1.0);
                }
                if y + 1 < h {
                    v = v.min(d[idx + w] + 1.0);
                    if x > 0 {
                        v = v.min(d[idx + w - 1] + DIAG);
                    }
                    if x + 1 < w {
                        v = v.min(d[idx + w + 1] + DIAG);
                    }
                }
                d[idx] = v;
            }
        }
        d
    };
    (run(true), run(false))
}

/// Rasterizes a brush stroke strictly inside its padded tight `DirtyRect` ROI (tiny RAM footprint!).
fn rasterize_stroke_roi(
    points: &[[f32; 2]],
    img_w: usize,
    img_h: usize,
    radius_px: f32,
    hardness: f32,
    extra_pad: usize,
) -> Option<(DirtyRect, Vec<f32>)> {
    if points.is_empty() || img_w == 0 || img_h == 0 {
        return None;
    }
    let r = radius_px.clamp(2.0, 240.0);
    let hard = hardness.clamp(0.0, 1.0);
    let pad = r.ceil() as usize + extra_pad;

    let mut min_x = img_w;
    let mut min_y = img_h;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut px_pts = Vec::with_capacity(points.len());
    for &[nx, ny] in points {
        let px = nx.clamp(0.0, 1.0) * (img_w - 1) as f32;
        let py = ny.clamp(0.0, 1.0) * (img_h - 1) as f32;
        px_pts.push((px, py));
        min_x = min_x.min((px.floor() as usize).saturating_sub(pad));
        min_y = min_y.min((py.floor() as usize).saturating_sub(pad));
        max_x = max_x.max(((px.ceil() as usize) + pad).min(img_w - 1));
        max_y = max_y.max(((py.ceil() as usize) + pad).min(img_h - 1));
    }

    let rect = DirtyRect {
        x: min_x,
        y: min_y,
        w: max_x - min_x + 1,
        h: max_y - min_y + 1,
    };
    let mut weights = vec![0.0f32; rect.w * rect.h];
    let step = (r * 0.25).max(1.0);

    for seg in px_pts.windows(2).chain(if px_pts.len() == 1 {
        Some(&px_pts[0..1])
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
            let bx0 = (cx - r).floor().max(0.0) as usize;
            let bx1 = (cx + r).ceil().min((rect.w - 1) as f32) as usize;
            let by0 = (cy - r).floor().max(0.0) as usize;
            let by1 = (cy + r).ceil().min((rect.h - 1) as f32) as usize;
            for py in by0..=by1 {
                let dy = py as f32 - cy;
                for px in bx0..=bx1 {
                    let dx = px as f32 - cx;
                    let d = dx.hypot(dy) / r;
                    if d > 1.0 {
                        continue;
                    }
                    let falloff = if d <= hard {
                        1.0
                    } else {
                        let te = (1.0 - d) / (1.0 - hard).max(0.001);
                        te * te * (3.0 - 2.0 * te)
                    };
                    let idx = py * rect.w + px;
                    if falloff > weights[idx] {
                        weights[idx] = falloff;
                    }
                }
            }
        }
    }
    Some((rect, weights))
}

#[inline]
pub(crate) fn sobel_grad_f32(a: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut g = vec![0.0f32; w * h];
    if w < 3 || h < 3 {
        return g;
    }
    for y in 1..h - 1 {
        let r0 = (y - 1) * w;
        let r1 = y * w;
        let r2 = (y + 1) * w;
        for x in 1..w - 1 {
            let gx = -a[r0 + x - 1] + a[r0 + x + 1] - 2.0 * a[r1 + x - 1] + 2.0 * a[r1 + x + 1]
                - a[r2 + x - 1]
                + a[r2 + x + 1];
            let gy = -a[r0 + x - 1] - 2.0 * a[r0 + x] - a[r0 + x + 1] + a[r2 + x - 1]
                + 2.0 * a[r2 + x]
                + a[r2 + x + 1];
            g[r1 + x] = (gx * 0.25).hypot(gy * 0.25);
        }
    }
    g
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Writes `a_target` blended by `blend_w` directly into `brush_delta` using exact base-referenced
/// solving (`delta[i] = round((a_final - a_base[i]) * 127)`), avoiding saturation dead zones.
fn commit_roi_alpha_to_delta(
    a_base: &[f32],
    delta: &mut [i8],
    img_w: usize,
    rect: DirtyRect,
    a_cur_roi: &[f32],
    a_target_roi: &[f32],
    blend_w_roi: &[f32],
) -> usize {
    let mut changed = 0usize;
    for ry in 0..rect.h {
        let g_row = (rect.y + ry) * img_w + rect.x;
        let r_row = ry * rect.w;
        for rx in 0..rect.w {
            let w = blend_w_roi[r_row + rx].clamp(0.0, 1.0);
            if w <= 0.002 {
                continue;
            }
            let gi = g_row + rx;
            let ri = r_row + rx;
            let a_final = (a_cur_roi[ri] + (a_target_roi[ri] - a_cur_roi[ri]) * w).clamp(0.0, 1.0);
            let next_d = ((a_final - a_base[gi]) * 127.0).round().clamp(-127.0, 127.0) as i8;
            if next_d != delta[gi] {
                delta[gi] = next_d;
                changed += 1;
            }
        }
    }
    changed
}

// ============================================================================
// 1. EDGE BLUR / SOFTEN BRUSH (Boundary-Targeted Gaussian + Optional SDF AA)
// ============================================================================

pub fn apply_soften_edge_brush(
    a_base: &[f32],
    delta: &mut [i8],
    img_w: usize,
    img_h: usize,
    params: &SoftenEdgeParams,
) -> usize {
    let sigma = params.softness_px.clamp(0.5, 4.5);
    let strength = params.strength.clamp(0.05, 1.0);
    let extra_pad = (sigma * 3.0).ceil() as usize + 4;
    let Some((rect, brush_w)) =
        rasterize_stroke_roi(&params.points, img_w, img_h, params.radius_px, params.hardness, extra_pad)
    else {
        return 0;
    };

    let rn = rect.w * rect.h;
    let mut a_cur = vec![0.0f32; rn];
    for ry in 0..rect.h {
        let g_row = (rect.y + ry) * img_w + rect.x;
        let r_row = ry * rect.w;
        for rx in 0..rect.w {
            let gi = g_row + rx;
            a_cur[r_row + rx] = (a_base[gi] + delta[gi] as f32 * (1.0 / 127.0)).clamp(0.0, 1.0);
        }
    }

    let grad = sobel_grad_f32(&a_cur, rect.w, rect.h);
    let mut target = separable_gaussian_f32(&a_cur, rect.w, rect.h, sigma);

    // Optional Smooth Staircase AA: straightens hard 1px diagonal Magic Wand bites via smoothed SDF
    if params.smooth_staircase {
        let bin: Vec<bool> = a_cur.iter().map(|&v| v >= 0.5).collect();
        let (d_out, d_in) = chamfer_distance_transform(&bin, rect.w, rect.h);
        let sdf: Vec<f32> = d_in.iter().zip(d_out.iter()).map(|(&i, &o)| i - o).collect();
        let sdf_smooth = separable_gaussian_f32(&sdf, rect.w, rect.h, (sigma * 0.9).max(1.0));
        let ramp_w = (sigma * 1.4).clamp(1.4, 3.5);
        for i in 0..rn {
            if grad[i] > 0.42 {
                let hard_w = ((grad[i] - 0.42) / 0.35).clamp(0.0, 1.0);
                let aa_val = smoothstep(-ramp_w * 0.5, ramp_w * 0.5, sdf_smooth[i]);
                target[i] = target[i] * (1.0 - hard_w) + aa_val * hard_w;
            }
        }
    }

    // Boundary-Targeted Guard: keeps solid interior pixels 100% bit-exact untouched!
    let blend_w: Vec<f32> = if params.edge_only {
        let raw_edge: Vec<f32> = grad.iter().map(|&g| if g > 0.03 { 1.0 } else { 0.0 }).collect();
        let band_r = (sigma.ceil() as usize).max(2);
        let guard = box_blur_f32(&raw_edge, rect.w, rect.h, band_r);
        brush_w
            .iter()
            .zip(guard.iter())
            .map(|(&bw, &g)| bw * strength * (g * 2.6).clamp(0.0, 1.0))
            .collect()
    } else {
        brush_w.iter().map(|&bw| bw * strength).collect()
    };

    commit_roi_alpha_to_delta(a_base, delta, img_w, rect, &a_cur, &target, &blend_w)
}

// ============================================================================
// 2. REFINE EDGE / HAIR MATTE BRUSH (8-Ray Linear-RGB Shared Sampling + Guided)
// ============================================================================

pub fn apply_refine_edge_brush(
    rgb: &[u8],
    a_base: &[f32],
    delta: &mut [i8],
    img_w: usize,
    img_h: usize,
    bg_swatches: &[String],
    params: &RefineEdgeParams,
) -> usize {
    let search_r = (params.search_radius as usize).clamp(16, 64);
    let strength = params.strength.clamp(0.15, 1.0);
    let Some((rect, brush_w)) =
        rasterize_stroke_roi(&params.points, img_w, img_h, params.radius_px, 0.35, search_r + 4)
    else {
        return 0;
    };

    let rw = rect.w;
    let rh = rect.h;
    let rn = rw * rh;

    let mut roi_rgb = vec![0u8; rn * 3];
    let mut roi_lin = vec![[0.0f32; 3]; rn];
    let mut a_cur = vec![0.0f32; rn];
    for ry in 0..rh {
        let g_row = (rect.y + ry) * img_w + rect.x;
        let r_row = ry * rw;
        roi_rgb[r_row * 3..(r_row + rw) * 3]
            .copy_from_slice(&rgb[g_row * 3..(g_row + rw) * 3]);
        for rx in 0..rw {
            let gi = g_row + rx;
            let ri = r_row + rx;
            a_cur[ri] = (a_base[gi] + delta[gi] as f32 * (1.0 / 127.0)).clamp(0.0, 1.0);
            roi_lin[ri] = rgb_u8_to_linear(roi_rgb[ri * 3], roi_rgb[ri * 3 + 1], roi_rgb[ri * 3 + 2]);
        }
    }

    // Build definite trimap outside painted Unknown region U
    let is_u: Vec<bool> = brush_w.iter().map(|&w| w > 0.05).collect();
    let fg_raw: Vec<f32> = (0..rn)
        .map(|i| if !is_u[i] && a_cur[i] >= 0.96 { 1.0 } else { 0.0 })
        .collect();
    let fg_erode2 = morph_pass(&fg_raw, rw, rh, 2, false);
    let fg_count2 = fg_erode2.iter().filter(|&&v| v > 0.5).count();
    let is_tf: Vec<bool> = if fg_count2 >= 16 {
        fg_erode2.into_iter().map(|v| v > 0.5).collect()
    } else {
        morph_pass(&fg_raw, rw, rh, 1, false)
            .into_iter()
            .map(|v| v > 0.5)
            .collect()
    };
    let is_tb: Vec<bool> = (0..rn).map(|i| !is_u[i] && a_cur[i] <= 0.04).collect();

    // Fallback global FG / BG samples inside ROI (or bg_swatches) if a ray misses
    let mut fallback_fg = [0.8f32, 0.7f32, 0.5f32];
    let mut fg_sum = [0.0f32; 3];
    let mut fg_cnt = 0.0f32;
    let mut bg_sum = [0.0f32; 3];
    let mut bg_cnt = 0.0f32;
    for i in 0..rn {
        if is_tf[i] {
            fg_sum[0] += roi_lin[i][0];
            fg_sum[1] += roi_lin[i][1];
            fg_sum[2] += roi_lin[i][2];
            fg_cnt += 1.0;
        } else if is_tb[i] {
            bg_sum[0] += roi_lin[i][0];
            bg_sum[1] += roi_lin[i][1];
            bg_sum[2] += roi_lin[i][2];
            bg_cnt += 1.0;
        }
    }
    if fg_cnt > 0.0 {
        fallback_fg = [fg_sum[0] / fg_cnt, fg_sum[1] / fg_cnt, fg_sum[2] / fg_cnt];
    }
    let fallback_bg = if bg_cnt > 0.0 {
        [bg_sum[0] / bg_cnt, bg_sum[1] / bg_cnt, bg_sum[2] / bg_cnt]
    } else if let Some(hex) = bg_swatches.first() {
        let c = parse_hex_rgb(hex);
        rgb_u8_to_linear(c[0], c[1], c[2])
    } else {
        [0.02, 0.04, 0.08]
    };

    const DIRS: [(isize, isize); 8] = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (-1, -1),
        (1, -1),
        (-1, 1),
    ];

    // Stage 1 + 2: 8-Ray Linear-RGB Shared Local Sampling on Unknown region U (Rayon-parallel!)
    let mut best_fg = vec![fallback_fg; rn];
    let mut best_bg = vec![fallback_bg; rn];
    let mut best_conf = vec![0.0f32; rn];
    let mut alpha_raw = a_cur.clone();

    struct RaySampleResult {
        idx: usize,
        fg: [f32; 3],
        bg: [f32; 3],
        alpha: f32,
        conf: f32,
    }

    let results: Vec<RaySampleResult> = (0..rn)
        .into_par_iter()
        .filter(|&i| is_u[i])
        .map(|idx| {
            let ux = (idx % rw) as isize;
            let uy = (idx / rw) as isize;
            let mut f_cands: Vec<([f32; 3], f32)> = Vec::with_capacity(9);
            let mut b_cands: Vec<([f32; 3], f32)> = Vec::with_capacity(9);

            for &(dx, dy) in &DIRS {
                let mut found_f = false;
                let mut found_b = false;
                for step in 1..=search_r as isize {
                    let nx = ux + dx * step;
                    let ny = uy + dy * step;
                    if nx < 0 || ny < 0 || nx >= rw as isize || ny >= rh as isize {
                        break;
                    }
                    let nidx = (ny as usize) * rw + (nx as usize);
                    if !found_f && is_tf[nidx] {
                        // Step 1px deeper if still inside T_F to avoid rim contamination
                        let dx2 = nx + dx;
                        let dy2 = ny + dy;
                        let sample_idx = if dx2 >= 0
                            && dy2 >= 0
                            && dx2 < rw as isize
                            && dy2 < rh as isize
                            && is_tf[(dy2 as usize) * rw + (dx2 as usize)]
                        {
                            (dy2 as usize) * rw + (dx2 as usize)
                        } else {
                            nidx
                        };
                        f_cands.push((roi_lin[sample_idx], step as f32));
                        found_f = true;
                    }
                    if !found_b && is_tb[nidx] {
                        b_cands.push((roi_lin[nidx], step as f32));
                        found_b = true;
                    }
                    if found_f && found_b {
                        break;
                    }
                }
            }
            if f_cands.is_empty() {
                f_cands.push((fallback_fg, search_r as f32));
            }
            if b_cands.is_empty() {
                b_cands.push((fallback_bg, search_r as f32));
            }

            let px = roi_lin[idx];
            let px_srgb = [
                roi_rgb[idx * 3] as f32 * (1.0 / 255.0),
                roi_rgb[idx * 3 + 1] as f32 * (1.0 / 255.0),
                roi_rgb[idx * 3 + 2] as f32 * (1.0 / 255.0),
            ];
            let inv_r = 1.0 / search_r as f32;

            let mut win_cost = f32::MAX;
            let mut win_f = f_cands[0].0;
            let mut win_b = b_cands[0].0;
            let mut win_a = a_cur[idx];
            let mut win_err = 1.0f32;
            let mut win_sep = 0.0f32;

            for &(f, df) in &f_cands {
                for &(b, db) in &b_cands {
                    let d = [f[0] - b[0], f[1] - b[1], f[2] - b[2]];
                    let d_sq = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                    if d_sq < 1e-4 {
                        continue;
                    }
                    let a_hat = (((px[0] - b[0]) * d[0]
                        + (px[1] - b[1]) * d[1]
                        + (px[2] - b[2]) * d[2])
                        / d_sq)
                        .clamp(0.0, 1.0);
                    let pred = [b[0] + a_hat * d[0], b[1] + a_hat * d[1], b[2] + a_hat * d[2]];
                    let e_lin = ((px[0] - pred[0]).powi(2)
                        + (px[1] - pred[1]).powi(2)
                        + (px[2] - pred[2]).powi(2))
                    .sqrt();
                    let cost = e_lin + 0.035 * (df + db) * inv_r;
                    if cost < win_cost {
                        win_cost = cost;
                        win_f = f;
                        win_b = b;
                        win_a = a_hat;
                        win_err = e_lin;
                        win_sep = d_sq.sqrt();
                    }
                }
            }

            // Dual-space check & dark-ink protection so authentic anime ink lines never dissolve
            let f_srgb = [
                linear_to_srgb_u8(win_f[0]) as f32 * (1.0 / 255.0),
                linear_to_srgb_u8(win_f[1]) as f32 * (1.0 / 255.0),
                linear_to_srgb_u8(win_f[2]) as f32 * (1.0 / 255.0),
            ];
            let b_srgb = [
                linear_to_srgb_u8(win_b[0]) as f32 * (1.0 / 255.0),
                linear_to_srgb_u8(win_b[1]) as f32 * (1.0 / 255.0),
                linear_to_srgb_u8(win_b[2]) as f32 * (1.0 / 255.0),
            ];
            let (_, ink_ok) = if params.protect_ink {
                compute_dual_space_ink_protect(px, win_f, win_b, px_srgb, f_srgb, b_srgb)
            } else {
                (0.0, 1.0)
            };

            let sep_w = smoothstep(0.03, 0.12, win_sep);
            let fit_w = (-(win_err * win_err) / (2.0 * 0.09 * 0.09)).exp();
            let conf = (fit_w * sep_w * ink_ok).clamp(0.0, 1.0);
            RaySampleResult {
                idx,
                fg: win_f,
                bg: win_b,
                alpha: win_a,
                conf,
            }
        })
        .collect();

    for r in results {
        best_fg[r.idx] = r.fg;
        best_bg[r.idx] = r.bg;
        best_conf[r.idx] = r.conf;
        alpha_raw[r.idx] = r.alpha;
    }

    // Stage 3: 5×5 Shared Neighborhood Consensus (eliminates salt-and-pepper noise!)
    let mut alpha_cons = a_cur.clone();
    for y in 0..rh {
        for x in 0..rw {
            let idx = y * rw + x;
            if !is_u[idx] {
                continue;
            }
            let px = roi_lin[idx];
            let y0 = y.saturating_sub(2);
            let y1 = (y + 2).min(rh - 1);
            let x0 = x.saturating_sub(2);
            let x1 = (x + 2).min(rw - 1);
            let mut sum_a = 0.0f32;
            let mut sum_w = 0.0f32;
            for ny in y0..=y1 {
                for nx in x0..=x1 {
                    let ni = ny * rw + nx;
                    let c = best_conf[ni];
                    if c < 0.05 {
                        continue;
                    }
                    let f = best_fg[ni];
                    let b = best_bg[ni];
                    let d = [f[0] - b[0], f[1] - b[1], f[2] - b[2]];
                    let d_sq = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                    if d_sq < 1e-4 {
                        continue;
                    }
                    let a_hat = (((px[0] - b[0]) * d[0]
                        + (px[1] - b[1]) * d[1]
                        + (px[2] - b[2]) * d[2])
                        / d_sq)
                        .clamp(0.0, 1.0);
                    let pred = [b[0] + a_hat * d[0], b[1] + a_hat * d[1], b[2] + a_hat * d[2]];
                    let err_sq = (px[0] - pred[0]).powi(2)
                        + (px[1] - pred[1]).powi(2)
                        + (px[2] - pred[2]).powi(2);
                    let w = c * (-err_sq / 0.008).exp();
                    sum_a += a_hat * w;
                    sum_w += w;
                }
            }
            if sum_w > 1e-4 {
                alpha_cons[idx] = (sum_a / sum_w).clamp(0.0, 1.0);
            } else {
                alpha_cons[idx] = alpha_raw[idx];
            }
        }
    }

    // Stage 4: ROI Color Fast Guided Filter polish (snaps hair wisps crisply to RGB lines!)
    let target = if rw >= 12 && rh >= 12 {
        fast_guided_filter_edge_band(&roi_rgb, &alpha_cons, rw, rh, 4, 1e-4)
    } else {
        alpha_cons
    };

    let blend_w: Vec<f32> = (0..rn)
        .map(|i| {
            if is_u[i] {
                brush_w[i] * strength * best_conf[i].max(0.25)
            } else {
                0.0
            }
        })
        .collect();

    commit_roi_alpha_to_delta(a_base, delta, img_w, rect, &a_cur, &target, &blend_w)
}

// ============================================================================
// 3. DEFRINGE / HALO KILLER BRUSH (Local Linear-RGB Background Unmix Eraser)
// ============================================================================

pub fn apply_defringe_brush(
    rgb: &[u8],
    a_base: &[f32],
    delta: &mut [i8],
    img_w: usize,
    img_h: usize,
    bg_swatches: &[String],
    params: &DefringeBrushParams,
) -> usize {
    let strength = params.strength.clamp(0.05, 1.0);
    let Some((rect, brush_w)) =
        rasterize_stroke_roi(&params.points, img_w, img_h, params.radius_px, 0.45, 16)
    else {
        return 0;
    };

    let rw = rect.w;
    let rh = rect.h;
    let rn = rw * rh;

    let mut roi_lin = [vec![0.0f32; rn], vec![0.0f32; rn], vec![0.0f32; rn]];
    let mut a_cur = vec![0.0f32; rn];
    let mut roi_rgb = vec![0u8; rn * 3];
    for ry in 0..rh {
        let g_row = (rect.y + ry) * img_w + rect.x;
        let r_row = ry * rw;
        roi_rgb[r_row * 3..(r_row + rw) * 3]
            .copy_from_slice(&rgb[g_row * 3..(g_row + rw) * 3]);
        for rx in 0..rw {
            let gi = g_row + rx;
            let ri = r_row + rx;
            a_cur[ri] = (a_base[gi] + delta[gi] as f32 * (1.0 / 127.0)).clamp(0.0, 1.0);
            roi_lin[0][ri] = srgb_u8_to_linear(roi_rgb[ri * 3]);
            roi_lin[1][ri] = srgb_u8_to_linear(roi_rgb[ri * 3 + 1]);
            roi_lin[2][ri] = srgb_u8_to_linear(roi_rgb[ri * 3 + 2]);
        }
    }

    // Local clean FG interior (erode(2) with thin-strand erode(1) fallback)
    let opaque_bin: Vec<f32> = a_cur.iter().map(|&a| if a >= 0.96 { 1.0 } else { 0.0 }).collect();
    let core_deep = morph_pass(&opaque_bin, rw, rh, 2, false);
    let core_thin = morph_pass(&opaque_bin, rw, rh, 1, false);
    let bg_bin: Vec<f32> = a_cur.iter().map(|&a| if a <= 0.06 { 1.0 } else { 0.0 }).collect();
    let edge_allowed: Option<Vec<f32>> = if !params.discontiguous {
        let trans_seed: Vec<f32> = a_cur.iter().map(|&a| if a < 0.95 { 1.0 } else { 0.0 }).collect();
        Some(morph_pass(&trans_seed, rw, rh, 4, true))
    } else {
        None
    };

    let r_loc = 7usize;
    let cd_w = box_blur_f32(&core_deep, rw, rh, r_loc);
    let ct_w = box_blur_f32(&core_thin, rw, rh, r_loc);
    let bg_w = box_blur_f32(&bg_bin, rw, rh, r_loc);

    let mut f_deep = [vec![0.0f32; rn], vec![0.0f32; rn], vec![0.0f32; rn]];
    let mut f_thin = [vec![0.0f32; rn], vec![0.0f32; rn], vec![0.0f32; rn]];
    let mut b_auto = [vec![0.0f32; rn], vec![0.0f32; rn], vec![0.0f32; rn]];
    for c in 0..3 {
        let fdn: Vec<f32> = roi_lin[c].iter().zip(core_deep.iter()).map(|(&v, &m)| v * m).collect();
        let ftn: Vec<f32> = roi_lin[c].iter().zip(core_thin.iter()).map(|(&v, &m)| v * m).collect();
        let bgn: Vec<f32> = roi_lin[c].iter().zip(bg_bin.iter()).map(|(&v, &m)| v * m).collect();
        let fdb = box_blur_f32(&fdn, rw, rh, r_loc);
        let ftb = box_blur_f32(&ftn, rw, rh, r_loc);
        let bgb = box_blur_f32(&bgn, rw, rh, r_loc);
        for i in 0..rn {
            f_deep[c][i] = if cd_w[i] > 1e-4 { fdb[i] / cd_w[i] } else { roi_lin[c][i] };
            f_thin[c][i] = if ct_w[i] > 1e-4 { ftb[i] / ct_w[i] } else { roi_lin[c][i] };
            b_auto[c][i] = if bg_w[i] > 1e-4 { bgb[i] / bg_w[i] } else { roi_lin[c][i] };
        }
    }

    // Determine explicit BG reference for "seed" or "swatch" sample modes
    let fixed_bg: Option<[f32; 3]> = if params.sample_mode == "swatch" {
        params
            .target_hex
            .as_deref()
            .or_else(|| bg_swatches.first().map(|s| s.as_str()))
            .map(|hex| {
                let c = parse_hex_rgb(hex);
                rgb_u8_to_linear(c[0], c[1], c[2])
            })
    } else if params.sample_mode == "seed" {
        let p0 = params.points[0];
        let sx = ((p0[0].clamp(0.0, 1.0) * (img_w - 1) as f32).round() as usize)
            .saturating_sub(rect.x)
            .min(rw - 1);
        let sy = ((p0[1].clamp(0.0, 1.0) * (img_h - 1) as f32).round() as usize)
            .saturating_sub(rect.y)
            .min(rh - 1);
        let si = sy * rw + sx;
        Some([roi_lin[0][si], roi_lin[1][si], roi_lin[2][si]])
    } else {
        None
    };

    let swatch_fallback = bg_swatches.first().map(|hex| {
        let c = parse_hex_rgb(hex);
        rgb_u8_to_linear(c[0], c[1], c[2])
    });

    let mut target = a_cur.clone();
    let mut blend_w = vec![0.0f32; rn];

    for i in 0..rn {
        let bw = brush_w[i];
        if bw <= 0.01 || a_cur[i] <= 0.01 {
            continue;
        }
        if let Some(ref allowed) = edge_allowed {
            if allowed[i] < 0.5 {
                continue;
            }
        }

        let fc = if cd_w[i] > 0.02 {
            [f_deep[0][i], f_deep[1][i], f_deep[2][i]]
        } else if ct_w[i] > 0.02 {
            [f_thin[0][i], f_thin[1][i], f_thin[2][i]]
        } else {
            continue;
        };

        let bg = if let Some(fb) = fixed_bg {
            fb
        } else if bg_w[i] > 0.02 {
            [b_auto[0][i], b_auto[1][i], b_auto[2][i]]
        } else if let Some(sf) = swatch_fallback {
            sf
        } else {
            continue;
        };

        let px = [roi_lin[0][i], roi_lin[1][i], roi_lin[2][i]];
        let i_srgb = [
            roi_rgb[i * 3] as f32 * (1.0 / 255.0),
            roi_rgb[i * 3 + 1] as f32 * (1.0 / 255.0),
            roi_rgb[i * 3 + 2] as f32 * (1.0 / 255.0),
        ];
        let f_srgb = [
            linear_to_srgb_u8(fc[0]) as f32 * (1.0 / 255.0),
            linear_to_srgb_u8(fc[1]) as f32 * (1.0 / 255.0),
            linear_to_srgb_u8(fc[2]) as f32 * (1.0 / 255.0),
        ];
        let b_srgb = [
            linear_to_srgb_u8(bg[0]) as f32 * (1.0 / 255.0),
            linear_to_srgb_u8(bg[1]) as f32 * (1.0 / 255.0),
            linear_to_srgb_u8(bg[2]) as f32 * (1.0 / 255.0),
        ];

        let (t_bg, ink_ok) = if params.protect_ink {
            compute_dual_space_ink_protect(px, fc, bg, i_srgb, f_srgb, b_srgb)
        } else {
            let (t, _) = super::oklab::project_color_segment(px, fc, bg);
            (t, 1.0)
        };

        // Also allow direct removal when pixel is very close to BG color (e.g., trapped dark-blue dot!)
        let d_bg = ((px[0] - bg[0]).powi(2) + (px[1] - bg[1]).powi(2) + (px[2] - bg[2]).powi(2)).sqrt();
        let d_fg = ((px[0] - fc[0]).powi(2) + (px[1] - fc[1]).powi(2) + (px[2] - fc[2]).powi(2)).sqrt();
        let direct_bg = if d_bg < 0.08 && d_bg < d_fg * 0.45 && linear_luma(px) <= linear_luma(bg) + 0.08 {
            1.0
        } else {
            0.0
        };

        let bg_frac = (t_bg * ink_ok).max(direct_bg);
        if bg_frac > 0.14 {
            let erase_amt = ((bg_frac - 0.12) / 0.88).clamp(0.0, 1.0);
            target[i] = (a_cur[i] * (1.0 - erase_amt)).clamp(0.0, 1.0);
            blend_w[i] = bw * strength;
        }
    }

    commit_roi_alpha_to_delta(a_base, delta, img_w, rect, &a_cur, &target, &blend_w)
}

// ============================================================================
// 4. ONE-CLICK "SOFTEN CUT EDGES" (Anti-Aliases All Crispy Manual Cuts)
// ============================================================================

/// Scans hard boundary pixels (`|∇α| > 0.48`) adjacent to manual edits (`brush_delta != 0`)
/// and applies a crisp 1.2 px boundary-targeted Gaussian anti-alias pass directly into `delta`.
pub fn apply_soften_cut_edges_global(
    a_base: &[f32],
    delta: &mut [i8],
    img_w: usize,
    img_h: usize,
) -> usize {
    let n = img_w * img_h;
    if n == 0 || a_base.len() != n || delta.len() != n {
        return 0;
    }

    // Restrict tightly to bounding box around non-zero delta edits (+6px pad) for blazing speed!
    let mut min_x = img_w;
    let mut min_y = img_h;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut any_delta = false;
    for y in 0..img_h {
        let row = y * img_w;
        for x in 0..img_w {
            if delta[row + x] != 0 {
                any_delta = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if !any_delta {
        return 0;
    }

    let rect = DirtyRect {
        x: min_x.saturating_sub(6),
        y: min_y.saturating_sub(6),
        w: (max_x + 6).min(img_w - 1) - min_x.saturating_sub(6) + 1,
        h: (max_y + 6).min(img_h - 1) - min_y.saturating_sub(6) + 1,
    };
    let rn = rect.w * rect.h;
    let mut a_cur = vec![0.0f32; rn];
    let mut edited_bin = vec![0.0f32; rn];
    for ry in 0..rect.h {
        let g_row = (rect.y + ry) * img_w + rect.x;
        let r_row = ry * rect.w;
        for rx in 0..rect.w {
            let gi = g_row + rx;
            let ri = r_row + rx;
            a_cur[ri] = (a_base[gi] + delta[gi] as f32 * (1.0 / 127.0)).clamp(0.0, 1.0);
            if delta[gi] != 0 {
                edited_bin[ri] = 1.0;
            }
        }
    }

    let near_edit = morph_pass(&edited_bin, rect.w, rect.h, 3, true);
    let grad = sobel_grad_f32(&a_cur, rect.w, rect.h);
    let hard_edge: Vec<f32> = (0..rn)
        .map(|i| if near_edit[i] > 0.5 && grad[i] > 0.45 { 1.0 } else { 0.0 })
        .collect();
    let guard = box_blur_f32(&hard_edge, rect.w, rect.h, 2);
    let blurred = separable_gaussian_f32(&a_cur, rect.w, rect.h, 1.2);
    let blend_w: Vec<f32> = guard.iter().map(|&g| (g * 2.4).clamp(0.0, 0.88)).collect();

    commit_roi_alpha_to_delta(a_base, delta, img_w, rect, &a_cur, &blurred, &blend_w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soften_edge_brush_smooths_hard_step_while_keeping_interior_bit_exact() {
        let w = 48;
        let h = 48;
        let mut a_base = vec![0.0f32; w * h];
        for y in 0..h {
            for x in 24..w {
                a_base[y * w + x] = 1.0;
            }
        }
        let mut delta = vec![0i8; w * h];
        let changed = apply_soften_edge_brush(
            &a_base,
            &mut delta,
            w,
            h,
            &SoftenEdgeParams {
                points: vec![[0.5, 0.5]],
                radius_px: 14.0,
                softness_px: 1.8,
                strength: 0.9,
                hardness: 0.6,
                edge_only: true,
                smooth_staircase: true,
            },
        );
        assert!(changed > 0);
        // Boundary pixel (24, 24) should become smoothly semi-transparent
        let edge_a = (a_base[24 * w + 24] + delta[24 * w + 24] as f32 / 127.0).clamp(0.0, 1.0);
        assert!(edge_a > 0.15 && edge_a < 0.92, "expected softened edge, got {edge_a}");
        // Deep interior pixel (34, 24) inside brush radius MUST stay 100% untouched!
        assert_eq!(delta[24 * w + 34], 0);
    }

    #[test]
    fn refine_edge_brush_recovers_fractional_alpha_on_blonde_navy_dark_rim() {
        let w = 48;
        let h = 48;
        let fg = [245u8, 200, 95];
        let bg = [18u8, 36, 68];
        let fg_lin = rgb_u8_to_linear(fg[0], fg[1], fg[2]);
        let bg_lin = rgb_u8_to_linear(bg[0], bg[1], bg[2]);
        // Exact 40% blonde hair / 60% dark navy linear blend (muddy brown rim!)
        let rim = [
            linear_to_srgb_u8(0.4 * fg_lin[0] + 0.6 * bg_lin[0]),
            linear_to_srgb_u8(0.4 * fg_lin[1] + 0.6 * bg_lin[1]),
            linear_to_srgb_u8(0.4 * fg_lin[2] + 0.6 * bg_lin[2]),
        ];

        let mut rgb = vec![0u8; w * h * 3];
        let mut a_base = vec![0.0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if x < 22 {
                    rgb[i * 3..i * 3 + 3].copy_from_slice(&bg);
                    a_base[i] = 0.0;
                } else if x < 25 {
                    // 3px muddy dark-brown rim mistakenly left at alpha = 1.0!
                    rgb[i * 3..i * 3 + 3].copy_from_slice(&rim);
                    a_base[i] = 1.0;
                } else {
                    rgb[i * 3..i * 3 + 3].copy_from_slice(&fg);
                    a_base[i] = 1.0;
                }
            }
        }
        let mut delta = vec![0i8; w * h];
        let changed = apply_refine_edge_brush(
            &rgb,
            &a_base,
            &mut delta,
            w,
            h,
            &[],
            &RefineEdgeParams {
                points: vec![[0.5, 0.5]],
                radius_px: 8.0,
                strength: 1.0,
                search_radius: 20,
                protect_ink: true,
            },
        );
        assert!(changed > 0);
        let rim_a = (a_base[24 * w + 23] + delta[24 * w + 23] as f32 / 127.0).clamp(0.0, 1.0);
        assert!(
            rim_a > 0.15 && rim_a < 0.72,
            "Refine Edge Brush should recover ~0.40 alpha on 40% hair rim: got {rim_a}"
        );
    }

    #[test]
    fn defringe_brush_attenuates_dark_navy_rim_without_eating_clean_hair() {
        let w = 48;
        let h = 48;
        let fg = [245u8, 200, 95];
        let bg = [18u8, 36, 68];
        let fg_lin = rgb_u8_to_linear(fg[0], fg[1], fg[2]);
        let bg_lin = rgb_u8_to_linear(bg[0], bg[1], bg[2]);
        let rim = [
            linear_to_srgb_u8(0.25 * fg_lin[0] + 0.75 * bg_lin[0]),
            linear_to_srgb_u8(0.25 * fg_lin[1] + 0.75 * bg_lin[1]),
            linear_to_srgb_u8(0.25 * fg_lin[2] + 0.75 * bg_lin[2]),
        ];

        let mut rgb = vec![0u8; w * h * 3];
        let mut a_base = vec![0.0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if x < 22 {
                    rgb[i * 3..i * 3 + 3].copy_from_slice(&bg);
                    a_base[i] = 0.0;
                } else if x < 25 {
                    rgb[i * 3..i * 3 + 3].copy_from_slice(&rim);
                    a_base[i] = 1.0;
                } else {
                    rgb[i * 3..i * 3 + 3].copy_from_slice(&fg);
                    a_base[i] = 1.0;
                }
            }
        }
        let mut delta = vec![0i8; w * h];
        apply_defringe_brush(
            &rgb,
            &a_base,
            &mut delta,
            w,
            h,
            &["#122444".into()],
            &DefringeBrushParams {
                points: vec![[0.5, 0.5]],
                radius_px: 10.0,
                strength: 1.0,
                sample_mode: "auto".into(),
                target_hex: None,
                discontiguous: true,
                protect_ink: true,
            },
        );
        let rim_a = (a_base[24 * w + 23] + delta[24 * w + 23] as f32 / 127.0).clamp(0.0, 1.0);
        let hair_a = (a_base[24 * w + 30] + delta[24 * w + 30] as f32 / 127.0).clamp(0.0, 1.0);
        assert!(rim_a < 0.45, "Defringe Brush should strongly attenuate 75%-navy rim: got {rim_a}");
        assert!(hair_a > 0.98, "Defringe Brush must NOT eat clean golden hair: got {hair_a}");
    }

    #[test]
    fn real_ref_test_image_edge_brushes_and_smart_wand_pipeline() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("Ref")
            .join("Test Image.png");
        if !path.exists() {
            return;
        }
        let bytes = std::fs::read(&path).expect("read Ref/Test Image.png");
        let dec = crate::imaging::decode_image_bytes(&bytes).expect("decode Ref/Test Image.png");
        let w = dec.width as usize;
        let h = dec.height as usize;

        // Build a simple realistic subject matte (center oval foreground) to exercise all 4 ops on real RGB
        let mut a_base = vec![0.0f32; w * h];
        for y in 0..h {
            let dy = (y as f32 / h as f32 - 0.5) / 0.42;
            for x in 0..w {
                let dx = (x as f32 / w as f32 - 0.5) / 0.30;
                if dx * dx + dy * dy <= 1.0 {
                    a_base[y * w + x] = 1.0;
                }
            }
        }
        let cur_u8: Vec<u8> = a_base.iter().map(|&v| (v * 255.0).round() as u8).collect();
        let swatches = crate::imaging::cleanup::detect_bg_swatches(&dec.rgb, &cur_u8, w, h, 3);
        let mut delta = vec![0i8; w * h];

        // 1. Upgraded Magic Wand with smart_unmix + expand + feather
        let wand_w = crate::imaging::selection::compute_magic_wand_weights(
            &dec.rgb,
            &cur_u8,
            w,
            h,
            &crate::imaging::selection::MagicWandParams {
                tool: "erase".into(),
                x: 0.25,
                y: 0.35,
                tolerance: 22.0,
                contiguous: true,
                anti_alias: true,
                respect_cutout: true,
                sample_avg: true,
                expand_px: 1.0,
                feather_px: 1.0,
                smart_unmix: true,
            },
        );
        crate::imaging::selection::apply_weights_to_delta(
            &mut delta,
            w,
            DirtyRect { x: 0, y: 0, w, h },
            &wand_w,
            true,
        );

        // 2. Soften Edge Brush on boundary
        let soften_changed = apply_soften_edge_brush(
            &a_base,
            &mut delta,
            w,
            h,
            &SoftenEdgeParams {
                points: vec![[0.20, 0.48], [0.22, 0.52]],
                radius_px: 24.0,
                softness_px: 1.4,
                strength: 0.8,
                hardness: 0.5,
                edge_only: true,
                smooth_staircase: true,
            },
        );
        assert!(soften_changed > 0);

        // 3. Refine Edge Brush on boundary
        apply_refine_edge_brush(
            &dec.rgb,
            &a_base,
            &mut delta,
            w,
            h,
            &swatches,
            &RefineEdgeParams {
                points: vec![[0.78, 0.45], [0.79, 0.50]],
                radius_px: 24.0,
                strength: 0.85,
                search_radius: 32,
                protect_ink: true,
            },
        );

        // 4. Defringe Brush on boundary
        apply_defringe_brush(
            &dec.rgb,
            &a_base,
            &mut delta,
            w,
            h,
            &swatches,
            &DefringeBrushParams {
                points: vec![[0.50, 0.08], [0.52, 0.10]],
                radius_px: 20.0,
                strength: 0.8,
                sample_mode: "auto".into(),
                target_hex: None,
                discontiguous: true,
                protect_ink: true,
            },
        );

        // 5. One-click Soften Cut Edges
        let _ = apply_soften_cut_edges_global(&a_base, &mut delta, w, h);

        // Deep center interior pixel (0.5, 0.5) must stay untouched (delta == 0)
        assert_eq!(delta[(h / 2) * w + (w / 2)], 0);
    }
}
