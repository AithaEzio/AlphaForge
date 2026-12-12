//! Adaptive inference orchestration:
//! - Exact single-pass Stretch / Letterbox with CatmullRom/Lanczos resampling
//! - Optional 2x Horizontal Flip Ensemble (Flip-TTA) in f32
//! - Global-Anchored HD Auto-Tile Matting (zero aspect distortion, Hann-window seams,
//!   eroded global boundary anchor so tiles never punch holes in solid interiors)
//! - Optional Dual-Model Hybrid Consensus Fusion (BEN3 pocket removal + ToonOut lineart).

use super::{
    edge_brushes::sobel_grad_f32,
    oklab::srgb_u8_to_linear,
    refine::{morph_pass, prepare_model_input, MODEL_RES},
    AspectMode, InferenceQuality,
};
use crate::engine::{ActiveDeviceInfo, DevicePreference, EngineManager, ModelId};
use rayon::prelude::*;

fn bilinear_upsample_f32(src: &[f32], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<f32> {
    if sw == dw && sh == dh {
        return src.to_vec();
    }
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 {
        return vec![0.0; dw * dh];
    }
    let sx_scale = if dw > 1 { (sw - 1) as f32 / (dw - 1) as f32 } else { 0.0 };
    let sy_scale = if dh > 1 { (sh - 1) as f32 / (dh - 1) as f32 } else { 0.0 };
    let mut dst = vec![0.0f32; dw * dh];
    dst.par_chunks_mut(dw).enumerate().for_each(|(y, row)| {
        let sy = (y as f32 * sy_scale).clamp(0.0, (sh - 1) as f32);
        let y0 = sy.floor() as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let fy = sy - y0 as f32;
        for (x, out) in row.iter_mut().enumerate() {
            let sx = (x as f32 * sx_scale).clamp(0.0, (sw - 1) as f32);
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(sw - 1);
            let fx = sx - x0 as f32;
            let v00 = src[y0 * sw + x0];
            let v10 = src[y0 * sw + x1];
            let v01 = src[y1 * sw + x0];
            let v11 = src[y1 * sw + x1];
            let top = v00 + (v10 - v00) * fx;
            let bot = v01 + (v11 - v01) * fx;
            *out = (top + (bot - top) * fy).clamp(0.0, 1.0);
        }
    });
    dst
}

fn flip_rgb_horizontal(rgb: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 3];
    out.par_chunks_mut(w * 3).enumerate().for_each(|(y, dst_row)| {
        let src_row = &rgb[y * w * 3..(y + 1) * w * 3];
        for x in 0..w {
            let sx = w - 1 - x;
            dst_row[x * 3..x * 3 + 3].copy_from_slice(&src_row[sx * 3..sx * 3 + 3]);
        }
    });
    out
}

fn flip_mask_horizontal_f32(mask: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, dst_row)| {
        let src_row = &mask[y * w..(y + 1) * w];
        for x in 0..w {
            dst_row[x] = src_row[w - 1 - x];
        }
    });
    out
}

fn restore_mask_f32(
    mask_1024: &[f32],
    letterbox: Option<super::refine::LetterboxRect>,
    target_w: u32,
    target_h: u32,
) -> Vec<f32> {
    if let Some(rect) = letterbox {
        let rw = rect.w as usize;
        let rh = rect.h as usize;
        let mut cropped = vec![0.0f32; rw * rh];
        for y in 0..rh {
            let src_off = (rect.y as usize + y) * (MODEL_RES as usize) + rect.x as usize;
            let dst_off = y * rw;
            cropped[dst_off..dst_off + rw].copy_from_slice(&mask_1024[src_off..src_off + rw]);
        }
        bilinear_upsample_f32(&cropped, rw, rh, target_w as usize, target_h as usize)
    } else {
        bilinear_upsample_f32(
            mask_1024,
            MODEL_RES as usize,
            MODEL_RES as usize,
            target_w as usize,
            target_h as usize,
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn infer_single_crop_f32(
    engine: &EngineManager,
    model: ModelId,
    rgb: &[u8],
    w: u32,
    h: u32,
    pref: DevicePreference,
    aspect_mode: AspectMode,
    flip_ensemble: bool,
) -> Result<(Vec<f32>, u64, ActiveDeviceInfo), String> {
    let (input_1024, letterbox) = prepare_model_input(rgb, w, h, aspect_mode)?;
    let (mask_1024, ms1, dev_info) =
        engine.predict_mask_f32(model, &input_1024, MODEL_RES, MODEL_RES, pref)?;
    let mut final_1024 = mask_1024;
    let mut total_ms = ms1;

    if flip_ensemble {
        let flipped_in = flip_rgb_horizontal(&input_1024, MODEL_RES as usize, MODEL_RES as usize);
        let (flipped_out, ms2, _) =
            engine.predict_mask_f32(model, &flipped_in, MODEL_RES, MODEL_RES, pref)?;
        total_ms += ms2;
        let unflipped = flip_mask_horizontal_f32(&flipped_out, MODEL_RES as usize, MODEL_RES as usize);
        for (a, b) in final_1024.iter_mut().zip(unflipped.iter()) {
            *a = 0.5 * (*a + *b);
        }
    }

    let restored = restore_mask_f32(&final_1024, letterbox, w, h);
    Ok((restored, total_ms, dev_info))
}

#[derive(Clone, Copy, Debug)]
struct SquareTile {
    x: usize,
    y: usize,
    size: usize,
}

fn compute_subject_square_tiles(
    img_w: usize,
    img_h: usize,
    min_x: usize,
    min_y: usize,
    max_x: usize,
    max_y: usize,
    max_tiles: usize,
) -> Vec<SquareTile> {
    let bw = (max_x - min_x + 1).max(1);
    let bh = (max_y - min_y + 1).max(1);
    let mut tile_size = bw.min(bh).min(img_w).min(img_h).max(512.min(img_w).min(img_h));

    // Grow tile_size gently if needed so grid fits inside `max_tiles`
    loop {
        let stride = ((tile_size as f32) * 0.72).round().max(1.0) as usize;
        let nx = if bw <= tile_size {
            1
        } else {
            (bw - tile_size).div_ceil(stride) + 1
        };
        let ny = if bh <= tile_size {
            1
        } else {
            (bh - tile_size).div_ceil(stride) + 1
        };
        if nx * ny <= max_tiles || tile_size >= img_w.min(img_h) {
            break;
        }
        tile_size = ((tile_size as f32) * 1.25).ceil() as usize;
        tile_size = tile_size.min(img_w).min(img_h);
    }

    let cx_box = (min_x + max_x) / 2;
    let cy_box = (min_y + max_y) / 2;

    let mut xs = if bw <= tile_size {
        vec![cx_box.saturating_sub(tile_size / 2).min(img_w - tile_size)]
    } else {
        let mut coords = Vec::new();
        let stride = ((tile_size as f32) * 0.72).round().max(1.0) as usize;
        let mut x = min_x;
        while x + tile_size < max_x + 1 {
            coords.push(x.min(img_w - tile_size));
            x += stride;
        }
        coords.push((max_x + 1).saturating_sub(tile_size).min(img_w - tile_size));
        coords.dedup();
        coords
    };

    let mut ys = if bh <= tile_size {
        vec![cy_box.saturating_sub(tile_size / 2).min(img_h - tile_size)]
    } else {
        let mut coords = Vec::new();
        let stride = ((tile_size as f32) * 0.72).round().max(1.0) as usize;
        let mut y = min_y;
        while y + tile_size < max_y + 1 {
            coords.push(y.min(img_h - tile_size));
            y += stride;
        }
        coords.push((max_y + 1).saturating_sub(tile_size).min(img_h - tile_size));
        coords.dedup();
        coords
    };

    xs.sort_unstable();
    xs.dedup();
    ys.sort_unstable();
    ys.dedup();

    let mut tiles = Vec::new();
    for y in ys {
        for &x in &xs {
            if tiles.len() < max_tiles {
                tiles.push(SquareTile {
                    x,
                    y,
                    size: tile_size,
                });
            }
        }
    }
    tiles
}

fn find_subject_box_padded(
    alpha: &[f32],
    w: usize,
    h: usize,
    thresh: f32,
    pad_frac: f32,
) -> Option<(usize, usize, usize, usize)> {
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut found = false;
    for y in 0..h {
        let row = &alpha[y * w..(y + 1) * w];
        for (x, &v) in row.iter().enumerate() {
            if v > thresh {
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
    let bw = max_x - min_x + 1;
    let bh = max_y - min_y + 1;
    let pad_x = ((bw as f32) * pad_frac).round() as usize;
    let pad_y = ((bh as f32) * pad_frac).round() as usize;
    Some((
        min_x.saturating_sub(pad_x),
        min_y.saturating_sub(pad_y),
        (max_x + pad_x).min(w - 1),
        (max_y + pad_y).min(h - 1),
    ))
}

/// Precomputed 1D raised-cosine (Hann) feather table for `[0..size]`, with interior plateau.
fn hann_1d_table(size: usize) -> Vec<f32> {
    if size <= 2 {
        return vec![1.0; size];
    }
    let border = ((size as f32) * 0.18).max(4.0);
    (0..size)
        .map(|i| {
            let d = (i as f32).min((size - 1 - i) as f32);
            if d >= border {
                1.0
            } else {
                0.5 * (1.0 - (std::f32::consts::PI * d / border).cos())
            }
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn infer_adaptive_single_model_f32(
    engine: &EngineManager,
    model: ModelId,
    rgb: &[u8],
    w: u32,
    h: u32,
    pref: DevicePreference,
    quality: InferenceQuality,
    aspect_mode: AspectMode,
    flip_ensemble: bool,
) -> Result<(Vec<f32>, u64, ActiveDeviceInfo), String> {
    let (global_alpha, mut total_ms, dev_info) =
        infer_single_crop_f32(engine, model, rgb, w, h, pref, aspect_mode, flip_ensemble)?;

    if quality == InferenceQuality::Standard {
        return Ok((global_alpha, total_ms, dev_info));
    }

    let wi = w as usize;
    let hi = h as usize;
    let Some((min_x, min_y, max_x, max_y)) = find_subject_box_padded(&global_alpha, wi, hi, 0.05, 0.08)
    else {
        return Ok((global_alpha, total_ms, dev_info));
    };

    let bw = max_x - min_x + 1;
    let bh = max_y - min_y + 1;
    let aspect = bw.max(bh) as f32 / bw.min(bh).max(1) as f32;
    let should_tile = quality == InferenceQuality::UltraTile
        || (bw.max(bh) > 1152 || aspect > 1.35);
    if !should_tile || wi.min(hi) < 512 {
        return Ok((global_alpha, total_ms, dev_info));
    }

    let max_tiles = if quality == InferenceQuality::UltraTile { 6 } else { 4 };
    let tiles = compute_subject_square_tiles(wi, hi, min_x, min_y, max_x, max_y, max_tiles);
    if tiles.is_empty() {
        return Ok((global_alpha, total_ms, dev_info));
    }

    let n = wi * hi;
    let mut tile_accum = vec![0.0f32; n];
    let mut weight_accum = vec![0.0f32; n];

    for tile in tiles {
        let mut crop_rgb = Vec::with_capacity(tile.size * tile.size * 3);
        for y in 0..tile.size {
            let off = ((tile.y + y) * wi + tile.x) * 3;
            crop_rgb.extend_from_slice(&rgb[off..off + tile.size * 3]);
        }
        // Tiles are exact 1:1 squares -> Stretch is zero aspect distortion!
        let (tile_alpha, ms_t, _) = infer_single_crop_f32(
            engine,
            model,
            &crop_rgb,
            tile.size as u32,
            tile.size as u32,
            pref,
            AspectMode::Stretch,
            flip_ensemble,
        )?;
        total_ms += ms_t;

        let w1d = hann_1d_table(tile.size);
        for (ly, &wy) in w1d.iter().enumerate() {
            let gy = tile.y + ly;
            let row_off = gy * wi + tile.x;
            let src_off = ly * tile.size;
            for (lx, &wx) in w1d.iter().enumerate() {
                let w_hann = (wx * wy).max(1e-3);
                tile_accum[row_off + lx] += tile_alpha[src_off + lx] * w_hann;
                weight_accum[row_off + lx] += w_hann;
            }
        }
    }

    // Global-Anchored Boundary Fusion: lock deep foreground interior and far background
    // using Pass 1 global topology so local tiles NEVER punch holes or hallucinate outside!
    let band_px = ((wi.max(hi) as f32) * 0.025).round().clamp(18.0, 48.0) as usize;
    let global_core_bin: Vec<f32> = global_alpha
        .iter()
        .map(|&a| if a > 0.98 { 1.0 } else { 0.0 })
        .collect();
    let global_bg_bin: Vec<f32> = global_alpha
        .iter()
        .map(|&a| if a < 0.02 { 1.0 } else { 0.0 })
        .collect();
    let safe_fg = morph_pass(&global_core_bin, wi, hi, band_px, false);
    let safe_bg = morph_pass(&global_bg_bin, wi, hi, band_px, false);

    let mut fused = vec![0.0f32; n];
    fused
        .par_iter_mut()
        .enumerate()
        .for_each(|(i, out)| {
            if safe_fg[i] > 0.5 {
                *out = 1.0;
            } else if safe_bg[i] > 0.5 || weight_accum[i] <= 1e-4 {
                *out = global_alpha[i];
            } else {
                *out = (tile_accum[i] / weight_accum[i]).clamp(0.0, 1.0);
            }
        });

    Ok((fused, total_ms, dev_info))
}

/// Topology-Gated Consensus Fusion between BEN3 (clean pockets) and ToonOut (sharp anime lineart).
fn fuse_hybrid_masks(
    rgb: &[u8],
    ben3: &[f32],
    toon: &[f32],
    w: usize,
    h: usize,
) -> Vec<f32> {
    let n = w * h;
    let luma: Vec<f32> = (0..n)
        .into_par_iter()
        .map(|i| {
            let r = srgb_u8_to_linear(rgb[i * 3]);
            let g = srgb_u8_to_linear(rgb[i * 3 + 1]);
            let b = srgb_u8_to_linear(rgb[i * 3 + 2]);
            0.2126 * r + 0.7152 * g + 0.0722 * b
        })
        .collect();
    let img_grad = sobel_grad_f32(&luma, w, h);
    let ben_grad = sobel_grad_f32(ben3, w, h);
    let toon_grad = sobel_grad_f32(toon, w, h);

    (0..n)
        .into_par_iter()
        .map(|i| {
            let b = ben3[i];
            let t = toon[i];
            // Suppress ToonOut trapped background pockets where BEN3 is confidently empty
            if b < 0.08 {
                return b.min(t);
            }
            if b > 0.96 && t > 0.92 {
                return b.max(t);
            }
            // Shared boundary: weight toward whichever model aligns tighter with local RGB edge
            let ig = img_grad[i].max(0.05);
            let align_b = (ben_grad[i] * ig).min(1.0);
            let align_t = (toon_grad[i] * ig).min(1.0);
            let wb = 0.60 + 0.40 * align_b;
            let wt = 0.40 + 0.40 * align_t;
            ((b * wb + t * wt) / (wb + wt)).clamp(0.0, 1.0)
        })
        .collect()
}

/// Runs the active AI model with Adaptive HD Auto-Tile Matting, optional 2x Flip Ensemble,
/// and optional BEN3+ToonOut Hybrid Consensus Fusion, returning the full-resolution `u8` matte.
#[allow(clippy::too_many_arguments)]
pub fn predict_mask_adaptive(
    engine: &EngineManager,
    model: ModelId,
    rgb: &[u8],
    w: u32,
    h: u32,
    pref: DevicePreference,
    quality: InferenceQuality,
    aspect_mode: AspectMode,
    flip_ensemble: bool,
) -> Result<(Vec<u8>, u64, ActiveDeviceInfo), String> {
    let (alpha_f32, elapsed_ms, device_info) = if model == ModelId::Hybrid {
        if engine.ort_dll_path().is_none() || !engine.model_file_path(ModelId::Ben3Fp32).is_file() {
            return Err(
                "Hybrid Fuse requires BEN3 FP32 (ONNX Runtime) and ToonOut (vision.cpp) installed in Settings → Engine."
                    .to_owned(),
            );
        }
        let (ben_a, ms_b, info_b) = infer_adaptive_single_model_f32(
            engine,
            ModelId::Ben3Fp32,
            rgb,
            w,
            h,
            pref,
            quality,
            aspect_mode,
            flip_ensemble,
        )?;
        let (toon_a, ms_t, _) = infer_adaptive_single_model_f32(
            engine,
            ModelId::ToonOut,
            rgb,
            w,
            h,
            pref,
            quality,
            aspect_mode,
            flip_ensemble,
        )?;
        let fused = fuse_hybrid_masks(rgb, &ben_a, &toon_a, w as usize, h as usize);
        (
            fused,
            ms_b + ms_t,
            ActiveDeviceInfo {
                backend: format!("Hybrid ({})", info_b.backend),
                name: format!("BEN3 + ToonOut · {}", info_b.name),
                description: "Topology-gated BEN3 + ToonOut fusion".into(),
                is_gpu: info_b.is_gpu,
            },
        )
    } else {
        infer_adaptive_single_model_f32(
            engine,
            model,
            rgb,
            w,
            h,
            pref,
            quality,
            aspect_mode,
            flip_ensemble,
        )?
    };

    let mask_u8 = alpha_f32
        .into_par_iter()
        .map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
        .collect();
    Ok((mask_u8, elapsed_ms, device_info))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hann_tile_stitching_has_zero_seam_error_on_uniform_field() {
        let w = 1080usize;
        let h = 1920usize;
        let tiles = compute_subject_square_tiles(w, h, 80, 100, 980, 1820, 4);
        assert!(tiles.len() >= 2 && tiles.len() <= 4);

        let mut acc = vec![0.0f32; w * h];
        let mut wsum = vec![0.0f32; w * h];
        for t in tiles {
            let w1d = hann_1d_table(t.size);
            for (ly, &wy) in w1d.iter().enumerate() {
                for (lx, &wx) in w1d.iter().enumerate() {
                    let wh = (wx * wy).max(1e-3);
                    acc[(t.y + ly) * w + (t.x + lx)] += 0.75 * wh;
                    wsum[(t.y + ly) * w + (t.x + lx)] += wh;
                }
            }
        }
        for i in 0..w * h {
            if wsum[i] > 1e-4 {
                assert!((acc[i] / wsum[i] - 0.75).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn horizontal_flip_round_trip_is_exact() {
        let rgb = vec![10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120];
        let fl = flip_rgb_horizontal(&rgb, 2, 2);
        let back = flip_rgb_horizontal(&fl, 2, 2);
        assert_eq!(back, rgb);
    }
}
