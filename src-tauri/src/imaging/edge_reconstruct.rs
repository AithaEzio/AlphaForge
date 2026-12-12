//! Stage-2 Pure-Rust Edge Reconstructor (<40 ms):
//! Solves Open BEN3's missing Stage-2 fusion network (DINOv3 16px patch bite marks,
//! wobbly curves, harsh >180 alpha cliffs, and ghost haze) without losing 1px hair wisps:
//!
//! 1. **Full-Res Linear-Light Dual-Scale Color Guided Matting** inside the uncertain edge band:
//!    - Fine scale (`r = 3, eps = 4e-5`): snaps onto 1px hair tips, eyelashes, drawstrings, ink lines.
//!    - Medium scale (`r = 6..12, eps = 2.5e-4`): heals 16px patch sawtooth bites on smooth curves.
//! 2. **Thin-Strand-Protected SDF Contour Anti-Jag**:
//!    - Separable Gaussian fairing on a local Chamfer SDF, gated OFF on thin wisps & sharp tips.
//! 3. **Gradient-Driven Sub-Pixel AA Floor**:
//!    - Converts harsh 1px `Δα > 180` cliffs into natural sub-pixel anti-aliasing.
//! 4. **Strict Lossless Subject Core Guarantee**:
//!    - Deep foreground core (`erode(alpha >= 0.98, 3)`) is NEVER modified.

use super::{
    edge_brushes::{chamfer_distance_transform, separable_gaussian_f32, sobel_grad_f32},
    guided_filter::box_blur_f32,
    history::DirtyRect,
    oklab::srgb_u8_to_linear,
    refine::morph_pass,
};
use rayon::prelude::*;

/// Solves a full-resolution 3x3 linear-light color guided filter restricted strictly to pixels
/// where `band_w[i] > 0.002`, keeping runtime <15 ms on 1080p-4K ROIs.
#[allow(clippy::too_many_arguments)]
fn guided_linear_band_f32(
    lin_r: &[f32],
    lin_g: &[f32],
    lin_b: &[f32],
    p: &[f32],
    band_w: &[f32],
    w: usize,
    h: usize,
    radius: usize,
    eps: f32,
) -> Vec<f32> {
    let n = w * h;
    if n == 0 || radius == 0 {
        return p.to_vec();
    }

    let mean_r = box_blur_f32(lin_r, w, h, radius);
    let mean_g = box_blur_f32(lin_g, w, h, radius);
    let mean_b = box_blur_f32(lin_b, w, h, radius);
    let mean_p = box_blur_f32(p, w, h, radius);

    let mul = |a: &[f32], b: &[f32]| -> Vec<f32> {
        a.par_iter().zip(b.par_iter()).map(|(&x, &y)| x * y).collect()
    };

    let mean_rp = box_blur_f32(&mul(lin_r, p), w, h, radius);
    let mean_gp = box_blur_f32(&mul(lin_g, p), w, h, radius);
    let mean_bp = box_blur_f32(&mul(lin_b, p), w, h, radius);

    let mean_rr = box_blur_f32(&mul(lin_r, lin_r), w, h, radius);
    let mean_rg = box_blur_f32(&mul(lin_r, lin_g), w, h, radius);
    let mean_rb = box_blur_f32(&mul(lin_r, lin_b), w, h, radius);
    let mean_gg = box_blur_f32(&mul(lin_g, lin_g), w, h, radius);
    let mean_gb = box_blur_f32(&mul(lin_g, lin_b), w, h, radius);
    let mean_bb = box_blur_f32(&mul(lin_b, lin_b), w, h, radius);

    let mut ar = vec![0.0f32; n];
    let mut ag = vec![0.0f32; n];
    let mut ab = vec![0.0f32; n];
    let mut b_coef = vec![0.0f32; n];

    ar.par_iter_mut()
        .zip(ag.par_iter_mut())
        .zip(ab.par_iter_mut())
        .zip(b_coef.par_iter_mut())
        .enumerate()
        .for_each(|(i, (((ar_i, ag_i), ab_i), bc_i))| {
            let mr = mean_r[i];
            let mg = mean_g[i];
            let mb = mean_b[i];
            let mp = mean_p[i];

            let rr = mean_rr[i] - mr * mr + eps;
            let rg = mean_rg[i] - mr * mg;
            let rb = mean_rb[i] - mr * mb;
            let gg = mean_gg[i] - mg * mg + eps;
            let gb = mean_gb[i] - mg * mb;
            let bb = mean_bb[i] - mb * mb + eps;

            let cr = mean_rp[i] - mr * mp;
            let cg = mean_gp[i] - mg * mp;
            let cb = mean_bp[i] - mb * mp;

            let c00 = gg * bb - gb * gb;
            let c01 = gb * rb - rg * bb;
            let c02 = rg * gb - gg * rb;
            let c11 = rr * bb - rb * rb;
            let c12 = rb * rg - rr * gb;
            let c22 = rr * gg - rg * rg;

            let det = rr * c00 + rg * c01 + rb * c02;
            if det.abs() > 1e-12 {
                let inv = 1.0 / det;
                let a0 = (c00 * cr + c01 * cg + c02 * cb) * inv;
                let a1 = (c01 * cr + c11 * cg + c12 * cb) * inv;
                let a2 = (c02 * cr + c12 * cg + c22 * cb) * inv;
                *ar_i = a0;
                *ag_i = a1;
                *ab_i = a2;
                *bc_i = mp - (a0 * mr + a1 * mg + a2 * mb);
            } else {
                *bc_i = mp;
            }
        });

    let mean_ar = box_blur_f32(&ar, w, h, radius);
    let mean_ag = box_blur_f32(&ag, w, h, radius);
    let mean_ab = box_blur_f32(&ab, w, h, radius);
    let mean_bc = box_blur_f32(&b_coef, w, h, radius);

    p.par_iter()
        .enumerate()
        .map(|(i, &pa)| {
            let bw = band_w[i];
            if bw <= 0.002 {
                return pa;
            }
            let guided =
                (mean_ar[i] * lin_r[i] + mean_ag[i] * lin_g[i] + mean_ab[i] * lin_b[i] + mean_bc[i])
                    .clamp(0.0, 1.0);
            pa * (1.0 - bw) + guided * bw
        })
        .collect()
}

fn find_boundary_roi(alpha: &[f32], grad_a: &[f32], w: usize, h: usize, pad: usize) -> Option<DirtyRect> {
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut found = false;
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let i = row + x;
            let a = alpha[i];
            if (a > 0.008 && a < 0.992) || grad_a[i] > 0.05 {
                found = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if !found {
        return None;
    }
    let x0 = min_x.saturating_sub(pad);
    let y0 = min_y.saturating_sub(pad);
    let x1 = (max_x + pad).min(w - 1);
    let y1 = (max_y + pad).min(h - 1);
    Some(DirtyRect {
        x: x0,
        y: y0,
        w: x1 - x0 + 1,
        h: y1 - y0 + 1,
    })
}

/// Runs Stage-2 Pure-Rust Edge Reconstruction on `alpha` (`0.0..=1.0`), preserving the eroded
/// `>= 0.98` foreground core strictly untouched.
pub fn reconstruct_edges_f32(
    rgb: &[u8],
    alpha: &[f32],
    w: usize,
    h: usize,
    edge_reconstruct: f32,
    detail_preserve: f32,
    anti_jag: f32,
) -> Vec<f32> {
    let rec = edge_reconstruct.clamp(0.0, 1.0);
    let detail = detail_preserve.clamp(0.0, 1.0);
    let jag = anti_jag.clamp(0.0, 1.0);
    let n = w * h;
    if (rec <= 0.001 && jag <= 0.001) || n == 0 || w < 12 || h < 12 || rgb.len() < n * 3 || alpha.len() < n {
        return alpha.to_vec();
    }

    let grad_full = sobel_grad_f32(alpha, w, h);
    let Some(roi) = find_boundary_roi(alpha, &grad_full, w, h, 24) else {
        return alpha.to_vec();
    };
    if roi.w < 12 || roi.h < 12 {
        return alpha.to_vec();
    }

    let rw = roi.w;
    let rh = roi.h;
    let rn = rw * rh;

    let mut r_alpha = vec![0.0f32; rn];
    let mut r_grad_a = vec![0.0f32; rn];
    let mut lin_r = vec![0.0f32; rn];
    let mut lin_g = vec![0.0f32; rn];
    let mut lin_b = vec![0.0f32; rn];
    let mut luma = vec![0.0f32; rn];

    for y in 0..rh {
        let gy = roi.y + y;
        let g_row = gy * w + roi.x;
        let r_row = y * rw;
        for x in 0..rw {
            let gi = g_row + x;
            let ri = r_row + x;
            r_alpha[ri] = alpha[gi];
            r_grad_a[ri] = grad_full[gi];
            let rr = srgb_u8_to_linear(rgb[gi * 3]);
            let gg = srgb_u8_to_linear(rgb[gi * 3 + 1]);
            let bb = srgb_u8_to_linear(rgb[gi * 3 + 2]);
            lin_r[ri] = rr;
            lin_g[ri] = gg;
            lin_b[ri] = bb;
            luma[ri] = 0.2126 * rr + 0.7152 * gg + 0.0722 * bb;
        }
    }

    // Lossless Interior Guard: eroded >=0.98 core stays 100% unmodified
    let opaque_bin: Vec<f32> = r_alpha.iter().map(|&a| if a >= 0.98 { 1.0 } else { 0.0 }).collect();
    let safe_core = morph_pass(&opaque_bin, rw, rh, 3, false);

    // Edge band for Stage A & B
    let band_seed: Vec<f32> = (0..rn)
        .map(|i| {
            if safe_core[i] > 0.5 {
                0.0
            } else if (r_alpha[i] > 0.01 && r_alpha[i] < 0.99) || r_grad_a[i] > 0.06 {
                1.0
            } else {
                0.0
            }
        })
        .collect();
    let band_w: Vec<f32> = box_blur_f32(&band_seed, rw, rh, 3)
        .into_iter()
        .enumerate()
        .map(|(i, v)| {
            if safe_core[i] > 0.5 {
                0.0
            } else {
                (v * 2.8).clamp(0.0, 1.0)
            }
        })
        .collect();

    // Thin-strand & fine-detail detector: distinguishes 1-4px hair wisps from broad sleeves
    let fg_strong: Vec<f32> = r_alpha.iter().map(|&a| if a >= 0.80 { 1.0 } else { 0.0 }).collect();
    let thick_core = box_blur_f32(&morph_pass(&fg_strong, rw, rh, 2, false), rw, rh, 2);
    let img_grad = sobel_grad_f32(&luma, rw, rh);

    let mut stage_a = r_alpha.clone();
    if rec > 0.001 {
        let fine = guided_linear_band_f32(&lin_r, &lin_g, &lin_b, &r_alpha, &band_w, rw, rh, 3, 4e-5);
        let r_med = ((w.max(h) as f32 / 1024.0) * 8.0).round().clamp(6.0, 12.0) as usize;
        let med = guided_linear_band_f32(&lin_r, &lin_g, &lin_b, &r_alpha, &band_w, rw, rh, r_med, 2.5e-4);

        stage_a
            .par_iter_mut()
            .enumerate()
            .for_each(|(i, dst)| {
                let bw = band_w[i];
                if bw <= 0.002 {
                    return;
                }
                let is_thin = if r_alpha[i] >= 0.14 && thick_core[i] < 0.25 { 1.0 } else { 0.0 };
                let crisp_edge = (img_grad[i] * 4.0).clamp(0.0, 1.0);
                let w_fine = (detail * (0.28 + 0.52 * is_thin + 0.20 * crisp_edge)).clamp(0.0, 1.0);
                let guided_mix = med[i] * (1.0 - w_fine) + fine[i] * w_fine;
                let mix = bw * rec;
                *dst = (*dst * (1.0 - mix) + guided_mix * mix).clamp(0.0, 1.0);
            });
    }

    // Stage B: Thin-Strand-Protected SDF Contour Anti-Jag
    let mut stage_b = stage_a.clone();
    if jag > 0.001 {
        let fg_half: Vec<bool> = stage_a.iter().map(|&a| a >= 0.5).collect();
        let (d_out, d_in) = chamfer_distance_transform(&fg_half, rw, rh);
        let sdf: Vec<f32> = (0..rn)
            .into_par_iter()
            .map(|i| {
                let sd = if fg_half[i] { d_in[i] - 0.5 } else { -(d_out[i] - 0.5) };
                sd.clamp(-12.0, 12.0)
            })
            .collect();
        let sigma_sdf = 0.70 + jag * 1.45;
        let sdf_smooth = separable_gaussian_f32(&sdf, rw, rh, sigma_sdf);
        let ramp = 0.90 + 0.80 * jag;

        stage_b
            .par_iter_mut()
            .enumerate()
            .for_each(|(i, dst)| {
                let bw = band_w[i];
                if bw <= 0.002 || safe_core[i] > 0.5 {
                    return;
                }
                let is_thin = if stage_a[i] >= 0.14 && thick_core[i] < 0.28 { 1.0 } else { 0.0 };
                // Protect fine hair tips/wisps (especially when hair & detail protect is high!)
                let protect = (is_thin * (0.45 + 0.55 * detail)).clamp(0.0, 0.96);
                let fair_w = bw * jag * 0.72 * (1.0 - protect);
                if fair_w <= 0.01 {
                    return;
                }
                let t = ((sdf_smooth[i] + ramp) / (2.0 * ramp)).clamp(0.0, 1.0);
                let a_sdf = t * t * (3.0 - 2.0 * t);
                *dst = (*dst * (1.0 - fair_w) + a_sdf * fair_w).clamp(0.0, 1.0);
            });
    }

    // Stage C: Gradient-Driven Sub-Pixel AA Floor (eliminates harsh Δα > 180 cliffs & spiky Laplacian steps)
    let aa_drive = (jag * 0.70 + rec * 0.40).clamp(0.0, 0.95);
    let mut stage_c = stage_b.clone();
    if aa_drive > 0.02 {
        let grad_b = sobel_grad_f32(&stage_b, rw, rh);
        let aa_soft = separable_gaussian_f32(&stage_b, rw, rh, 0.70 + 0.35 * jag);
        stage_c.par_chunks_mut(rw).enumerate().for_each(|(y, out_row)| {
            if y == 0 || y + 1 >= rh {
                return;
            }
            for (x, slot) in out_row.iter_mut().enumerate().take(rw - 1).skip(1) {
                let i = y * rw + x;
                if safe_core[i] > 0.5 || band_w[i] <= 0.002 {
                    continue;
                }
                let a_c = stage_b[i];
                let lap = (4.0 * a_c
                    - stage_b[i - 1]
                    - stage_b[i + 1]
                    - stage_b[i - rw]
                    - stage_b[i + rw])
                    .abs();
                let cliff = ((grad_b[i] - 0.34) / 0.45).clamp(0.0, 1.0);
                let spike = ((lap - 0.32) / 0.65).clamp(0.0, 1.0);
                let aa_amt = cliff.max(spike) * aa_drive;
                if aa_amt > 0.01 {
                    let is_thin = if a_c >= 0.14 && thick_core[i] < 0.25 { 1.0 } else { 0.0 };
                    let w_aa = (aa_amt * (1.0 - 0.35 * detail * is_thin)).clamp(0.0, 0.92);
                    *slot = (a_c * (1.0 - w_aa) + aa_soft[i] * w_aa).clamp(0.0, 1.0);
                }
            }
        });
    }

    // Stage D: Ghost-Haze & Outer-Tail Gate
    // Prevents Stage A/B/C from bleeding sub-threshold haze into empty background pixels
    // and strips floating alpha<=0.125 ghost halos while keeping fine hair wisps (alpha>=0.18).
    let mut stage_d = stage_c;
    if rec > 0.001 {
        let haze_floor = (0.04 + 0.09 * rec * (1.0 - 0.15 * detail)).clamp(0.0, 0.135);
        for y in 0..rh {
            let row = y * rw;
            let ym1 = y.saturating_sub(1) * rw;
            let yp1 = (y + 1).min(rh - 1) * rw;
            for x in 0..rw {
                let i = row + x;
                if safe_core[i] > 0.5 {
                    continue;
                }
                let xm1 = x.saturating_sub(1);
                let xp1 = (x + 1).min(rw - 1);
                let max_nbr_raw = r_alpha[row + xm1]
                    .max(r_alpha[row + xp1])
                    .max(r_alpha[ym1 + x])
                    .max(r_alpha[yp1 + x]);
                // Never invent alpha in empty background pixels away from strong foreground
                if r_alpha[i] < 0.05 && max_nbr_raw < 0.25 {
                    stage_d[i] = 0.0;
                    continue;
                }
                // Strip floating low-opacity ghost clouds outside real hair/edge contours
                let a = stage_d[i];
                if a > 0.0 && a < haze_floor {
                    stage_d[i] = 0.0;
                }
            }
        }
    }

    let mut out = alpha.to_vec();
    for y in 0..rh {
        let gi = (roi.y + y) * w + roi.x;
        let ri = y * rw;
        out[gi..gi + rw].copy_from_slice(&stage_d[ri..ri + rw]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imaging::{
        decode_image_bytes, defringe::composite_lossless_with_defringe, refine::refine_alpha_mask,
        RefinementSettings,
    };
    use std::{fs, path::PathBuf};

    fn edge_metrics(alpha: &[u8], w: usize, h: usize) -> (usize, usize, usize) {
        let mut harsh = 0usize;
        let mut jagged = 0usize;
        let mut haze = 0usize;
        for y in 1..h - 1 {
            let row = y * w;
            for x in 1..w - 1 {
                let i = row + x;
                let a = alpha[i] as i32;
                if a > 0 && a < 32 {
                    haze += 1;
                }
                let dx = (a - alpha[i + 1] as i32).abs();
                let dy = (a - alpha[i + w] as i32).abs();
                if dx > 180 {
                    harsh += 1;
                }
                if dy > 180 {
                    harsh += 1;
                }
                if (16..=240).contains(&a) {
                    let lap = (4 * a
                        - alpha[i - 1] as i32
                        - alpha[i + 1] as i32
                        - alpha[i - w] as i32
                        - alpha[i + w] as i32)
                        .abs();
                    if lap > 140 {
                        jagged += 1;
                    }
                }
            }
        }
        (harsh, jagged, haze)
    }

    #[test]
    fn real_ben3_ref_image_slashes_harsh_jagged_haze_while_keeping_core_bit_exact() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("Ref");
        let src_path = root.join("Test Image.png");
        let hf_path = root.join("Web HF output.png");
        if !src_path.is_file() || !hf_path.is_file() {
            return;
        }
        let src = decode_image_bytes(&fs::read(&src_path).unwrap()).unwrap();
        let hf_img = image::load_from_memory(&fs::read(&hf_path).unwrap()).unwrap().to_rgba8();
        let w = src.width as usize;
        let h = src.height as usize;
        assert_eq!((hf_img.width() as usize, hf_img.height() as usize), (w, h));
        let raw_alpha: Vec<u8> = hf_img.as_raw().as_chunks::<4>().0.iter().map(|p| p[3]).collect();

        let (raw_harsh, raw_jagged, raw_haze) = edge_metrics(&raw_alpha, w, h);

        let settings = RefinementSettings::default();
        let refined = refine_alpha_mask(&src.rgb, &raw_alpha, None, src.width, src.height, &settings);
        let (ref_harsh, ref_jagged, ref_haze) = edge_metrics(&refined, w, h);

        eprintln!(
            "BEN3 Edge Reconstruct metrics: harsh {raw_harsh}->{ref_harsh}, jagged {raw_jagged}->{ref_jagged}, haze {raw_haze}->{ref_haze}"
        );

        assert!(
            ref_harsh * 10 <= raw_harsh * 3,
            "Harsh cliffs should drop >=70%: raw={raw_harsh}, refined={ref_harsh}"
        );
        assert!(
            ref_jagged * 2 <= raw_jagged,
            "Jagged edge px should drop >=50%: raw={raw_jagged}, refined={ref_jagged}"
        );
        assert!(
            ref_haze * 5 <= raw_haze,
            "Ghost haze should drop >=80%: raw={raw_haze}, refined={ref_haze}"
        );

        // Deep foreground interior must remain 100% bit-exact verbatim!
        let rgba = composite_lossless_with_defringe(
            &src.rgb,
            &refined,
            w,
            h,
            settings.defringe_strength,
            settings.halo_killer,
        );
        let opaque: Vec<f32> = refined.iter().map(|&a| if a == 255 { 1.0 } else { 0.0 }).collect();
        let deep = morph_pass(&opaque, w, h, 3, false);
        let mut checked = 0usize;
        for i in 0..w * h {
            if deep[i] > 0.5 {
                assert_eq!(&rgba[i * 4..i * 4 + 3], &src.rgb[i * 3..i * 3 + 3]);
                assert_eq!(rgba[i * 4 + 3], 255);
                checked += 1;
            }
        }
        assert!(checked > 100_000);

        // Hair tip region (y=70..160) must keep >=92% of foreground mass (zero tip erosion!)
        let mut raw_hair_sum = 0u64;
        let mut ref_hair_sum = 0u64;
        for y in 70..160.min(h) {
            for x in 0..w {
                let i = y * w + x;
                raw_hair_sum += raw_alpha[i] as u64;
                ref_hair_sum += refined[i] as u64;
            }
        }
        assert!(
            ref_hair_sum * 100 >= raw_hair_sum * 92,
            "Hair tips lost too much coverage: raw={raw_hair_sum}, ref={ref_hair_sum}"
        );
    }
}
