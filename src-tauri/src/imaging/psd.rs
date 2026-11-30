//! Pure-Rust Adobe PSD v1 (`8BPS`) Non-Destructive Masked PSD Writer.
//! Emits:
//! - Untouched full-resolution original RGB layer (`Subject`)
//! - Editable User Supplied Layer Mask (Channel ID `-2`)
//! - Optional embedded ICC profile resource (`0x040F`)
//! - White-matted RGBA merged composite preview (so Photoshop, Clip Studio Paint,
//!   Krita, Affinity Photo, and Explorer thumbnails all display cleanly)
//! - PackBits RLE channel compression (method 1) for compact lossless files.

fn packbits_encode_row(row: &[u8], out: &mut Vec<u8>) {
    let n = row.len();
    let mut i = 0;
    while i < n {
        // Check for a run of >= 3 identical bytes
        let mut run = 1;
        while i + run < n && run < 128 && row[i + run] == row[i] {
            run += 1;
        }
        if run >= 3 {
            out.push((257 - run) as u8); // -(run - 1) in i8
            out.push(row[i]);
            i += run;
        } else {
            let lit_start = i;
            let mut lit_len = 0;
            while i < n && lit_len < 128 {
                let mut next_run = 1;
                while i + next_run < n && next_run < 3 && row[i + next_run] == row[i] {
                    next_run += 1;
                }
                if next_run >= 3 && lit_len > 0 {
                    break;
                }
                i += 1;
                lit_len += 1;
            }
            out.push((lit_len - 1) as u8);
            out.extend_from_slice(&row[lit_start..lit_start + lit_len]);
        }
    }
}

fn encode_plane_packbits(plane: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut row_lens = Vec::with_capacity(height);
    let mut compressed = Vec::with_capacity(plane.len() / 2);
    for y in 0..height {
        let start = compressed.len();
        packbits_encode_row(&plane[y * width..(y + 1) * width], &mut compressed);
        row_lens.push((compressed.len() - start) as u16);
    }
    let mut out = Vec::with_capacity(2 + height * 2 + compressed.len());
    out.extend_from_slice(&1u16.to_be_bytes()); // Compression = 1 (RLE PackBits)
    for len in row_lens {
        out.extend_from_slice(&len.to_be_bytes());
    }
    out.extend_from_slice(&compressed);
    out
}

/// Writes a spec-compliant Non-Destructive Masked PSD (`.psd`) containing:
/// - `original_rgb`: Untouched native RGB pixels (`width * height * 3`)
/// - `mask_alpha`: 8-bit grayscale alpha mask (`width * height`)
/// - `composite_rgba`: Optional defringed RGBA preview (`width * height * 4`) for merged image data
/// - `icc_profile`: Optional ICC color profile bytes embedded as Image Resource `0x040F`
pub fn write_masked_psd(
    original_rgb: &[u8],
    mask_alpha: &[u8],
    composite_rgba: &[u8],
    width: u32,
    height: u32,
    icc_profile: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || w > 30_000 || h > 30_000 {
        return Err("PSD dimensions must be between 1x1 and 30000x30000.".into());
    }
    if original_rgb.len() != w * h * 3 || mask_alpha.len() != w * h || composite_rgba.len() != w * h * 4 {
        return Err("Mismatched pixel buffer dimensions for PSD export.".into());
    }

    // Separate untouched original RGB planes for the layer
    let mut r_plane = vec![0u8; w * h];
    let mut g_plane = vec![0u8; w * h];
    let mut b_plane = vec![0u8; w * h];
    for i in 0..(w * h) {
        r_plane[i] = original_rgb[i * 3];
        g_plane[i] = original_rgb[i * 3 + 1];
        b_plane[i] = original_rgb[i * 3 + 2];
    }

    let ch_r = encode_plane_packbits(&r_plane, w, h);
    let ch_g = encode_plane_packbits(&g_plane, w, h);
    let ch_b = encode_plane_packbits(&b_plane, w, h);
    let ch_mask = encode_plane_packbits(mask_alpha, w, h);

    let mut out = Vec::with_capacity(ch_r.len() + ch_g.len() + ch_b.len() + ch_mask.len() * 2 + 4096);

    // 1. File Header Section (26 bytes)
    out.extend_from_slice(b"8BPS");
    out.extend_from_slice(&1u16.to_be_bytes()); // Version 1 (PSD)
    out.extend_from_slice(&[0u8; 6]);           // Reserved
    out.extend_from_slice(&4u16.to_be_bytes()); // 4 merged channels (R, G, B, Transparency)
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&8u16.to_be_bytes()); // 8 bits per channel
    out.extend_from_slice(&3u16.to_be_bytes()); // Color mode = RGB

    // 2. Color Mode Data Section (empty)
    out.extend_from_slice(&0u32.to_be_bytes());

    // 3. Image Resources Section (optional ICC profile 0x040F)
    if let Some(icc) = icc_profile {
        let mut res = Vec::with_capacity(12 + icc.len() + 1);
        res.extend_from_slice(b"8BIM");
        res.extend_from_slice(&0x040Fu16.to_be_bytes()); // ICC Profile resource ID
        res.extend_from_slice(&[0u8, 0u8]);             // Empty Pascal string (padded to even)
        res.extend_from_slice(&(icc.len() as u32).to_be_bytes());
        res.extend_from_slice(icc);
        if icc.len() % 2 == 1 {
            res.push(0);
        }
        out.extend_from_slice(&(res.len() as u32).to_be_bytes());
        out.extend_from_slice(&res);
    } else {
        out.extend_from_slice(&0u32.to_be_bytes());
    }

    // 4. Layer and Mask Information Section
    let mut layer_info = Vec::new();
    // Negative layer count (-1) tells Photoshop the first extra merged channel is transparency
    layer_info.extend_from_slice(&(-1i16).to_be_bytes());

    // Layer Record (1 layer: "Subject", full bounds, 4 channels: R=0, G=1, B=2, UserMask=-2)
    layer_info.extend_from_slice(&0i32.to_be_bytes());             // Top
    layer_info.extend_from_slice(&0i32.to_be_bytes());             // Left
    layer_info.extend_from_slice(&(height as i32).to_be_bytes());  // Bottom
    layer_info.extend_from_slice(&(width as i32).to_be_bytes());   // Right
    layer_info.extend_from_slice(&4u16.to_be_bytes());             // Number of channels
    for (id, data) in [(0i16, &ch_r), (1i16, &ch_g), (2i16, &ch_b), (-2i16, &ch_mask)] {
        layer_info.extend_from_slice(&id.to_be_bytes());
        layer_info.extend_from_slice(&(data.len() as u32).to_be_bytes());
    }
    layer_info.extend_from_slice(b"8BIM");
    layer_info.extend_from_slice(b"norm");
    layer_info.push(255); // Opacity
    layer_info.push(0);   // Clipping: base
    layer_info.push(0);   // Flags: visible, editable
    layer_info.push(0);   // Filler

    // Extra Data Field: Layer Mask Data + Blending Ranges + Layer Name
    let mut extra = Vec::new();
    // Layer Mask Data (20 bytes)
    extra.extend_from_slice(&20u32.to_be_bytes());
    extra.extend_from_slice(&0i32.to_be_bytes());            // Mask top
    extra.extend_from_slice(&0i32.to_be_bytes());            // Mask left
    extra.extend_from_slice(&(height as i32).to_be_bytes()); // Mask bottom
    extra.extend_from_slice(&(width as i32).to_be_bytes());  // Mask right
    extra.push(0);                                           // Default color (0 = hidden outside rect)
    extra.push(0);                                           // Flags (enabled, relative=false)
    extra.extend_from_slice(&0u16.to_be_bytes());            // Padding
    // Layer Blending Ranges (empty: 0 bytes)
    extra.extend_from_slice(&0u32.to_be_bytes());
    // Layer Name Pascal string padded to multiple of 4 ("Subject" = 1 len byte + 7 chars = 8 bytes)
    extra.push(7);
    extra.extend_from_slice(b"Subject");

    layer_info.extend_from_slice(&(extra.len() as u32).to_be_bytes());
    layer_info.extend_from_slice(&extra);

    // Channel Image Data in exact channel record order
    layer_info.extend_from_slice(&ch_r);
    layer_info.extend_from_slice(&ch_g);
    layer_info.extend_from_slice(&ch_b);
    layer_info.extend_from_slice(&ch_mask);
    if layer_info.len() % 2 == 1 {
        layer_info.push(0);
    }

    let mut layer_and_mask = Vec::with_capacity(layer_info.len() + 8);
    layer_and_mask.extend_from_slice(&(layer_info.len() as u32).to_be_bytes());
    layer_and_mask.extend_from_slice(&layer_info);
    layer_and_mask.extend_from_slice(&0u32.to_be_bytes()); // Global Layer Mask Info (empty)

    out.extend_from_slice(&(layer_and_mask.len() as u32).to_be_bytes());
    out.extend_from_slice(&layer_and_mask);

    // 5. Image Data Section (Merged white-matted RGB + Transparency Alpha, PackBits RLE)
    let mut m_r = vec![0u8; w * h];
    let mut m_g = vec![0u8; w * h];
    let mut m_b = vec![0u8; w * h];
    let mut m_a = vec![0u8; w * h];
    for i in 0..(w * h) {
        let a = composite_rgba[i * 4 + 3] as u16;
        let inv = 255 - a;
        m_r[i] = ((composite_rgba[i * 4] as u16 * a + 255 * inv + 127) / 255) as u8;
        m_g[i] = ((composite_rgba[i * 4 + 1] as u16 * a + 255 * inv + 127) / 255) as u8;
        m_b[i] = ((composite_rgba[i * 4 + 2] as u16 * a + 255 * inv + 127) / 255) as u8;
        m_a[i] = a as u8;
    }

    out.extend_from_slice(&1u16.to_be_bytes()); // Compression = 1 (PackBits RLE)
    let planes = [&m_r[..], &m_g[..], &m_b[..], &m_a[..]];
    let mut row_lens = Vec::with_capacity(h * 4);
    let mut body = Vec::with_capacity(w * h);
    for plane in planes {
        for y in 0..h {
            let start = body.len();
            packbits_encode_row(&plane[y * w..(y + 1) * w], &mut body);
            row_lens.push((body.len() - start) as u16);
        }
    }
    for len in row_lens {
        out.extend_from_slice(&len.to_be_bytes());
    }
    out.extend_from_slice(&body);

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_valid_masked_psd_readable_by_independent_parser() {
        let w = 16u32;
        let h = 12u32;
        let n = (w * h) as usize;
        let mut rgb = vec![0u8; n * 3];
        let mut mask = vec![0u8; n];
        let mut rgba = vec![0u8; n * 4];
        for i in 0..n {
            rgb[i * 3] = 200;
            rgb[i * 3 + 1] = 80;
            rgb[i * 3 + 2] = 160;
            mask[i] = if i % 2 == 0 { 255 } else { 0 };
            rgba[i * 4] = 200;
            rgba[i * 4 + 1] = 80;
            rgba[i * 4 + 2] = 160;
            rgba[i * 4 + 3] = mask[i];
        }

        let bytes = write_masked_psd(&rgb, &mask, &rgba, w, h, None).unwrap();
        let parsed = psd::Psd::from_bytes(&bytes).expect("PSD must parse cleanly");
        assert_eq!(parsed.width(), w);
        assert_eq!(parsed.height(), h);
        assert_eq!(parsed.layers().len(), 1);
        assert_eq!(parsed.layers()[0].name(), "Subject");
        let merged = parsed.rgba();
        assert_eq!(merged.len(), n * 4);
        assert_eq!(merged[3], 255);
        assert_eq!(merged[7], 0);
    }
}
