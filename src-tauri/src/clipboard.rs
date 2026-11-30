//! Win32 multi-format transparent PNG clipboard (fixes the Windows black-background paste bug).
//! Writes registered "PNG" + CF_HDROP (temp file) + CF_DIB (white-matted fallback) atomically.

use crate::imaging::encode::flatten_rgba_on_white;
use std::path::Path;

#[cfg(windows)]
mod win {
    use super::*;
    use windows_sys::Win32::{
        Foundation::HANDLE,
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard,
                RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE},
        },
        UI::Shell::DROPFILES,
    };

    const CF_DIB: u32 = 8;
    const CF_HDROP: u32 = 15;

    unsafe fn alloc_and_copy(bytes: &[u8]) -> Result<HANDLE, String> {
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if hmem.is_null() {
            return Err("Could not allocate clipboard memory".into());
        }
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            return Err("Could not lock clipboard memory".into());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
        GlobalUnlock(hmem);
        Ok(hmem)
    }

    fn build_dib_24(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
        let rgb = flatten_rgba_on_white(rgba);
        let w = width as usize;
        let h = height as usize;
        let row_stride = (w * 3).div_ceil(4) * 4;
        let img_size = row_stride * h;
        let mut dib = vec![0u8; 40 + img_size];
        // BITMAPINFOHEADER (40 bytes)
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[4..8].copy_from_slice(&(width as i32).to_le_bytes());
        dib[8..12].copy_from_slice(&(height as i32).to_le_bytes()); // bottom-up
        dib[12..14].copy_from_slice(&1u16.to_le_bytes()); // planes
        dib[14..16].copy_from_slice(&24u16.to_le_bytes()); // 24-bit BGR
        dib[16..20].copy_from_slice(&0u32.to_le_bytes()); // BI_RGB
        dib[20..24].copy_from_slice(&(img_size as u32).to_le_bytes());

        for y in 0..h {
            let dst_y = h - 1 - y;
            let dst_off = 40 + dst_y * row_stride;
            for x in 0..w {
                let s = (y * w + x) * 3;
                dib[dst_off + x * 3] = rgb[s + 2];     // B
                dib[dst_off + x * 3 + 1] = rgb[s + 1]; // G
                dib[dst_off + x * 3 + 2] = rgb[s];     // R
            }
        }
        dib
    }

    fn build_hdrop(path: &Path) -> Vec<u8> {
        let header_size = std::mem::size_of::<DROPFILES>();
        let wide: Vec<u16> = path
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain([0u16, 0u16])
            .collect();
        let mut buf = vec![0u8; header_size + wide.len() * 2];
        let df = DROPFILES {
            pFiles: header_size as u32,
            pt: windows_sys::Win32::Foundation::POINT { x: 0, y: 0 },
            fNC: 0,
            fWide: 1,
        };
        unsafe {
            std::ptr::copy_nonoverlapping(
                &df as *const DROPFILES as *const u8,
                buf.as_mut_ptr(),
                header_size,
            );
            std::ptr::copy_nonoverlapping(
                wide.as_ptr() as *const u8,
                buf.as_mut_ptr().add(header_size),
                wide.len() * 2,
            );
        }
        buf
    }

    fn register_png_format() -> u32 {
        let name: Vec<u16> = "PNG".encode_utf16().chain(Some(0)).collect();
        unsafe { RegisterClipboardFormatW(name.as_ptr()) }
    }

    pub fn write_transparent_png(
        png_bytes: &[u8],
        rgba: &[u8],
        width: u32,
        height: u32,
        temp_file: Option<&Path>,
    ) -> Result<(), String> {
        let png_fmt = register_png_format();
        let dib = build_dib_24(rgba, width, height);
        let hdrop = temp_file.map(build_hdrop);

        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return Err("Clipboard is busy in another application. Try again.".into());
            }
            EmptyClipboard();

            if png_fmt != 0 {
                if let Ok(h_png) = alloc_and_copy(png_bytes) {
                    SetClipboardData(png_fmt, h_png);
                }
            }
            if let Some(ref drop_bytes) = hdrop {
                if let Ok(h_drop) = alloc_and_copy(drop_bytes) {
                    SetClipboardData(CF_HDROP, h_drop);
                }
            }
            if let Ok(h_dib) = alloc_and_copy(&dib) {
                SetClipboardData(CF_DIB, h_dib);
            }

            CloseClipboard();
        }
        Ok(())
    }

    pub fn read_image_bytes() -> Result<Vec<u8>, String> {
        let png_fmt = register_png_format();
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return Err("Could not open Windows clipboard.".into());
            }
            let result = (|| -> Result<Vec<u8>, String> {
                // 1. Prefer lossless PNG stream if present
                if png_fmt != 0 {
                    let h = GetClipboardData(png_fmt);
                    if !h.is_null() {
                        let size = GlobalSize(h);
                        let ptr = GlobalLock(h);
                        if !ptr.is_null() && size > 8 {
                            let bytes = std::slice::from_raw_parts(ptr as *const u8, size).to_vec();
                            GlobalUnlock(h);
                            return Ok(bytes);
                        }
                    }
                }
                // 2. File drop (copied PNG/JPG/WebP from Explorer)
                let h_drop = GetClipboardData(CF_HDROP);
                if !h_drop.is_null() {
                    let size = GlobalSize(h_drop);
                    let ptr = GlobalLock(h_drop);
                    if !ptr.is_null() && size > std::mem::size_of::<DROPFILES>() {
                        let df = &*(ptr as *const DROPFILES);
                        let offset = df.pFiles as usize;
                        if offset < size && df.fWide != 0 {
                            let u16_slice = std::slice::from_raw_parts(
                                (ptr as *const u8).add(offset) as *const u16,
                                (size - offset) / 2,
                            );
                            let end = u16_slice.iter().position(|&c| c == 0).unwrap_or(0);
                            let path_str = String::from_utf16_lossy(&u16_slice[..end]);
                            GlobalUnlock(h_drop);
                            if !path_str.is_empty() {
                                return std::fs::read(&path_str)
                                    .map_err(|e| format!("Could not read clipboard file: {e}"));
                            }
                        } else {
                            GlobalUnlock(h_drop);
                        }
                    }
                }
                // 3. Standard CF_DIB bitmap -> wrap with 14-byte BMP file header so `image` decodes cleanly
                let h_dib = GetClipboardData(CF_DIB);
                if !h_dib.is_null() {
                    let size = GlobalSize(h_dib);
                    let ptr = GlobalLock(h_dib);
                    if !ptr.is_null() && size >= 40 {
                        let dib = std::slice::from_raw_parts(ptr as *const u8, size);
                        let header_size = u32::from_le_bytes([dib[0], dib[1], dib[2], dib[3]]);
                        let bpp = u16::from_le_bytes([dib[14], dib[15]]);
                        let compression = u32::from_le_bytes([dib[16], dib[17], dib[18], dib[19]]);
                        let colors_used = u32::from_le_bytes([dib[32], dib[33], dib[34], dib[35]]);
                        let extra_masks = if compression == 3 && header_size == 40 { 12 } else { 0 };
                        let palette = if bpp <= 8 {
                            (if colors_used == 0 { 1u32 << bpp } else { colors_used }) * 4
                        } else {
                            colors_used * 4
                        };
                        let pixel_offset = 14 + header_size + extra_masks + palette;
                        let total_size = 14 + size as u32;
                        let mut bmp = Vec::with_capacity(total_size as usize);
                        bmp.extend_from_slice(b"BM");
                        bmp.extend_from_slice(&total_size.to_le_bytes());
                        bmp.extend_from_slice(&0u32.to_le_bytes());
                        bmp.extend_from_slice(&pixel_offset.to_le_bytes());
                        bmp.extend_from_slice(dib);
                        GlobalUnlock(h_dib);

                        // Re-encode BMP into clean PNG bytes
                        let decoded = image::load_from_memory(&bmp)
                            .map_err(|e| format!("Could not decode clipboard bitmap: {e}"))?;
                        let rgba = decoded.to_rgba8();
                        return crate::imaging::encode::encode_png_rgba(
                            rgba.as_raw(),
                            rgba.width(),
                            rgba.height(),
                            crate::imaging::PngCompression::Fast,
                        );
                    }
                }
                Err("No image found on the clipboard. Copy an image or file first.".into())
            })();
            CloseClipboard();
            result
        }
    }
}

pub fn copy_transparent_png(
    png_bytes: &[u8],
    rgba: &[u8],
    width: u32,
    height: u32,
    temp_file: Option<&Path>,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        win::write_transparent_png(png_bytes, rgba, width, height, temp_file)
    }
    #[cfg(not(windows))]
    {
        let _ = (png_bytes, rgba, width, height, temp_file);
        Err("Clipboard copy is supported in the Windows desktop app.".into())
    }
}

pub fn paste_image_bytes() -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    {
        win::read_image_bytes()
    }
    #[cfg(not(windows))]
    {
        Err("Clipboard paste is supported in the Windows desktop app.".into())
    }
}
