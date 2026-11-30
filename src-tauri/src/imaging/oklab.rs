//! Fast perceptual Oklab color space conversion (Björn Ottosson, 2020) and
//! Linear-Light sRGB LUTs + dual-space anime ink-line protection. Zero external dependencies.

use std::sync::OnceLock;

static SRGB_TO_LINEAR_LUT: OnceLock<[f32; 256]> = OnceLock::new();
static LINEAR_TO_SRGB_LUT: OnceLock<[u8; 4097]> = OnceLock::new();

#[inline]
fn srgb_lut() -> &'static [f32; 256] {
    SRGB_TO_LINEAR_LUT.get_or_init(|| {
        let mut lut = [0.0f32; 256];
        for (i, slot) in lut.iter_mut().enumerate() {
            let c = i as f32 * (1.0 / 255.0);
            *slot = if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            };
        }
        lut
    })
}

#[inline]
fn linear_lut() -> &'static [u8; 4097] {
    LINEAR_TO_SRGB_LUT.get_or_init(|| {
        let mut lut = [0u8; 4097];
        for (i, slot) in lut.iter_mut().enumerate() {
            let c = i as f32 * (1.0 / 4096.0);
            let s = if c <= 0.0031308 {
                12.92 * c
            } else {
                1.055 * c.powf(1.0 / 2.4) - 0.055
            };
            *slot = (s * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        lut
    })
}

/// Fast O(1) LUT conversion from sRGB `u8` (`0..=255`) to Linear-Light `f32` (`0.0..=1.0`).
#[inline]
pub fn srgb_u8_to_linear(c: u8) -> f32 {
    srgb_lut()[c as usize]
}

/// Fast O(1) 4097-entry LUT conversion from Linear-Light `f32` (`0.0..=1.0`) to sRGB `u8`.
#[inline]
pub fn linear_to_srgb_u8(c: f32) -> u8 {
    let idx = (c.clamp(0.0, 1.0) * 4096.0).round() as usize;
    linear_lut()[idx.min(4096)]
}

#[inline]
pub fn rgb_u8_to_linear(r: u8, g: u8, b: u8) -> [f32; 3] {
    let lut = srgb_lut();
    [lut[r as usize], lut[g as usize], lut[b as usize]]
}

#[inline]
pub fn linear_luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// Projects `p` onto segment `[a, b]`, returning `(t_clamped, perpendicular_distance)`.
#[inline]
pub fn project_color_segment(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> (f32, f32) {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len_sq = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    if len_sq <= 1e-6 {
        return (0.0, 1.0);
    }
    let v = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    let t = ((v[0] * d[0] + v[1] * d[1] + v[2] * d[2]) / len_sq).clamp(0.0, 1.0);
    let proj = [a[0] + t * d[0], a[1] + t * d[1], a[2] + t * d[2]];
    let perp = ((p[0] - proj[0]).powi(2) + (p[1] - proj[1]).powi(2) + (p[2] - proj[2]).powi(2)).sqrt();
    (t, perp)
}

/// Dual-space (Linear-RGB + sRGB) + dark-ink guard returning `0.0..=1.0` where `1.0` means
/// pixel `i` genuinely lies along the FG↔BG color-bleed blend line (safe to unmix/defringe),
/// and low values protect authentic dark anime ink lines sitting between bright FG & bright BG.
#[inline]
pub fn compute_dual_space_ink_protect(
    i_lin: [f32; 3],
    f_lin: [f32; 3],
    b_lin: [f32; 3],
    i_srgb: [f32; 3],
    f_srgb: [f32; 3],
    b_srgb: [f32; 3],
) -> (f32, f32) {
    let (t_lin, perp_lin) = project_color_segment(i_lin, f_lin, b_lin);
    let (_, perp_srgb) = project_color_segment(i_srgb, f_srgb, b_srgb);
    let perp = perp_lin.min(perp_srgb);
    let mut protect = (1.0 - ((perp - 0.11) / 0.16).clamp(0.0, 1.0)).clamp(0.0, 1.0);

    // Protect authentic dark anime ink lines that are significantly darker than BOTH FG and BG
    let li = linear_luma(i_lin);
    let min_fb = linear_luma(f_lin).min(linear_luma(b_lin));
    if li < 0.035 && li < min_fb * 0.55 {
        protect *= 0.12;
    }
    (t_lin, protect)
}

/// Converts an 8-bit sRGB pixel to Oklab `[L, a, b]`.
/// `L` is in `0.0..=1.0`, `a` and `b` are roughly in `-0.4..=0.4`.
#[inline]
#[allow(clippy::excessive_precision)]
pub fn rgb_u8_to_oklab(r: u8, g: u8, b: u8) -> [f32; 3] {
    let lut = srgb_lut();
    let lr = lut[r as usize];
    let lg = lut[g as usize];
    let lb = lut[b as usize];

    let l = (0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb).cbrt();
    let m = (0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb).cbrt();
    let s = (0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb).cbrt();

    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

/// Converts an Oklab `[L, a, b]` triplet back to clamped 8-bit sRGB `[R, G, B]`.
#[allow(clippy::excessive_precision)]
pub fn oklab_to_rgb_u8(lab: [f32; 3]) -> [u8; 3] {
    let l_ = lab[0] + 0.3963377774 * lab[1] + 0.2158037573 * lab[2];
    let m_ = lab[0] - 0.1055613458 * lab[1] - 0.0638541728 * lab[2];
    let s_ = lab[0] - 0.0894841775 * lab[1] - 1.2914855480 * lab[2];

    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;

    let lr = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
    let lg = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
    let lb = -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s;

    [
        linear_to_srgb_u8(lr),
        linear_to_srgb_u8(lg),
        linear_to_srgb_u8(lb),
    ]
}

#[inline]
pub fn oklab_dist_sq(p: [f32; 3], q: [f32; 3]) -> f32 {
    let dl = p[0] - q[0];
    let da = p[1] - q[1];
    let db = p[2] - q[2];
    dl * dl + da * da + db * db
}

#[inline]
pub fn oklab_dist(p: [f32; 3], q: [f32; 3]) -> f32 {
    oklab_dist_sq(p, q).sqrt()
}

/// Non-linear mapping from UI tolerance slider (`0.0..=100.0`) to Oklab distance threshold.
/// Gives surgical low-end precision for cel-shaded flats while reaching wide gradients at 60–100.
#[inline]
pub fn tolerance_to_oklab(tolerance_0_100: f32) -> f32 {
    let t = (tolerance_0_100.clamp(0.0, 100.0)) * 0.01;
    0.005 + 0.65 * t.powf(1.6)
}

/// Samples a single pixel (`radius == 0`) or `(2r+1)x(2r+1)` averaged RGB patch in Oklab.
pub fn sample_patch_oklab(
    rgb: &[u8],
    width: usize,
    height: usize,
    cx: usize,
    cy: usize,
    radius: usize,
) -> [f32; 3] {
    if radius == 0 {
        let i = (cy.min(height - 1) * width + cx.min(width - 1)) * 3;
        return rgb_u8_to_oklab(rgb[i], rgb[i + 1], rgb[i + 2]);
    }
    let x0 = cx.saturating_sub(radius);
    let x1 = (cx + radius).min(width - 1);
    let y0 = cy.saturating_sub(radius);
    let y1 = (cy + radius).min(height - 1);
    let mut sum = [0.0f32; 3];
    let mut count = 0.0f32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let i = (y * width + x) * 3;
            let lab = rgb_u8_to_oklab(rgb[i], rgb[i + 1], rgb[i + 2]);
            sum[0] += lab[0];
            sum[1] += lab[1];
            sum[2] += lab[2];
            count += 1.0;
        }
    }
    if count > 0.0 {
        [sum[0] / count, sum[1] / count, sum[2] / count]
    } else {
        [0.0, 0.0, 0.0]
    }
}

pub fn rgb_to_hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_srgb_lut_roundtrips_all_256_levels_exact() {
        for v in 0..=255u8 {
            let lin = srgb_u8_to_linear(v);
            let back = linear_to_srgb_u8(lin);
            assert!(
                (v as i16 - back as i16).abs() <= 1,
                "sRGB LUT roundtrip error at {v}: got {back}"
            );
        }
    }

    #[test]
    fn oklab_roundtrip_is_accurate_across_primaries_and_grays() {
        let samples = [
            [0, 0, 0],
            [255, 255, 255],
            [128, 128, 128],
            [255, 63, 164],
            [15, 36, 59],
            [252, 238, 9],
        ];
        for rgb in samples {
            let lab = rgb_u8_to_oklab(rgb[0], rgb[1], rgb[2]);
            let back = oklab_to_rgb_u8(lab);
            for c in 0..3 {
                assert!(
                    (rgb[c] as i16 - back[c] as i16).abs() <= 1,
                    "Mismatch for {rgb:?} -> {back:?}"
                );
            }
        }
    }

    #[test]
    fn dual_space_ink_guard_passes_blonde_navy_blend_and_protects_black_ink() {
        let fg_u8 = [245u8, 200, 95]; // golden hair
        let bg_u8 = [18u8, 36, 68]; // dark navy BG
        let fg_lin = rgb_u8_to_linear(fg_u8[0], fg_u8[1], fg_u8[2]);
        let bg_lin = rgb_u8_to_linear(bg_u8[0], bg_u8[1], bg_u8[2]);
        // Exact 40% hair / 60% navy linear blend -> muddy brown in sRGB!
        let mix_lin = [
            0.4 * fg_lin[0] + 0.6 * bg_lin[0],
            0.4 * fg_lin[1] + 0.6 * bg_lin[1],
            0.4 * fg_lin[2] + 0.6 * bg_lin[2],
        ];
        let mix_srgb = [
            linear_to_srgb_u8(mix_lin[0]) as f32 / 255.0,
            linear_to_srgb_u8(mix_lin[1]) as f32 / 255.0,
            linear_to_srgb_u8(mix_lin[2]) as f32 / 255.0,
        ];
        let (t, protect) = compute_dual_space_ink_protect(
            mix_lin,
            fg_lin,
            bg_lin,
            mix_srgb,
            [fg_u8[0] as f32 / 255.0, fg_u8[1] as f32 / 255.0, fg_u8[2] as f32 / 255.0],
            [bg_u8[0] as f32 / 255.0, bg_u8[1] as f32 / 255.0, bg_u8[2] as f32 / 255.0],
        );
        assert!((t - 0.60).abs() < 0.03, "expected t~0.60, got {t}");
        assert!(protect > 0.9, "blended brown rim must NOT be blocked by ink guard: {protect}");

        // Authentic black anime ink line between pastel skin & bright sky MUST stay protected!
        let skin = rgb_u8_to_linear(245, 210, 185);
        let sky = rgb_u8_to_linear(160, 210, 250);
        let ink = rgb_u8_to_linear(12, 12, 14);
        let (_, ink_p) = compute_dual_space_ink_protect(
            ink,
            skin,
            sky,
            [12.0 / 255.0, 12.0 / 255.0, 14.0 / 255.0],
            [245.0 / 255.0, 210.0 / 255.0, 185.0 / 255.0],
            [160.0 / 255.0, 210.0 / 255.0, 250.0 / 255.0],
        );
        assert!(ink_p < 0.2, "authentic dark ink line should be protected: got {ink_p}");
    }
}
