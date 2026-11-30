//! Pluggable inference engine layer with automatic idle VRAM unload and live state events.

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

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DevicePreference {
    #[default]
    Auto,
    Vulkan,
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
pub struct EngineRuntimeSnapshot {
    pub runtime_installed: bool,
    pub model_installed: bool,
    pub loaded: bool,
    pub device: Option<ActiveDeviceInfo>,
    pub runtime_path: String,
    pub model_path: String,
    pub last_inference_ms: Option<u64>,
    pub last_load_ms: Option<u64>,
}

/// Abstract backend trait so alternative engines can be plugged in cleanly.
pub trait InferenceBackend: Send {
    fn predict_birefnet_mask(
        &mut self,
        rgb_1024: &[u8],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, String>;
    fn device_info(&self) -> ActiveDeviceInfo;
    fn unload(&mut self);
    fn is_loaded(&self) -> bool;
}

struct LoadedState {
    backend: Box<dyn InferenceBackend>,
    preference: DevicePreference,
    last_used: Instant,
}

type StateListener = Arc<Mutex<Option<Box<dyn Fn(EngineRuntimeSnapshot) + Send + Sync>>>>;

fn build_snapshot(
    runtime_dir: &Path,
    models_dir: &Path,
    loaded_lock: &Mutex<Option<LoadedState>>,
    last_inf: &Mutex<Option<u64>>,
    last_load: &Mutex<Option<u64>>,
) -> EngineRuntimeSnapshot {
    let dll = crate::download::find_visioncpp_dll(runtime_dir);
    let model = models_dir.join("BiRefNet-ToonOut-F16.gguf");
    let guard = loaded_lock.lock().unwrap_or_else(|e| e.into_inner());
    let (loaded, device) = match guard.as_ref() {
        Some(s) if s.backend.is_loaded() => (true, Some(s.backend.device_info())),
        _ => (false, None),
    };
    EngineRuntimeSnapshot {
        runtime_installed: dll.is_some(),
        model_installed: model.is_file(),
        loaded,
        device,
        runtime_path: dll
            .unwrap_or_else(|| runtime_dir.join("visioncpp.dll"))
            .display()
            .to_string(),
        model_path: model.display().to_string(),
        last_inference_ms: *last_inf.lock().unwrap_or_else(|e| e.into_inner()),
        last_load_ms: *last_load.lock().unwrap_or_else(|e| e.into_inner()),
    }
}

pub struct EngineManager {
    runtime_dir: PathBuf,
    models_dir: PathBuf,
    loaded: Arc<Mutex<Option<LoadedState>>>,
    last_inference_ms: Arc<Mutex<Option<u64>>>,
    last_load_ms: Arc<Mutex<Option<u64>>>,
    idle_timeout_secs: Arc<Mutex<u64>>,
    stop_watchdog: Arc<AtomicBool>,
    listener: StateListener,
}

impl EngineManager {
    pub fn new(runtime_dir: PathBuf, models_dir: PathBuf, idle_timeout_secs: u64) -> Self {
        let loaded: Arc<Mutex<Option<LoadedState>>> = Arc::new(Mutex::new(None));
        let last_inference_ms: Arc<Mutex<Option<u64>>> = Arc::new(Mutex::new(None));
        let last_load_ms: Arc<Mutex<Option<u64>>> = Arc::new(Mutex::new(None));
        let timeout = Arc::new(Mutex::new(idle_timeout_secs));
        let stop = Arc::new(AtomicBool::new(false));
        let listener: StateListener = Arc::new(Mutex::new(None));

        // Watchdog unloads the model after idle timeout and emits a live state event to UI.
        let loaded_bg = Arc::clone(&loaded);
        let last_inf_bg = Arc::clone(&last_inference_ms);
        let last_load_bg = Arc::clone(&last_load_ms);
        let timeout_bg = Arc::clone(&timeout);
        let stop_bg = Arc::clone(&stop);
        let listener_bg = Arc::clone(&listener);
        let rt_bg = runtime_dir.clone();
        let md_bg = models_dir.clone();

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
                        let snap =
                            build_snapshot(&rt_bg, &md_bg, &loaded_bg, &last_inf_bg, &last_load_bg);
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
            runtime_dir,
            models_dir,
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

    pub fn runtime_dir(&self) -> &Path {
        &self.runtime_dir
    }

    pub fn model_path(&self) -> PathBuf {
        self.models_dir.join("BiRefNet-ToonOut-F16.gguf")
    }

    pub fn dll_path(&self) -> Option<PathBuf> {
        crate::download::find_visioncpp_dll(&self.runtime_dir)
    }

    pub fn set_idle_timeout(&self, secs: u64) {
        if let Ok(mut guard) = self.idle_timeout_secs.lock() {
            *guard = secs;
        }
    }

    pub fn snapshot(&self) -> EngineRuntimeSnapshot {
        build_snapshot(
            &self.runtime_dir,
            &self.models_dir,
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

    pub fn ensure_loaded(&self, pref: DevicePreference) -> Result<ActiveDeviceInfo, String> {
        let info = {
            let mut guard = self.loaded.lock().map_err(|_| "Engine lock poisoned")?;
            if let Some(state) = guard.as_mut() {
                if state.preference == pref && state.backend.is_loaded() {
                    state.last_used = Instant::now();
                    return Ok(state.backend.device_info());
                }
                state.backend.unload();
                *guard = None;
            }

            let dll = self.dll_path().ok_or_else(|| {
                "vision.cpp runtime is not installed. Open Settings → Engine to download or import it."
                    .to_owned()
            })?;
            let model = self.model_path();
            if !model.is_file() {
                return Err(
                    "ToonOut model (BiRefNet-ToonOut-F16.gguf) is missing. Open Settings → Engine to download or import it."
                        .into(),
                );
            }

            let t0 = Instant::now();
            let backend = vision_cpp::VisionCppBackend::load(&dll, &model, pref)?;
            let load_ms = t0.elapsed().as_millis() as u64;
            if let Ok(mut lm) = self.last_load_ms.lock() {
                *lm = Some(load_ms);
            }
            let info = backend.device_info();
            *guard = Some(LoadedState {
                backend: Box::new(backend),
                preference: pref,
                last_used: Instant::now(),
            });
            info
        };
        self.emit_snapshot();
        Ok(info)
    }

    pub fn predict_mask(
        &self,
        rgb: &[u8],
        width: u32,
        height: u32,
        pref: DevicePreference,
    ) -> Result<(Vec<u8>, u64, ActiveDeviceInfo), String> {
        self.ensure_loaded(pref)?;
        let mut guard = self.loaded.lock().map_err(|_| "Engine lock poisoned")?;
        let state = guard
            .as_mut()
            .ok_or_else(|| "Inference engine is not loaded".to_owned())?;
        let t0 = Instant::now();
        let mask = state.backend.predict_birefnet_mask(rgb, width, height)?;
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
        fn predict_birefnet_mask(&mut self, _: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
            Ok(vec![255u8; (w * h) as usize])
        }
        fn device_info(&self) -> ActiveDeviceInfo {
            ActiveDeviceInfo {
                backend: "CPU".into(),
                name: "Test".into(),
                description: "Dummy".into(),
                is_gpu: false,
            }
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
        let mgr = EngineManager::new(dir.path().join("runtime"), dir.path().join("models"), 60);
        let snap = mgr.snapshot();
        assert!(!snap.runtime_installed);
        assert!(!snap.model_installed);
        assert!(!snap.loaded);
        assert!(mgr.ensure_loaded(DevicePreference::Auto).is_err());
    }

    #[test]
    fn notifies_listener_when_unloaded() {
        let dir = tempdir().unwrap();
        let mgr = EngineManager::new(dir.path().join("runtime"), dir.path().join("models"), 60);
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
                preference: DevicePreference::Auto,
                last_used: Instant::now(),
            });
        }
        assert!(mgr.snapshot().loaded);
        mgr.unload();
        assert!(!mgr.snapshot().loaded);
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }
}
