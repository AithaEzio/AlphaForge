//! SIMD image resizing, Stretch/Letterbox model input prep, non-destructive mask
//! refinement (Shift Edge, Feather, Smooth, Contrast, Brush delta), Auto-Crop + Margin,
//! Background replacement, and Sticker Outline.

use super::{
    cleanup::remove_small_islands_f32,
    defringe::composite_lossless_with_defringe,
    edge_reconstruct::reconstruct_edges_f32,
    guided_filter::{box_blur_f32, fast_guided_filter_edge_band},
    oklab::{compute_dual_space_ink_protect, linear_to_srgb_u8, srgb_u8_to_linear},
    parse_hex_rgb, AspectMode, BackgroundKind, FramingSettings, MarginUnit, RefinementSettings,
};
use fast_image_resize::{
    images::Image as FirImage, FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer,
};
use rayon::prelude::*;
use serde::Serialize;

pub const MODEL_RES: u32 = 1024;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CropRect {
    pub min_x: u32,
    pub min_y: u32,
    pub crop_w: u32,
    pub crop_h: u32,
    pub pad: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct LetterboxRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

pub fn resize_rgb(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Result<Vec<u8>, String> {
    if sw == dw && sh == dh {
        return Ok(src.to_vec());
    }
    let src_img = FirImage::from_vec_u8(sw, sh, src.to_vec(), PixelType::U8x3)
        .map_err(|e| format!("Resize source error: {e}"))?;
    let mut dst_img = FirImage::new(dw, dh, PixelType::U8x3);
    let mut resizer = Resizer::new();
    let opts = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom));
    resizer
        .resize(&src_img, &mut dst_img, &opts)
        .map_err(|e| format!("RGB resize failed: {e}"))?;
    Ok(dst_img.into_vec())
}

pub fn resize_alpha(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Result<Vec<u8>, String> {
    if sw == dw && sh == dh {
        return Ok(src.to_vec());
    }
    let src_img = FirImage::from_vec_u8(sw, sh, src.to_vec(), PixelType::U8)
        .map_err(|e| format!("Mask resize source error: {e}"))?;
    let mut dst_img = FirImage::new(dw, dh, PixelType::U8);
    let mut resizer = Resizer::new();
    let opts = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom));
    resizer
        .resize(&src_img, &mut dst_img, &opts)
        .map_err(|e| format!("Mask resize failed: {e}"))?;
    Ok(dst_img.into_vec())
}

/// Generates a compact RGB buffer fitted within `max_dim` (returns original if already within bounds).
pub fn make_thumbnail_rgb(rgb: &[u8], w: u32, h: u32, max_dim: u32) -> Result<(Vec<u8>, u32, u32), String> {
    if w <= max_dim && h <= max_dim {
        return Ok((rgb.to_vec(), w, h));
    }
    let scale = max_dim as f32 / w.max(h) as f32;
    let dw = ((w as f32 * scale).round() as u32).max(1);
    let dh = ((h as f32 * scale).round() as u32).max(1);
    let resized = resize_rgb(rgb, w, h, dw, dh)?;
    Ok((resized, dw, dh))
}

/// Resizes an RGBA8 buffer proportionally so `max(w, h) <= max_dim` for viewport previews.
pub fn fit_rgba_max_dim(rgba: &[u8], w: u32, h: u32, max_dim: u32) -> Result<(Vec<u8>, u32, u32), String> {
    if w <= max_dim && h <= max_dim {
        return Ok((rgba.to_vec(), w, h));
    }
    let scale = max_dim as f32 / w.max(h) as f32;
    let dw = ((w as f32 * scale).round() as u32).max(1);
    let dh = ((h as f32 * scale).round() as u32).max(1);
    let src_img = FirImage::from_vec_u8(w, h, rgba.to_vec(), PixelType::U8x4)
        .map_err(|e| format!("Preview RGBA source error: {e}"))?;
    let mut dst_img = FirImage::new(dw, dh, PixelType::U8x4);
    let mut resizer = Resizer::new();
    let opts = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom));
    resizer
        .resize(&src_img, &mut dst_img, &opts)
        .map_err(|e| format!("Preview RGBA resize failed: {e}"))?;
    Ok((dst_img.into_vec(), dw, dh))
}

/// Resizes an 8-bit grayscale mask proportionally so `max(w, h) <= max_dim`.
pub fn fit_alpha_max_dim(alpha: &[u8], w: u32, h: u32, max_dim: u32) -> Result<(Vec<u8>, u32, u32), String> {
    if w <= max_dim && h <= max_dim {
        return Ok((alpha.to_vec(), w, h));
    }
    let scale = max_dim as f32 / w.max(h) as f32;
    let dw = ((w as f32 * scale).round() as u32).max(1);
    let dh = ((h as f32 * scale).round() as u32).max(1);
    let resized = resize_alpha(alpha, w, h, dw, dh)?;
    Ok((resized, dw, dh))
}

/// Prepares a 1024x1024 RGB input tensor for ToonOut (Stretch default or Letterbox with edge-replicate padding).
pub fn prepare_model_input(
    rgb: &[u8],
    width: u32,
    height: u32,
    aspect_mode: AspectMode,
) -> Result<(Vec<u8>, Option<LetterboxRect>), String> {
    match aspect_mode {
        AspectMode::Stretch => {
            let resized = resize_rgb(rgb, width, height, MODEL_RES, MODEL_RES)?;
            Ok((resized, None))
        }
        AspectMode::Letterbox => {
            let scale = MODEL_RES as f32 / width.max(height) as f32;
            let rw = ((width as f32 * scale).round() as u32).clamp(1, MODEL_RES);
            let rh = ((height as f32 * scale).round() as u32).clamp(1, MODEL_RES);
            let x0 = (MODEL_RES - rw) / 2;
            let y0 = (MODEL_RES - rh) / 2;
            let inner = resize_rgb(rgb, width, height, rw, rh)?;
            let mut canvas = vec![0u8; (MODEL_RES * MODEL_RES * 3) as usize];
            // Edge-replicate padding prevents artificial black border transitions
            for y in 0..MODEL_RES {
                let sy = y.saturating_sub(y0).min(rh - 1);
                for x in 0..MODEL_RES {
                    let sx = x.saturating_sub(x0).min(rw - 1);
                    let src_i = ((sy * rw + sx) * 3) as usize;
                    let dst_i = ((y * MODEL_RES + x) * 3) as usize;
                    canvas[dst_i..dst_i + 3].copy_from_slice(&inner[src_i..src_i + 3]);
                }
            }
            Ok((
                canvas,
                Some(LetterboxRect {
                    x: x0,
                    y: y0,
                    w: rw,
                    h: rh,
                }),
            ))
        }
    }
}

/// Unpads (if Letterbox) and upsamples the 1024x1024 ToonOut mask back to native `(width, height)`.
pub fn restore_raw_mask(
    mask_1024: &[u8],
    letterbox: Option<LetterboxRect>,
    target_w: u32,
    target_h: u32,
) -> Result<Vec<u8>, String> {
    if let Some(rect) = letterbox {
        let mut cropped = vec![0u8; (rect.w * rect.h) as usize];
        for y in 0..rect.h {
            let src_off = ((rect.y + y) * MODEL_RES + rect.x) as usize;
            let dst_off = (y * rect.w) as usize;
            cropped[dst_off..dst_off + rect.w as usize]
                .copy_from_slice(&mask_1024[src_off..src_off + rect.w as usize]);
        }
        resize_alpha(&cropped, rect.w, rect.h, target_w, target_h)
    } else {
        resize_alpha(mask_1024, MODEL_RES, MODEL_RES, target_w, target_h)
    }
}

/// Separable min/max morphological pass (erode when `dilate == false`, dilate when `true`).
pub(crate) fn morph_pass(src: &[f32], w: usize, h: usize, radius: usize, dilate: bool) -> Vec<f32> {
    if radius == 0 || w == 0 || h == 0 {
        return src.to_vec();
    }
    let mut temp = vec![0.0f32; w * h];
    temp.par_chunks_mut(w).enumerate().for_each(|(y, out_row)| {
        let row = &src[y * w..(y + 1) * w];
        for (x, dst_px) in out_row.iter_mut().enumerate() {
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius).min(w - 1);
            let mut acc = row[x0];
            for &v in &row[x0 + 1..=x1] {
                acc = if dilate { acc.max(v) } else { acc.min(v) };
            }
            *dst_px = acc;
        }
    });

    let mut dst = vec![0.0f32; w * h];
    dst.par_chunks_mut(w).enumerate().for_each(|(y, out_row)| {
        let y0 = y.saturating_sub(radius);
        let y1 = (y + radius).min(h - 1);
        for (x, dst_px) in out_row.iter_mut().enumerate() {
            let mut acc = temp[y0 * w + x];
            for yy in y0 + 1..=y1 {
                let v = temp[yy * w + x];
                acc = if dilate { acc.max(v) } else { acc.min(v) };
            }
            *dst_px = acc;
        }
    });
    dst
}

/// Linear-Light RGB color-aware outer-ring edge choke: runs AFTER `brush_delta` with a
/// Manual-Keep Shield (skipping explicit user Keep pixels `delta[i] > 10`) so it cleanly
/// trims dark-brown/colored rims clinging to Magic Wand Erase pockets as well as ToonOut edges!
fn smart_color_choke_f32(
    rgb: &[u8],
    a: &mut [f32],
    brush_delta: Option<&[i8]>,
    w: usize,
    h: usize,
    strength: f32,
) {
    let choke = strength.clamp(0.0, 1.0);
    if choke <= 0.001 || w < 6 || h < 6 {
        return;
    }
    let n = w * h;
    let core_bin: Vec<f32> = a.iter().map(|&v| if v >= 0.96 { 1.0 } else { 0.0 }).collect();
    let core_deep = morph_pass(&core_bin, w, h, 2, false);
    let core_thin = morph_pass(&core_bin, w, h, 1, false);
    let bg_bin: Vec<f32> = a.iter().map(|&v| if v <= 0.04 { 1.0 } else { 0.0 }).collect();
    let near_bg = morph_pass(&bg_bin, w, h, 3, true);

    let r = ((w.max(h) as f32 / 1024.0) * 6.0).round().clamp(4.0, 12.0) as usize;
    let core_deep_w = box_blur_f32(&core_deep, w, h, r);
    let core_thin_w = box_blur_f32(&core_thin, w, h, r);
    let bg_w = box_blur_f32(&bg_bin, w, h, r);

    let mut img_lin = [vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n]];
    for i in 0..n {
        img_lin[0][i] = srgb_u8_to_linear(rgb[i * 3]);
        img_lin[1][i] = srgb_u8_to_linear(rgb[i * 3 + 1]);
        img_lin[2][i] = srgb_u8_to_linear(rgb[i * 3 + 2]);
    }

    let mut f_deep = [vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n]];
    let mut f_thin = [vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n]];
    let mut b_lin = [vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n]];
    for c in 0..3 {
        let fd_num: Vec<f32> = img_lin[c].iter().zip(core_deep.iter()).map(|(&v, &m)| v * m).collect();
        let ft_num: Vec<f32> = img_lin[c].iter().zip(core_thin.iter()).map(|(&v, &m)| v * m).collect();
        let bg_num: Vec<f32> = img_lin[c].iter().zip(bg_bin.iter()).map(|(&v, &m)| v * m).collect();
        let fdb = box_blur_f32(&fd_num, w, h, r);
        let ftb = box_blur_f32(&ft_num, w, h, r);
        let bgb = box_blur_f32(&bg_num, w, h, r);
        for i in 0..n {
            f_deep[c][i] = if core_deep_w[i] > 1e-4 { fdb[i] / core_deep_w[i] } else { img_lin[c][i] };
            f_thin[c][i] = if core_thin_w[i] > 1e-4 { ftb[i] / core_thin_w[i] } else { img_lin[c][i] };
            b_lin[c][i] = if bg_w[i] > 1e-4 { bgb[i] / bg_w[i] } else { img_lin[c][i] };
        }
    }

    a.par_iter_mut().enumerate().for_each(|(i, alpha_slot)| {
        let cur_a = *alpha_slot;
        if cur_a <= 0.01 || core_deep[i] > 0.5 || near_bg[i] < 0.5 || bg_w[i] <= 0.02 {
            return;
        }
        // Manual-Keep Shield: never choke pixels the user explicitly painted Keep on!
        if let Some(d) = brush_delta {
            if d.len() == n && d[i] > 10 {
                return;
            }
        }
        let fc = if core_deep_w[i] > 0.02 {
            [f_deep[0][i], f_deep[1][i], f_deep[2][i]]
        } else if core_thin_w[i] > 0.02 {
            [f_thin[0][i], f_thin[1][i], f_thin[2][i]]
        } else {
            return;
        };
        let bg = [b_lin[0][i], b_lin[1][i], b_lin[2][i]];
        let px = [img_lin[0][i], img_lin[1][i], img_lin[2][i]];
        let i_srgb = [
            rgb[i * 3] as f32 * (1.0 / 255.0),
            rgb[i * 3 + 1] as f32 * (1.0 / 255.0),
            rgb[i * 3 + 2] as f32 * (1.0 / 255.0),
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
        let (t_bg, ink_protect) = compute_dual_space_ink_protect(px, fc, bg, i_srgb, f_srgb, b_srgb);
        if t_bg > 0.22 && ink_protect > 0.05 {
            let atten = ((t_bg - 0.18) / 0.82).clamp(0.0, 1.0) * choke * ink_protect;
            *alpha_slot = (cur_a * (1.0 - atten)).clamp(0.0, 1.0);
        }
    });
}

/// Bipolar Cutout Strength curve (`-100..=100`, ported from AlphaCut-maxxing):
/// - `s == 0`: identity
/// - `s > 0`: raises low-end cutoff & gamma to crisply trim stubborn fringes
/// - `s < 0`: lowers ceiling & gamma < 1 to recover fine hair wisps & translucent details.
pub fn adjust_cutout_strength_f32(alpha: &mut [f32], strength: i8) {
    let s = strength.clamp(-100, 100);
    if s == 0 {
        return;
    }
    if s > 0 {
        let t = f32::from(s) / 100.0;
        let low = 0.55 * t;
        let inv = 1.0 / (1.0 - low).max(1e-4);
        let gamma = 1.0 + 1.5 * t;
        alpha.par_iter_mut().for_each(|v| {
            *v = ((*v - low) * inv).clamp(0.0, 1.0).powf(gamma);
        });
    } else {
        let t = f32::from(-s) / 100.0;
        let high = 1.0 - 0.55 * t;
        let inv = 1.0 / high.max(1e-4);
        let gamma = 1.0 / (1.0 + 1.5 * t);
        alpha.par_iter_mut().for_each(|v| {
            *v = (*v * inv).clamp(0.0, 1.0).powf(gamma);
        });
    }
}

/// Computes the pre-delta refined alpha (`0.0..=1.0`) from `(rgb, base_alpha, settings)`.
/// Shared by all Refine Studio edge brushes for exact base-referenced delta solving
/// (`delta[i] = round((a_final - a_base[i]) * 127)`), avoiding saturation dead zones.
pub fn refine_base_alpha_f32(
    rgb: &[u8],
    base_alpha: &[u8],
    width: u32,
    height: u32,
    settings: &RefinementSettings,
) -> Vec<f32> {
    let w = width as usize;
    let h = height as usize;
    let n = w * h;
    let mut a: Vec<f32> = base_alpha.iter().map(|&v| v as f32 * (1.0 / 255.0)).collect();

    // 1. Stage-2 Pure-Rust Edge Reconstructor (Full-res Linear Dual-Scale Guided + SDF Anti-Jag + AA)
    if (settings.edge_reconstruct > 0.001 || settings.anti_jag > 0.001) && w >= 12 && h >= 12 {
        a = reconstruct_edges_f32(
            rgb,
            &a,
            w,
            h,
            settings.edge_reconstruct,
            settings.detail_preserve,
            settings.anti_jag,
        );
    } else if settings.guided_upsample && w >= 12 && h >= 12 {
        let r = if width.max(height) > MODEL_RES {
            ((width.max(height) as f32 / 1024.0) * 6.0).round().clamp(4.0, 16.0) as usize
        } else {
            3usize
        };
        a = fast_guided_filter_edge_band(rgb, &a, w, h, r, 1e-4);
    }

    // 1b. Bipolar Cutout Strength (-100..+100)
    adjust_cutout_strength_f32(&mut a, settings.cutout_strength);

    // 2. Clean Haze (Alpha noise floor & ceiling remap)
    let haze = settings.clean_haze.clamp(0.0, 0.25);
    if haze > 0.001 {
        let high = (1.0 - haze * 0.5).max(haze + 0.05);
        let inv_span = 1.0 / (high - haze);
        a.par_iter_mut().for_each(|v| {
            *v = ((*v - haze) * inv_span).clamp(0.0, 1.0);
        });
    }

    // 3. Remove Stray Islands (CCL Despeckle — runs BEFORE manual brush_delta so manual Keep always wins!)
    if settings.remove_islands > 0.001 {
        remove_small_islands_f32(&mut a, w, h, settings.remove_islands);
    }

    // 4. Smooth (gentle anti-staircase blur on boundary)
    if settings.smooth > 0 {
        let r = settings.smooth.min(5) as usize;
        a = box_blur_f32(&a, w, h, r);
    }

    // 5. Shift Edge (Choke < 0, Expand > 0) with fractional linear blend
    let shift = settings.shift_edge.clamp(-5.0, 5.0);
    if shift.abs() > 0.01 {
        let dilate = shift > 0.0;
        let abs_s = shift.abs();
        let r_floor = abs_s.floor() as usize;
        let frac = abs_s - r_floor as f32;
        let low = if r_floor > 0 {
            morph_pass(&a, w, h, r_floor, dilate)
        } else {
            a.clone()
        };
        if frac > 0.01 {
            let high = morph_pass(&a, w, h, r_floor + 1, dilate);
            for i in 0..n {
                a[i] = low[i] + (high[i] - low[i]) * frac;
            }
        } else {
            a = low;
        }
    }

    // 6. Feather (2-pass box blur approximates Gaussian cleanly at O(N))
    let feather = settings.feather.clamp(0.0, 10.0);
    if feather >= 0.5 {
        let r = feather.round() as usize;
        a = box_blur_f32(&a, w, h, r);
        a = box_blur_f32(&a, w, h, (r / 2).max(1));
    }

    // 7. Contrast / Softness curve around 0.5
    let contrast = settings.contrast.clamp(-0.5, 1.0);
    if contrast.abs() > 0.01 {
        let gain = if contrast >= 0.0 {
            1.0 + contrast * 9.0
        } else {
            1.0 + contrast
        };
        a.par_iter_mut().for_each(|v| {
            *v = ((*v - 0.5) * gain + 0.5).clamp(0.0, 1.0);
        });
    }

    a
}

/// Applies non-destructive mask refinements + optional brush delta (`i8` in `-127..=127`)
/// + post-delta Linear-RGB Smart Color Edge Choke (shielding explicit Keep strokes).
pub fn refine_alpha_mask(
    rgb: &[u8],
    base_alpha: &[u8],
    brush_delta: Option<&[i8]>,
    width: u32,
    height: u32,
    settings: &RefinementSettings,
) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let n = w * h;
    let mut a = refine_base_alpha_f32(rgb, base_alpha, width, height, settings);

    // 8. Apply manual non-destructive touch-up & selection delta layer (Keep > 0, Erase < 0)
    if let Some(delta) = brush_delta {
        if delta.len() == n {
            a.par_iter_mut().enumerate().for_each(|(i, v)| {
                let d = delta[i];
                if d != 0 {
                    *v = (*v + d as f32 * (1.0 / 127.0)).clamp(0.0, 1.0);
                }
            });
        }
    }

    // 9. Post-Delta Linear-RGB Smart Color Edge Choke (cleans rims around Magic Wand pockets too!)
    if settings.smart_choke > 0.001 {
        smart_color_choke_f32(rgb, &mut a, brush_delta, w, h, settings.smart_choke);
    }

    a.par_iter()
        .map(|&v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
        .collect()
}

pub struct RenderedCutout {
    pub width: u32,
    pub height: u32,
    pub original_rgb: Vec<u8>,
    pub alpha: Vec<u8>,
    pub rgba: Vec<u8>,
    pub crop_rect: Option<CropRect>,
}

/// Full non-destructive render from cached `(original_rgb, base_mask)` + touch-ups + settings.
#[allow(clippy::too_many_arguments)]
pub fn render_cutout(
    original_rgb: &[u8],
    source_alpha: Option<&[u8]>,
    base_mask: &[u8],
    brush_delta: Option<&[i8]>,
    width: u32,
    height: u32,
    refine: &RefinementSettings,
    framing: &FramingSettings,
) -> RenderedCutout {
    let w = width as usize;
    let h = height as usize;

    let mut refined_alpha =
        refine_alpha_mask(original_rgb, base_mask, brush_delta, width, height, refine);
    if let Some(sa) = source_alpha {
        if sa.len() == refined_alpha.len() {
            refined_alpha
                .par_iter_mut()
                .zip(sa.par_iter())
                .for_each(|(a, &s)| {
                    *a = ((*a as u16 * s as u16 + 127) / 255) as u8;
                });
        }
    }
    let strength = if refine.defringe_enabled {
        refine.defringe_strength
    } else {
        0.0
    };
    let halo = if refine.defringe_enabled {
        refine.halo_killer
    } else {
        0.0
    };
    let mut rgba = composite_lossless_with_defringe(original_rgb, &refined_alpha, w, h, strength, halo);

    // Optional Sticker Outline (placed behind subject alpha)
    if framing.outline_width > 0 {
        let ow = framing.outline_width.min(32) as usize;
        let alpha_f: Vec<f32> = refined_alpha.iter().map(|&v| v as f32 * (1.0 / 255.0)).collect();
        let dilated = morph_pass(&alpha_f, w, h, ow, true);
        let oc = parse_hex_rgb(&framing.outline_color);
        rgba.par_chunks_mut(4).enumerate().for_each(|(i, px)| {
            let fg_a = px[3] as f32 * (1.0 / 255.0);
            let out_a = dilated[i].clamp(0.0, 1.0);
            if out_a > fg_a {
                let comp_a = fg_a + out_a * (1.0 - fg_a);
                if comp_a > 1e-4 {
                    let inv = (1.0 - fg_a) * out_a;
                    px[0] = ((px[0] as f32 * fg_a + oc[0] as f32 * inv) / comp_a)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    px[1] = ((px[1] as f32 * fg_a + oc[1] as f32 * inv) / comp_a)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    px[2] = ((px[2] as f32 * fg_a + oc[2] as f32 * inv) / comp_a)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    px[3] = (comp_a * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        });
    }

    // Optional Background Replacement (Solid Color or Blurred Original)
    match framing.background {
        BackgroundKind::Transparent => {}
        BackgroundKind::Solid => {
            let bg = parse_hex_rgb(&framing.background_color);
            rgba.par_chunks_mut(4).for_each(|px| {
                let a = px[3] as u16;
                let inv = 255 - a;
                px[0] = ((px[0] as u16 * a + bg[0] as u16 * inv + 127) / 255) as u8;
                px[1] = ((px[1] as u16 * a + bg[1] as u16 * inv + 127) / 255) as u8;
                px[2] = ((px[2] as u16 * a + bg[2] as u16 * inv + 127) / 255) as u8;
                px[3] = 255;
            });
        }
        BackgroundKind::Blur => {
            let r = framing.blur_radius.clamp(1, 60) as usize;
            let n = w * h;
            let mut ch = [vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n]];
            for i in 0..n {
                ch[0][i] = original_rgb[i * 3] as f32;
                ch[1][i] = original_rgb[i * 3 + 1] as f32;
                ch[2][i] = original_rgb[i * 3 + 2] as f32;
            }
            let br = box_blur_f32(&box_blur_f32(&ch[0], w, h, r), w, h, r);
            let bg = box_blur_f32(&box_blur_f32(&ch[1], w, h, r), w, h, r);
            let bb = box_blur_f32(&box_blur_f32(&ch[2], w, h, r), w, h, r);
            rgba.par_chunks_mut(4).enumerate().for_each(|(i, px)| {
                let a = px[3] as f32 * (1.0 / 255.0);
                let inv = 1.0 - a;
                px[0] = (px[0] as f32 * a + br[i] * inv).round().clamp(0.0, 255.0) as u8;
                px[1] = (px[1] as f32 * a + bg[i] * inv).round().clamp(0.0, 255.0) as u8;
                px[2] = (px[2] as f32 * a + bb[i] * inv).round().clamp(0.0, 255.0) as u8;
                px[3] = 255;
            });
        }
    }

    // Optional Auto-Crop to Subject + CSS-style Margin (px or %)
    if framing.auto_crop {
        if let Some((min_x, min_y, max_x, max_y)) = find_alpha_bounds(&refined_alpha, w, h, 12) {
            let crop_w = max_x - min_x + 1;
            let crop_h = max_y - min_y + 1;
            let pad = match framing.margin_unit {
                MarginUnit::Px => framing.margin.max(0.0).round() as usize,
                MarginUnit::Percent => {
                    (crop_w.max(crop_h) as f32 * framing.margin.clamp(0.0, 100.0) / 100.0).round()
                        as usize
                }
            };
            let out_w = crop_w + pad * 2;
            let out_h = crop_h + pad * 2;
            let fill_rgba = match framing.background {
                BackgroundKind::Transparent => [0, 0, 0, 0],
                BackgroundKind::Solid => {
                    let c = parse_hex_rgb(&framing.background_color);
                    [c[0], c[1], c[2], 255]
                }
                BackgroundKind::Blur => [0, 0, 0, 255],
            };
            let mut out_rgba = vec![0u8; out_w * out_h * 4];
            if fill_rgba != [0, 0, 0, 0] {
                for px in out_rgba.as_chunks_mut::<4>().0 {
                    *px = fill_rgba;
                }
            }
            let mut out_rgb = vec![0u8; out_w * out_h * 3];
            let mut out_alpha = vec![0u8; out_w * out_h];

            for y in 0..crop_h {
                let sy = min_y + y;
                let dy = pad + y;
                let src_rgba_off = (sy * w + min_x) * 4;
                let dst_rgba_off = (dy * out_w + pad) * 4;
                out_rgba[dst_rgba_off..dst_rgba_off + crop_w * 4]
                    .copy_from_slice(&rgba[src_rgba_off..src_rgba_off + crop_w * 4]);

                let src_rgb_off = (sy * w + min_x) * 3;
                let dst_rgb_off = (dy * out_w + pad) * 3;
                out_rgb[dst_rgb_off..dst_rgb_off + crop_w * 3]
                    .copy_from_slice(&original_rgb[src_rgb_off..src_rgb_off + crop_w * 3]);

                let src_a_off = sy * w + min_x;
                let dst_a_off = dy * out_w + pad;
                out_alpha[dst_a_off..dst_a_off + crop_w]
                    .copy_from_slice(&refined_alpha[src_a_off..src_a_off + crop_w]);
            }

            return RenderedCutout {
                width: out_w as u32,
                height: out_h as u32,
                original_rgb: out_rgb,
                alpha: out_alpha,
                rgba: out_rgba,
                crop_rect: Some(CropRect {
                    min_x: min_x as u32,
                    min_y: min_y as u32,
                    crop_w: crop_w as u32,
                    crop_h: crop_h as u32,
                    pad: pad as u32,
                }),
            };
        }
    }

    RenderedCutout {
        width,
        height,
        original_rgb: original_rgb.to_vec(),
        alpha: refined_alpha,
        rgba,
        crop_rect: None,
    }
}

pub fn find_alpha_bounds(
    alpha: &[u8],
    width: usize,
    height: usize,
    threshold: u8,
) -> Option<(usize, usize, usize, usize)> {
    let mut min_x = width;
    let mut min_y = height;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut found = false;
    for y in 0..height {
        let row = &alpha[y * width..(y + 1) * width];
        for (x, &v) in row.iter().enumerate() {
            if v >= threshold {
                found = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if found {
        Some((min_x, min_y, max_x, max_y))
    } else {
        None
    }
}

/// Renders an Edge Audit heatmap overlay revealing edge quality at pixel resolution:
/// - Solid subject core (`a == 255`): dimmed original RGB for orientation
/// - Faint ghost haze (`1..=24`): Bright Cyan
/// - Harsh cliffs (`Δα > 180`) or high-curvature jagged spikes (`|lap| > 140`): Neon Magenta/Red
/// - Smooth anti-aliased edge (`25..=254`): Emerald Green.
pub fn render_edge_audit_rgba(rgb: &[u8], alpha: &[u8], w: usize, h: usize) -> Vec<u8> {
    let n = w * h;
    let mut out = vec![0u8; n * 4];
    if n == 0 || rgb.len() < n * 3 || alpha.len() < n {
        return out;
    }
    out.par_chunks_mut(4 * w).enumerate().for_each(|(y, row_out)| {
        let row_off = y * w;
        for x in 0..w {
            let i = row_off + x;
            let a = alpha[i];
            let px = &mut row_out[x * 4..x * 4 + 4];
            if a == 0 {
                px.copy_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            if a <= 24 {
                px.copy_from_slice(&[0, 232, 255, 235]);
                continue;
            }
            let al = if x > 0 { alpha[i - 1] as i32 } else { a as i32 };
            let ar = if x + 1 < w { alpha[i + 1] as i32 } else { a as i32 };
            let au = if y > 0 { alpha[i - w] as i32 } else { a as i32 };
            let ad = if y + 1 < h { alpha[i + w] as i32 } else { a as i32 };
            let ac = a as i32;
            let max_step = (ac - al)
                .abs()
                .max((ac - ar).abs())
                .max((ac - au).abs())
                .max((ac - ad).abs());
            let lap = (4 * ac - al - ar - au - ad).abs();
            if max_step > 180 || ((16..=240).contains(&ac) && lap > 140) {
                px.copy_from_slice(&[255, 42, 130, 255]);
            } else if a < 255 {
                px.copy_from_slice(&[34, 211, 132, 245]);
            } else {
                // Dimmed core
                px[0] = (rgb[i * 3] as u16 * 45 / 100) as u8;
                px[1] = (rgb[i * 3 + 1] as u16 * 45 / 100) as u8;
                px[2] = (rgb[i * 3 + 2] as u16 * 45 / 100) as u8;
                px[3] = 255;
            }
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_crop_trims_padding_and_applies_percent_margin() {
        let w = 40;
        let h = 40;
        let rgb = vec![180u8; w * h * 3];
        let mut mask = vec![0u8; w * h];
        for y in 10..30 {
            for x in 15..25 {
                mask[y * w + x] = 255;
            }
        }
        // Subject box is 10x20; 10% of max(10,20)=20 -> 2px margin each side -> 14x24
        let framing = FramingSettings {
            auto_crop: true,
            margin: 10.0,
            margin_unit: MarginUnit::Percent,
            ..Default::default()
        };
        let out = render_cutout(
            &rgb,
            None,
            &mask,
            None,
            w as u32,
            h as u32,
            &RefinementSettings {
                defringe_enabled: false,
                guided_upsample: false,
                edge_reconstruct: 0.0,
                anti_jag: 0.0,
                ..Default::default()
            },
            &framing,
        );
        assert_eq!(out.width, 14);
        assert_eq!(out.height, 24);
        assert_eq!(
            out.crop_rect,
            Some(CropRect {
                min_x: 15,
                min_y: 10,
                crop_w: 10,
                crop_h: 20,
                pad: 2,
            })
        );
    }

    #[test]
    fn bipolar_cutout_strength_recovers_hair_below_zero_and_trims_above_zero() {
        let mut soft = vec![0.35f32];
        adjust_cutout_strength_f32(&mut soft, -50);
        assert!(soft[0] > 0.55);

        let mut crisp = vec![0.15f32];
        adjust_cutout_strength_f32(&mut crisp, 60);
        assert_eq!(crisp[0], 0.0);
    }
}
