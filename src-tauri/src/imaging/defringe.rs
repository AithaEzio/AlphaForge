//! Linear-Light Forte & Pitié (2021) Approximate Fast Foreground Colour Estimation
//! (`FB_blur_fusion`) + Halo Killer v3 (Outer-Ring Linear-RGB Spill Suppression with
//! thin-strand fallback & dual-space anime ink-line protection).
//!
//! Lossless guarantee:
//! - Deep opaque subject interior pixels (eroded 2–3 px inward from the mask edge) are ALWAYS
//!   copied BIT-EXACT verbatim from `rgb`.
//! - When `halo_killer == 0.0`, EVERY `alpha == 255` pixel is copied BIT-EXACT.
//! - Fully transparent pixels (`alpha == 0`) are cleanly zeroed to `(0, 0, 0, 0)`.

use super::{
    guided_filter::box_blur_f32,
    oklab::{compute_dual_space_ink_protect, linear_to_srgb_u8, srgb_u8_to_linear},
    refine::morph_pass,
};
use rayon::prelude::*;

fn blur_fusion_pass(
    image: &[Vec<f32>; 3],
    fg: &[Vec<f32>; 3],
    bg: &[Vec<f32>; 3],
    alpha: &[f32],
    width: usize,
    height: usize,
    radius: usize,
) -> ([Vec<f32>; 3], [Vec<f32>; 3]) {
    let n = width * height;
    let eps = 1e-5f32;
    let blurred_alpha = box_blur_f32(alpha, width, height, radius);

    let mut out_fg = [vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n]];
    let mut out_bg = [vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n]];

    for c in 0..3 {
        let fa: Vec<f32> = fg[c]
            .iter()
            .zip(alpha.iter())
            .map(|(&f, &a)| f * a)
            .collect();
        let b1a: Vec<f32> = bg[c]
            .iter()
            .zip(alpha.iter())
            .map(|(&b, &a)| b * (1.0 - a))
            .collect();

        let blurred_fa = box_blur_f32(&fa, width, height, radius);
        let blurred_b1a = box_blur_f32(&b1a, width, height, radius);

        let fg_c = &mut out_fg[c];
        let bg_c = &mut out_bg[c];
        let img_c = &image[c];

        fg_c.par_iter_mut()
            .zip(bg_c.par_iter_mut())
            .enumerate()
            .for_each(|(i, (f_dst, b_dst))| {
                let ba = blurred_alpha[i];
                let bf = blurred_fa[i] / (ba + eps);
                let bb = blurred_b1a[i] / ((1.0 - ba) + eps);
                let a = alpha[i];
                let residual = img_c[i] - a * bf - (1.0 - a) * bb;
                *f_dst = (bf + a * residual).clamp(0.0, 1.0);
                *b_dst = (bb + (1.0 - a) * residual).clamp(0.0, 1.0);
            });
    }

    (out_fg, out_bg)
}

struct HaloContext {
    core_deep: Vec<f32>,
    core_deep_w: Vec<f32>,
    core_thin_w: Vec<f32>,
    bg_w: Vec<f32>,
    f_deep: [Vec<f32>; 3],
    f_thin: [Vec<f32>; 3],
    b_bg: [Vec<f32>; 3],
}

/// Composites `rgb` and `alpha_u8` into an RGBA8 buffer, running **Linear-Light** Forte 2021
/// two-pass Blur-Fusion (`defringe_strength`) AND **Linear-Light Halo Killer v3** (`halo_killer`)
/// on outer rim pixels (including `alpha = 235..255` dark-brown fringes around bright hair!).
pub fn composite_lossless_with_defringe(
    rgb: &[u8],
    alpha_u8: &[u8],
    width: usize,
    height: usize,
    defringe_strength: f32,
    halo_killer: f32,
) -> Vec<u8> {
    let n = width * height;
    let mut rgba = vec![0u8; n * 4];
    let strength = defringe_strength.clamp(0.0, 1.0);
    let halo = halo_killer.clamp(0.0, 1.0);

    let has_semi = strength > 0.001 && alpha_u8.iter().any(|&a| a > 0 && a < 255);
    let has_bg = alpha_u8.iter().any(|&a| a < 12);
    let run_halo = halo > 0.001 && has_bg && width >= 6 && height >= 6;

    if !has_semi && !run_halo {
        rgba.par_chunks_mut(4).enumerate().for_each(|(i, px)| {
            let a = alpha_u8[i];
            if a == 0 {
                px.copy_from_slice(&[0, 0, 0, 0]);
            } else {
                px[0] = rgb[i * 3];
                px[1] = rgb[i * 3 + 1];
                px[2] = rgb[i * 3 + 2];
                px[3] = a;
            }
        });
        return rgba;
    }

    // Work in Linear-Light RGB (fixes +56% sRGB gamma distortion on blonde-hair + dark-navy blends!)
    let mut image_lin = [vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n]];
    let mut alpha = vec![0.0f32; n];
    for i in 0..n {
        image_lin[0][i] = srgb_u8_to_linear(rgb[i * 3]);
        image_lin[1][i] = srgb_u8_to_linear(rgb[i * 3 + 1]);
        image_lin[2][i] = srgb_u8_to_linear(rgb[i * 3 + 2]);
        alpha[i] = alpha_u8[i] as f32 * (1.0 / 255.0);
    }

    // 1. Linear-Light Forte 2021 Blur-Fusion (scale-aware up to 4K+)
    let f2 = if has_semi {
        let max_dim = width.max(height);
        let r_coarse = ((max_dim as f32 / 1024.0) * 90.0).round().clamp(8.0, 180.0) as usize;
        let r_fine = ((max_dim as f32 / 1024.0) * 6.0).round().clamp(2.0, 12.0) as usize;
        let (f1, b1) = blur_fusion_pass(&image_lin, &image_lin, &image_lin, &alpha, width, height, r_coarse);
        let (fg_est, _) = blur_fusion_pass(&image_lin, &f1, &b1, &alpha, width, height, r_fine);
        Some(fg_est)
    } else {
        None
    };

    // 2. Linear-Light Halo Killer v3: scale-aware 2–3px rim + thin-strand erode(1) fallback
    let halo_ctx = if run_halo {
        let opaque_bin: Vec<f32> = alpha_u8.iter().map(|&a| if a >= 248 { 1.0 } else { 0.0 }).collect();
        let rim_px = if width.max(height) >= 2000 || halo > 0.65 {
            3usize
        } else {
            2usize
        };
        let core_deep = morph_pass(&opaque_bin, width, height, rim_px, false);
        let core_thin = morph_pass(&opaque_bin, width, height, 1, false);
        let bg_bin: Vec<f32> = alpha_u8.iter().map(|&a| if a < 12 { 1.0 } else { 0.0 }).collect();

        let r_ring = ((width.max(height) as f32 / 1024.0) * 6.0).round().clamp(4.0, 14.0) as usize;
        let core_deep_w = box_blur_f32(&core_deep, width, height, r_ring);
        let core_thin_w = box_blur_f32(&core_thin, width, height, r_ring);
        let bg_w = box_blur_f32(&bg_bin, width, height, r_ring);

        let mut f_deep = [vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n]];
        let mut f_thin = [vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n]];
        let mut b_bg = [vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n]];
        for c in 0..3 {
            let fd_num: Vec<f32> = image_lin[c].iter().zip(core_deep.iter()).map(|(&v, &m)| v * m).collect();
            let ft_num: Vec<f32> = image_lin[c].iter().zip(core_thin.iter()).map(|(&v, &m)| v * m).collect();
            let bg_num: Vec<f32> = image_lin[c].iter().zip(bg_bin.iter()).map(|(&v, &m)| v * m).collect();
            let fd_blur = box_blur_f32(&fd_num, width, height, r_ring);
            let ft_blur = box_blur_f32(&ft_num, width, height, r_ring);
            let bg_blur = box_blur_f32(&bg_num, width, height, r_ring);
            for i in 0..n {
                f_deep[c][i] = if core_deep_w[i] > 1e-4 { fd_blur[i] / core_deep_w[i] } else { image_lin[c][i] };
                f_thin[c][i] = if core_thin_w[i] > 1e-4 { ft_blur[i] / core_thin_w[i] } else { image_lin[c][i] };
                b_bg[c][i] = if bg_w[i] > 1e-4 { bg_blur[i] / bg_w[i] } else { image_lin[c][i] };
            }
        }
        Some(HaloContext {
            core_deep,
            core_deep_w,
            core_thin_w,
            bg_w,
            f_deep,
            f_thin,
            b_bg,
        })
    } else {
        None
    };

    let halo_gain = (halo * 1.35).min(1.0);

    rgba.par_chunks_mut(4).enumerate().for_each(|(i, px)| {
        let a = alpha_u8[i];
        if a == 0 {
            px.copy_from_slice(&[0, 0, 0, 0]);
            return;
        }

        let is_deep_core = halo_ctx
            .as_ref()
            .map(|ctx| ctx.core_deep[i] > 0.5)
            .unwrap_or(a == 255);

        if a == 255 && is_deep_core {
            // BIT-EXACT lossless subject interior!
            px[0] = rgb[i * 3];
            px[1] = rgb[i * 3 + 1];
            px[2] = rgb[i * 3 + 2];
            px[3] = 255;
            return;
        }

        let mut r = image_lin[0][i];
        let mut g = image_lin[1][i];
        let mut b = image_lin[2][i];

        // Step 1: Linear-Light Forte Blur-Fusion on semi-transparent fringe pixels
        if a < 255 {
            if let Some(ref est) = f2 {
                r += (est[0][i] - r) * strength;
                g += (est[1][i] - g) * strength;
                b += (est[2][i] - b) * strength;
            }
        }

        // Step 2: Linear-Light Halo Killer v3 on outer rim (protects authentic dark anime ink lines!)
        if !is_deep_core {
            if let Some(ref ctx) = halo_ctx {
                if ctx.bg_w[i] > 0.02 {
                    let (has_fg, fc) = if ctx.core_deep_w[i] > 0.02 {
                        (true, [ctx.f_deep[0][i], ctx.f_deep[1][i], ctx.f_deep[2][i]])
                    } else if ctx.core_thin_w[i] > 0.02 {
                        // Thin-strand fallback so 3–5px hair strands keep their own golden color!
                        (true, [ctx.f_thin[0][i], ctx.f_thin[1][i], ctx.f_thin[2][i]])
                    } else {
                        (false, [r, g, b])
                    };

                    if has_fg {
                        let bg = [ctx.b_bg[0][i], ctx.b_bg[1][i], ctx.b_bg[2][i]];
                        let seg_sq = (bg[0] - fc[0]).powi(2)
                            + (bg[1] - fc[1]).powi(2)
                            + (bg[2] - fc[2]).powi(2);
                        if seg_sq > 0.008 {
                            let i_srgb = [
                                linear_to_srgb_u8(r) as f32 * (1.0 / 255.0),
                                linear_to_srgb_u8(g) as f32 * (1.0 / 255.0),
                                linear_to_srgb_u8(b) as f32 * (1.0 / 255.0),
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
                            let (t_lin, ink_protect) =
                                compute_dual_space_ink_protect([r, g, b], fc, bg, i_srgb, f_srgb, b_srgb);
                            if t_lin > 0.02 && ink_protect > 0.02 {
                                let spill = (t_lin.powf(0.75) * halo_gain * ink_protect).clamp(0.0, 1.0);
                                r += (fc[0] - r) * spill;
                                g += (fc[1] - g) * spill;
                                b += (fc[2] - b) * spill;
                            }
                        }
                    }
                }
            }
        }

        px[0] = linear_to_srgb_u8(r);
        px[1] = linear_to_srgb_u8(g);
        px[2] = linear_to_srgb_u8(b);
        px[3] = a;
    });
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imaging::oklab::rgb_u8_to_linear;

    #[test]
    fn opaque_subject_pixels_are_bit_exact_and_transparent_pixels_are_zeroed() {
        let w = 24;
        let h = 24;
        let mut rgb = vec![0u8; w * h * 3];
        let mut alpha = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if (6..18).contains(&x) && (6..18).contains(&y) {
                    rgb[i * 3] = ((x * 17 + y * 3) % 256) as u8;
                    rgb[i * 3 + 1] = ((x * 7 + y * 29) % 256) as u8;
                    rgb[i * 3 + 2] = ((x * 41 + y * 11) % 256) as u8;
                    alpha[i] = 255;
                } else if (4..20).contains(&x) && (4..20).contains(&y) {
                    rgb[i * 3] = 80;
                    rgb[i * 3 + 1] = 200;
                    rgb[i * 3 + 2] = 220;
                    alpha[i] = 128;
                } else {
                    rgb[i * 3] = 0;
                    rgb[i * 3 + 1] = 255;
                    rgb[i * 3 + 2] = 255;
                    alpha[i] = 0;
                }
            }
        }

        let rgba = composite_lossless_with_defringe(&rgb, &alpha, w, h, 1.0, 0.0);
        for i in 0..(w * h) {
            if alpha[i] == 255 {
                assert_eq!(rgba[i * 4], rgb[i * 3]);
                assert_eq!(rgba[i * 4 + 1], rgb[i * 3 + 1]);
                assert_eq!(rgba[i * 4 + 2], rgb[i * 3 + 2]);
                assert_eq!(rgba[i * 4 + 3], 255);
            } else if alpha[i] == 0 {
                assert_eq!(&rgba[i * 4..i * 4 + 4], &[0, 0, 0, 0]);
            }
        }
    }

    #[test]
    fn linear_halo_killer_cleans_blonde_on_navy_muddy_brown_rim_and_keeps_deep_interior_exact() {
        let w = 36;
        let h = 36;
        let mut rgb = vec![0u8; w * h * 3];
        let mut alpha = vec![0u8; w * h];
        let fg = [245u8, 200, 95];
        let bg = [18u8, 36, 68];
        let fg_lin = rgb_u8_to_linear(fg[0], fg[1], fg[2]);
        let bg_lin = rgb_u8_to_linear(bg[0], bg[1], bg[2]);
        // Exact 40% golden hair + 60% dark navy linear blend -> muddy dark brown in sRGB!
        let rim_srgb = [
            linear_to_srgb_u8(0.4 * fg_lin[0] + 0.6 * bg_lin[0]),
            linear_to_srgb_u8(0.4 * fg_lin[1] + 0.6 * bg_lin[1]),
            linear_to_srgb_u8(0.4 * fg_lin[2] + 0.6 * bg_lin[2]),
        ];

        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if (12..24).contains(&x) && (12..24).contains(&y) {
                    rgb[i * 3..i * 3 + 3].copy_from_slice(&fg);
                    alpha[i] = 255;
                } else if (10..26).contains(&x) && (10..26).contains(&y) {
                    rgb[i * 3..i * 3 + 3].copy_from_slice(&rim_srgb);
                    alpha[i] = 255;
                } else {
                    rgb[i * 3..i * 3 + 3].copy_from_slice(&bg);
                    alpha[i] = 0;
                }
            }
        }

        let rgba = composite_lossless_with_defringe(&rgb, &alpha, w, h, 0.85, 0.85);
        // Deep interior pixel (18, 18) MUST stay 100% bit-exact!
        let center = (18 * w + 18) * 4;
        assert_eq!(&rgba[center..center + 4], &[245, 200, 95, 255]);
        // Muddy dark-brown rim pixel (10, 18) should be strongly restored toward warm golden hair!
        let rim = (18 * w + 10) * 4;
        assert!(
            rgba[rim] > 210 && rgba[rim + 1] > 165,
            "Linear Halo Killer v3 should restore golden hair from muddy brown rim: got {:?} (orig rim {:?})",
            &rgba[rim..rim + 4],
            rim_srgb
        );
    }
}
