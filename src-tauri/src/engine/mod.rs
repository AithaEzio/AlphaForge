//! Pluggable dual-engine inference layer (ONNX Runtime DirectML + vision.cpp Vulkan)
//! with automatic idle VRAM unload and live state events.

pub mod onnx_dml;
pub mod vision_cpp;

use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum ModelId {
    #[serde(alias = "ben3-fp16")]
    Ben3Fp32,
    #[serde(rename = "toonout", alias = "toon-out")]
    ToonOut,
    #[default]
    Hybrid,
}

impl ModelId {
    pub fn short_name(self) -> &'static str {
        match self {
            ModelId::Ben3Fp32 => "BEN3 FP32",
            ModelId::ToonOut => "ToonOut",
            ModelId::Hybrid => "Hybrid Fuse",
        }
    }

    pub fn filename(self) -> &'static str {
        match self {
            ModelId::Ben3Fp32 => "BEN3-Selected-FP32.onnx",
            ModelId::ToonOut => "BiRefNet-ToonOut-F16.gguf",
            ModelId::Hybrid => "BEN3+ToonOut",
        }
    }

    pub fn is_ben3(self) -> bool {
        matches!(self, ModelId::Ben3Fp32)
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DevicePreference {
    #[default]
    Auto,
    #[serde(alias = "vulkan", alias = "directml")]
    Gpu,
    Cpu,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveDeviceInfo {
    pub backend: String,
    pub name: String,
    pub description: String,
    pub is_gpu: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    pub id: ModelId,
    pub name: &'static str,
    pub short_name: &'static str,
    pub runtime_id: &'static str,
    pub component_id: &'static str,
    pub runtime_installed: bool,
    pub model_installed: bool,
    pub ready: bool,
    pub recommended: bool,
    pub description: &'static str,
    pub size_mb: u64,
    pub license: &'static str,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineRuntimeSnapshot {
    pub active_model: ModelId,
    pub loaded_model: Option<ModelId>,
    pub runtime_installed: bool,
    pub model_installed: bool,
    pub loaded: bool,
    pub device: Option<ActiveDeviceInfo>,
    pub fallback_reason: Option<String>,
    pub runtime_path: String,
    pub model_path: String,
    pub last_inference_ms: Option<u64>,
    pub last_load_ms: Option<u64>,
    pub models: Vec<ModelStatus>,
}

/// Removes the Windows `\\?\` verbatim prefix from drive-letter paths before passing
/// paths into ONNX Runtime DLL loaders or Windows Registry keys.
#[cfg(windows)]
pub fn strip_windows_verbatim(path: PathBuf) -> PathBuf {
    path.to_str()
        .and_then(|s| s.strip_prefix(r"\\?\"))
        .filter(|rest| {
            let b = rest.as_bytes();
            b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
        })
        .map(PathBuf::from)
        .unwrap_or(path)
}

#[cfg(not(windows))]
pub fn strip_windows_verbatim(path: PathBuf) -> PathBuf {
    path
}

/// Abstract backend trait so ONNX Runtime DirectML and vision.cpp run side-by-side cleanly.
pub trait InferenceBackend: Send {
    fn predict_mask_f32(
        &mut self,
        rgb: &[u8],
        width: u32,
        height: u32,
    ) -> Result<Vec<f32>, String>;
    fn input_size(&self) -> u32;
    fn model_id(&self) -> ModelId;
    fn device_info(&self) -> ActiveDeviceInfo;
    fn fallback_reason(&self) -> Option<&str>;
    fn unload(&mut self);
    fn is_loaded(&self) -> bool;
}

struct LoadedState {
    backend: Box<dyn InferenceBackend>,
    model: ModelId,
    preference: DevicePreference,
    last_used: Instant,
}

type StateListener = Arc<Mutex<Option<Box<dyn Fn(EngineRuntimeSnapshot) + Send + Sync>>>>;

pub fn build_model_statuses(
    ort_runtime_dir: &Path,
    vcpp_runtime_dir: &Path,
    models_dir: &Path,
) -> Vec<ModelStatus> {
    let ort_ok = crate::download::find_onnxruntime_dll(ort_runtime_dir).is_some();
    let vcpp_ok = crate::download::find_visioncpp_dll(vcpp_runtime_dir).is_some();
    let fp32_ok = models_dir.join(ModelId::Ben3Fp32.filename()).is_file();
    let toon_ok = models_dir.join(ModelId::ToonOut.filename()).is_file();
    let ben3_ready = ort_ok && fp32_ok;
    let toon_ready = vcpp_ok && toon_ok;

    vec![
        ModelStatus {
            id: ModelId::Hybrid,
            name: "Hybrid Fuse (BEN3 + ToonOut)",
            short_name: "Hybrid Fuse",
            runtime_id: "both",
            component_id: "hybrid",
            runtime_installed: ort_ok && vcpp_ok,
            model_installed: fp32_ok && toon_ok,
            ready: ben3_ready && toon_ready,
            recommended: true,
            description: "Default topology-gated consensus combining BEN3 pocket removal with ToonOut anime lineart.",
            size_mb: 832,
            license: "MIT / DINOv3",
        },
        ModelStatus {
            id: ModelId::Ben3Fp32,
            name: "BEN3 Selected-Head (FP32)",
            short_name: "BEN3 FP32",
            runtime_id: "onnxruntime-dml",
            component_id: "ben3-fp32",
            runtime_installed: ort_ok,
            model_installed: fp32_ok,
            ready: ben3_ready,
            recommended: false,
            description: "Single-pass PramaLLC/BEN3 DINOv3 model with selected-head speed optimization & exact FP32 fidelity.",
            size_mb: 412,
            license: "MIT / DINOv3",
        },
        ModelStatus {
            id: ModelId::ToonOut,
            name: "ToonOut (BiRefNet Anime F16)",
            short_name: "ToonOut",
            runtime_id: "visioncpp",
            component_id: "toonout",
            runtime_installed: vcpp_ok,
            model_installed: toon_ok,
            ready: toon_ready,
            recommended: false,
            description: "Classic 2D anime lineart specialist running via vision.cpp Vulkan/CPU.",
            size_mb: 420,
            license: "MIT",
        },
    ]
}

fn build_snapshot(
    ort_runtime_dir: &Path,
    vcpp_runtime_dir: &Path,
    models_dir: &Path,
    active_model: ModelId,
    loaded_lock: &Mutex<Option<LoadedState>>,
    last_inf: &Mutex<Option<u64>>,
    last_load: &Mutex<Option<u64>>,
) -> EngineRuntimeSnapshot {
    let models = build_model_statuses(ort_runtime_dir, vcpp_runtime_dir, models_dir);
    let active_entry = models.iter().find(|m| m.id == active_model);
    let (runtime_installed, model_installed) = active_entry
        .map(|m| (m.runtime_installed, m.model_installed))
        .unwrap_or((false, false));

    let (runtime_path, model_path) = match active_model {
        ModelId::Ben3Fp32 | ModelId::Hybrid => (
            crate::download::find_onnxruntime_dll(ort_runtime_dir)
                .unwrap_or_else(|| ort_runtime_dir.join("onnxruntime.dll"))
                .display()
                .to_string(),
            models_dir.join(active_model.filename()).display().to_string(),
        ),
        ModelId::ToonOut => (
            crate::download::find_visioncpp_dll(vcpp_runtime_dir)
                .unwrap_or_else(|| vcpp_runtime_dir.join("visioncpp.dll"))
                .display()
                .to_string(),
            models_dir.join(ModelId::ToonOut.filename()).display().to_string(),
        ),
    };

    let guard = loaded_lock.lock().unwrap_or_else(|e| e.into_inner());
    let (loaded, loaded_model, device, fallback_reason) = match guard.as_ref() {
        Some(s) if s.backend.is_loaded() => (
            true,
            Some(s.model),
            Some(s.backend.device_info()),
            s.backend.fallback_reason().map(str::to_owned),
        ),
        _ => (false, None, None, None),
    };

    EngineRuntimeSnapshot {
        active_model,
        loaded_model,
        runtime_installed,
        model_installed,
        loaded,
        device,
        fallback_reason,
        runtime_path,
        model_path,
        last_inference_ms: *last_inf.lock().unwrap_or_else(|e| e.into_inner()),
        last_load_ms: *last_load.lock().unwrap_or_else(|e| e.into_inner()),
        models,
    }
}

pub struct EngineManager {
    ort_runtime_dir: PathBuf,
    vcpp_runtime_dir: PathBuf,
    models_dir: PathBuf,
    active_model: Arc<Mutex<ModelId>>,
    loaded: Arc<Mutex<Option<LoadedState>>>,
    last_inference_ms: Arc<Mutex<Option<u64>>>,
    last_load_ms: Arc<Mutex<Option<u64>>>,
    idle_timeout_secs: Arc<Mutex<u64>>,
    stop_watchdog: Arc<AtomicBool>,
    listener: StateListener,
}

impl EngineManager {
    pub fn new(
        ort_runtime_dir: PathBuf,
        vcpp_runtime_dir: PathBuf,
        models_dir: PathBuf,
        initial_model: ModelId,
        idle_timeout_secs: u64,
    ) -> Self {
        let active_model = Arc::new(Mutex::new(initial_model));
        let loaded: Arc<Mutex<Option<LoadedState>>> = Arc::new(Mutex::new(None));
        let last_inference_ms: Arc<Mutex<Option<u64>>> = Arc::new(Mutex::new(None));
        let last_load_ms: Arc<Mutex<Option<u64>>> = Arc::new(Mutex::new(None));
        let timeout = Arc::new(Mutex::new(idle_timeout_secs));
        let stop = Arc::new(AtomicBool::new(false));
        let listener: StateListener = Arc::new(Mutex::new(None));

        let loaded_bg = Arc::clone(&loaded);
        let last_inf_bg = Arc::clone(&last_inference_ms);
        let last_load_bg = Arc::clone(&last_load_ms);
        let timeout_bg = Arc::clone(&timeout);
        let stop_bg = Arc::clone(&stop);
        let listener_bg = Arc::clone(&listener);
        let ort_bg = ort_runtime_dir.clone();
        let vcpp_bg = vcpp_runtime_dir.clone();
        let md_bg = models_dir.clone();
        let active_bg = Arc::clone(&active_model);

        std::thread::Builder::new()
            .name("alphaforge-vram-watchdog".into())
            .spawn(move || {
                while !stop_bg.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_secs(2));
                    let secs = *timeout_bg.lock().unwrap_or_else(|e| e.into_inner());
                    if secs == 0 {
                        continue;
                    }
                    let mut unloaded = false;
                    if let Ok(mut guard) = loaded_bg.try_lock() {
                        if let Some(state) = guard.as_ref() {
                            if state.last_used.elapsed() >= Duration::from_secs(secs) {
                                if let Some(mut old) = guard.take() {
                                    old.backend.unload();
                                    unloaded = true;
                                }
                            }
                        }
                    }
                    if unloaded {
                        let cur_model = *active_bg.lock().unwrap_or_else(|e| e.into_inner());
                        let snap = build_snapshot(
                            &ort_bg,
                            &vcpp_bg,
                            &md_bg,
                            cur_model,
                            &loaded_bg,
                            &last_inf_bg,
                            &last_load_bg,
                        );
                        if let Ok(cb) = listener_bg.lock() {
                            if let Some(ref f) = *cb {
                                f(snap);
                            }
                        }
                    }
                }
            })
            .ok();

        Self {
            ort_runtime_dir,
            vcpp_runtime_dir,
            models_dir,
            active_model,
            loaded,
            last_inference_ms,
            last_load_ms,
            idle_timeout_secs: timeout,
            stop_watchdog: stop,
            listener,
        }
    }

    pub fn set_on_state_change<F>(&self, f: F)
    where
        F: Fn(EngineRuntimeSnapshot) + Send + Sync + 'static,
    {
        if let Ok(mut guard) = self.listener.lock() {
            *guard = Some(Box::new(f));
        }
    }

    fn emit_snapshot(&self) {
        let snap = self.snapshot();
        if let Ok(guard) = self.listener.lock() {
            if let Some(ref f) = *guard {
                f(snap);
            }
        }
    }

    pub fn active_model(&self) -> ModelId {
        *self.active_model.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_active_model(&self, model: ModelId) {
        if let Ok(mut g) = self.active_model.lock() {
            *g = model;
        }
        self.emit_snapshot();
    }

    pub fn ort_dll_path(&self) -> Option<PathBuf> {
        crate::download::find_onnxruntime_dll(&self.ort_runtime_dir)
    }

    pub fn vcpp_dll_path(&self) -> Option<PathBuf> {
        crate::download::find_visioncpp_dll(&self.vcpp_runtime_dir)
    }

    pub fn model_file_path(&self, model: ModelId) -> PathBuf {
        self.models_dir.join(model.filename())
    }

    pub fn set_idle_timeout(&self, secs: u64) {
        if let Ok(mut guard) = self.idle_timeout_secs.lock() {
            *guard = secs;
        }
    }

    pub fn snapshot(&self) -> EngineRuntimeSnapshot {
        build_snapshot(
            &self.ort_runtime_dir,
            &self.vcpp_runtime_dir,
            &self.models_dir,
            self.active_model(),
            &self.loaded,
            &self.last_inference_ms,
            &self.last_load_ms,
        )
    }

    pub fn unload(&self) {
        let mut changed = false;
        if let Ok(mut guard) = self.loaded.lock() {
            if let Some(mut state) = guard.take() {
                state.backend.unload();
                changed = true;
            }
        }
        if changed {
            self.emit_snapshot();
        }
    }

    pub fn ensure_loaded_for(
        &self,
        model: ModelId,
        pref: DevicePreference,
    ) -> Result<ActiveDeviceInfo, String> {
        let target_model = if model == ModelId::Hybrid {
            if self.ort_dll_path().is_none()
                || !self.model_file_path(ModelId::Ben3Fp32).is_file()
                || self.vcpp_dll_path().is_none()
                || !self.model_file_path(ModelId::ToonOut).is_file()
            {
                return Err(
                    "Hybrid Fuse requires BEN3 FP32 (ONNX Runtime) and ToonOut (vision.cpp) installed in Settings → Engine."
                        .to_owned(),
                );
            }
            ModelId::Ben3Fp32
        } else {
            model
        };

        let info = {
            let mut guard = self.loaded.lock().map_err(|_| "Engine lock poisoned")?;
            if let Some(state) = guard.as_mut() {
                if state.model == target_model && state.preference == pref && state.backend.is_loaded()
                {
                    state.last_used = Instant::now();
                    return Ok(state.backend.device_info());
                }
                state.backend.unload();
                *guard = None;
            }

            let t0 = Instant::now();
            let backend: Box<dyn InferenceBackend> = match target_model {
                ModelId::Ben3Fp32 => {
                    let dll = self.ort_dll_path().ok_or_else(|| {
                        "ONNX Runtime (DirectML) is not installed. Open Settings → Engine to install it."
                            .to_owned()
                    })?;
                    let weights = self.model_file_path(target_model);
                    if !weights.is_file() {
                        return Err(format!(
                            "{} model ({}) is missing. Open Settings → Engine to download or import it.",
                            target_model.short_name(),
                            target_model.filename()
                        ));
                    }
                    Box::new(onnx_dml::OnnxDmlBackend::load(
                        &dll,
                        &weights,
                        target_model,
                        pref,
                    )?)
                }
                ModelId::ToonOut => {
                    let dll = self.vcpp_dll_path().ok_or_else(|| {
                        "vision.cpp runtime is not installed. Open Settings → Engine to install it."
                            .to_owned()
                    })?;
                    let weights = self.model_file_path(ModelId::ToonOut);
                    if !weights.is_file() {
                        return Err(
                            "ToonOut model (BiRefNet-ToonOut-F16.gguf) is missing. Open Settings → Engine to download or import it."
                                .into(),
                        );
                    }
                    Box::new(vision_cpp::VisionCppBackend::load(&dll, &weights, pref)?)
                }
                ModelId::Hybrid => unreachable!(),
            };

            let load_ms = t0.elapsed().as_millis() as u64;
            if let Ok(mut lm) = self.last_load_ms.lock() {
                *lm = Some(load_ms);
            }
            let info = backend.device_info();
            *guard = Some(LoadedState {
                backend,
                model: target_model,
                preference: pref,
                last_used: Instant::now(),
            });
            info
        };
        self.emit_snapshot();
        Ok(info)
    }

    pub fn ensure_loaded(&self, pref: DevicePreference) -> Result<ActiveDeviceInfo, String> {
        self.ensure_loaded_for(self.active_model(), pref)
    }

    pub fn predict_mask_f32(
        &self,
        model: ModelId,
        rgb: &[u8],
        width: u32,
        height: u32,
        pref: DevicePreference,
    ) -> Result<(Vec<f32>, u64, ActiveDeviceInfo), String> {
        self.ensure_loaded_for(model, pref)?;
        let mut guard = self.loaded.lock().map_err(|_| "Engine lock poisoned")?;
        let state = guard
            .as_mut()
            .ok_or_else(|| "Inference engine is not loaded".to_owned())?;
        let t0 = Instant::now();
        let mask = state.backend.predict_mask_f32(rgb, width, height)?;
        let elapsed = t0.elapsed().as_millis() as u64;
        state.last_used = Instant::now();
        if let Ok(mut lm) = self.last_inference_ms.lock() {
            *lm = Some(elapsed);
        }
        Ok((mask, elapsed, state.backend.device_info()))
    }
}

impl Drop for EngineManager {
    fn drop(&mut self) {
        self.stop_watchdog.store(true, Ordering::Relaxed);
        if let Ok(mut guard) = self.loaded.lock() {
            if let Some(mut state) = guard.take() {
                state.backend.unload();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use tempfile::tempdir;

    struct DummyBackend {
        loaded: bool,
    }
    impl InferenceBackend for DummyBackend {
        fn predict_mask_f32(&mut self, _: &[u8], w: u32, h: u32) -> Result<Vec<f32>, String> {
            Ok(vec![1.0f32; (w * h) as usize])
        }
        fn input_size(&self) -> u32 {
            1024
        }
        fn model_id(&self) -> ModelId {
            ModelId::Ben3Fp32
        }
        fn device_info(&self) -> ActiveDeviceInfo {
            ActiveDeviceInfo {
                backend: "CPU".into(),
                name: "Test".into(),
                description: "Dummy".into(),
                is_gpu: false,
            }
        }
        fn fallback_reason(&self) -> Option<&str> {
            None
        }
        fn unload(&mut self) {
            self.loaded = false;
        }
        fn is_loaded(&self) -> bool {
            self.loaded
        }
    }

    #[test]
    fn reports_missing_engine_gracefully() {
        let dir = tempdir().unwrap();
        let mgr = EngineManager::new(
            dir.path().join("ort"),
            dir.path().join("vcpp"),
            dir.path().join("models"),
            ModelId::Ben3Fp32,
            60,
        );
        let snap = mgr.snapshot();
        assert_eq!(snap.active_model, ModelId::Ben3Fp32);
        assert!(!snap.runtime_installed);
        assert!(!snap.model_installed);
        assert!(!snap.loaded);
        assert_eq!(snap.models.len(), 3);
        assert_eq!(snap.models[0].id, ModelId::Hybrid);
        assert!(mgr.ensure_loaded(DevicePreference::Auto).is_err());
    }

    #[test]
    fn notifies_listener_when_unloaded() {
        let dir = tempdir().unwrap();
        let mgr = EngineManager::new(
            dir.path().join("ort"),
            dir.path().join("vcpp"),
            dir.path().join("models"),
            ModelId::Ben3Fp32,
            60,
        );
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_cb = Arc::clone(&hits);
        mgr.set_on_state_change(move |snap| {
            if !snap.loaded {
                hits_cb.fetch_add(1, Ordering::SeqCst);
            }
        });
        {
            let mut g = mgr.loaded.lock().unwrap();
            *g = Some(LoadedState {
                backend: Box::new(DummyBackend { loaded: true }),
                model: ModelId::Ben3Fp32,
                preference: DevicePreference::Auto,
                last_used: Instant::now(),
            });
        }
        assert!(mgr.snapshot().loaded);
        mgr.unload();
        assert!(!mgr.snapshot().loaded);
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn legacy_device_preference_aliases_deserialize() {
        let v: DevicePreference = serde_json::from_str("\"vulkan\"").unwrap();
        assert_eq!(v, DevicePreference::Gpu);
        let d: DevicePreference = serde_json::from_str("\"directml\"").unwrap();
        assert_eq!(d, DevicePreference::Gpu);
    }

    #[test]
    fn model_id_serde_roundtrip_and_legacy_aliases() {
        assert_eq!(ModelId::default(), ModelId::Hybrid);
        assert_eq!(serde_json::to_string(&ModelId::Hybrid).unwrap(), "\"hybrid\"");
        assert_eq!(serde_json::to_string(&ModelId::Ben3Fp32).unwrap(), "\"ben3-fp32\"");
        assert_eq!(serde_json::to_string(&ModelId::ToonOut).unwrap(), "\"toonout\"");
        assert_eq!(
            serde_json::from_str::<ModelId>("\"toon-out\"").unwrap(),
            ModelId::ToonOut
        );
        assert_eq!(
            serde_json::from_str::<ModelId>("\"ben3-fp16\"").unwrap(),
            ModelId::Ben3Fp32
        );
    }

    #[test]
    #[cfg(windows)]
    fn strips_verbatim_drive_prefix_only() {
        assert_eq!(
            strip_windows_verbatim(PathBuf::from(r"\\?\D:\Apps\AlphaForge.exe")),
            PathBuf::from(r"D:\Apps\AlphaForge.exe")
        );
        assert_eq!(
            strip_windows_verbatim(PathBuf::from(r"\\?\UNC\server\share\a.png")),
            PathBuf::from(r"\\?\UNC\server\share\a.png")
        );
    }
}
