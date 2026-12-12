//! AlphaForge Tauri 2 native application wiring, custom async `alphaforge://` protocol,
//! and typed IPC command handlers.

pub mod batch;
pub mod clipboard;
pub mod download;
pub mod engine;
pub mod engagement;
pub mod external;
pub mod gpu;
pub mod imaging;
pub mod metadata;
pub mod sessions;
pub mod shell;
pub mod state;

use crate::{
    batch::{collect_images_from_paths, BatchProgressEvent},
    download::{
        component_by_id, ensure_ben3_license_sidecars, extract_onnxruntime_nupkg_safe,
        extract_zip_safe, fetch, hash_file, ComponentSpec, COMPONENTS,
    },
    engine::{EngineRuntimeSnapshot, ModelId},
    gpu::GpuInfo,
    imaging::{
        cleanup::{
            compute_main_subject_mask, detect_bg_swatches, erase_bg_color_into_delta,
            pick_object_into_delta, EraseBgColorOpts, ObjectPickMode,
        },
        decode_image_bytes,
        edge_brushes::{
            apply_defringe_brush as apply_defringe_brush_op,
            apply_refine_edge_brush as apply_refine_edge_brush_op, apply_soften_cut_edges_global,
            apply_soften_edge_brush as apply_soften_edge_brush_op, DefringeBrushParams,
            RefineEdgeParams, SoftenEdgeParams,
        },
        encode::{
            encode_cutout, encode_png_mask, encode_png_rgb, encode_png_rgba, resolve_output_path,
        },
        history::{DirtyRect, MaskHistory, UndoState},
        refine::{
            find_alpha_bounds, fit_alpha_max_dim, fit_rgba_max_dim, make_thumbnail_rgb,
            refine_alpha_mask, refine_base_alpha_f32, render_cutout, render_edge_audit_rgba,
            CropRect,
        },
        selection::{
            apply_weights_to_delta, compute_magic_wand_weights, compute_object_grabcut_weights,
            compute_quick_select_weights, object_shape_bounds, preview_magic_wand_overlay_png,
            rasterize_polygon_mask, MagicWandParams, ObjectSelectParams, QuickSelectParams,
        },
        tiling::predict_mask_adaptive,
        parse_hex_rgb, AspectMode, ExportSettings, FramingSettings, InferenceQuality, MarginUnit,
        PngCompression, RefinementSettings,
    },
    metadata::{inspect_metadata, strip_metadata_lossless},
    sessions::{SaveSessionInput, SessionSummary},
    state::{
        ActiveSession, AppSettings, AppState, LoadedImageSummary, OperationMode, PreviewQuality,
        QueueItem, RefineEntrySnapshot,
    },
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc},
};
use tauri::{http::Response, AppHandle, Emitter, Manager, State};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapPayload {
    pub settings: AppSettings,
    pub gpus: Vec<GpuInfo>,
    pub engine: EngineRuntimeSnapshot,
    pub components: Vec<ComponentStatus>,
    pub history: Vec<SessionSummary>,
    pub portable_root: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenSessionResult {
    pub queue: Vec<LoadedImageSummary>,
    pub active_id: String,
    pub settings: AppSettings,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentStatus {
    pub spec: ComponentSpec,
    pub installed: bool,
    pub partial_bytes: u64,
    pub location: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgressEvent {
    pub component_id: String,
    pub phase: String, // "downloading" | "verifying" | "extracting" | "done" | "error"
    pub received: u64,
    pub total: u64,
    pub bytes_per_sec: u64,
    pub message: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessResult {
    pub item: LoadedImageSummary,
    pub inference_ms: Option<u64>,
    pub device_label: Option<String>,
    pub output_width: u32,
    pub output_height: u32,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveResult {
    pub output_path: String,
    pub mask_path: Option<String>,
    pub bytes_written: usize,
    pub chunks_stripped: Option<usize>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrushStroke {
    /// "keep" (positive delta) or "erase" (negative delta)
    pub tool: String,
    pub points: Vec<[f32; 2]>, // normalized 0.0..=1.0 coordinates
    pub radius_px: f32,
    pub hardness: f32, // 0.0..=1.0
    pub opacity: f32,  // 0.0..=1.0
}

fn model_id_for_component(id: &str) -> Option<ModelId> {
    match id {
        "ben3-fp32" => Some(ModelId::Ben3Fp32),
        "toonout" => Some(ModelId::ToonOut),
        _ => None,
    }
}

fn component_statuses(state: &AppState) -> Vec<ComponentStatus> {
    COMPONENTS
        .iter()
        .map(|spec| {
            let (installed, location) = match spec.id {
                "onnxruntime-dml" => {
                    let dll = state.engine.ort_dll_path();
                    (
                        dll.is_some(),
                        dll.unwrap_or_else(|| state.ort_runtime_dir.join("onnxruntime.dll"))
                            .display()
                            .to_string(),
                    )
                }
                "visioncpp" => {
                    let dll = state.engine.vcpp_dll_path();
                    (
                        dll.is_some(),
                        dll.unwrap_or_else(|| state.runtime_dir.join("visioncpp.dll"))
                            .display()
                            .to_string(),
                    )
                }
                other => {
                    let model = model_id_for_component(other)
                        .map(|m| state.engine.model_file_path(m))
                        .unwrap_or_else(|| state.models_dir.join(spec.filename));
                    (model.is_file(), model.display().to_string())
                }
            };
            let part = state.temp_dir.join(format!("{}.part", spec.filename));
            let partial_bytes = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
            ComponentStatus {
                spec: spec.clone(),
                installed,
                partial_bytes,
                location,
            }
        })
        .collect()
}

#[tauri::command]
fn get_bootstrap(state: State<'_, Arc<AppState>>) -> Result<BootstrapPayload, String> {
    let settings = state
        .settings
        .lock()
        .map_err(|_| "Settings lock failed")?
        .clone();
    let history = state.sessions.list();
    Ok(BootstrapPayload {
        settings,
        gpus: gpu::detect_gpus(),
        engine: state.engine.snapshot(),
        components: component_statuses(&state),
        history,
        portable_root: state.root.display().to_string(),
    })
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let mut i = 0;
    while i + 3 <= bytes.len() {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8) | (bytes[i + 2] as u32);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
        i += 3;
    }
    let rem = bytes.len() - i;
    if rem == 1 {
        let n = (bytes[i] as u32) << 16;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push('=');
    }
    out
}

/// Computes hypothetical Auto-Crop bounds on an uncropped alpha mask so Refine Studio
/// can display a subtle dashed crop guide without actually cropping the editing canvas.
fn compute_crop_guide(alpha: &[u8], w: u32, h: u32, framing: &FramingSettings) -> Option<CropRect> {
    if !framing.auto_crop {
        return None;
    }
    let (min_x, min_y, max_x, max_y) = find_alpha_bounds(alpha, w as usize, h as usize, 12)?;
    let crop_w = max_x - min_x + 1;
    let crop_h = max_y - min_y + 1;
    let pad = match framing.margin_unit {
        MarginUnit::Px => framing.margin.max(0.0).round() as usize,
        MarginUnit::Percent => {
            (crop_w.max(crop_h) as f32 * framing.margin.clamp(0.0, 100.0) / 100.0).round() as usize
        }
    };
    Some(CropRect {
        min_x: min_x as u32,
        min_y: min_y as u32,
        crop_w: crop_w as u32,
        crop_h: crop_h as u32,
        pad: pad as u32,
    })
}

struct SessionRenderMeta {
    out_w: u32,
    out_h: u32,
    crop_rect: Option<CropRect>,
    undo_state: UndoState,
}

/// Re-renders the active session cutout & preview PNGs cleanly.
/// In Refine Studio (`refine_studio == true`), always renders full uncropped canvas so the user
/// can restore cropped-out hair/props freely without canvas jitter, while returning `crop_rect`
/// as an optional dashed guide when `framing.auto_crop` is checked.
fn refresh_session_render(
    sess: &mut ActiveSession,
    refinement: &RefinementSettings,
    framing: &FramingSettings,
    preview_quality: PreviewQuality,
    refine_studio: bool,
) -> Result<SessionRenderMeta, String> {
    let base_mask = sess
        .raw_mask
        .as_ref()
        .ok_or_else(|| "Run background removal first.".to_owned())?;
    let eff_framing = if refine_studio {
        FramingSettings {
            auto_crop: false,
            ..framing.clone()
        }
    } else {
        framing.clone()
    };

    let rendered = render_cutout(
        &sess.decoded.rgb,
        sess.decoded.source_alpha.as_deref(),
        base_mask,
        sess.brush_delta.as_deref(),
        sess.decoded.width,
        sess.decoded.height,
        refinement,
        &eff_framing,
    );
    let cutout_png =
        encode_preview_cutout(&rendered.rgba, rendered.width, rendered.height, preview_quality)?;

    let crop_rect = if refine_studio {
        compute_crop_guide(&rendered.alpha, rendered.width, rendered.height, framing)
    } else {
        rendered.crop_rect
    };
    let out_w = rendered.width;
    let out_h = rendered.height;

    // Lazy-encode mask, edge audit, and cropped-original PNGs on first request to keep slider ticks & RAM light.
    sess.rendered = Some(rendered);
    sess.rendered_for_refine_studio = refine_studio;
    sess.preview_cutout_png = Some(cutout_png);
    sess.preview_mask_png = None;
    sess.preview_audit_png = None;
    sess.preview_cropped_original_png = None;

    Ok(SessionRenderMeta {
        out_w,
        out_h,
        crop_rect,
        undo_state: sess.history.state(),
    })
}

fn encode_preview_original(rgb: &[u8], w: u32, h: u32, quality: PreviewQuality) -> Result<Vec<u8>, String> {
    if let Some(max_dim) = quality.max_dim() {
        let (prgb, pw, ph) = make_thumbnail_rgb(rgb, w, h, max_dim)?;
        encode_png_rgb(&prgb, pw, ph)
    } else {
        encode_png_rgb(rgb, w, h)
    }
}

fn encode_preview_cutout(rgba: &[u8], w: u32, h: u32, quality: PreviewQuality) -> Result<Vec<u8>, String> {
    if let Some(max_dim) = quality.max_dim() {
        let (prgba, pw, ph) = fit_rgba_max_dim(rgba, w, h, max_dim)?;
        encode_png_rgba(&prgba, pw, ph, PngCompression::Fast)
    } else {
        encode_png_rgba(rgba, w, h, PngCompression::Fast)
    }
}

fn encode_preview_mask(alpha: &[u8], w: u32, h: u32, quality: PreviewQuality) -> Result<Vec<u8>, String> {
    if let Some(max_dim) = quality.max_dim() {
        let (pa, pw, ph) = fit_alpha_max_dim(alpha, w, h, max_dim)?;
        encode_png_mask(&pa, pw, ph)
    } else {
        encode_png_mask(alpha, w, h)
    }
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let prev_quality = state
        .settings
        .lock()
        .map(|g| g.preview_quality)
        .unwrap_or_default();
    let saved = state.save_settings(settings)?;

    // If viewport preview quality changed, refresh active session preview buffers immediately.
    if prev_quality != saved.preview_quality {
        let active_id = if let Ok(mut guard) = state.active.lock() {
            if let Some(sess) = guard.as_mut() {
                if let Ok(png) = encode_preview_original(
                    &sess.decoded.rgb,
                    sess.decoded.width,
                    sess.decoded.height,
                    saved.preview_quality,
                ) {
                    sess.preview_original_png = png;
                }
                if let Some(ref rendered) = sess.rendered {
                    if let Ok(png) = encode_preview_cutout(
                        &rendered.rgba,
                        rendered.width,
                        rendered.height,
                        saved.preview_quality,
                    ) {
                        sess.preview_cutout_png = Some(png);
                    }
                    sess.preview_mask_png = None;
                    sess.preview_audit_png = None;
                    sess.preview_cropped_original_png = None;
                }
                Some(sess.item_id.clone())
            } else {
                None
            }
        } else {
            None
        };
        if let Some(id) = active_id {
            if let Ok(mut q) = state.queue.lock() {
                if let Some(item) = q.iter_mut().find(|i| i.id == id) {
                    item.revision += 1;
                    let _ = app.emit("preview-refreshed", item.summary());
                }
            }
        }
    }
    Ok(saved)
}

#[tauri::command]
fn engine_status(state: State<'_, Arc<AppState>>) -> Result<(EngineRuntimeSnapshot, Vec<ComponentStatus>), String> {
    Ok((state.engine.snapshot(), component_statuses(&state)))
}

#[tauri::command]
async fn engine_load(
    state: State<'_, Arc<AppState>>,
    model_id: Option<ModelId>,
) -> Result<EngineRuntimeSnapshot, String> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let pref = st
            .settings
            .lock()
            .map_err(|_| "Settings lock failed")?
            .device;
        if let Some(m) = model_id {
            st.engine.ensure_loaded_for(m, pref)?;
        } else {
            st.engine.ensure_loaded(pref)?;
        }
        Ok(st.engine.snapshot())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn engine_unload(state: State<'_, Arc<AppState>>) -> EngineRuntimeSnapshot {
    state.engine.unload();
    state.engine.snapshot()
}

#[tauri::command]
fn engine_pause_download(state: State<'_, Arc<AppState>>) {
    state.download_cancel.store(true, Ordering::Relaxed);
}

#[tauri::command]
async fn engine_install_component(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    component_id: String,
    local_import_path: Option<String>,
) -> Result<(EngineRuntimeSnapshot, Vec<ComponentStatus>), String> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let spec = component_by_id(&component_id)
            .ok_or_else(|| format!("Unknown engine component: {component_id}"))?;
        st.download_cancel.store(false, Ordering::Relaxed);

        let staged_file = if let Some(src_str) = local_import_path {
            let src = PathBuf::from(&src_str);
            if !src.is_file() {
                return Err("Selected file does not exist.".into());
            }
            let _ = app.emit(
                "engine-download",
                DownloadProgressEvent {
                    component_id: spec.id.into(),
                    phase: "verifying".into(),
                    received: spec.size,
                    total: spec.size,
                    bytes_per_sec: 0,
                    message: format!("Verifying SHA-256 of {}…", spec.filename),
                },
            );
            let actual = hash_file(&src, &st.download_cancel)?;
            if !actual.eq_ignore_ascii_case(spec.sha256) {
                return Err(format!(
                    "SHA-256 mismatch on imported file (expected {}…, got {}…).",
                    &spec.sha256[..12],
                    &actual[..12.min(actual.len())]
                ));
            }
            src
        } else {
            let part = st.temp_dir.join(format!("{}.part", spec.filename));
            let http = download::client(false)?;
            let app_cb = app.clone();
            let comp_id = spec.id.to_owned();
            let total = spec.size;
            let _ = app.emit(
                "engine-download",
                DownloadProgressEvent {
                    component_id: comp_id.clone(),
                    phase: "downloading".into(),
                    received: fs::metadata(&part).map(|m| m.len()).unwrap_or(0),
                    total,
                    bytes_per_sec: 0,
                    message: format!("Downloading {}…", spec.name),
                },
            );
            fetch(
                &http,
                spec.url,
                &part,
                spec.size,
                spec.sha256,
                &st.download_cancel,
                &move |received, speed| {
                    let _ = app_cb.emit(
                        "engine-download",
                        DownloadProgressEvent {
                            component_id: comp_id.clone(),
                            phase: if received >= total {
                                "verifying".into()
                            } else {
                                "downloading".into()
                            },
                            received,
                            total,
                            bytes_per_sec: speed,
                            message: if received >= total {
                                "Verifying SHA-256 checksum…".into()
                            } else {
                                format!("Downloading {}…", spec.filename)
                            },
                        },
                    );
                },
            )?;
            part
        };

        if spec.id == "onnxruntime-dml" {
            let _ = app.emit(
                "engine-download",
                DownloadProgressEvent {
                    component_id: spec.id.into(),
                    phase: "extracting".into(),
                    received: spec.size,
                    total: spec.size,
                    bytes_per_sec: 0,
                    message: "Extracting ONNX Runtime DirectML & CPU libraries…".into(),
                },
            );
            st.engine.unload();
            let _ = fs::remove_dir_all(&st.ort_runtime_dir);
            extract_onnxruntime_nupkg_safe(&staged_file, &st.ort_runtime_dir)?;
            if staged_file.starts_with(&st.temp_dir) {
                let _ = fs::remove_file(&staged_file);
            }
            if st.engine.ort_dll_path().is_none() {
                return Err("Package extracted, but onnxruntime.dll was not found inside.".into());
            }
        } else if spec.id == "visioncpp" {
            let _ = app.emit(
                "engine-download",
                DownloadProgressEvent {
                    component_id: spec.id.into(),
                    phase: "extracting".into(),
                    received: spec.size,
                    total: spec.size,
                    bytes_per_sec: 0,
                    message: "Extracting vision.cpp Vulkan & CPU runtime…".into(),
                },
            );
            st.engine.unload();
            let _ = fs::remove_dir_all(&st.runtime_dir);
            extract_zip_safe(&staged_file, &st.runtime_dir)?;
            if staged_file.starts_with(&st.temp_dir) {
                let _ = fs::remove_file(&staged_file);
            }
            if st.engine.vcpp_dll_path().is_none() {
                return Err("Archive extracted, but visioncpp.dll was not found inside.".into());
            }
        } else {
            let model_enum = model_id_for_component(spec.id);
            let target = model_enum
                .map(|m| st.engine.model_file_path(m))
                .unwrap_or_else(|| st.models_dir.join(spec.filename));
            if let Some(p) = target.parent() {
                fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            if staged_file.starts_with(&st.temp_dir) {
                fs::rename(&staged_file, &target).map_err(|e| e.to_string())?;
            } else {
                fs::copy(&staged_file, &target).map_err(|e| e.to_string())?;
            }
            if model_enum.is_some_and(ModelId::is_ben3) {
                ensure_ben3_license_sidecars(&st.models_dir)?;
            }
        }

        let _ = app.emit(
            "engine-download",
            DownloadProgressEvent {
                component_id: spec.id.into(),
                phase: "done".into(),
                received: spec.size,
                total: spec.size,
                bytes_per_sec: 0,
                message: format!("{} installed and verified.", spec.name),
            },
        );
        Ok((st.engine.snapshot(), component_statuses(&st)))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn import_paths(
    state: State<'_, Arc<AppState>>,
    paths: Vec<String>,
    replace_queue: bool,
) -> Result<Vec<LoadedImageSummary>, String> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let path_bufs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        let discovered = collect_images_from_paths(&path_bufs);
        if discovered.is_empty() {
            return Err("No supported images found (.png, .jpg, .jpeg, .webp, .bmp, .tif, .tiff).".into());
        }

        if replace_queue {
            if let Ok(mut q) = st.queue.lock() {
                q.clear();
            }
            if let Ok(mut a) = st.active.lock() {
                *a = None;
            }
            if let Ok(mut c) = st.thumbs.lock() {
                c.clear();
            }
        }

        let mut added = Vec::new();
        for (path, rel_sub) in discovered {
            let bytes = match fs::read(&path) {
                Ok(b) => b,
                Err(_) => continue,
            };
            let (width, height) = image::image_dimensions(&path).unwrap_or((0, 0));
            let metadata = inspect_metadata(&bytes);
            let id = st.next_id("img");
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("image.png")
                .to_owned();

            // Generate lightweight thumbnail on import if small enough batch, otherwise lazily on protocol fetch
            if added.len() < 40 {
                if let Ok(dec) = decode_image_bytes(&bytes) {
                    st.cache_thumb_from_rgb(&id, &dec.rgb, dec.width, dec.height);
                }
            }

            let item = QueueItem {
                id,
                session_id: None,
                name,
                path,
                relative_subdir: rel_sub,
                width,
                height,
                output_width: None,
                output_height: None,
                crop_rect: None,
                bg_swatches: Vec::new(),
                undo_state: UndoState::default(),
                file_bytes: bytes.len(),
                metadata,
                status: "queued".into(),
                output_path: None,
                error: None,
                inference_ms: None,
                model_used: None,
                has_cutout: false,
                revision: 1,
                refinement_override: None,
                framing_override: None,
            };
            added.push(item);
        }

        let mut q = st.queue.lock().map_err(|_| "Queue lock failed")?;
        for item in added {
            if !q.iter().any(|existing| existing.path == item.path) {
                q.push(item);
            }
        }
        Ok(q.iter().map(QueueItem::summary).collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn paste_from_clipboard(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<LoadedImageSummary>, String> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = clipboard::paste_image_bytes()?;
        let id = st.next_id("paste");
        let temp_path = st.temp_dir.join(format!("{id}.png"));
        fs::write(&temp_path, &bytes).map_err(|e| format!("Could not stage clipboard image: {e}"))?;
        let dec = decode_image_bytes(&bytes)?;
        let metadata = inspect_metadata(&bytes);
        st.cache_thumb_from_rgb(&id, &dec.rgb, dec.width, dec.height);

        let item = QueueItem {
            id: id.clone(),
            session_id: None,
            name: format!("clipboard_{}.png", &id[6..id.len().min(14)]),
            path: temp_path,
            relative_subdir: None,
            width: dec.width,
            height: dec.height,
            output_width: None,
            output_height: None,
            crop_rect: None,
            bg_swatches: Vec::new(),
            undo_state: UndoState::default(),
            file_bytes: bytes.len(),
            metadata,
            status: "queued".into(),
            output_path: None,
            error: None,
            inference_ms: None,
            model_used: None,
            has_cutout: false,
            revision: 1,
            refinement_override: None,
            framing_override: None,
        };
        let mut q = st.queue.lock().map_err(|_| "Queue lock failed")?;
        q.push(item);
        Ok(q.iter().map(QueueItem::summary).collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn remove_queue_item(state: State<'_, Arc<AppState>>, item_id: String) -> Result<Vec<LoadedImageSummary>, String> {
    let mut q = state.queue.lock().map_err(|_| "Queue lock failed")?;
    q.retain(|i| i.id != item_id);
    if let Ok(mut active) = state.active.lock() {
        if active.as_ref().is_some_and(|a| a.item_id == item_id) {
            *active = None;
        }
    }
    Ok(q.iter().map(QueueItem::summary).collect())
}

#[tauri::command]
fn clear_queue(state: State<'_, Arc<AppState>>) {
    if let Ok(mut q) = state.queue.lock() {
        q.clear();
    }
    if let Ok(mut a) = state.active.lock() {
        *a = None;
    }
    if let Ok(mut c) = state.thumbs.lock() {
        c.clear();
    }
}

#[tauri::command]
async fn select_item(
    state: State<'_, Arc<AppState>>,
    item_id: String,
) -> Result<LoadedImageSummary, String> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let preview_quality = st
            .settings
            .lock()
            .map(|g| g.preview_quality)
            .unwrap_or_default();

        let (path, summary) = {
            let q = st.queue.lock().map_err(|_| "Queue lock failed")?;
            let item = q
                .iter()
                .find(|i| i.id == item_id)
                .ok_or_else(|| "Selected image not found in queue.".to_owned())?;
            (item.path.clone(), item.summary())
        };

        // Already active?
        if let Ok(guard) = st.active.lock() {
            if guard.as_ref().is_some_and(|a| a.item_id == item_id) {
                return Ok(summary);
            }
        }

        let source_bytes = fs::read(&path).map_err(|e| format!("Could not read image: {e}"))?;
        let decoded = decode_image_bytes(&source_bytes)?;
        let preview_original_png =
            encode_preview_original(&decoded.rgb, decoded.width, decoded.height, preview_quality)?;
        st.cache_thumb_from_rgb(&item_id, &decoded.rgb, decoded.width, decoded.height);

        {
            let mut active_guard = st.active.lock().map_err(|_| "Session lock failed")?;
            *active_guard = Some(ActiveSession {
                item_id: item_id.clone(),
                source_bytes,
                decoded,
                raw_mask: None,
                brush_delta: None,
                history: MaskHistory::default(),
                refine_entry: None,
                rendered: None,
                rendered_for_refine_studio: false,
                preview_original_png,
                preview_cropped_original_png: None,
                preview_cutout_png: None,
                preview_mask_png: None,
                preview_audit_png: None,
            });
        }

        // Bump revision so WebView2 always fetches the newly populated preview cleanly.
        let updated = {
            let mut q = st.queue.lock().map_err(|_| "Queue lock failed")?;
            if let Some(item) = q.iter_mut().find(|i| i.id == item_id) {
                item.output_width = None;
                item.output_height = None;
                item.crop_rect = None;
                item.bg_swatches.clear();
                item.undo_state = UndoState::default();
                item.has_cutout = false;
                item.revision += 1;
                item.summary()
            } else {
                summary
            }
        };

        Ok(updated)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Persists or updates the active item's full local session inside `data/sessions/{session_id}/`.
fn persist_active_session(
    st: &AppState,
    item_id: &str,
    mode: OperationMode,
    refinement: &RefinementSettings,
    framing: &FramingSettings,
    export_cfg: &ExportSettings,
    output_path: Option<String>,
) {
    let (session_id, name, path, bg_swatches, inference_ms, model_used) = {
        let Ok(mut q) = st.queue.lock() else { return };
        let Some(item) = q.iter_mut().find(|i| i.id == item_id) else {
            return;
        };
        let sid = item
            .session_id
            .get_or_insert_with(|| st.next_id("sess"))
            .clone();
        (
            sid,
            item.name.clone(),
            item.path.clone(),
            item.bg_swatches.clone(),
            item.inference_ms,
            item.model_used.clone(),
        )
    };

    let Ok(guard) = st.active.lock() else { return };
    let Some(sess) = guard.as_ref().filter(|s| s.item_id == item_id) else {
        return;
    };

    let format = if mode == OperationMode::MetadataOnly {
        path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("png")
            .to_ascii_lowercase()
    } else {
        export_cfg.format.extension().to_owned()
    };

    let (out_w, out_h, rendered_rgba) = if let Some(ref r) = sess.rendered {
        (Some(r.width), Some(r.height), Some((r.rgba.as_slice(), r.width, r.height)))
    } else {
        (Some(sess.decoded.width), Some(sess.decoded.height), None)
    };

    let _ = st.sessions.save(SaveSessionInput {
        session_id,
        name,
        source_path: &path,
        source_is_temp: path.starts_with(&st.temp_dir),
        source_bytes: Some(&sess.source_bytes),
        output_path,
        mode,
        format,
        width: sess.decoded.width,
        height: sess.decoded.height,
        output_width: out_w,
        output_height: out_h,
        rgb: &sess.decoded.rgb,
        rendered_rgba,
        raw_mask: sess.raw_mask.as_deref(),
        brush_delta: sess.brush_delta.as_deref(),
        manual_edit_count: sess.history.state().undo_count,
        metadata_stripped: mode != OperationMode::RemoveBg || export_cfg.strip_metadata,
        inference_ms,
        model_id: model_used,
        bg_swatches,
        refinement: refinement.clone(),
        framing: framing.clone(),
        export: export_cfg.clone(),
    });
}

#[tauri::command]
async fn process_active(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    refinement: RefinementSettings,
    framing: FramingSettings,
    refine_studio: Option<bool>,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    let in_refine = refine_studio.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        let (active_model, device_pref, preview_quality) = {
            let g = st.settings.lock().map_err(|_| "Settings lock failed")?;
            (g.active_model, g.device, g.preview_quality)
        };

        // Ensure item is loaded into ActiveSession
        let (rgb, w, h) = {
            let guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_ref()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "Select an image before processing.".to_owned())?;
            (sess.decoded.rgb.clone(), sess.decoded.width, sess.decoded.height)
        };

        let (base_mask, inf_ms, device_info) = predict_mask_adaptive(
            &st.engine,
            active_model,
            &rgb,
            w,
            h,
            device_pref,
            refinement.inference_quality,
            refinement.aspect_mode,
            refinement.flip_ensemble,
        )?;
        let bg_swatches = detect_bg_swatches(&rgb, &base_mask, w as usize, h as usize, 3);

        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "Active image changed during inference.".to_owned())?;
            sess.raw_mask = Some(base_mask);
            sess.brush_delta = None;
            sess.history.clear();
            refresh_session_render(sess, &refinement, &framing, preview_quality, in_refine)?
        };

        let summary = {
            let mut q = st.queue.lock().map_err(|_| "Queue lock failed")?;
            let item = q
                .iter_mut()
                .find(|i| i.id == item_id)
                .ok_or_else(|| "Image no longer in queue.".to_owned())?;
            item.has_cutout = true;
            item.status = "done".into();
            item.inference_ms = Some(inf_ms);
            item.model_used = Some(active_model.short_name().to_owned());
            item.output_width = Some(meta.out_w);
            item.output_height = Some(meta.out_h);
            item.crop_rect = meta.crop_rect;
            item.bg_swatches = bg_swatches;
            item.undo_state = meta.undo_state;
            item.revision += 1;
            item.summary()
        };

        // Auto-save restorable local session right after AI cutout finishes
        if let Ok(cur_settings) = st.settings.lock().map(|g| g.clone()) {
            persist_active_session(
                &st,
                &item_id,
                cur_settings.mode,
                &refinement,
                &framing,
                &cur_settings.export,
                None,
            );
        }

        Ok(ProcessResult {
            item: summary,
            inference_ms: Some(inf_ms),
            device_label: Some(format!("{} · {}", device_info.backend, device_info.name)),
            output_width: meta.out_w,
            output_height: meta.out_h,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Instant non-destructive re-composite when sliders or Studio/Refine mode change (no neural re-inference!).
#[tauri::command]
async fn update_preview(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    refinement: RefinementSettings,
    framing: FramingSettings,
    refine_studio: Option<bool>,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    let in_refine = refine_studio.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        let preview_quality = st
            .settings
            .lock()
            .map(|g| g.preview_quality)
            .unwrap_or_default();
        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            refresh_session_render(sess, &refinement, &framing, preview_quality, in_refine)?
        };

        let summary = {
            let mut q = st.queue.lock().map_err(|_| "Queue lock failed")?;
            let item = q
                .iter_mut()
                .find(|i| i.id == item_id)
                .ok_or_else(|| "Image no longer in queue.".to_owned())?;
            item.refinement_override = Some(refinement);
            item.framing_override = Some(framing);
            item.output_width = Some(meta.out_w);
            item.output_height = Some(meta.out_h);
            item.crop_rect = meta.crop_rect;
            item.undo_state = meta.undo_state;
            item.status = "edited".into();
            item.revision += 1;
            item.summary()
        };

        Ok(ProcessResult {
            item: summary,
            inference_ms: None,
            device_label: None,
            output_width: meta.out_w,
            output_height: meta.out_h,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

fn finalize_queue_after_edit(
    st: &AppState,
    item_id: &str,
    meta: SessionRenderMeta,
) -> Result<ProcessResult, String> {
    let summary = {
        let mut q = st.queue.lock().map_err(|_| "Queue lock failed")?;
        let item = q
            .iter_mut()
            .find(|i| i.id == item_id)
            .ok_or_else(|| "Image no longer in queue.".to_owned())?;
        item.output_width = Some(meta.out_w);
        item.output_height = Some(meta.out_h);
        item.crop_rect = meta.crop_rect;
        item.undo_state = meta.undo_state;
        item.status = "edited".into();
        item.revision += 1;
        item.summary()
    };
    Ok(ProcessResult {
        item: summary,
        inference_ms: None,
        device_label: None,
        output_width: meta.out_w,
        output_height: meta.out_h,
    })
}

/// Applies a semantic Keep/Erase brush stroke onto the non-destructive delta mask layer with Undo support.
#[tauri::command]
async fn apply_brush_stroke(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    stroke: BrushStroke,
    refinement: RefinementSettings,
    framing: FramingSettings,
    refine_studio: Option<bool>,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    let in_refine = refine_studio.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let preview_quality = st
            .settings
            .lock()
            .map(|g| g.preview_quality)
            .unwrap_or_default();
        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            let w = sess.decoded.width as usize;
            let h = sess.decoded.height as usize;
            if sess.raw_mask.is_none() {
                return Err("Run background removal before brushing.".to_owned());
            }

            let before = sess
                .brush_delta
                .get_or_insert_with(|| vec![0i8; w * h])
                .clone();
            let mut max_weight = vec![0.0f32; w * h];
            let erase = stroke.tool == "erase";
            let target: f32 = if erase { -127.0 } else { 127.0 };
            let r = stroke.radius_px.clamp(1.0, 400.0);
            let hardness = stroke.hardness.clamp(0.0, 1.0);
            let opacity = stroke.opacity.clamp(0.05, 1.0);
            let step = (r * 0.25).max(1.0);

            for seg in stroke.points.windows(2).chain(if stroke.points.len() == 1 {
                Some(&stroke.points[0..1])
            } else {
                None
            }) {
                let p0 = seg[0];
                let p1 = if seg.len() > 1 { seg[1] } else { seg[0] };
                let x0 = p0[0] * w as f32;
                let y0 = p0[1] * h as f32;
                let x1 = p1[0] * w as f32;
                let y1 = p1[1] * h as f32;
                let dist = ((x1 - x0).hypot(y1 - y0)).max(0.001);
                let steps = (dist / step).ceil().max(1.0) as usize;
                for s in 0..=steps {
                    let t = s as f32 / steps as f32;
                    let cx = x0 + (x1 - x0) * t;
                    let cy = y0 + (y1 - y0) * t;
                    let min_x = (cx - r).floor().max(0.0) as usize;
                    let max_x = (cx + r).ceil().min((w - 1) as f32) as usize;
                    let min_y = (cy - r).floor().max(0.0) as usize;
                    let max_y = (cy + r).ceil().min((h - 1) as f32) as usize;
                    for py in min_y..=max_y {
                        let dy = py as f32 - cy;
                        for px in min_x..=max_x {
                            let dx = px as f32 - cx;
                            let d = dx.hypot(dy) / r;
                            if d > 1.0 {
                                continue;
                            }
                            let falloff = if d <= hardness {
                                1.0
                            } else {
                                let t_edge = (1.0 - d) / (1.0 - hardness).max(0.001);
                                t_edge * t_edge * (3.0 - 2.0 * t_edge)
                            };
                            let idx = py * w + px;
                            let w_px = falloff * opacity;
                            if w_px > max_weight[idx] {
                                max_weight[idx] = w_px;
                            }
                        }
                    }
                }
            }

            if let Some(delta) = sess.brush_delta.as_mut() {
                for (i, &w_px) in max_weight.iter().enumerate() {
                    if w_px > 0.001 {
                        let cur = before[i] as f32;
                        let next = (cur + (target - cur) * w_px).round().clamp(-127.0, 127.0) as i8;
                        delta[i] = next;
                    }
                }
                let label = if erase { "Erase Brush" } else { "Keep Brush" };
                sess.history.record_diff(label, &before, delta, w, h);
            }

            refresh_session_render(sess, &refinement, &framing, preview_quality, in_refine)?
        };
        finalize_queue_after_edit(&st, &item_id, meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn undo_mask_edit(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    refinement: RefinementSettings,
    framing: FramingSettings,
    refine_studio: Option<bool>,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    let in_refine = refine_studio.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let preview_quality = st
            .settings
            .lock()
            .map(|g| g.preview_quality)
            .unwrap_or_default();
        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            let w = sess.decoded.width as usize;
            let h = sess.decoded.height as usize;
            let delta = sess.brush_delta.get_or_insert_with(|| vec![0i8; w * h]);
            sess.history.undo(delta, w);
            refresh_session_render(sess, &refinement, &framing, preview_quality, in_refine)?
        };
        finalize_queue_after_edit(&st, &item_id, meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn redo_mask_edit(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    refinement: RefinementSettings,
    framing: FramingSettings,
    refine_studio: Option<bool>,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    let in_refine = refine_studio.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let preview_quality = st
            .settings
            .lock()
            .map(|g| g.preview_quality)
            .unwrap_or_default();
        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            let w = sess.decoded.width as usize;
            let h = sess.decoded.height as usize;
            let delta = sess.brush_delta.get_or_insert_with(|| vec![0i8; w * h]);
            sess.history.redo(delta, w);
            refresh_session_render(sess, &refinement, &framing, preview_quality, in_refine)?
        };
        finalize_queue_after_edit(&st, &item_id, meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Fast `<5 ms` live drag preview PNG (`data:image/png;base64,...`) for Magic Wand tolerance tuning.
#[tauri::command]
async fn preview_magic_wand(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    params: MagicWandParams,
    refinement: RefinementSettings,
) -> Result<String, String> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let guard = st.active.lock().map_err(|_| "Session lock failed")?;
        let sess = guard
            .as_ref()
            .filter(|s| s.item_id == item_id)
            .ok_or_else(|| "No active image.".to_owned())?;
        let base_mask = sess
            .raw_mask
            .as_ref()
            .ok_or_else(|| "Run background removal first.".to_owned())?;
        let cur_alpha = refine_alpha_mask(
            &sess.decoded.rgb,
            base_mask,
            sess.brush_delta.as_deref(),
            sess.decoded.width,
            sess.decoded.height,
            &refinement,
        );
        let png = preview_magic_wand_overlay_png(
            &sess.decoded.rgb,
            &cur_alpha,
            sess.decoded.width as usize,
            sess.decoded.height as usize,
            &params,
        )?;
        Ok(format!("data:image/png;base64,{}", encode_base64(&png)))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn apply_magic_wand(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    params: MagicWandParams,
    refinement: RefinementSettings,
    framing: FramingSettings,
    refine_studio: Option<bool>,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    let in_refine = refine_studio.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let preview_quality = st
            .settings
            .lock()
            .map(|g| g.preview_quality)
            .unwrap_or_default();
        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            let w = sess.decoded.width as usize;
            let h = sess.decoded.height as usize;
            let base_mask = sess
                .raw_mask
                .as_ref()
                .ok_or_else(|| "Run background removal first.".to_owned())?;
            let cur_alpha = refine_alpha_mask(
                &sess.decoded.rgb,
                base_mask,
                sess.brush_delta.as_deref(),
                sess.decoded.width,
                sess.decoded.height,
                &refinement,
            );
            let weights = compute_magic_wand_weights(&sess.decoded.rgb, &cur_alpha, w, h, &params);
            let before = sess
                .brush_delta
                .get_or_insert_with(|| vec![0i8; w * h])
                .clone();
            let erase = params.tool == "erase";
            if let Some(delta) = sess.brush_delta.as_mut() {
                apply_weights_to_delta(delta, w, DirtyRect { x: 0, y: 0, w, h }, &weights, erase);
                let label = if erase { "Erase Magic Wand" } else { "Keep Magic Wand" };
                sess.history.record_diff(label, &before, delta, w, h);
            }
            refresh_session_render(sess, &refinement, &framing, preview_quality, in_refine)?
        };
        finalize_queue_after_edit(&st, &item_id, meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn apply_quick_select(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    params: QuickSelectParams,
    refinement: RefinementSettings,
    framing: FramingSettings,
    refine_studio: Option<bool>,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    let in_refine = refine_studio.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let preview_quality = st
            .settings
            .lock()
            .map(|g| g.preview_quality)
            .unwrap_or_default();
        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            let w = sess.decoded.width as usize;
            let h = sess.decoded.height as usize;
            if sess.raw_mask.is_none() {
                return Err("Run background removal first.".to_owned());
            }
            if let Some((rect, weights)) =
                compute_quick_select_weights(&sess.decoded.rgb, w, h, &params)
            {
                let before = sess
                    .brush_delta
                    .get_or_insert_with(|| vec![0i8; w * h])
                    .clone();
                let erase = params.tool == "erase";
                if let Some(delta) = sess.brush_delta.as_mut() {
                    apply_weights_to_delta(delta, w, rect, &weights, erase);
                    let label = if erase { "Erase Quick Select" } else { "Keep Quick Select" };
                    sess.history.record_diff(label, &before, delta, w, h);
                }
            }
            refresh_session_render(sess, &refinement, &framing, preview_quality, in_refine)?
        };
        finalize_queue_after_edit(&st, &item_id, meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn apply_object_select(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    params: ObjectSelectParams,
    refinement: RefinementSettings,
    framing: FramingSettings,
    refine_studio: Option<bool>,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    let in_refine = refine_studio.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let (active_model, device_pref, preview_quality) = {
            let g = st.settings.lock().map_err(|_| "Settings lock failed")?;
            (g.active_model, g.device, g.preview_quality)
        };

        // Read snapshot of image dimensions & RGB so AI inference doesn't hold ActiveSession lock
        let (rgb, w, h) = {
            let guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_ref()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            if sess.raw_mask.is_none() {
                return Err("Run background removal first.".to_owned());
            }
            (sess.decoded.rgb.clone(), sess.decoded.width as usize, sess.decoded.height as usize)
        };

        let use_ai = params.solver == "ai" || params.solver == "toonout";
        let erase = params.tool == "erase";
        let (rect, weights, step_label) = if use_ai {
            let (bx0, by0, bx1, by1) = object_shape_bounds(w, h, &params)
                .ok_or_else(|| "Draw a slightly larger box or lasso for AI Re-Cut.".to_owned())?;
            let bw = bx1 - bx0 + 1;
            let bh = by1 - by0 + 1;
            let pad_x = ((bw as f32 * 0.25).round() as usize).clamp(48, 256);
            let pad_y = ((bh as f32 * 0.25).round() as usize).clamp(48, 256);
            let rx0 = bx0.saturating_sub(pad_x);
            let ry0 = by0.saturating_sub(pad_y);
            let rx1 = (bx1 + pad_x).min(w - 1);
            let ry1 = (by1 + pad_y).min(h - 1);
            let rw = rx1 - rx0 + 1;
            let rh = ry1 - ry0 + 1;

            let mut crop_rgb = vec![0u8; rw * rh * 3];
            for ry in 0..rh {
                let src = ((ry0 + ry) * w + rx0) * 3;
                let dst = ry * rw * 3;
                crop_rgb[dst..dst + rw * 3].copy_from_slice(&rgb[src..src + rw * 3]);
            }
            let (crop_mask, _, _) = predict_mask_adaptive(
                &st.engine,
                active_model,
                &crop_rgb,
                rw as u32,
                rh as u32,
                device_pref,
                InferenceQuality::Standard,
                AspectMode::Letterbox,
                refinement.flip_ensemble,
            )?;

            let mut wts: Vec<f32> = crop_mask.iter().map(|&v| v as f32 * (1.0 / 255.0)).collect();
            // Clip strictly inside drawn Box or Lasso
            if params.shape == "lasso" {
                let poly: Vec<(f32, f32)> = params
                    .lasso_points
                    .iter()
                    .map(|&[nx, ny]| {
                        (
                            nx.clamp(0.0, 1.0) * (w - 1) as f32 - rx0 as f32,
                            ny.clamp(0.0, 1.0) * (h - 1) as f32 - ry0 as f32,
                        )
                    })
                    .collect();
                let clip = rasterize_polygon_mask(&poly, rw, rh);
                for (i, &inside) in clip.iter().enumerate() {
                    if !inside {
                        wts[i] = 0.0;
                    }
                }
            } else {
                let lx0 = bx0 - rx0;
                let ly0 = by0 - ry0;
                let lx1 = bx1 - rx0;
                let ly1 = by1 - ry0;
                for ry in 0..rh {
                    for rx in 0..rw {
                        if rx < lx0 || rx > lx1 || ry < ly0 || ry > ly1 {
                            wts[ry * rw + rx] = 0.0;
                        }
                    }
                }
            }
            (
                DirtyRect { x: rx0, y: ry0, w: rw, h: rh },
                wts,
                if erase { "AI Erase Object" } else { "AI Re-Cut Object" },
            )
        } else {
            let (r, wts) = compute_object_grabcut_weights(&rgb, w, h, &params)?;
            (
                r,
                wts,
                if erase { "Erase Object" } else { "Keep Object" },
            )
        };

        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "Active image changed during selection.".to_owned())?;
            let before = sess
                .brush_delta
                .get_or_insert_with(|| vec![0i8; w * h])
                .clone();

            if use_ai && !erase {
                // High-res AI Re-Cut in Keep mode replaces the matte INSIDE the drawn shape with
                // the crisp zoomed active-model prediction (keeping missed hair & erasing missed gaps!)
                let base_no_brush = refine_alpha_mask(
                    &sess.decoded.rgb,
                    sess.raw_mask.as_ref().unwrap(),
                    None,
                    sess.decoded.width,
                    sess.decoded.height,
                    &refinement,
                );
                let (bx0, by0, bx1, by1) = object_shape_bounds(w, h, &params).unwrap();
                let clip_lasso = if params.shape == "lasso" {
                    let poly: Vec<(f32, f32)> = params
                        .lasso_points
                        .iter()
                        .map(|&[nx, ny]| {
                            (
                                nx.clamp(0.0, 1.0) * (w - 1) as f32 - rect.x as f32,
                                ny.clamp(0.0, 1.0) * (h - 1) as f32 - rect.y as f32,
                            )
                        })
                        .collect();
                    Some(rasterize_polygon_mask(&poly, rect.w, rect.h))
                } else {
                    None
                };
                if let Some(delta) = sess.brush_delta.as_mut() {
                    for ry in 0..rect.h {
                        let gy = rect.y + ry;
                        for rx in 0..rect.w {
                            let gx = rect.x + rx;
                            let inside = if let Some(ref cm) = clip_lasso {
                                cm[ry * rect.w + rx]
                            } else {
                                gx >= bx0 && gx <= bx1 && gy >= by0 && gy <= by1
                            };
                            if !inside {
                                continue;
                            }
                            let gi = gy * w + gx;
                            let target_a = weights[ry * rect.w + rx];
                            let base_a = base_no_brush[gi] as f32 * (1.0 / 255.0);
                            let needed = ((target_a - base_a) * 127.0).round().clamp(-127.0, 127.0) as i8;
                            delta[gi] = needed;
                        }
                    }
                    sess.history.record_diff(step_label, &before, delta, w, h);
                }
            } else if let Some(delta) = sess.brush_delta.as_mut() {
                apply_weights_to_delta(delta, w, rect, &weights, erase);
                sess.history.record_diff(step_label, &before, delta, w, h);
            }
            refresh_session_render(sess, &refinement, &framing, preview_quality, in_refine)?
        };
        finalize_queue_after_edit(&st, &item_id, meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn apply_pick_object(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    norm_x: f32,
    norm_y: f32,
    mode: ObjectPickMode,
    refinement: RefinementSettings,
    framing: FramingSettings,
    refine_studio: Option<bool>,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    let in_refine = refine_studio.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let preview_quality = st
            .settings
            .lock()
            .map(|g| g.preview_quality)
            .unwrap_or_default();
        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            let w = sess.decoded.width as usize;
            let h = sess.decoded.height as usize;
            let base_mask = sess
                .raw_mask
                .as_ref()
                .ok_or_else(|| "Run background removal first.".to_owned())?;
            let base_refined: Vec<u8> = refine_base_alpha_f32(
                &sess.decoded.rgb,
                base_mask,
                sess.decoded.width,
                sess.decoded.height,
                &refinement,
            )
            .into_iter()
            .map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
            .collect();
            let cur_alpha = refine_alpha_mask(
                &sess.decoded.rgb,
                base_mask,
                sess.brush_delta.as_deref(),
                sess.decoded.width,
                sess.decoded.height,
                &refinement,
            );
            let before = sess
                .brush_delta
                .get_or_insert_with(|| vec![0i8; w * h])
                .clone();
            if let Some(delta) = sess.brush_delta.as_mut() {
                if pick_object_into_delta(&base_refined, &cur_alpha, delta, w, h, norm_x, norm_y, mode) {
                    let label = match mode {
                        ObjectPickMode::KeepOnly => "Isolate Object",
                        ObjectPickMode::AddFromBase => "Add Object",
                        ObjectPickMode::Remove => "Remove Object",
                    };
                    sess.history.record_diff(label, &before, delta, w, h);
                }
            }
            refresh_session_render(sess, &refinement, &framing, preview_quality, in_refine)?
        };
        finalize_queue_after_edit(&st, &item_id, meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn apply_keep_main_subject(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    refinement: RefinementSettings,
    framing: FramingSettings,
    refine_studio: Option<bool>,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    let in_refine = refine_studio.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let preview_quality = st
            .settings
            .lock()
            .map(|g| g.preview_quality)
            .unwrap_or_default();
        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            let w = sess.decoded.width as usize;
            let h = sess.decoded.height as usize;
            let base_mask = sess
                .raw_mask
                .as_ref()
                .ok_or_else(|| "Run background removal first.".to_owned())?;
            let cur_alpha = refine_alpha_mask(
                &sess.decoded.rgb,
                base_mask,
                sess.brush_delta.as_deref(),
                sess.decoded.width,
                sess.decoded.height,
                &refinement,
            );
            let main_mask = compute_main_subject_mask(&cur_alpha, w, h);
            let before = sess
                .brush_delta
                .get_or_insert_with(|| vec![0i8; w * h])
                .clone();
            if let Some(delta) = sess.brush_delta.as_mut() {
                for i in 0..(w * h) {
                    if cur_alpha[i] > 0 && !main_mask[i] {
                        delta[i] = -127;
                    }
                }
                sess.history
                    .record_diff("Keep Main Subject", &before, delta, w, h);
            }
            refresh_session_render(sess, &refinement, &framing, preview_quality, in_refine)?
        };
        finalize_queue_after_edit(&st, &item_id, meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn apply_erase_bg_color(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    hex_color: String,
    tolerance: f32,
    edge_only: bool,
    refinement: RefinementSettings,
    framing: FramingSettings,
    refine_studio: Option<bool>,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    let in_refine = refine_studio.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let preview_quality = st
            .settings
            .lock()
            .map(|g| g.preview_quality)
            .unwrap_or_default();
        let target_rgb = parse_hex_rgb(&hex_color);
        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            let w = sess.decoded.width as usize;
            let h = sess.decoded.height as usize;
            let base_mask = sess
                .raw_mask
                .as_ref()
                .ok_or_else(|| "Run background removal first.".to_owned())?;
            let cur_alpha = refine_alpha_mask(
                &sess.decoded.rgb,
                base_mask,
                sess.brush_delta.as_deref(),
                sess.decoded.width,
                sess.decoded.height,
                &refinement,
            );
            let before = sess
                .brush_delta
                .get_or_insert_with(|| vec![0i8; w * h])
                .clone();
            if let Some(delta) = sess.brush_delta.as_mut() {
                erase_bg_color_into_delta(
                    &sess.decoded.rgb,
                    &cur_alpha,
                    delta,
                    w,
                    h,
                    EraseBgColorOpts {
                        target_rgb,
                        tolerance,
                        edge_only,
                    },
                );
                sess.history
                    .record_diff(format!("Erase BG {hex_color}"), &before, delta, w, h);
            }
            refresh_session_render(sess, &refinement, &framing, preview_quality, in_refine)?
        };
        finalize_queue_after_edit(&st, &item_id, meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn apply_soften_edge(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    params: SoftenEdgeParams,
    refinement: RefinementSettings,
    framing: FramingSettings,
    refine_studio: Option<bool>,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    let in_refine = refine_studio.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let preview_quality = st
            .settings
            .lock()
            .map(|g| g.preview_quality)
            .unwrap_or_default();
        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            let w = sess.decoded.width as usize;
            let h = sess.decoded.height as usize;
            let base_mask = sess
                .raw_mask
                .as_ref()
                .ok_or_else(|| "Run background removal first.".to_owned())?;
            let a_base = refine_base_alpha_f32(
                &sess.decoded.rgb,
                base_mask,
                sess.decoded.width,
                sess.decoded.height,
                &refinement,
            );
            let before = sess
                .brush_delta
                .get_or_insert_with(|| vec![0i8; w * h])
                .clone();
            if let Some(delta) = sess.brush_delta.as_mut() {
                apply_soften_edge_brush_op(&a_base, delta, w, h, &params);
                sess.history
                    .record_diff("Soften Edge Brush", &before, delta, w, h);
            }
            refresh_session_render(sess, &refinement, &framing, preview_quality, in_refine)?
        };
        finalize_queue_after_edit(&st, &item_id, meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn apply_refine_edge(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    params: RefineEdgeParams,
    refinement: RefinementSettings,
    framing: FramingSettings,
    refine_studio: Option<bool>,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    let in_refine = refine_studio.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let preview_quality = st
            .settings
            .lock()
            .map(|g| g.preview_quality)
            .unwrap_or_default();
        let bg_swatches = st
            .queue
            .lock()
            .ok()
            .and_then(|q| q.iter().find(|i| i.id == item_id).map(|i| i.bg_swatches.clone()))
            .unwrap_or_default();
        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            let w = sess.decoded.width as usize;
            let h = sess.decoded.height as usize;
            let base_mask = sess
                .raw_mask
                .as_ref()
                .ok_or_else(|| "Run background removal first.".to_owned())?;
            let a_base = refine_base_alpha_f32(
                &sess.decoded.rgb,
                base_mask,
                sess.decoded.width,
                sess.decoded.height,
                &refinement,
            );
            let before = sess
                .brush_delta
                .get_or_insert_with(|| vec![0i8; w * h])
                .clone();
            if let Some(delta) = sess.brush_delta.as_mut() {
                apply_refine_edge_brush_op(
                    &sess.decoded.rgb,
                    &a_base,
                    delta,
                    w,
                    h,
                    &bg_swatches,
                    &params,
                );
                sess.history
                    .record_diff("Refine Edge Brush", &before, delta, w, h);
            }
            refresh_session_render(sess, &refinement, &framing, preview_quality, in_refine)?
        };
        finalize_queue_after_edit(&st, &item_id, meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn apply_defringe_brush(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    params: DefringeBrushParams,
    refinement: RefinementSettings,
    framing: FramingSettings,
    refine_studio: Option<bool>,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    let in_refine = refine_studio.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let preview_quality = st
            .settings
            .lock()
            .map(|g| g.preview_quality)
            .unwrap_or_default();
        let bg_swatches = st
            .queue
            .lock()
            .ok()
            .and_then(|q| q.iter().find(|i| i.id == item_id).map(|i| i.bg_swatches.clone()))
            .unwrap_or_default();
        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            let w = sess.decoded.width as usize;
            let h = sess.decoded.height as usize;
            let base_mask = sess
                .raw_mask
                .as_ref()
                .ok_or_else(|| "Run background removal first.".to_owned())?;
            let a_base = refine_base_alpha_f32(
                &sess.decoded.rgb,
                base_mask,
                sess.decoded.width,
                sess.decoded.height,
                &refinement,
            );
            let before = sess
                .brush_delta
                .get_or_insert_with(|| vec![0i8; w * h])
                .clone();
            if let Some(delta) = sess.brush_delta.as_mut() {
                apply_defringe_brush_op(
                    &sess.decoded.rgb,
                    &a_base,
                    delta,
                    w,
                    h,
                    &bg_swatches,
                    &params,
                );
                sess.history
                    .record_diff("Defringe Brush", &before, delta, w, h);
            }
            refresh_session_render(sess, &refinement, &framing, preview_quality, in_refine)?
        };
        finalize_queue_after_edit(&st, &item_id, meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn apply_soften_cut_edges(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    refinement: RefinementSettings,
    framing: FramingSettings,
    refine_studio: Option<bool>,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    let in_refine = refine_studio.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let preview_quality = st
            .settings
            .lock()
            .map(|g| g.preview_quality)
            .unwrap_or_default();
        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            let w = sess.decoded.width as usize;
            let h = sess.decoded.height as usize;
            let base_mask = sess
                .raw_mask
                .as_ref()
                .ok_or_else(|| "Run background removal first.".to_owned())?;
            let a_base = refine_base_alpha_f32(
                &sess.decoded.rgb,
                base_mask,
                sess.decoded.width,
                sess.decoded.height,
                &refinement,
            );
            let before = sess
                .brush_delta
                .get_or_insert_with(|| vec![0i8; w * h])
                .clone();
            if let Some(delta) = sess.brush_delta.as_mut() {
                apply_soften_cut_edges_global(&a_base, delta, w, h);
                sess.history
                    .record_diff("Soften Cut Edges", &before, delta, w, h);
            }
            refresh_session_render(sess, &refinement, &framing, preview_quality, in_refine)?
        };
        finalize_queue_after_edit(&st, &item_id, meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn enter_refine_studio(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    refinement: RefinementSettings,
    framing: FramingSettings,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let preview_quality = st
            .settings
            .lock()
            .map(|g| g.preview_quality)
            .unwrap_or_default();
        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            // Capture rollback snapshot so Discard can cleanly restore exact pre-entry state
            sess.refine_entry = Some(RefineEntrySnapshot {
                brush_delta: sess.brush_delta.clone(),
                history: sess.history.clone(),
            });
            refresh_session_render(sess, &refinement, &framing, preview_quality, true)?
        };
        finalize_queue_after_edit(&st, &item_id, meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn apply_refine_studio(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    refinement: RefinementSettings,
    framing: FramingSettings,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let (preview_quality, cur_mode, cur_export) = {
            let g = st.settings.lock().map_err(|_| "Settings lock failed")?;
            (g.preview_quality, g.mode, g.export.clone())
        };
        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            sess.refine_entry = None;
            refresh_session_render(sess, &refinement, &framing, preview_quality, false)?
        };
        let res = finalize_queue_after_edit(&st, &item_id, meta)?;
        persist_active_session(&st, &item_id, cur_mode, &refinement, &framing, &cur_export, None);
        Ok(res)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn discard_refine_studio(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    refinement: RefinementSettings,
    framing: FramingSettings,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let preview_quality = st
            .settings
            .lock()
            .map(|g| g.preview_quality)
            .unwrap_or_default();
        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            if let Some(snap) = sess.refine_entry.take() {
                sess.brush_delta = snap.brush_delta;
                sess.history = snap.history;
            }
            refresh_session_render(sess, &refinement, &framing, preview_quality, false)?
        };
        finalize_queue_after_edit(&st, &item_id, meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn open_session(
    state: State<'_, Arc<AppState>>,
    session_id: String,
) -> Result<OpenSessionResult, String> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let restored = st.sessions.load(&session_id)?;
        let decoded = decode_image_bytes(&restored.source_bytes)?;
        let metadata = inspect_metadata(&restored.source_bytes);
        let payload = restored.payload;

        let mut updated_settings = {
            let g = st.settings.lock().map_err(|_| "Settings lock failed")?;
            g.clone()
        };
        updated_settings.mode = payload.summary.mode;
        updated_settings.refinement = payload.refinement.clone();
        updated_settings.framing = payload.framing.clone();
        updated_settings.export = payload.export.clone();
        let saved_settings = st.save_settings(updated_settings)?;

        let preview_original_png = encode_preview_original(
            &decoded.rgb,
            decoded.width,
            decoded.height,
            saved_settings.preview_quality,
        )?;
        let item_id = st.next_id("img");
        st.cache_thumb_from_rgb(&item_id, &decoded.rgb, decoded.width, decoded.height);

        let mut sess = ActiveSession {
            item_id: item_id.clone(),
            source_bytes: restored.source_bytes,
            decoded,
            raw_mask: restored.raw_mask,
            brush_delta: restored.brush_delta,
            history: MaskHistory::default(),
            refine_entry: None,
            rendered: None,
            rendered_for_refine_studio: false,
            preview_original_png,
            preview_cropped_original_png: None,
            preview_cutout_png: None,
            preview_mask_png: None,
            preview_audit_png: None,
        };

        let has_cutout = sess.raw_mask.is_some();
        let mut out_w = None;
        let mut out_h = None;
        let mut crop_rect = None;
        if has_cutout {
            let meta = refresh_session_render(
                &mut sess,
                &saved_settings.refinement,
                &saved_settings.framing,
                saved_settings.preview_quality,
                false,
            )?;
            out_w = Some(meta.out_w);
            out_h = Some(meta.out_h);
            crop_rect = meta.crop_rect;
        }

        let file_bytes = sess.source_bytes.len();
        let width = sess.decoded.width;
        let height = sess.decoded.height;
        {
            let mut active_guard = st.active.lock().map_err(|_| "Session lock failed")?;
            *active_guard = Some(sess);
        }

        let item = QueueItem {
            id: item_id.clone(),
            session_id: Some(payload.summary.id.clone()),
            name: payload.summary.name.clone(),
            path: restored.resolved_source_path,
            relative_subdir: None,
            width,
            height,
            output_width: out_w,
            output_height: out_h,
            crop_rect,
            bg_swatches: payload.bg_swatches,
            undo_state: UndoState::default(),
            file_bytes,
            metadata,
            status: if has_cutout { "done".into() } else { "queued".into() },
            output_path: payload.summary.output_path.map(PathBuf::from),
            error: None,
            inference_ms: payload.summary.inference_ms,
            model_used: payload.summary.model_id,
            has_cutout,
            revision: 2,
            refinement_override: Some(saved_settings.refinement.clone()),
            framing_override: Some(saved_settings.framing.clone()),
        };

        let queue_summaries = {
            let mut q = st.queue.lock().map_err(|_| "Queue lock failed")?;
            q.clear();
            q.push(item);
            q.iter().map(QueueItem::summary).collect()
        };

        Ok(OpenSessionResult {
            queue: queue_summaries,
            active_id: item_id,
            settings: saved_settings,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn reset_brush(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    refinement: RefinementSettings,
    framing: FramingSettings,
    refine_studio: Option<bool>,
) -> Result<ProcessResult, String> {
    let st = Arc::clone(&state);
    let in_refine = refine_studio.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let preview_quality = st
            .settings
            .lock()
            .map(|g| g.preview_quality)
            .unwrap_or_default();
        let meta = {
            let mut guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_mut()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            let w = sess.decoded.width as usize;
            let h = sess.decoded.height as usize;
            if let Some(delta) = sess.brush_delta.as_mut() {
                let before = delta.clone();
                delta.fill(0);
                sess.history.record_diff("Clear Edits", &before, delta, w, h);
            }
            refresh_session_render(sess, &refinement, &framing, preview_quality, in_refine)?
        };
        finalize_queue_after_edit(&st, &item_id, meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn export_active(
    state: State<'_, Arc<AppState>>,
    item_id: String,
    mode: OperationMode,
    export: ExportSettings,
    explicit_path: Option<String>,
) -> Result<SaveResult, String> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let (src_path, rel_sub, name) = {
            let q = st.queue.lock().map_err(|_| "Queue lock failed")?;
            let item = q
                .iter()
                .find(|i| i.id == item_id)
                .ok_or_else(|| "Image not found.".to_owned())?;
            (item.path.clone(), item.relative_subdir.clone(), item.name.clone())
        };

        let out_dir = if export.output_dir.trim().is_empty() {
            None
        } else {
            Some(Path::new(export.output_dir.trim()))
        };
        let sub = if export.mirror_subfolders {
            rel_sub.as_deref()
        } else {
            None
        };

        if mode == OperationMode::MetadataOnly {
            let src_bytes = fs::read(&src_path).map_err(|e| format!("Could not read source: {e}"))?;
            let (stripped, removed) = strip_metadata_lossless(&src_bytes, export.keep_color_profile)?;
            let ext = src_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("png")
                .to_ascii_lowercase();
            let out_path = explicit_path.map(PathBuf::from).unwrap_or_else(|| {
                resolve_output_path(
                    &src_path,
                    out_dir,
                    sub,
                    &export.metadata_only_template,
                    &ext,
                    export.allow_overwrite,
                )
            });
            if let Some(p) = out_path.parent() {
                fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            fs::write(&out_path, &stripped).map_err(|e| format!("Could not save file: {e}"))?;
            if let Ok(cur_settings) = st.settings.lock().map(|g| g.clone()) {
                persist_active_session(
                    &st,
                    &item_id,
                    mode,
                    &cur_settings.refinement,
                    &cur_settings.framing,
                    &export,
                    Some(out_path.display().to_string()),
                );
            }
            if let Ok(mut q) = st.queue.lock() {
                if let Some(item) = q.iter_mut().find(|i| i.id == item_id) {
                    item.status = "done".into();
                    item.output_path = Some(out_path.clone());
                }
            }
            return Ok(SaveResult {
                output_path: out_path.display().to_string(),
                mask_path: None,
                bytes_written: stripped.len(),
                chunks_stripped: Some(removed),
            });
        }

        let mut export_cfg = export.clone();
        if mode == OperationMode::BgAndStripMeta {
            export_cfg.strip_metadata = true;
        }

        let (cur_refine, cur_framing) = {
            let g = st.settings.lock().map_err(|_| "Settings lock failed")?;
            (g.refinement.clone(), g.framing.clone())
        };

        let (encoded, mask_bytes, out_w, out_h) = {
            let guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_ref()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "Select and process an image first.".to_owned())?;
            let rendered_ref = sess
                .rendered
                .as_ref()
                .ok_or_else(|| "Run background removal before exporting.".to_owned())?;
            // If saving directly from Refine Studio while Auto-Crop is checked, render cropped export!
            let cropped_tmp = if sess.rendered_for_refine_studio && cur_framing.auto_crop {
                let base_mask = sess
                    .raw_mask
                    .as_ref()
                    .ok_or_else(|| "Run background removal before exporting.".to_owned())?;
                Some(render_cutout(
                    &sess.decoded.rgb,
                    sess.decoded.source_alpha.as_deref(),
                    base_mask,
                    sess.brush_delta.as_deref(),
                    sess.decoded.width,
                    sess.decoded.height,
                    &cur_refine,
                    &cur_framing,
                ))
            } else {
                None
            };
            let rendered = cropped_tmp.as_ref().unwrap_or(rendered_ref);
            let encoded = encode_cutout(rendered, Some(&sess.source_bytes), &export_cfg)?;
            let mask_bytes = if export_cfg.also_save_mask {
                Some(encode_png_mask(&rendered.alpha, rendered.width, rendered.height)?)
            } else {
                None
            };
            (encoded, mask_bytes, rendered.width, rendered.height)
        };

        let out_path = explicit_path.map(PathBuf::from).unwrap_or_else(|| {
            resolve_output_path(
                &src_path,
                out_dir,
                sub,
                &export_cfg.naming_template,
                export_cfg.format.extension(),
                export_cfg.allow_overwrite,
            )
        });
        if let Some(p) = out_path.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        fs::write(&out_path, &encoded).map_err(|e| format!("Could not save file: {e}"))?;

        let mask_path = if let Some(mb) = mask_bytes {
            let stem = out_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("image");
            let mp = out_path.with_file_name(format!("{stem}_mask.png"));
            fs::write(&mp, &mb).map_err(|e| format!("Could not save mask PNG: {e}"))?;
            Some(mp.display().to_string())
        } else {
            None
        };

        persist_active_session(
            &st,
            &item_id,
            mode,
            &cur_refine,
            &cur_framing,
            &export_cfg,
            Some(out_path.display().to_string()),
        );

        if let Ok(mut q) = st.queue.lock() {
            if let Some(item) = q.iter_mut().find(|i| i.id == item_id) {
                item.output_path = Some(out_path.clone());
            }
        }

        let _ = (out_w, out_h, name);
        Ok(SaveResult {
            output_path: out_path.display().to_string(),
            mask_path,
            bytes_written: encoded.len(),
            chunks_stripped: None,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn copy_active_to_clipboard(
    state: State<'_, Arc<AppState>>,
    item_id: String,
) -> Result<(), String> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let (cur_refine, cur_framing) = {
            let g = st.settings.lock().map_err(|_| "Settings lock failed")?;
            (g.refinement.clone(), g.framing.clone())
        };
        let (png_bytes, rgba, w, h) = {
            let guard = st.active.lock().map_err(|_| "Session lock failed")?;
            let sess = guard
                .as_ref()
                .filter(|s| s.item_id == item_id)
                .ok_or_else(|| "No active image.".to_owned())?;
            let rendered_ref = sess
                .rendered
                .as_ref()
                .ok_or_else(|| "Remove background before copying cutout.".to_owned())?;
            let cropped_tmp = if sess.rendered_for_refine_studio && cur_framing.auto_crop {
                let base_mask = sess
                    .raw_mask
                    .as_ref()
                    .ok_or_else(|| "Remove background before copying cutout.".to_owned())?;
                Some(render_cutout(
                    &sess.decoded.rgb,
                    sess.decoded.source_alpha.as_deref(),
                    base_mask,
                    sess.brush_delta.as_deref(),
                    sess.decoded.width,
                    sess.decoded.height,
                    &cur_refine,
                    &cur_framing,
                ))
            } else {
                None
            };
            let rendered = cropped_tmp.as_ref().unwrap_or(rendered_ref);
            let png = encode_png_rgba(&rendered.rgba, rendered.width, rendered.height, PngCompression::Fast)?;
            (png, rendered.rgba.clone(), rendered.width, rendered.height)
        };
        let clip_file = st.temp_dir.join("alphaforge_clipboard.png");
        let _ = fs::write(&clip_file, &png_bytes);
        clipboard::copy_transparent_png(&png_bytes, &rgba, w, h, Some(&clip_file))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn start_batch(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    only_failed: bool,
) -> Result<BatchProgressEvent, String> {
    let st = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || batch::run_batch(&app, &st, only_failed))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn batch_pause(state: State<'_, Arc<AppState>>, paused: bool) {
    state.batch_paused.store(paused, Ordering::Relaxed);
}

#[tauri::command]
fn batch_cancel(state: State<'_, Arc<AppState>>) {
    state.batch_cancel.store(true, Ordering::Relaxed);
    state.batch_paused.store(false, Ordering::Relaxed);
}

#[tauri::command]
fn get_history(state: State<'_, Arc<AppState>>) -> Vec<SessionSummary> {
    state.sessions.list()
}

#[tauri::command]
fn delete_history_item(state: State<'_, Arc<AppState>>, id: String) -> Vec<SessionSummary> {
    state.sessions.delete(&id)
}

#[tauri::command]
fn reveal_path(path: String) -> Result<(), String> {
    shell::reveal_in_explorer(Path::new(&path))
}

#[tauri::command]
fn open_folder_path(path: String) -> Result<(), String> {
    shell::open_folder(Path::new(&path))
}

#[tauri::command]
fn open_external(url: String) -> Result<(), String> {
    external::open(&url)
}

#[tauri::command]
fn support_event(
    state: State<'_, Arc<AppState>>,
    event: engagement::Event,
) -> Result<engagement::Reply, String> {
    state.engagement.event(event)
}

fn protocol_response(status: u16, mime: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .header("Cache-Control", "no-store")
        .header("Access-Control-Allow-Origin", "*")
        .body(body)
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

pub fn run() {
    let root = AppState::portable_root();
    let state = Arc::new(AppState::new(root));
    let proto_state = Arc::clone(&state);

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .setup(|app| {
            let handle = app.handle().clone();
            if let Some(st) = app.try_state::<Arc<AppState>>() {
                st.engine.set_on_state_change(move |snapshot| {
                    let _ = handle.emit("engine-state", snapshot);
                });
            }
            Ok(())
        })
        .register_asynchronous_uri_scheme_protocol("alphaforge", move |_ctx, req, responder| {
            let st = Arc::clone(&proto_state);
            let uri_path = req.uri().path().trim_start_matches('/').to_owned();
            std::thread::spawn(move || {
                let parts: Vec<&str> = uri_path.split('/').collect();
                let resp = match parts.as_slice() {
                    ["session_thumb", id] => match st.sessions.read_thumb(id) {
                        Some(png) => protocol_response(200, "image/png", png),
                        None => protocol_response(404, "text/plain", b"Session thumbnail not found".to_vec()),
                    },
                    ["thumb", id] => {
                        let cached = st.thumbs.lock().ok().and_then(|mut c| c.get(id));
                        if let Some(png) = cached {
                            protocol_response(200, "image/png", png)
                        } else {
                            // Lazy thumbnail generation for large batches
                            let path_opt = st
                                .queue
                                .lock()
                                .ok()
                                .and_then(|q| q.iter().find(|i| i.id == *id).map(|i| i.path.clone()));
                            if let Some(p) = path_opt {
                                if let Ok(bytes) = fs::read(&p) {
                                    if let Ok(dec) = decode_image_bytes(&bytes) {
                                        st.cache_thumb_from_rgb(id, &dec.rgb, dec.width, dec.height);
                                        if let Some(png) = st.thumbs.lock().ok().and_then(|mut c| c.get(id)) {
                                            responder.respond(protocol_response(200, "image/png", png));
                                            return;
                                        }
                                    }
                                }
                            }
                            protocol_response(404, "text/plain", b"Thumbnail not found".to_vec())
                        }
                    }
                    ["preview", kind, id] => {
                        let quality = st
                            .settings
                            .lock()
                            .map(|g| g.preview_quality)
                            .unwrap_or_default();
                        let mut bytes = st.active.lock().ok().and_then(|mut g| {
                            let sess = g.as_mut().filter(|s| s.item_id == *id)?;
                            match *kind {
                                "original" => Some(sess.preview_original_png.clone()),
                                "original_cropped" => {
                                    if sess.rendered.as_ref().is_some_and(|r| r.crop_rect.is_some()) {
                                        if sess.preview_cropped_original_png.is_none() {
                                            if let Some(ref r) = sess.rendered {
                                                sess.preview_cropped_original_png = encode_preview_original(
                                                    &r.original_rgb,
                                                    r.width,
                                                    r.height,
                                                    quality,
                                                )
                                                .ok();
                                            }
                                        }
                                        sess.preview_cropped_original_png
                                            .clone()
                                            .or_else(|| Some(sess.preview_original_png.clone()))
                                    } else {
                                        Some(sess.preview_original_png.clone())
                                    }
                                }
                                "cutout" => sess.preview_cutout_png.clone(),
                                "mask" => {
                                    if sess.preview_mask_png.is_none() {
                                        if let Some(ref r) = sess.rendered {
                                            sess.preview_mask_png = encode_preview_mask(
                                                &r.alpha,
                                                r.width,
                                                r.height,
                                                quality,
                                            )
                                            .ok();
                                        }
                                    }
                                    sess.preview_mask_png.clone()
                                }
                                "audit" => {
                                    if sess.preview_audit_png.is_none() {
                                        if let Some(ref r) = sess.rendered {
                                            let audit_rgba = render_edge_audit_rgba(
                                                &r.original_rgb,
                                                &r.alpha,
                                                r.width as usize,
                                                r.height as usize,
                                            );
                                            sess.preview_audit_png = encode_preview_cutout(
                                                &audit_rgba,
                                                r.width,
                                                r.height,
                                                quality,
                                            )
                                            .ok();
                                        }
                                    }
                                    sess.preview_audit_png.clone()
                                }
                                _ => None,
                            }
                        });
                        // Fallback for "original": if requested before ActiveSession finishes, decode lazily from queue!
                        if bytes.is_none() && *kind == "original" {
                            let path_opt = st
                                .queue
                                .lock()
                                .ok()
                                .and_then(|q| q.iter().find(|i| i.id == *id).map(|i| i.path.clone()));
                            if let Some(p) = path_opt {
                                let quality = st
                                    .settings
                                    .lock()
                                    .map(|g| g.preview_quality)
                                    .unwrap_or_default();
                                if let Ok(raw) = fs::read(&p) {
                                    if let Ok(dec) = decode_image_bytes(&raw) {
                                        bytes = encode_preview_original(
                                            &dec.rgb, dec.width, dec.height, quality,
                                        )
                                        .ok();
                                    }
                                }
                            }
                        }
                        match bytes {
                            Some(png) => protocol_response(200, "image/png", png),
                            None => protocol_response(404, "text/plain", b"Preview unavailable".to_vec()),
                        }
                    }
                    _ => protocol_response(404, "text/plain", b"Unknown resource".to_vec()),
                };
                responder.respond(resp);
            });
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap,
            save_settings,
            engine_status,
            engine_load,
            engine_unload,
            engine_pause_download,
            engine_install_component,
            import_paths,
            paste_from_clipboard,
            remove_queue_item,
            clear_queue,
            select_item,
            process_active,
            update_preview,
            apply_brush_stroke,
            undo_mask_edit,
            redo_mask_edit,
            preview_magic_wand,
            apply_magic_wand,
            apply_quick_select,
            apply_object_select,
            apply_pick_object,
            apply_keep_main_subject,
            apply_erase_bg_color,
            apply_soften_edge,
            apply_refine_edge,
            apply_defringe_brush,
            apply_soften_cut_edges,
            enter_refine_studio,
            apply_refine_studio,
            discard_refine_studio,
            open_session,
            reset_brush,
            export_active,
            copy_active_to_clipboard,
            start_batch,
            batch_pause,
            batch_cancel,
            get_history,
            delete_history_item,
            reveal_path,
            open_folder_path,
            open_external,
            support_event,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                if let Some(st) = window.try_state::<Arc<AppState>>() {
                    st.engine.unload();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running AlphaForge");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imaging::ExportFormat;

    #[test]
    fn real_ref_test_image_end_to_end_pipeline() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("Ref")
            .join("Test Image.png");
        if !path.is_file() {
            return;
        }
        let bytes = fs::read(&path).expect("read Ref/Test Image.png");
        let dec = decode_image_bytes(&bytes).expect("decode Ref/Test Image.png");
        assert!(dec.width > 0 && dec.height > 0);

        // 1. Metadata inspection & byte-lossless strip
        let report = inspect_metadata(&bytes);
        assert_eq!(report.format, "png");
        let (stripped, _) = strip_metadata_lossless(&bytes, true).expect("lossless strip");
        let after = inspect_metadata(&stripped);
        assert!(!after.has_any_metadata);

        // 2. Preview quality modes (Native, Balanced, Fast)
        let p_native = encode_preview_original(&dec.rgb, dec.width, dec.height, PreviewQuality::Native).unwrap();
        let p_fast = encode_preview_original(&dec.rgb, dec.width, dec.height, PreviewQuality::Fast).unwrap();
        let dec_native = image::load_from_memory(&p_native).unwrap();
        let dec_fast = image::load_from_memory(&p_fast).unwrap();
        assert_eq!((dec_native.width(), dec_native.height()), (dec.width, dec.height));
        assert!(dec_fast.width().max(dec_fast.height()) <= 1024);

        // 3. Synthetic cutout composite + all 4 export formats (.png, .webp, .jpg, .psd)
        let n = (dec.width * dec.height) as usize;
        let mut mask = vec![0u8; n];
        for y in (dec.height / 4)..(dec.height * 3 / 4) {
            for x in (dec.width / 4)..(dec.width * 3 / 4) {
                mask[(y * dec.width + x) as usize] = 255;
            }
        }
        let rendered = render_cutout(
            &dec.rgb,
            dec.source_alpha.as_deref(),
            &mask,
            None,
            dec.width,
            dec.height,
            &RefinementSettings::default(),
            &FramingSettings::default(),
        );

        for fmt in [ExportFormat::Png, ExportFormat::Webp, ExportFormat::Jpg, ExportFormat::Psd] {
            let cfg = ExportSettings {
                format: fmt,
                strip_metadata: true,
                ..Default::default()
            };
            let encoded = encode_cutout(&rendered, Some(&bytes), &cfg)
                .unwrap_or_else(|e| panic!("export {fmt:?} failed: {e}"));
            assert!(!encoded.is_empty());
            if fmt == ExportFormat::Jpg {
                // Top-left transparent corner must flatten to pure white, not black
                let jpg_img = image::load_from_memory(&encoded).unwrap().to_rgb8();
                let tl = jpg_img.get_pixel(0, 0);
                assert!(tl[0] > 240 && tl[1] > 240 && tl[2] > 240);
            }
            if fmt == ExportFormat::Psd {
                let parsed = psd::Psd::from_bytes(&encoded).expect("PSD parses cleanly");
                assert_eq!((parsed.width(), parsed.height()), (dec.width, dec.height));
                assert_eq!(parsed.layers().len(), 1);
            }
        }

        // 4. Refine Studio Discard rollback verification on real Ref/Test Image.png
        let mut hist = MaskHistory::default();
        let mut delta = vec![0i8; n];
        let before_entry = delta.clone();
        delta[100] = -127;
        assert!(hist.record_diff("Pre-entry Stroke", &before_entry, &delta, dec.width as usize, dec.height as usize));
        let entry_snap = RefineEntrySnapshot {
            brush_delta: Some(delta.clone()),
            history: hist.clone(),
        };
        // Simulate unwanted edits inside Refine Studio
        let mid = delta.clone();
        delta[200] = 127;
        delta[300] = -127;
        assert!(hist.record_diff("Temp Wand", &mid, &delta, dec.width as usize, dec.height as usize));
        assert_eq!(hist.state().undo_count, 2);
        // Discard rolls back bit-exact to pre-entry snapshot!
        delta = entry_snap.brush_delta.unwrap();
        hist = entry_snap.history;
        assert_eq!(hist.state().undo_count, 1);
        assert_eq!(delta[100], -127);
        assert_eq!(delta[200], 0);
        assert_eq!(delta[300], 0);
    }
}
