//! Export encoders for .png (Fast & oxipng --alpha), .webp (Lossless RGBA),
//! .jpg (pure-white #FFFFFF alpha flattening), .psd (Non-Destructive Masked),
//! grayscale Mask-Only .png, and collision-safe naming template resolution.

use super::{
    psd::write_masked_psd, refine::RenderedCutout, ExportFormat, ExportSettings, PngCompression,
};
use crate::metadata::{extract_icc_profile, extract_png_chunks, splice_png_chunks};
use image::{codecs::jpeg::JpegEncoder, ExtendedColorType, ImageEncoder};
use image_webp::{ColorType as WebpColorType, WebPEncoder};
use rayon::prelude::*;
use std::path::{Path, PathBuf};

/// Encodes an RGBA8 image into PNG bytes (Fast or oxipng --alpha optimized).
pub fn encode_png_rgba(
    rgba: &[u8],
    width: u32,
    height: u32,
    compression: PngCompression,
) -> Result<Vec<u8>, String> {
    let mut buf = Vec::with_capacity((width as usize) * (height as usize));
    {
        let mut enc = png::Encoder::new(&mut buf, width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(match compression {
            PngCompression::Fast => png::Compression::Fast,
            PngCompression::Smallest => png::Compression::Default,
        });
        let mut writer = enc
            .write_header()
            .map_err(|e| format!("PNG header error: {e}"))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| format!("PNG write error: {e}"))?;
    }
    if compression == PngCompression::Smallest {
        let mut opts = oxipng::Options::from_preset(2);
        opts.optimize_alpha = true;
        opts.strip = oxipng::StripChunks::None; // Metadata is controlled explicitly via img-parts
        if let Ok(optimized) = oxipng::optimize_from_memory(&buf, &opts) {
            return Ok(optimized);
        }
    }
    Ok(buf)
}

/// Encodes an 8-bit grayscale alpha mask PNG.
pub fn encode_png_mask(alpha: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut buf = Vec::with_capacity((width as usize) * (height as usize) / 2);
    {
        let mut enc = png::Encoder::new(&mut buf, width, height);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc
            .write_header()
            .map_err(|e| format!("Mask PNG header error: {e}"))?;
        writer
            .write_image_data(alpha)
            .map_err(|e| format!("Mask PNG write error: {e}"))?;
    }
    Ok(buf)
}

/// Encodes an RGB8 preview/thumbnail PNG quickly (for custom protocol streams).
pub fn encode_png_rgb(rgb: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut buf = Vec::with_capacity((width as usize) * (height as usize));
    {
        let mut enc = png::Encoder::new(&mut buf, width, height);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc
            .write_header()
            .map_err(|e| format!("RGB PNG header error: {e}"))?;
        writer
            .write_image_data(rgb)
            .map_err(|e| format!("RGB PNG write error: {e}"))?;
    }
    Ok(buf)
}

/// Encodes a 32-bit Lossless RGBA WebP via pure-Rust `image-webp`.
pub fn encode_webp_lossless(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity((width as usize) * (height as usize));
    let encoder = WebPEncoder::new(&mut out);
    encoder
        .encode(rgba, width, height, WebpColorType::Rgba8)
        .map_err(|e| format!("Lossless WebP encode failed: {e}"))?;
    Ok(out)
}

/// Flattens RGBA8 onto pure white `#FFFFFF` (for non-alpha formats like `.jpg`) and encodes JPEG.
/// Transparent pixels NEVER flatten to black.
pub fn flatten_rgba_on_white(rgba: &[u8]) -> Vec<u8> {
    let n = rgba.len() / 4;
    let mut rgb = vec![0u8; n * 3];
    rgb.par_chunks_mut(3).enumerate().for_each(|(i, dst)| {
        let a = rgba[i * 4 + 3] as u16;
        let inv = 255 - a;
        dst[0] = ((rgba[i * 4] as u16 * a + 255 * inv + 127) / 255) as u8;
        dst[1] = ((rgba[i * 4 + 1] as u16 * a + 255 * inv + 127) / 255) as u8;
        dst[2] = ((rgba[i * 4 + 2] as u16 * a + 255 * inv + 127) / 255) as u8;
    });
    rgb
}

pub fn encode_jpg_from_rgba(
    rgba: &[u8],
    width: u32,
    height: u32,
    quality: u8,
) -> Result<Vec<u8>, String> {
    let rgb = flatten_rgba_on_white(rgba);
    let mut out = Vec::with_capacity((width as usize) * (height as usize) / 2);
    let encoder = JpegEncoder::new_with_quality(&mut out, quality.clamp(70, 100));
    encoder
        .write_image(&rgb, width, height, ExtendedColorType::Rgb8)
        .map_err(|e| format!("JPEG encode failed: {e}"))?;
    Ok(out)
}

/// Encodes the rendered cutout to the requested format (`.png`, `.webp`, `.jpg`, `.psd`)
/// respecting metadata preservation vs stripping and color profile rules.
pub fn encode_cutout(
    cutout: &RenderedCutout,
    source_bytes: Option<&[u8]>,
    export: &ExportSettings,
) -> Result<Vec<u8>, String> {
    match export.format {
        ExportFormat::Png => {
            let encoded = encode_png_rgba(
                &cutout.rgba,
                cutout.width,
                cutout.height,
                export.png_compression,
            )?;
            if let Some(src) = source_bytes {
                let preserved = extract_png_chunks(src);
                splice_png_chunks(
                    encoded,
                    &preserved,
                    export.keep_color_profile,
                    !export.strip_metadata,
                )
            } else {
                Ok(encoded)
            }
        }
        ExportFormat::Webp => encode_webp_lossless(&cutout.rgba, cutout.width, cutout.height),
        ExportFormat::Jpg => {
            encode_jpg_from_rgba(&cutout.rgba, cutout.width, cutout.height, export.jpg_quality)
        }
        ExportFormat::Psd => {
            let icc = if export.keep_color_profile {
                source_bytes.and_then(extract_icc_profile)
            } else {
                None
            };
            write_masked_psd(
                &cutout.original_rgb,
                &cutout.alpha,
                &cutout.rgba,
                cutout.width,
                cutout.height,
                icc.as_deref(),
            )
        }
    }
}

/// Resolves a collision-safe output file path using naming templates like `{name}_alpha` or `{name}_clean`.
pub fn resolve_output_path(
    source_path: &Path,
    output_dir: Option<&Path>,
    relative_subdir: Option<&Path>,
    template: &str,
    extension: &str,
    allow_overwrite: bool,
) -> PathBuf {
    let stem = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("image");
    let tpl = if template.trim().is_empty() {
        "{name}_alpha"
    } else {
        template.trim()
    };
    let rendered = tpl.replace("{name}", stem);
    // Sanitize illegal Windows filename characters
    let clean_stem: String = rendered
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ => c,
        })
        .collect();

    let mut dir = match output_dir {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => source_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf(),
    };
    if let Some(sub) = relative_subdir {
        if !sub.as_os_str().is_empty() {
            dir = dir.join(sub);
        }
    }

    let candidate = dir.join(format!("{clean_stem}.{extension}"));
    // Never silently overwrite the source file itself unless allow_overwrite is true
    if allow_overwrite && candidate != source_path {
        return candidate;
    }
    if !candidate.exists() && candidate != source_path {
        return candidate;
    }
    for n in 2..10_000 {
        let next = dir.join(format!("{clean_stem}_{n}.{extension}"));
        if !next.exists() && next != source_path {
            return next;
        }
    }
    dir.join(format!("{clean_stem}_out.{extension}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn jpg_export_flattens_transparency_onto_pure_white_not_black() {
        let rgba = vec![
            0, 0, 0, 0,         // transparent -> must become pure white (255, 255, 255)
            20, 40, 60, 255,    // opaque -> preserved
            100, 100, 100, 128, // 50% gray over white -> ~178
            255, 0, 0, 255,
        ];
        let flat = flatten_rgba_on_white(&rgba);
        assert_eq!(&flat[0..3], &[255, 255, 255]);
        assert_eq!(&flat[3..6], &[20, 40, 60]);
        assert!(flat[6] >= 175 && flat[6] <= 180);

        let jpg_bytes = encode_jpg_from_rgba(&rgba, 2, 2, 100).unwrap();
        let decoded = image::load_from_memory(&jpg_bytes).unwrap().to_rgb8();
        let top_left = decoded.get_pixel(0, 0);
        assert!(top_left[0] > 240 && top_left[1] > 240 && top_left[2] > 240);
    }

    #[test]
    fn webp_lossless_round_trips_exact_rgba_pixels() {
        let rgba = vec![
            12, 34, 56, 255,
            0, 0, 0, 0,
            200, 100, 50, 128,
            255, 255, 255, 255,
        ];
        let bytes = encode_webp_lossless(&rgba, 2, 2).unwrap();
        let decoded = image::load_from_memory(&bytes).unwrap().to_rgba8();
        assert_eq!(decoded.as_raw().as_slice(), rgba.as_slice());
    }

    #[test]
    fn resolve_output_path_never_clobbers_existing_files_by_default() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("girl.png");
        std::fs::write(&src, b"x").unwrap();
        let p1 = resolve_output_path(&src, None, None, "{name}_alpha", "png", false);
        assert_eq!(p1.file_name().unwrap(), "girl_alpha.png");
        std::fs::write(&p1, b"y").unwrap();
        let p2 = resolve_output_path(&src, None, None, "{name}_alpha", "png", false);
        assert_eq!(p2.file_name().unwrap(), "girl_alpha_2.png");
    }
}
