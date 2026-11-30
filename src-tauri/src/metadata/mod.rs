//! Container-level metadata inspection, byte-lossless stripping (zero pixel re-encode),
//! and selective chunk preservation for PNG, JPEG, and WebP via `img-parts`.

use img_parts::{
    jpeg::{markers, Jpeg, JpegSegment},
    png::{Png, PngChunk},
    webp::WebP,
    Bytes, ImageEXIF, ImageICC,
};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataEntry {
    pub chunk_type: String,
    pub key: String,
    pub preview: String,
    pub byte_len: usize,
    pub is_ai_generation: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataReport {
    pub format: String,
    pub source_tag: Option<String>,
    pub has_ai_metadata: bool,
    pub has_any_metadata: bool,
    pub has_color_profile: bool,
    pub total_metadata_bytes: usize,
    pub entries: Vec<MetadataEntry>,
}

/// Preserved chunks extracted from a source image so they can be cleanly spliced
/// back onto a newly encoded cutout PNG without corrupting color management.
#[derive(Clone, Debug, Default)]
pub struct PreservedPngChunks {
    /// Color & DPI chunks that must appear before the first `IDAT` chunk (`iCCP`, `sRGB`, `gAMA`, `cHRM`, `pHYs`).
    pub pre_idat: Vec<PngChunk>,
    /// AI generation / text chunks (`tEXt`, `iTXt`, `zTXt`, `eXIf`) placed before `IEND`.
    pub text_meta: Vec<PngChunk>,
}

const PNG_COLOR_CHUNKS: &[[u8; 4]] = &[*b"iCCP", *b"sRGB", *b"gAMA", *b"cHRM", *b"pHYs"];
const PNG_META_CHUNKS: &[[u8; 4]] = &[*b"tEXt", *b"iTXt", *b"zTXt", *b"eXIf", *b"tIME"];

fn is_ai_keyword(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "prompt"
            | "workflow"
            | "parameters"
            | "comment"
            | "description"
            | "software"
            | "source"
            | "generation time"
            | "dream"
            | "sd-metadata"
            | "invokeai_metadata"
            | "title"
    )
}

fn detect_source_tag(entries: &[MetadataEntry]) -> Option<String> {
    let has = |k: &str| {
        entries
            .iter()
            .any(|e| e.key.eq_ignore_ascii_case(k) || e.preview.contains(k))
    };
    if has("workflow") || has("prompt") {
        if entries.iter().any(|e| {
            e.preview.to_ascii_lowercase().contains("anima")
                || e.preview.to_ascii_lowercase().contains("circlestone")
        }) {
            return Some("ComfyUI · Anima".into());
        }
        return Some("ComfyUI Workflow".into());
    }
    if has("parameters") {
        return Some("A1111 / Forge".into());
    }
    if entries
        .iter()
        .any(|e| e.key.eq_ignore_ascii_case("software") && e.preview.contains("NovelAI"))
    {
        return Some("NovelAI".into());
    }
    if entries.iter().any(|e| e.is_ai_generation) {
        return Some("AI Generation".into());
    }
    if !entries.is_empty() {
        return Some("EXIF / Text".into());
    }
    None
}

fn parse_png_text_preview(chunk: &PngChunk) -> (String, String) {
    let data = chunk.contents();
    let nul = data.iter().position(|&b| b == 0).unwrap_or(data.len().min(40));
    let key = String::from_utf8_lossy(&data[..nul]).to_string();
    let kind = chunk.kind();
    let raw_val = if kind == *b"tEXt" && nul + 1 < data.len() {
        String::from_utf8_lossy(&data[nul + 1..]).to_string()
    } else if kind == *b"iTXt" && nul + 3 < data.len() {
        // iTXt: keyword\0 compression_flag compression_method lang\0 translated\0 text
        let compressed = data[nul + 1] != 0;
        if compressed {
            format!("(compressed iTXt · {} bytes)", data.len())
        } else {
            let rest = &data[nul + 3..];
            let mut zeros = rest.iter().enumerate().filter(|(_, &b)| b == 0).map(|(i, _)| i);
            let _ = zeros.next();
            let text_start = zeros.next().map(|i| i + 1).unwrap_or(0);
            String::from_utf8_lossy(&rest[text_start.min(rest.len())..]).to_string()
        }
    } else if kind == *b"zTXt" {
        format!("(compressed zTXt · {} bytes)", data.len())
    } else {
        format!("({} bytes)", data.len())
    };
    let preview = if raw_val.chars().count() > 600 {
        let truncated: String = raw_val.chars().take(600).collect();
        format!("{truncated}…")
    } else {
        raw_val
    };
    (key, preview)
}

/// Inspects metadata chunks in PNG, JPEG, or WebP bytes without decoding pixel data.
pub fn inspect_metadata(bytes: &[u8]) -> MetadataReport {
    let mut entries = Vec::new();
    let mut has_color_profile = false;
    let mut format = "unknown".to_owned();

    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        format = "png".into();
        if let Ok(png) = Png::from_bytes(Bytes::copy_from_slice(bytes)) {
            for chunk in png.chunks() {
                let kind = chunk.kind();
                if kind == *b"iCCP" || kind == *b"sRGB" {
                    has_color_profile = true;
                }
                if PNG_META_CHUNKS.contains(&kind) {
                    let chunk_type = String::from_utf8_lossy(&kind).to_string();
                    let (key, preview) = if kind == *b"eXIf" {
                        ("EXIF".into(), format!("Binary EXIF ({} bytes)", chunk.contents().len()))
                    } else if kind == *b"tIME" {
                        ("Timestamp".into(), format!("PNG tIME ({} bytes)", chunk.contents().len()))
                    } else {
                        parse_png_text_preview(chunk)
                    };
                    let ai = is_ai_keyword(&key)
                        || (kind == *b"eXIf" && chunk.contents().windows(6).any(|w| w == b"prompt"));
                    entries.push(MetadataEntry {
                        chunk_type,
                        key,
                        preview,
                        byte_len: chunk.contents().len(),
                        is_ai_generation: ai,
                    });
                }
            }
        }
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        format = "jpg".into();
        if let Ok(jpeg) = Jpeg::from_bytes(Bytes::copy_from_slice(bytes)) {
            for seg in jpeg.segments() {
                let m = seg.marker();
                let data = seg.contents();
                if m == markers::APP2 && data.starts_with(b"ICC_PROFILE\0") {
                    has_color_profile = true;
                } else if m == markers::APP1 {
                    let is_xmp = data.starts_with(b"http://ns.adobe.com/xap/");
                    let key = if is_xmp { "XMP" } else { "EXIF" }.to_owned();
                    let preview = if is_xmp {
                        String::from_utf8_lossy(&data[..data.len().min(600)]).to_string()
                    } else {
                        format!("JPEG EXIF segment ({} bytes)", data.len())
                    };
                    let ai = data.windows(10).any(|w| w == b"parameters" || w == b"\"workflow\"");
                    entries.push(MetadataEntry {
                        chunk_type: "APP1".into(),
                        key,
                        preview,
                        byte_len: data.len(),
                        is_ai_generation: ai,
                    });
                } else if m == markers::COM {
                    let text = String::from_utf8_lossy(&data[..data.len().min(600)]).to_string();
                    let ai = text.contains("Steps:") || text.contains("workflow") || text.contains("prompt");
                    entries.push(MetadataEntry {
                        chunk_type: "COM".into(),
                        key: "Comment".into(),
                        preview: text,
                        byte_len: data.len(),
                        is_ai_generation: ai,
                    });
                } else if m == markers::APP13 {
                    entries.push(MetadataEntry {
                        chunk_type: "APP13".into(),
                        key: "IPTC / Photoshop".into(),
                        preview: format!("Binary APP13 ({} bytes)", data.len()),
                        byte_len: data.len(),
                        is_ai_generation: false,
                    });
                }
            }
        }
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        format = "webp".into();
        if let Ok(webp) = WebP::from_bytes(Bytes::copy_from_slice(bytes)) {
            for chunk in webp.chunks() {
                let id = chunk.id();
                if id == *b"ICCP" {
                    has_color_profile = true;
                } else if id == *b"EXIF" || id == *b"XMP " {
                    if let Some(data) = chunk.content().data() {
                        let chunk_type = String::from_utf8_lossy(&id).trim().to_string();
                        let preview = if id == *b"XMP " {
                            String::from_utf8_lossy(&data[..data.len().min(600)]).to_string()
                        } else {
                            format!("WebP EXIF ({} bytes)", data.len())
                        };
                        let ai = data.windows(6).any(|w| w == b"prompt")
                            || data.windows(10).any(|w| w == b"parameters");
                        entries.push(MetadataEntry {
                            chunk_type: chunk_type.clone(),
                            key: chunk_type,
                            preview,
                            byte_len: data.len(),
                            is_ai_generation: ai,
                        });
                    }
                }
            }
        }
    }

    let total_metadata_bytes = entries.iter().map(|e| e.byte_len).sum();
    let has_ai_metadata = entries.iter().any(|e| e.is_ai_generation);
    let has_any_metadata = !entries.is_empty();
    let source_tag = detect_source_tag(&entries);

    MetadataReport {
        format,
        source_tag,
        has_ai_metadata,
        has_any_metadata,
        has_color_profile,
        total_metadata_bytes,
        entries,
    }
}

/// Extracts color-management and text metadata chunks from a source PNG (if PNG).
pub fn extract_png_chunks(bytes: &[u8]) -> PreservedPngChunks {
    let mut out = PreservedPngChunks::default();
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return out;
    }
    if let Ok(png) = Png::from_bytes(Bytes::copy_from_slice(bytes)) {
        for chunk in png.chunks() {
            let kind = chunk.kind();
            if PNG_COLOR_CHUNKS.contains(&kind) {
                out.pre_idat.push(chunk.clone());
            } else if PNG_META_CHUNKS.contains(&kind) {
                out.text_meta.push(chunk.clone());
            }
        }
    }
    out
}

/// Extracts an embedded ICC profile (if present) from PNG, JPEG, or WebP.
pub fn extract_icc_profile(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        let jpeg = Jpeg::from_bytes(Bytes::copy_from_slice(bytes)).ok()?;
        let mut parts: Vec<(u8, Vec<u8>)> = Vec::new();
        for seg in jpeg.segments() {
            let data = seg.contents();
            if seg.marker() == markers::APP2 && data.len() > 14 && data.starts_with(b"ICC_PROFILE\0") {
                parts.push((data[12], data[14..].to_vec()));
            }
        }
        if !parts.is_empty() {
            parts.sort_by_key(|(seq, _)| *seq);
            return Some(parts.into_iter().flat_map(|(_, b)| b).collect());
        }
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        let webp = WebP::from_bytes(Bytes::copy_from_slice(bytes)).ok()?;
        return webp.icc_profile().map(|b| b.to_vec());
    }
    None
}

/// Splices preserved color chunks (and optionally AI text/EXIF chunks) into a newly encoded PNG.
pub fn splice_png_chunks(
    encoded_png: Vec<u8>,
    preserved: &PreservedPngChunks,
    keep_color_profile: bool,
    keep_ai_metadata: bool,
) -> Result<Vec<u8>, String> {
    if !keep_color_profile && !keep_ai_metadata {
        return Ok(encoded_png);
    }
    let mut png = Png::from_bytes(Bytes::from(encoded_png))
        .map_err(|e| format!("Failed to parse output PNG for metadata splice: {e}"))?;

    if keep_color_profile && !preserved.pre_idat.is_empty() {
        // Avoid duplicating chunks already written by encoder (e.g. sRGB/gAMA).
        let existing_kinds: Vec<[u8; 4]> = png.chunks().iter().map(|c| c.kind()).collect();
        let insert_pos = png
            .chunks()
            .iter()
            .position(|c| c.kind() == *b"PLTE" || c.kind() == *b"IDAT")
            .unwrap_or(1);
        let mut offset = 0;
        for chunk in &preserved.pre_idat {
            if !existing_kinds.contains(&chunk.kind()) {
                png.chunks_mut().insert(insert_pos + offset, chunk.clone());
                offset += 1;
            }
        }
    }

    if keep_ai_metadata && !preserved.text_meta.is_empty() {
        let iend_pos = png
            .chunks()
            .iter()
            .position(|c| c.kind() == *b"IEND")
            .unwrap_or(png.chunks().len());
        for (idx, chunk) in preserved.text_meta.iter().enumerate() {
            png.chunks_mut().insert(iend_pos + idx, chunk.clone());
        }
    }

    let mut out = Vec::new();
    png.encoder()
        .write_to(&mut out)
        .map_err(|e| format!("Failed to write spliced PNG: {e}"))?;
    Ok(out)
}

/// Byte-lossless container metadata stripper for PNG, JPEG, and WebP.
/// Drops prompt/workflow/EXIF/XMP/comment chunks WITHOUT decoding or re-encoding pixel streams!
pub fn strip_metadata_lossless(
    bytes: &[u8],
    keep_color_profile: bool,
) -> Result<(Vec<u8>, usize), String> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let mut png = Png::from_bytes(Bytes::copy_from_slice(bytes))
            .map_err(|e| format!("Invalid PNG container: {e}"))?;
        let mut removed = 0usize;
        png.chunks_mut().retain(|chunk| {
            let kind = chunk.kind();
            let drop_meta = PNG_META_CHUNKS.contains(&kind);
            let drop_color = !keep_color_profile && matches!(&kind, b"iCCP" | b"sRGB" | b"gAMA" | b"cHRM");
            if drop_meta || drop_color {
                removed += 1;
                false
            } else {
                true
            }
        });
        let mut out = Vec::with_capacity(bytes.len());
        png.encoder()
            .write_to(&mut out)
            .map_err(|e| format!("PNG strip encode failed: {e}"))?;
        return Ok((out, removed));
    }

    if bytes.starts_with(&[0xFF, 0xD8]) {
        let mut jpeg = Jpeg::from_bytes(Bytes::copy_from_slice(bytes))
            .map_err(|e| format!("Invalid JPEG container: {e}"))?;
        let mut removed = 0usize;
        jpeg.segments_mut().retain(|seg: &JpegSegment| {
            let m = seg.marker();
            let is_icc = m == markers::APP2 && seg.contents().starts_with(b"ICC_PROFILE\0");
            let drop_meta = matches!(m, markers::APP1 | markers::APP13 | markers::COM);
            let drop_color = !keep_color_profile && is_icc;
            if drop_meta || drop_color {
                removed += 1;
                false
            } else {
                true
            }
        });
        let mut out = Vec::with_capacity(bytes.len());
        jpeg.encoder()
            .write_to(&mut out)
            .map_err(|e| format!("JPEG strip encode failed: {e}"))?;
        return Ok((out, removed));
    }

    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        let mut webp = WebP::from_bytes(Bytes::copy_from_slice(bytes))
            .map_err(|e| format!("Invalid WebP container: {e}"))?;
        let mut removed = 0usize;
        if webp.has_chunk(*b"EXIF") {
            webp.set_exif(None);
            removed += 1;
        }
        if webp.has_chunk(*b"XMP ") {
            webp.remove_chunks_by_id(*b"XMP ");
            removed += 1;
        }
        if !keep_color_profile && webp.has_chunk(*b"ICCP") {
            webp.set_icc_profile(None);
            removed += 1;
        }
        let mut out = Vec::with_capacity(bytes.len());
        webp.encoder()
            .write_to(&mut out)
            .map_err(|e| format!("WebP strip encode failed: {e}"))?;
        return Ok((out, removed));
    }

    Err("Unsupported image format for lossless metadata stripping (supported: PNG, JPG, WebP).".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_test_png_with_comfy_metadata() -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut buf, 4, 4);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(&[128u8; 4 * 4 * 4]).unwrap();
        }
        let mut png = Png::from_bytes(Bytes::from(buf)).unwrap();
        let iend = png.chunks().len() - 1;
        png.chunks_mut().insert(
            iend,
            PngChunk::new(
                *b"tEXt",
                Bytes::from_static(b"prompt\0{\"1\":{\"class_type\":\"AnimaLoader\"}}"),
            ),
        );
        png.chunks_mut().insert(
            iend + 1,
            PngChunk::new(
                *b"tEXt",
                Bytes::from_static(b"workflow\0{\"nodes\":[\"circlestone_anima\"]}"),
            ),
        );
        // Add sRGB chunk before IDAT
        let idat_pos = png.chunks().iter().position(|c| c.kind() == *b"IDAT").unwrap();
        png.chunks_mut()
            .insert(idat_pos, PngChunk::new(*b"sRGB", Bytes::from_static(&[0])));
        let mut out = Vec::new();
        png.encoder().write_to(&mut out).unwrap();
        out
    }

    #[test]
    fn inspects_comfyui_anima_chunks_accurately() {
        let png_bytes = make_test_png_with_comfy_metadata();
        let report = inspect_metadata(&png_bytes);
        assert_eq!(report.format, "png");
        assert!(report.has_ai_metadata);
        assert!(report.has_color_profile);
        assert_eq!(report.source_tag.as_deref(), Some("ComfyUI · Anima"));
        assert_eq!(report.entries.len(), 2);
    }

    #[test]
    fn strips_png_metadata_with_byte_exact_idat_pixels() {
        let original = make_test_png_with_comfy_metadata();
        let orig_idat: Vec<Vec<u8>> = Png::from_bytes(Bytes::copy_from_slice(&original))
            .unwrap()
            .chunks()
            .iter()
            .filter(|c| c.kind() == *b"IDAT")
            .map(|c| c.contents().to_vec())
            .collect();

        let (stripped, removed) = strip_metadata_lossless(&original, true).unwrap();
        assert_eq!(removed, 2);

        let report = inspect_metadata(&stripped);
        assert!(!report.has_ai_metadata);
        assert!(!report.has_any_metadata);
        assert!(report.has_color_profile); // sRGB preserved!

        let new_idat: Vec<Vec<u8>> = Png::from_bytes(Bytes::copy_from_slice(&stripped))
            .unwrap()
            .chunks()
            .iter()
            .filter(|c| c.kind() == *b"IDAT")
            .map(|c| c.contents().to_vec())
            .collect();
        assert_eq!(orig_idat, new_idat, "IDAT pixel stream must remain byte-for-byte untouched");
    }

    #[test]
    fn splices_preserved_chunks_onto_new_png() {
        let original = make_test_png_with_comfy_metadata();
        let preserved = extract_png_chunks(&original);

        let mut clean = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut clean, 4, 4);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(&[200u8; 4 * 4 * 4]).unwrap();
        }
        let spliced = splice_png_chunks(clean, &preserved, true, true).unwrap();
        let report = inspect_metadata(&spliced);
        assert!(report.has_ai_metadata);
        assert!(report.has_color_profile);
        assert_eq!(report.entries.len(), 2);
    }
}
