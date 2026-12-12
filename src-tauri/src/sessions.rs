//! PoseSnap-inspired persistent local session history (`data/sessions/`).
//!
//! Each saved session stores lightweight, self-contained artifacts:
//! - `session.json`: metadata, mode, refinement, framing, export settings, swatches
//! - `thumb.png`: 200px visual preview (cutout on dark checkerboard or original image)
//! - `base_mask.png`: 8-bit lossless ToonOut raw mask (~30–80 KB, restores with zero AI re-run!)
//! - `delta.rle`: PackBits-RLE compressed manual brush/selection delta (only if non-zero)
//! - `source.png`: copied ONLY for ephemeral clipboard pastes (disk files stay referenced in place)
//!
//! Deleting a history session removes ONLY `data/sessions/{id}/` and NEVER touches original
//! or exported files on disk.

use crate::{
    imaging::{
        encode::{encode_png_mask, encode_png_rgb},
        history::{packbits_decode, packbits_encode},
        refine::{fit_rgba_max_dim, make_thumbnail_rgb},
        ExportSettings, FramingSettings, RefinementSettings,
    },
    state::{HistoryItem, OperationMode},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

pub const MAX_SESSIONS: usize = 60;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub id: String,
    pub name: String,
    pub source_path: String,
    pub output_path: Option<String>,
    pub mode: OperationMode,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub output_width: Option<u32>,
    pub output_height: Option<u32>,
    pub has_cutout: bool,
    pub manual_edit_count: usize,
    pub metadata_stripped: bool,
    pub inference_ms: Option<u64>,
    #[serde(default)]
    pub model_id: Option<String>,
    pub has_thumb: bool,
    pub created_ms: u64,
    pub updated_ms: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionPayload {
    pub summary: SessionSummary,
    #[serde(default)]
    pub cached_source_file: Option<String>,
    #[serde(default)]
    pub bg_swatches: Vec<String>,
    #[serde(default)]
    pub refinement: RefinementSettings,
    #[serde(default)]
    pub framing: FramingSettings,
    #[serde(default)]
    pub export: ExportSettings,
}

pub struct SaveSessionInput<'a> {
    pub session_id: String,
    pub name: String,
    pub source_path: &'a Path,
    pub source_is_temp: bool,
    pub source_bytes: Option<&'a [u8]>,
    pub output_path: Option<String>,
    pub mode: OperationMode,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub output_width: Option<u32>,
    pub output_height: Option<u32>,
    pub rgb: &'a [u8],
    pub rendered_rgba: Option<(&'a [u8], u32, u32)>,
    pub raw_mask: Option<&'a [u8]>,
    pub brush_delta: Option<&'a [i8]>,
    pub manual_edit_count: usize,
    pub metadata_stripped: bool,
    pub inference_ms: Option<u64>,
    pub model_id: Option<String>,
    pub bg_swatches: Vec<String>,
    pub refinement: RefinementSettings,
    pub framing: FramingSettings,
    pub export: ExportSettings,
}

pub struct RestoredSession {
    pub payload: SessionPayload,
    pub resolved_source_path: PathBuf,
    pub source_bytes: Vec<u8>,
    pub raw_mask: Option<Vec<u8>>,
    pub brush_delta: Option<Vec<i8>>,
}

pub struct SessionStore {
    sessions_dir: PathBuf,
    index: Mutex<Vec<SessionSummary>>,
}

impl SessionStore {
    pub fn new(data_dir: &Path) -> Self {
        let sessions_dir = data_dir.join("sessions");
        let _ = fs::create_dir_all(&sessions_dir);
        let index_path = sessions_dir.join("index.json");

        let mut items: Vec<SessionSummary> = fs::read(&index_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();

        // Gracefully import legacy data/history.json entries on first upgrade if index is empty
        if items.is_empty() {
            let legacy_path = data_dir.join("history.json");
            if let Ok(bytes) = fs::read(&legacy_path) {
                if let Ok(legacy) = serde_json::from_slice::<Vec<HistoryItem>>(&bytes) {
                    items = legacy
                        .into_iter()
                        .take(MAX_SESSIONS)
                        .map(|h| SessionSummary {
                            id: h.id,
                            name: h.name,
                            source_path: h.source_path,
                            output_path: Some(h.output_path),
                            mode: h.mode,
                            format: h.format,
                            width: h.width,
                            height: h.height,
                            output_width: Some(h.width),
                            output_height: Some(h.height),
                            has_cutout: h.mode != OperationMode::MetadataOnly,
                            manual_edit_count: 0,
                            metadata_stripped: h.metadata_stripped,
                            inference_ms: None,
                            model_id: None,
                            has_thumb: false,
                            created_ms: h.timestamp_ms,
                            updated_ms: h.timestamp_ms,
                        })
                        .collect();
                    if !items.is_empty() {
                        let _ = write_json_atomic(&index_path, &items);
                    }
                }
            }
        }

        Self {
            sessions_dir,
            index: Mutex::new(items),
        }
    }

    pub fn list(&self) -> Vec<SessionSummary> {
        self.index
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn read_thumb(&self, id: &str) -> Option<Vec<u8>> {
        if !is_safe_id(id) {
            return None;
        }
        fs::read(self.sessions_dir.join(id).join("thumb.png")).ok()
    }

    /// Saves or updates a complete local session directory + index entry cleanly.
    pub fn save(&self, input: SaveSessionInput<'_>) -> Result<SessionSummary, String> {
        if !is_safe_id(&input.session_id) {
            return Err("Invalid session ID.".into());
        }
        let dir = self.sessions_dir.join(&input.session_id);
        fs::create_dir_all(&dir).map_err(|e| format!("Could not create session folder: {e}"))?;

        let now = now_ms();
        let existing = self
            .index
            .lock()
            .ok()
            .and_then(|g| g.iter().find(|s| s.id == input.session_id).cloned());

        // 1. Visual 200px thumbnail (cutout composited onto dark checkerboard so alpha pops!)
        let thumb_bytes = if let Some((rgba, rw, rh)) = input.rendered_rgba {
            make_checker_cutout_thumb(rgba, rw, rh, 200).ok()
        } else {
            make_thumbnail_rgb(input.rgb, input.width, input.height, 200)
                .ok()
                .and_then(|(trgb, tw, th)| encode_png_rgb(&trgb, tw, th).ok())
        };
        let has_thumb = if let Some(tb) = thumb_bytes {
            fs::write(dir.join("thumb.png"), tb).is_ok()
        } else {
            dir.join("thumb.png").is_file()
        };

        // 2. Lossless 8-bit ToonOut base mask (skips AI re-run on restore!)
        let mask_path = dir.join("base_mask.png");
        if let Some(mask) = input.raw_mask {
            let png = encode_png_mask(mask, input.width, input.height)?;
            fs::write(&mask_path, png)
                .map_err(|e| format!("Could not save session mask: {e}"))?;
        }

        // 3. Compact PackBits-RLE manual delta (only if non-zero)
        let delta_path = dir.join("delta.rle");
        if let Some(delta) = input.brush_delta {
            if delta.iter().any(|&v| v != 0) {
                let raw: Vec<u8> = delta.iter().map(|&v| v as u8).collect();
                let rle = packbits_encode(&raw);
                fs::write(&delta_path, rle)
                    .map_err(|e| format!("Could not save session edits: {e}"))?;
            } else {
                let _ = fs::remove_file(&delta_path);
            }
        } else {
            let _ = fs::remove_file(&delta_path);
        }

        // 4. For clipboard pastes (ephemeral temp files), copy source image into session folder
        let cached_source_file = if input.source_is_temp {
            let cached = dir.join("source.png");
            if !cached.is_file() {
                if let Some(bytes) = input.source_bytes {
                    let _ = fs::write(&cached, bytes);
                } else {
                    let _ = fs::copy(input.source_path, &cached);
                }
            }
            if cached.is_file() {
                Some("source.png".to_owned())
            } else {
                None
            }
        } else {
            None
        };

        let summary = SessionSummary {
            id: input.session_id.clone(),
            name: input.name,
            source_path: input.source_path.display().to_string(),
            output_path: input
                .output_path
                .or_else(|| existing.as_ref().and_then(|e| e.output_path.clone())),
            mode: input.mode,
            format: input.format,
            width: input.width,
            height: input.height,
            output_width: input.output_width,
            output_height: input.output_height,
            has_cutout: input.raw_mask.is_some(),
            manual_edit_count: input.manual_edit_count,
            metadata_stripped: input.metadata_stripped,
            inference_ms: input
                .inference_ms
                .or_else(|| existing.as_ref().and_then(|e| e.inference_ms)),
            model_id: input
                .model_id
                .or_else(|| existing.as_ref().and_then(|e| e.model_id.clone())),
            has_thumb,
            created_ms: existing.as_ref().map(|e| e.created_ms).unwrap_or(now),
            updated_ms: now,
        };

        let payload = SessionPayload {
            summary: summary.clone(),
            cached_source_file,
            bg_swatches: input.bg_swatches,
            refinement: input.refinement,
            framing: input.framing,
            export: input.export,
        };
        write_json_atomic(&dir.join("session.json"), &payload)?;

        // Update sorted index & prune oldest past MAX_SESSIONS
        if let Ok(mut guard) = self.index.lock() {
            guard.retain(|s| s.id != summary.id);
            guard.insert(0, summary.clone());
            while guard.len() > MAX_SESSIONS {
                if let Some(evicted) = guard.pop() {
                    if is_safe_id(&evicted.id) {
                        let _ = fs::remove_dir_all(self.sessions_dir.join(&evicted.id));
                    }
                }
            }
            let _ = write_json_atomic(&self.sessions_dir.join("index.json"), &*guard);
        }

        Ok(summary)
    }

    /// Loads a persisted local session back into memory (zero neural re-inference!).
    pub fn load(&self, id: &str) -> Result<RestoredSession, String> {
        if !is_safe_id(id) {
            return Err("Invalid session ID.".into());
        }
        let dir = self.sessions_dir.join(id);
        let json_path = dir.join("session.json");
        let payload: SessionPayload = if json_path.is_file() {
            let bytes = fs::read(&json_path)
                .map_err(|e| format!("Could not read saved session metadata: {e}"))?;
            serde_json::from_slice(&bytes)
                .map_err(|e| format!("Saved session metadata is corrupted: {e}"))?
        } else {
            // Fallback for legacy index-only entries imported from old history.json
            let summary = self
                .index
                .lock()
                .ok()
                .and_then(|g| g.iter().find(|s| s.id == id).cloned())
                .ok_or_else(|| "Session not found in local history.".to_owned())?;
            SessionPayload {
                summary,
                cached_source_file: None,
                bg_swatches: Vec::new(),
                refinement: RefinementSettings::default(),
                framing: FramingSettings::default(),
                export: ExportSettings::default(),
            }
        };

        let orig_path = PathBuf::from(&payload.summary.source_path);
        let resolved_source_path = if orig_path.is_file() {
            orig_path
        } else if let Some(ref cached) = payload.cached_source_file {
            let cp = dir.join(cached);
            if cp.is_file() {
                cp
            } else {
                return Err(format!(
                    "Original source image was moved or deleted: {}",
                    payload.summary.source_path
                ));
            }
        } else {
            return Err(format!(
                "Original source image was moved or deleted: {}",
                payload.summary.source_path
            ));
        };

        let source_bytes = fs::read(&resolved_source_path)
            .map_err(|e| format!("Could not read source image: {e}"))?;

        let expected_pixels = (payload.summary.width as usize) * (payload.summary.height as usize);
        let mask_path = dir.join("base_mask.png");
        let raw_mask = if mask_path.is_file() {
            let mbytes = fs::read(&mask_path)
                .map_err(|e| format!("Could not read saved session mask: {e}"))?;
            let img = image::load_from_memory(&mbytes)
                .map_err(|e| format!("Could not decode saved session mask: {e}"))?;
            let gray = img.to_luma8().into_raw();
            if gray.len() == expected_pixels {
                Some(gray)
            } else {
                None
            }
        } else {
            None
        };

        let delta_path = dir.join("delta.rle");
        let brush_delta = if delta_path.is_file() && expected_pixels > 0 {
            let rle = fs::read(&delta_path)
                .map_err(|e| format!("Could not read saved session edits: {e}"))?;
            let decoded = packbits_decode(&rle, expected_pixels);
            Some(decoded.into_iter().map(|b| b as i8).collect())
        } else {
            None
        };

        Ok(RestoredSession {
            payload,
            resolved_source_path,
            source_bytes,
            raw_mask,
            brush_delta,
        })
    }

    /// Removes ONLY the cached session folder and index entry. Never deletes user files.
    pub fn delete(&self, id: &str) -> Vec<SessionSummary> {
        if is_safe_id(id) {
            let _ = fs::remove_dir_all(self.sessions_dir.join(id));
        }
        if let Ok(mut guard) = self.index.lock() {
            guard.retain(|s| s.id != id);
            let _ = write_json_atomic(&self.sessions_dir.join("index.json"), &*guard);
            return guard.clone();
        }
        Vec::new()
    }
}

/// Composites an RGBA cutout thumbnail onto a crisp subtle dark checkerboard so transparency
/// is immediately readable in History cards.
fn make_checker_cutout_thumb(
    rgba: &[u8],
    w: u32,
    h: u32,
    max_dim: u32,
) -> Result<Vec<u8>, String> {
    let (trgba, tw, th) = fit_rgba_max_dim(rgba, w, h, max_dim)?;
    let mut rgb = vec![0u8; (tw * th * 3) as usize];
    for y in 0..th {
        for x in 0..tw {
            let idx = (y * tw + x) as usize;
            let checker = ((x / 8) + (y / 8)) % 2 == 0;
            let (bg_r, bg_g, bg_b) = if checker {
                (26u16, 30u16, 44u16)
            } else {
                (38u16, 43u16, 62u16)
            };
            let a = trgba[idx * 4 + 3] as u16;
            let inv = 255 - a;
            rgb[idx * 3] = ((trgba[idx * 4] as u16 * a + bg_r * inv + 127) / 255) as u8;
            rgb[idx * 3 + 1] = ((trgba[idx * 4 + 1] as u16 * a + bg_g * inv + 127) / 255) as u8;
            rgb[idx * 3 + 2] = ((trgba[idx * 4 + 2] as u16 * a + bg_b * inv + 127) / 255) as u8;
        }
    }
    encode_png_rgb(&rgb, tw, th)
}

fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    use std::io::Write;
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("tmp");
    let mut f = fs::File::create(&tmp)
        .map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    f.write_all(&bytes)
        .map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    f.sync_all()
        .map_err(|e| format!("Could not flush {}: {e}", path.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("Could not save {}: {e}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imaging::decode_image_bytes;

    #[test]
    fn saves_restores_and_deletes_session_on_real_ref_test_image_without_touching_source() {
        let ref_img = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("Ref")
            .join("Test Image.png");
        if !ref_img.is_file() {
            return;
        }
        let raw_bytes = fs::read(&ref_img).expect("read Ref/Test Image.png");
        let dec = decode_image_bytes(&raw_bytes).expect("decode Ref/Test Image.png");
        let n = (dec.width * dec.height) as usize;
        let mut mask = vec![0u8; n];
        for y in (dec.height / 4)..(dec.height * 3 / 4) {
            for x in (dec.width / 4)..(dec.width * 3 / 4) {
                mask[(y * dec.width + x) as usize] = 255;
            }
        }
        let mut delta = vec![0i8; n];
        for x in 10..40 {
            delta[10 * dec.width as usize + x] = -127;
            delta[20 * dec.width as usize + x] = 96;
        }

        let tmp = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(tmp.path());

        let custom_ref = RefinementSettings {
            halo_killer: 0.65,
            clean_haze: 0.05,
            ..Default::default()
        };

        let summary = store
            .save(SaveSessionInput {
                session_id: "sess-test-1".into(),
                name: "Test Image.png".into(),
                source_path: &ref_img,
                source_is_temp: false,
                source_bytes: None,
                output_path: None,
                mode: OperationMode::BgAndStripMeta,
                format: "png".into(),
                width: dec.width,
                height: dec.height,
                output_width: Some(dec.width),
                output_height: Some(dec.height),
                rgb: &dec.rgb,
                rendered_rgba: None,
                raw_mask: Some(&mask),
                brush_delta: Some(&delta),
                manual_edit_count: 2,
                metadata_stripped: true,
                inference_ms: Some(184),
                model_id: Some("BEN3 FP32".into()),
                bg_swatches: vec!["#0f243b".into()],
                refinement: custom_ref.clone(),
                framing: FramingSettings::default(),
                export: ExportSettings::default(),
            })
            .expect("save session");

        assert!(summary.has_thumb);
        assert!(summary.has_cutout);
        assert_eq!(summary.manual_edit_count, 2);
        assert!(store.read_thumb("sess-test-1").is_some());

        // Restore session and assert bit-exact raw mask, brush delta, and custom refinement
        let restored = store.load("sess-test-1").expect("load session");
        assert_eq!(restored.raw_mask.as_deref(), Some(mask.as_slice()));
        assert_eq!(restored.brush_delta.as_deref(), Some(delta.as_slice()));
        assert!((restored.payload.refinement.halo_killer - 0.65).abs() < 1e-5);
        assert_eq!(restored.payload.bg_swatches, vec!["#0f243b".to_string()]);

        // Delete removes session folder cleanly while leaving Ref/Test Image.png untouched!
        let remaining = store.delete("sess-test-1");
        assert!(remaining.is_empty());
        assert!(store.read_thumb("sess-test-1").is_none());
        assert!(ref_img.is_file(), "deleting session must NEVER delete source file");
    }
}
