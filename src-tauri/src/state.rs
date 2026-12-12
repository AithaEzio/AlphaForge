//! Portable folder layout, persistent settings, history, bounded 32 MB LRU cache,
//! and active image editing session state.

use crate::{
    engine::{DevicePreference, EngineManager, ModelId},
    engagement,
    imaging::{
        encode::encode_png_rgb,
        history::{MaskHistory, UndoState},
        refine::{make_thumbnail_rgb, CropRect, RenderedCutout},
        DecodedImage, ExportSettings, FramingSettings, RefinementSettings,
    },
    metadata::MetadataReport,
    sessions::SessionStore,
};
use lru::LruCache;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum OperationMode {
    #[default]
    RemoveBg,
    BgAndStripMeta,
    MetadataOnly,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Neon,
    Light,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PreviewQuality {
    #[default]
    Native,
    Balanced,
    Fast,
}

impl PreviewQuality {
    pub fn max_dim(self) -> Option<u32> {
        match self {
            PreviewQuality::Native => None,
            PreviewQuality::Balanced => Some(2048),
            PreviewQuality::Fast => Some(1024),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default)]
    pub theme: Theme,
    #[serde(default = "default_motion")]
    pub motion: String, // "auto" | "reduced"
    #[serde(default = "default_true")]
    pub show_curtain: bool,
    #[serde(default)]
    pub onboarded: bool,
    #[serde(default = "default_true")]
    pub auto_close_notices: bool,
    #[serde(default = "default_notice_secs")]
    pub notice_duration_secs: u64,
    #[serde(default)]
    pub preview_quality: PreviewQuality,
    #[serde(default)]
    pub mode: OperationMode,
    #[serde(default)]
    pub active_model: ModelId,
    #[serde(default)]
    pub device: DevicePreference,
    #[serde(default = "default_idle_secs")]
    pub idle_unload_secs: u64,
    #[serde(default)]
    pub refinement: RefinementSettings,
    #[serde(default)]
    pub framing: FramingSettings,
    #[serde(default)]
    pub export: ExportSettings,
}

fn default_motion() -> String {
    "auto".into()
}
fn default_true() -> bool {
    true
}
fn default_idle_secs() -> u64 {
    60
}
fn default_notice_secs() -> u64 {
    10
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            motion: "auto".into(),
            show_curtain: true,
            onboarded: false,
            auto_close_notices: true,
            notice_duration_secs: 10,
            preview_quality: PreviewQuality::Native,
            mode: OperationMode::RemoveBg,
            active_model: ModelId::Hybrid,
            device: DevicePreference::Auto,
            idle_unload_secs: 60,
            refinement: RefinementSettings::default(),
            framing: FramingSettings::default(),
            export: ExportSettings::default(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: String,
    pub name: String,
    pub source_path: String,
    pub output_path: String,
    pub mode: OperationMode,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub timestamp_ms: u64,
    pub metadata_stripped: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedImageSummary {
    pub id: String,
    pub name: String,
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub output_width: Option<u32>,
    pub output_height: Option<u32>,
    pub crop_rect: Option<CropRect>,
    pub bg_swatches: Vec<String>,
    pub undo_state: UndoState,
    pub file_bytes: usize,
    pub metadata: MetadataReport,
    pub has_cutout: bool,
    pub status: String, // "queued" | "processing" | "done" | "edited" | "failed"
    pub output_path: Option<String>,
    pub error: Option<String>,
    pub relative_subdir: Option<String>,
    pub inference_ms: Option<u64>,
    pub model_used: Option<String>,
    pub revision: u64,
}

pub struct QueueItem {
    pub id: String,
    pub session_id: Option<String>,
    pub name: String,
    pub path: PathBuf,
    pub relative_subdir: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub output_width: Option<u32>,
    pub output_height: Option<u32>,
    pub crop_rect: Option<CropRect>,
    pub bg_swatches: Vec<String>,
    pub undo_state: UndoState,
    pub file_bytes: usize,
    pub metadata: MetadataReport,
    pub status: String,
    pub output_path: Option<PathBuf>,
    pub error: Option<String>,
    pub inference_ms: Option<u64>,
    pub model_used: Option<String>,
    pub has_cutout: bool,
    pub revision: u64,
    /// Optional per-item refinement override
    pub refinement_override: Option<RefinementSettings>,
    /// Optional per-item framing override
    pub framing_override: Option<FramingSettings>,
}

impl QueueItem {
    pub fn summary(&self) -> LoadedImageSummary {
        LoadedImageSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            path: self.path.display().to_string(),
            width: self.width,
            height: self.height,
            output_width: self.output_width,
            output_height: self.output_height,
            crop_rect: self.crop_rect,
            bg_swatches: self.bg_swatches.clone(),
            undo_state: self.undo_state.clone(),
            file_bytes: self.file_bytes,
            metadata: self.metadata.clone(),
            has_cutout: self.has_cutout,
            status: self.status.clone(),
            output_path: self.output_path.as_ref().map(|p| p.display().to_string()),
            error: self.error.clone(),
            relative_subdir: self.relative_subdir.as_ref().map(|p| p.display().to_string()),
            inference_ms: self.inference_ms,
            model_used: self.model_used.clone(),
            revision: self.revision,
        }
    }
}

pub struct RefineEntrySnapshot {
    pub brush_delta: Option<Vec<i8>>,
    pub history: MaskHistory,
}

/// Holds full-resolution buffers ONLY for the single currently inspected image,
/// keeping memory flat regardless of batch queue length.
pub struct ActiveSession {
    pub item_id: String,
    pub source_bytes: Vec<u8>,
    pub decoded: DecodedImage,
    pub raw_mask: Option<Vec<u8>>,
    pub brush_delta: Option<Vec<i8>>,
    pub history: MaskHistory,
    pub refine_entry: Option<RefineEntrySnapshot>,
    pub rendered: Option<RenderedCutout>,
    pub rendered_for_refine_studio: bool,
    pub preview_original_png: Vec<u8>,
    pub preview_cropped_original_png: Option<Vec<u8>>,
    pub preview_cutout_png: Option<Vec<u8>>,
    pub preview_mask_png: Option<Vec<u8>>,
    pub preview_audit_png: Option<Vec<u8>>,
}

/// Bounded byte-budget LRU cache for thumbnails (capped at ~64 MB).
pub struct ByteLruCache {
    cache: LruCache<String, Vec<u8>>,
    bytes: usize,
    max_bytes: usize,
}

impl ByteLruCache {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            cache: LruCache::new(NonZeroUsize::new(512).unwrap()),
            bytes: 0,
            max_bytes,
        }
    }

    pub fn get(&mut self, key: &str) -> Option<Vec<u8>> {
        self.cache.get(key).cloned()
    }

    pub fn insert(&mut self, key: String, val: Vec<u8>) {
        let len = val.len();
        if let Some(old) = self.cache.put(key, val) {
            self.bytes = self.bytes.saturating_sub(old.len());
        }
        self.bytes += len;
        while self.bytes > self.max_bytes {
            if let Some((_, evicted)) = self.cache.pop_lru() {
                self.bytes = self.bytes.saturating_sub(evicted.len());
            } else {
                break;
            }
        }
    }

    pub fn clear(&mut self) {
        self.cache.clear();
        self.bytes = 0;
    }
}

pub struct AppState {
    pub root: PathBuf,
    pub data_dir: PathBuf,
    pub models_dir: PathBuf,
    pub ort_runtime_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub temp_dir: PathBuf,
    pub settings: Mutex<AppSettings>,
    pub sessions: SessionStore,
    pub queue: Mutex<Vec<QueueItem>>,
    pub active: Mutex<Option<ActiveSession>>,
    pub thumbs: Mutex<ByteLruCache>,
    pub engine: Arc<EngineManager>,
    pub engagement: Arc<engagement::Service>,
    pub download_cancel: Arc<AtomicBool>,
    pub batch_cancel: Arc<AtomicBool>,
    pub batch_paused: Arc<AtomicBool>,
    pub batch_running: Arc<AtomicBool>,
    pub id_counter: AtomicU64,
}

impl AppState {
    pub fn portable_root() -> PathBuf {
        // Portable-first: keep data/, models/, runtime/, logs/ beside AlphaForge.exe
        // In `cargo run` dev mode (inside target/debug), step up to project root.
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
        let dir = exe.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
        if dir.ends_with("target\\debug") || dir.ends_with("target/debug") {
            if let Some(proj) = dir.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
                return proj.to_path_buf();
            }
        }
        dir
    }

    pub fn new(root: PathBuf) -> Self {
        let data_dir = root.join("data");
        let models_dir = root.join("models");
        let ort_runtime_dir = root.join("runtime").join("onnxruntime");
        let runtime_dir = root.join("runtime").join("visioncpp");
        let temp_dir = root.join("temp");
        for d in [
            &data_dir,
            &models_dir,
            &ort_runtime_dir,
            &runtime_dir,
            &temp_dir,
            &root.join("logs"),
        ] {
            let _ = fs::create_dir_all(d);
        }

        let settings_path = data_dir.join("settings.json");
        let raw_settings = fs::read(&settings_path).ok();
        let mut settings = raw_settings
            .as_deref()
            .and_then(|b| serde_json::from_slice::<AppSettings>(b).ok())
            .unwrap_or_default();

        // Seamless v1.0 -> v2.0 upgrade: if user had an old settings.json without activeModel
        // and already installed ToonOut (with no BEN3 weights yet), keep ToonOut active so it works out of the box.
        let had_model_field = raw_settings
            .as_deref()
            .and_then(|b| std::str::from_utf8(b).ok())
            .is_some_and(|s| s.contains("\"activeModel\""));
        if !had_model_field
            && models_dir.join(ModelId::ToonOut.filename()).is_file()
            && crate::download::find_visioncpp_dll(&runtime_dir).is_some()
            && !models_dir.join(ModelId::Ben3Fp32.filename()).is_file()
        {
            settings.active_model = ModelId::ToonOut;
        }

        let sessions = SessionStore::new(&data_dir);
        let engine = Arc::new(EngineManager::new(
            ort_runtime_dir.clone(),
            runtime_dir.clone(),
            models_dir.clone(),
            settings.active_model,
            settings.idle_unload_secs,
        ));
        let engagement = Arc::new(engagement::Service::new(data_dir.clone()));

        Self {
            root,
            data_dir,
            models_dir,
            ort_runtime_dir,
            runtime_dir,
            temp_dir,
            settings: Mutex::new(settings),
            sessions,
            queue: Mutex::new(Vec::new()),
            active: Mutex::new(None),
            thumbs: Mutex::new(ByteLruCache::new(32 * 1024 * 1024)),
            engine,
            engagement,
            download_cancel: Arc::new(AtomicBool::new(false)),
            batch_cancel: Arc::new(AtomicBool::new(false)),
            batch_paused: Arc::new(AtomicBool::new(false)),
            batch_running: Arc::new(AtomicBool::new(false)),
            id_counter: AtomicU64::new(1),
        }
    }

    pub fn next_id(&self, prefix: &str) -> String {
        let n = self.id_counter.fetch_add(1, Ordering::Relaxed);
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        format!("{prefix}-{ts}-{n}")
    }

    pub fn save_settings(&self, updated: AppSettings) -> Result<AppSettings, String> {
        self.engine.set_idle_timeout(updated.idle_unload_secs);
        self.engine.set_active_model(updated.active_model);
        save_json_atomic(&self.data_dir.join("settings.json"), &updated)?;
        let mut guard = self.settings.lock().map_err(|_| "Settings lock failed")?;
        *guard = updated.clone();
        Ok(updated)
    }

    pub fn cache_thumb_from_rgb(&self, id: &str, rgb: &[u8], w: u32, h: u32) {
        if let Ok((trgb, tw, th)) = make_thumbnail_rgb(rgb, w, h, 280) {
            if let Ok(png) = encode_png_rgb(&trgb, tw, th) {
                if let Ok(mut cache) = self.thumbs.lock() {
                    cache.insert(id.to_owned(), png);
                }
            }
        }
    }
}

fn save_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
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
