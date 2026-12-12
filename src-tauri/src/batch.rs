//! Recursive image discovery (.png, .jpg, .jpeg, .webp) and streaming batch processor
//! supporting Remove BG, BG + Strip Metadata, and byte-lossless Metadata Only modes.

use crate::{
    imaging::{
        cleanup::detect_bg_swatches,
        decode_image_bytes,
        encode::{encode_cutout, encode_png_mask, resolve_output_path},
        refine::{make_thumbnail_rgb, render_cutout},
        tiling::predict_mask_adaptive,
    },
    metadata::strip_metadata_lossless,
    sessions::SaveSessionInput,
    state::{AppState, OperationMode},
};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};

pub fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff"
            )
        })
        .unwrap_or(false)
}

/// Recursively collects supported `.png`, `.jpg`, `.jpeg`, `.webp` files from a folder
/// along with their relative subfolder path (for optional subfolder mirroring).
pub fn collect_images_from_paths(paths: &[PathBuf]) -> Vec<(PathBuf, Option<PathBuf>)> {
    let mut found = Vec::new();
    for root in paths {
        if root.is_file() && is_supported_image(root) {
            found.push((root.clone(), None));
        } else if root.is_dir() {
            walk_dir(root, root, &mut found);
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found.dedup_by(|a, b| a.0 == b.0);
    found
}

fn walk_dir(base: &Path, dir: &Path, out: &mut Vec<(PathBuf, Option<PathBuf>)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            walk_dir(base, &p, out);
        } else if p.is_file() && is_supported_image(&p) {
            let rel = p
                .parent()
                .and_then(|parent| parent.strip_prefix(base).ok())
                .filter(|r| !r.as_os_str().is_empty())
                .map(|r| r.to_path_buf());
            out.push((p, rel));
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchProgressEvent {
    pub item_id: String,
    pub item_name: String,
    pub status: String,
    pub completed: usize,
    pub total: usize,
    pub failed: usize,
    pub elapsed_ms: u64,
    pub eta_ms: Option<u64>,
    pub output_path: Option<String>,
    pub error: Option<String>,
    pub inference_ms: Option<u64>,
    pub paused: bool,
    pub finished: bool,
}

pub fn run_batch(
    app: &AppHandle,
    state: &AppState,
    only_failed: bool,
) -> Result<BatchProgressEvent, String> {
    if state.batch_running.swap(true, Ordering::SeqCst) {
        return Err("A batch job is already running.".into());
    }
    state.batch_cancel.store(false, Ordering::SeqCst);
    state.batch_paused.store(false, Ordering::SeqCst);

    struct Guard<'a>(&'a AppState);
    impl Drop for Guard<'_> {
        fn drop(&mut self) {
            self.0.batch_running.store(false, Ordering::SeqCst);
            self.0.batch_paused.store(false, Ordering::SeqCst);
        }
    }
    let _guard = Guard(state);

    let settings = state
        .settings
        .lock()
        .map_err(|_| "Settings lock failed")?
        .clone();

    // Snapshot target item IDs
    let targets: Vec<(String, PathBuf, Option<PathBuf>, String)> = {
        let q = state.queue.lock().map_err(|_| "Queue lock failed")?;
        q.iter()
            .filter(|item| {
                if only_failed {
                    item.status == "failed"
                } else {
                    true
                }
            })
            .map(|item| {
                (
                    item.id.clone(),
                    item.path.clone(),
                    item.relative_subdir.clone(),
                    item.name.clone(),
                )
            })
            .collect()
    };

    if targets.is_empty() {
        return Err(if only_failed {
            "No failed items to retry.".into()
        } else {
            "Add images or a folder before starting batch processing.".into()
        });
    }

    // Warm the active AI model once up front if AI removal is needed
    if settings.mode != OperationMode::MetadataOnly {
        state.engine.ensure_loaded(settings.device)?;
    }

    let total = targets.len();
    let mut completed = 0usize;
    let mut failed = 0usize;
    let started = Instant::now();

    for (id, path, rel_sub, name) in targets {
        // Respect Pause
        while state.batch_paused.load(Ordering::Relaxed) {
            if state.batch_cancel.load(Ordering::Relaxed) {
                break;
            }
            let _ = app.emit(
                "batch-progress",
                BatchProgressEvent {
                    item_id: id.clone(),
                    item_name: name.clone(),
                    status: "paused".into(),
                    completed,
                    total,
                    failed,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    eta_ms: None,
                    output_path: None,
                    error: None,
                    inference_ms: None,
                    paused: true,
                    finished: false,
                },
            );
            std::thread::sleep(Duration::from_millis(180));
        }

        if state.batch_cancel.load(Ordering::Relaxed) {
            break;
        }

        // Mark processing
        if let Ok(mut q) = state.queue.lock() {
            if let Some(item) = q.iter_mut().find(|i| i.id == id) {
                item.status = "processing".into();
                item.error = None;
            }
        }
        let _ = app.emit(
            "batch-progress",
            BatchProgressEvent {
                item_id: id.clone(),
                item_name: name.clone(),
                status: "processing".into(),
                completed,
                total,
                failed,
                elapsed_ms: started.elapsed().as_millis() as u64,
                eta_ms: None,
                output_path: None,
                error: None,
                inference_ms: None,
                paused: false,
                finished: false,
            },
        );

        let result = process_one_batch_item(state, &id, &path, rel_sub.as_deref(), &settings);
        completed += 1;
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let avg_ms = elapsed_ms / completed.max(1) as u64;
        let eta_ms = Some(avg_ms * (total.saturating_sub(completed)) as u64);

        match result {
            Ok((out_path, inf_ms, session_id)) => {
                if let Ok(mut q) = state.queue.lock() {
                    if let Some(item) = q.iter_mut().find(|i| i.id == id) {
                        item.status = "done".into();
                        item.output_path = Some(out_path.clone());
                        item.inference_ms = inf_ms;
                        if inf_ms.is_some() {
                            item.model_used = Some(settings.active_model.short_name().to_owned());
                        }
                        item.session_id = Some(session_id);
                        item.has_cutout = settings.mode != OperationMode::MetadataOnly;
                        item.revision += 1;
                    }
                }
                let _ = app.emit(
                    "batch-progress",
                    BatchProgressEvent {
                        item_id: id,
                        item_name: name,
                        status: "done".into(),
                        completed,
                        total,
                        failed,
                        elapsed_ms,
                        eta_ms,
                        output_path: Some(out_path.display().to_string()),
                        error: None,
                        inference_ms: inf_ms,
                        paused: false,
                        finished: false,
                    },
                );
            }
            Err(err) => {
                failed += 1;
                if let Ok(mut q) = state.queue.lock() {
                    if let Some(item) = q.iter_mut().find(|i| i.id == id) {
                        item.status = "failed".into();
                        item.error = Some(err.clone());
                    }
                }
                let _ = app.emit(
                    "batch-progress",
                    BatchProgressEvent {
                        item_id: id,
                        item_name: name,
                        status: "failed".into(),
                        completed,
                        total,
                        failed,
                        elapsed_ms,
                        eta_ms,
                        output_path: None,
                        error: Some(err),
                        inference_ms: None,
                        paused: false,
                        finished: false,
                    },
                );
            }
        }
    }

    let final_event = BatchProgressEvent {
        item_id: String::new(),
        item_name: String::new(),
        status: if state.batch_cancel.load(Ordering::Relaxed) {
            "cancelled".into()
        } else {
            "finished".into()
        },
        completed,
        total,
        failed,
        elapsed_ms: started.elapsed().as_millis() as u64,
        eta_ms: Some(0),
        output_path: None,
        error: None,
        inference_ms: None,
        paused: false,
        finished: true,
    };
    let _ = app.emit("batch-progress", final_event.clone());
    Ok(final_event)
}

fn process_one_batch_item(
    state: &AppState,
    id: &str,
    path: &Path,
    rel_sub: Option<&Path>,
    settings: &crate::state::AppSettings,
) -> Result<(PathBuf, Option<u64>, String), String> {
    let source_bytes = fs::read(path).map_err(|e| format!("Cannot read file: {e}"))?;
    let item_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("image.png")
        .to_owned();
    let session_id = state.next_id("sess");
    let source_is_temp = path.starts_with(&state.temp_dir);
    let out_dir = if settings.export.output_dir.trim().is_empty() {
        None
    } else {
        Some(Path::new(settings.export.output_dir.trim()))
    };
    let sub = if settings.export.mirror_subfolders {
        rel_sub
    } else {
        None
    };

    if settings.mode == OperationMode::MetadataOnly {
        let (stripped, _removed) =
            strip_metadata_lossless(&source_bytes, settings.export.keep_color_profile)?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("png")
            .to_ascii_lowercase();
        let out_path = resolve_output_path(
            path,
            out_dir,
            sub,
            &settings.export.metadata_only_template,
            &ext,
            settings.export.allow_overwrite,
        );
        if let Some(p) = out_path.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        fs::write(&out_path, &stripped).map_err(|e| format!("Failed to save output: {e}"))?;
        if let Ok(decoded) = decode_image_bytes(&source_bytes) {
            let _ = state.sessions.save(SaveSessionInput {
                session_id: session_id.clone(),
                name: item_name,
                source_path: path,
                source_is_temp,
                source_bytes: Some(&source_bytes),
                output_path: Some(out_path.display().to_string()),
                mode: settings.mode,
                format: ext,
                width: decoded.width,
                height: decoded.height,
                output_width: Some(decoded.width),
                output_height: Some(decoded.height),
                rgb: &decoded.rgb,
                rendered_rgba: None,
                raw_mask: None,
                brush_delta: None,
                manual_edit_count: 0,
                metadata_stripped: true,
                inference_ms: None,
                model_id: None,
                bg_swatches: Vec::new(),
                refinement: settings.refinement.clone(),
                framing: settings.framing.clone(),
                export: settings.export.clone(),
            });
        }
        return Ok((out_path, None, session_id));
    }

    // Check for per-item override
    let (refine_cfg, framing_cfg) = {
        let q = state.queue.lock().map_err(|_| "Queue lock failed")?;
        if let Some(item) = q.iter().find(|i| i.id == id) {
            (
                item.refinement_override
                    .clone()
                    .unwrap_or_else(|| settings.refinement.clone()),
                item.framing_override
                    .clone()
                    .unwrap_or_else(|| settings.framing.clone()),
            )
        } else {
            (settings.refinement.clone(), settings.framing.clone())
        }
    };

    let decoded = decode_image_bytes(&source_bytes)?;
    // Re-cache thumbnail with EXIF orientation applied cleanly
    if let Ok((trgb, tw, th)) = make_thumbnail_rgb(&decoded.rgb, decoded.width, decoded.height, 280) {
        if let Ok(png) = crate::imaging::encode::encode_png_rgb(&trgb, tw, th) {
            if let Ok(mut cache) = state.thumbs.lock() {
                cache.insert(id.to_owned(), png);
            }
        }
    }
    let (base_mask, inf_ms, _) = predict_mask_adaptive(
        &state.engine,
        settings.active_model,
        &decoded.rgb,
        decoded.width,
        decoded.height,
        settings.device,
        refine_cfg.inference_quality,
        refine_cfg.aspect_mode,
        refine_cfg.flip_ensemble,
    )?;

    let rendered = render_cutout(
        &decoded.rgb,
        decoded.source_alpha.as_deref(),
        &base_mask,
        None,
        decoded.width,
        decoded.height,
        &refine_cfg,
        &framing_cfg,
    );

    let mut export_cfg = settings.export.clone();
    if settings.mode == OperationMode::BgAndStripMeta {
        export_cfg.strip_metadata = true;
    }

    let encoded = encode_cutout(&rendered, Some(&source_bytes), &export_cfg)?;
    let out_path = resolve_output_path(
        path,
        out_dir,
        sub,
        &export_cfg.naming_template,
        export_cfg.format.extension(),
        export_cfg.allow_overwrite,
    );
    if let Some(p) = out_path.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    fs::write(&out_path, &encoded).map_err(|e| format!("Failed to save output: {e}"))?;

    if export_cfg.also_save_mask {
        let mask_png = encode_png_mask(&rendered.alpha, rendered.width, rendered.height)?;
        let stem = out_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("image");
        let mask_path = out_path.with_file_name(format!("{stem}_mask.png"));
        let _ = fs::write(&mask_path, &mask_png);
    }

    let bg_swatches = detect_bg_swatches(
        &decoded.rgb,
        &base_mask,
        decoded.width as usize,
        decoded.height as usize,
        3,
    );
    let _ = state.sessions.save(SaveSessionInput {
        session_id: session_id.clone(),
        name: item_name,
        source_path: path,
        source_is_temp,
        source_bytes: Some(&source_bytes),
        output_path: Some(out_path.display().to_string()),
        mode: settings.mode,
        format: export_cfg.format.extension().to_owned(),
        width: decoded.width,
        height: decoded.height,
        output_width: Some(rendered.width),
        output_height: Some(rendered.height),
        rgb: &decoded.rgb,
        rendered_rgba: Some((&rendered.rgba, rendered.width, rendered.height)),
        raw_mask: Some(&base_mask),
        brush_delta: None,
        manual_edit_count: 0,
        metadata_stripped: export_cfg.strip_metadata,
        inference_ms: Some(inf_ms),
        model_id: Some(settings.active_model.short_name().to_owned()),
        bg_swatches,
        refinement: refine_cfg,
        framing: framing_cfg,
        export: export_cfg,
    });

    Ok((out_path, Some(inf_ms), session_id))
}
