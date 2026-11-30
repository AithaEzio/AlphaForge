//! O(N) separable box filter and Edge-Band Color Fast Guided Filter (He & Sun 2015)
//! for snapping the 1024x1024 ToonOut matte cleanly onto crisp full-res anime ink lines.

use rayon::prelude::*;

/// O(N) separable sliding-window box filter (radius-independent complexity).
pub fn box_blur_f32(src: &[f32], width: usize, height: usize, radius: usize) -> Vec<f32> {
    if radius == 0 || width == 0 || height == 0 {
        return src.to_vec();
    }
    let mut temp = vec![0.0f32; width * height];
    let mut dst = vec![0.0f32; width * height];

    // Horizontal pass (parallel over rows)
    temp.par_chunks_mut(width)
        .enumerate()
        .for_each(|(y, out_row)| {
            let row = &src[y * width..(y + 1) * width];
            let r = radius.min(width.saturating_sub(1));
            let mut sum = 0.0f32;
            for &val in row.iter().take(r + 1) {
                sum += val;
            }
            let mut count = (r + 1) as f32;
            out_row[0] = sum / count;
            for x in 1..width {
                if x + r < width {
                    sum += row[x + r];
                    count += 1.0;
                }
                if x > r {
                    sum -= row[x - r - 1];
                    count -= 1.0;
                }
                out_row[x] = sum / count;
            }
        });

    // Vertical pass (parallel over column strips)
    let r = radius.min(height.saturating_sub(1));
    let strip = 64usize;
    let strips = width.div_ceil(strip);
    let cols: Vec<Vec<f32>> = (0..strips)
        .into_par_iter()
        .map(|s| {
            let x0 = s * strip;
            let x1 = (x0 + strip).min(width);
            let w_strip = x1 - x0;
            let mut block = vec![0.0f32; w_strip * height];
            let mut sums = vec![0.0f32; w_strip];
            for y in 0..=r {
                let row = &temp[y * width + x0..y * width + x1];
                for i in 0..w_strip {
                    sums[i] += row[i];
                }
            }
            let mut count = (r + 1) as f32;
            for i in 0..w_strip {
                block[i] = sums[i] / count;
            }
            for y in 1..height {
                if y + r < height {
                    let row = &temp[(y + r) * width + x0..(y + r) * width + x1];
                    for i in 0..w_strip {
                        sums[i] += row[i];
                    }
                    count += 1.0;
                }
                if y > r {
                    let row = &temp[(y - r - 1) * width + x0..(y - r - 1) * width + x1];
                    for i in 0..w_strip {
                        sums[i] -= row[i];
                    }
                    count -= 1.0;
                }
                let out_off = y * w_strip;
                for i in 0..w_strip {
                    block[out_off + i] = sums[i] / count;
                }
            }
            block
        })
        .collect();

    for (s, block) in cols.into_iter().enumerate() {
        let x0 = s * strip;
        let x1 = (x0 + strip).min(width);
        let w_strip = x1 - x0;
        for y in 0..height {
            dst[y * width + x0..y * width + x1]
                .copy_from_slice(&block[y * w_strip..(y + 1) * w_strip]);
        }
    }
    dst
}

fn bilinear_sample(src: &[f32], sw: usize, sh: usize, x: f32, y: f32) -> f32 {
    let x0 = (x.floor() as isize).clamp(0, sw as isize - 1) as usize;
    let y0 = (y.floor() as isize).clamp(0, sh as isize - 1) as usize;
    let x1 = (x0 + 1).min(sw - 1);
    let y1 = (y0 + 1).min(sh - 1);
    let fx = (x - x0 as f32).clamp(0.0, 1.0);
    let fy = (y - y0 as f32).clamp(0.0, 1.0);
    let v00 = src[y0 * sw + x0];
    let v10 = src[y0 * sw + x1];
    let v01 = src[y1 * sw + x0];
    let v11 = src[y1 * sw + x1];
    let top = v00 + (v10 - v00) * fx;
    let bot = v01 + (v11 - v01) * fx;
    top + (bot - top) * fy
}

/// Edge-band-restricted Color Fast Guided Filter.
/// Only refines pixels within a dilated band around the semi-transparent matte boundary so
/// opaque subject interiors (including dark internal anime ink lines) remain completely untouched.
pub fn fast_guided_filter_edge_band(
    rgb: &[u8],
    alpha_f32: &[f32],
    width: usize,
    height: usize,
    radius: usize,
    eps: f32,
) -> Vec<f32> {
    let n = width * height;
    if n == 0 || radius == 0 || rgb.len() < n * 3 {
        return alpha_f32.to_vec();
    }

    // Subsampling factor for fast guided filter
    let sub = if width.max(height) >= 2400 {
        4usize
    } else if width.max(height) >= 1200 {
        2usize
    } else {
        1usize
    };
    let sw = (width / sub).max(1);
    let sh = (height / sub).max(1);
    let sn = sw * sh;
    let r_sub = (radius / sub).max(2);

    let mut ir = vec![0.0f32; sn];
    let mut ig = vec![0.0f32; sn];
    let mut ib = vec![0.0f32; sn];
    let mut p = vec![0.0f32; sn];

    for sy in 0..sh {
        let y = (sy * sub).min(height - 1);
        for sx in 0..sw {
            let x = (sx * sub).min(width - 1);
            let idx = y * width + x;
            let sidx = sy * sw + sx;
            ir[sidx] = rgb[idx * 3] as f32 * (1.0 / 255.0);
            ig[sidx] = rgb[idx * 3 + 1] as f32 * (1.0 / 255.0);
            ib[sidx] = rgb[idx * 3 + 2] as f32 * (1.0 / 255.0);
            p[sidx] = alpha_f32[idx];
        }
    }

    let mean_r = box_blur_f32(&ir, sw, sh, r_sub);
    let mean_g = box_blur_f32(&ig, sw, sh, r_sub);
    let mean_b = box_blur_f32(&ib, sw, sh, r_sub);
    let mean_p = box_blur_f32(&p, sw, sh, r_sub);

    let mul = |a: &[f32], b: &[f32]| -> Vec<f32> {
        a.iter().zip(b.iter()).map(|(&x, &y)| x * y).collect()
    };

    let mean_rp = box_blur_f32(&mul(&ir, &p), sw, sh, r_sub);
    let mean_gp = box_blur_f32(&mul(&ig, &p), sw, sh, r_sub);
    let mean_bp = box_blur_f32(&mul(&ib, &p), sw, sh, r_sub);

    let mean_rr = box_blur_f32(&mul(&ir, &ir), sw, sh, r_sub);
    let mean_rg = box_blur_f32(&mul(&ir, &ig), sw, sh, r_sub);
    let mean_rb = box_blur_f32(&mul(&ir, &ib), sw, sh, r_sub);
    let mean_gg = box_blur_f32(&mul(&ig, &ig), sw, sh, r_sub);
    let mean_gb = box_blur_f32(&mul(&ig, &ib), sw, sh, r_sub);
    let mean_bb = box_blur_f32(&mul(&ib, &ib), sw, sh, r_sub);

    let mut ar = vec![0.0f32; sn];
    let mut ag = vec![0.0f32; sn];
    let mut ab = vec![0.0f32; sn];
    let mut b_coef = vec![0.0f32; sn];

    for i in 0..sn {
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

        // Symmetric 3x3 inverse via cofactors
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
            ar[i] = a0;
            ag[i] = a1;
            ab[i] = a2;
            b_coef[i] = mp - (a0 * mr + a1 * mg + a2 * mb);
        } else {
            b_coef[i] = mp;
        }
    }

    let mean_ar = box_blur_f32(&ar, sw, sh, r_sub);
    let mean_ag = box_blur_f32(&ag, sw, sh, r_sub);
    let mean_ab = box_blur_f32(&ab, sw, sh, r_sub);
    let mean_b_coef = box_blur_f32(&b_coef, sw, sh, r_sub);

    // Build smooth edge-band weight so interior solid pixels stay untouched
    let raw_edge: Vec<f32> = alpha_f32
        .iter()
        .map(|&a| if a > 0.015 && a < 0.985 { 1.0 } else { 0.0 })
        .collect();
    let band = box_blur_f32(&raw_edge, width, height, (radius / 2).max(2));

    let scale_x = if width > 1 { (sw - 1) as f32 / (width - 1) as f32 } else { 0.0 };
    let scale_y = if height > 1 { (sh - 1) as f32 / (height - 1) as f32 } else { 0.0 };

    let mut out = vec![0.0f32; n];
    out.par_chunks_mut(width).enumerate().for_each(|(y, row)| {
        let sy = y as f32 * scale_y;
        for (x, out_px) in row.iter_mut().enumerate() {
            let idx = y * width + x;
            let w = (band[idx] * 3.0).clamp(0.0, 1.0);
            if w <= 0.001 {
                *out_px = alpha_f32[idx];
                continue;
            }
            let sx = x as f32 * scale_x;
            let a0 = bilinear_sample(&mean_ar, sw, sh, sx, sy);
            let a1 = bilinear_sample(&mean_ag, sw, sh, sx, sy);
            let a2 = bilinear_sample(&mean_ab, sw, sh, sx, sy);
            let bv = bilinear_sample(&mean_b_coef, sw, sh, sx, sy);
            let r = rgb[idx * 3] as f32 * (1.0 / 255.0);
            let g = rgb[idx * 3 + 1] as f32 * (1.0 / 255.0);
            let b = rgb[idx * 3 + 2] as f32 * (1.0 / 255.0);
            let guided = (a0 * r + a1 * g + a2 * b + bv).clamp(0.0, 1.0);
            *out_px = alpha_f32[idx] * (1.0 - w) + guided * w;
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guided_filter_leaves_opaque_interior_unchanged() {
        let w = 32;
        let h = 32;
        let mut rgb = vec![240u8; w * h * 3];
        // Dark ink line right in the middle of the solid interior
        for x in 10..22 {
            let idx = 16 * w + x;
            rgb[idx * 3] = 10;
            rgb[idx * 3 + 1] = 10;
            rgb[idx * 3 + 2] = 10;
        }
        let alpha = vec![1.0f32; w * h];
        let out = fast_guided_filter_edge_band(&rgb, &alpha, w, h, 4, 1e-4);
        assert!(out.iter().all(|&a| (a - 1.0).abs() < 1e-6));
    }
}
