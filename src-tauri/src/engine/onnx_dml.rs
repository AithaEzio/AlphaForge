//! Zero-Python BEN3 ONNX Runtime backend (`onnxruntime.dll` + Windows DirectML GPU / CPU).
//!
//! Uses `ort` (`load-dynamic`) with:
//! - DirectML discrete DXGI GPU targeting + `Level1` graph optimization & `with_memory_pattern(false)`
//! - Automatic CPU EP (`PreferCPU`) + runtime GPU->CPU fallback on `DevicePreference::Auto`
//! - Dynamic input/output tensor introspection (supports FP32 selected-head 512/768/1024 exports)
//! - Clean 0 MB VRAM release on `unload()`.

use super::{strip_windows_verbatim, ActiveDeviceInfo, DevicePreference, InferenceBackend, ModelId};
use ort::{
    environment::Environment,
    session::{
        builder::{AutoDevicePolicy, GraphOptimizationLevel},
        Session,
    },
    value::{TensorElementType, TensorRef, ValueType},
};
use rayon::prelude::*;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

const IMAGENET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const IMAGENET_STD: [f32; 3] = [0.229, 0.224, 0.225];

static ORT_ENV: Mutex<Option<(PathBuf, Environment)>> = Mutex::new(None);

#[cfg(windows)]
fn set_dll_search_dir(dir: &Path) {
    use windows_sys::Win32::System::LibraryLoader::SetDllDirectoryW;
    let wide: Vec<u16> = dir
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect();
    unsafe {
        SetDllDirectoryW(wide.as_ptr());
    }
}

#[cfg(not(windows))]
fn set_dll_search_dir(_dir: &Path) {}

fn get_or_init_env(dll_path: &Path) -> Result<Environment, String> {
    let clean = strip_windows_verbatim(std::fs::canonicalize(dll_path).unwrap_or_else(|_| dll_path.to_path_buf()));
    if !clean.is_file() {
        return Err(format!(
            "ONNX Runtime library is missing: {}. Open Settings -> Engine to install it.",
            clean.display()
        ));
    }
    let mut slot = ORT_ENV
        .lock()
        .map_err(|_| "ONNX Runtime environment lock poisoned".to_owned())?;
    if let Some((active, env)) = &*slot {
        if active == &clean {
            return Ok(env.clone());
        }
        return Err(format!(
            "ONNX Runtime is already initialized from {}",
            active.display()
        ));
    }
    if let Some(dir) = clean.parent() {
        set_dll_search_dir(dir);
    }
    let builder = ort::init_from(&clean)
        .map_err(|e| format!("Failed to load {}: {e}", clean.display()))?;
    let env = builder
        .with_name("AlphaForge")
        .with_telemetry(false)
        .build()
        .map_err(|e| format!("Failed to build ONNX Runtime environment: {e}"))?;
    *slot = Some((clean, env.clone()));
    Ok(env)
}

struct SessionSpec {
    size: u32,
    input_name: String,
    output_name: String,
}

fn inspect_ben3_session(session: &Session) -> Result<SessionSpec, String> {
    let inputs = session.inputs();
    let outputs = session.outputs();
    if inputs.len() != 1 || outputs.len() != 1 {
        return Err(format!(
            "Expected BEN3 ONNX graph with 1 input and 1 output (got {} / {}).",
            inputs.len(),
            outputs.len()
        ));
    }
    let input = &inputs[0];
    let output = &outputs[0];
    let ValueType::Tensor {
        ty: TensorElementType::Float32,
        shape: in_shape,
        ..
    } = input.dtype()
    else {
        return Err("Expected FP32 tensor input for BEN3 ONNX model.".into());
    };
    let [1, 3, h, w] = &in_shape[..] else {
        return Err(format!(
            "Expected NCHW [1, 3, H, W] BEN3 input, got {:?}.",
            &in_shape[..]
        ));
    };
    if h != w || !matches!(*h, 512 | 768 | 1024) {
        return Err(format!(
            "Unsupported BEN3 input dimensions: {w}x{h} (expected 512, 768, or 1024)."
        ));
    }
    let ValueType::Tensor {
        ty: TensorElementType::Float32,
        shape: out_shape,
        ..
    } = output.dtype()
    else {
        return Err("Expected FP32 tensor alpha output for BEN3 ONNX model.".into());
    };
    if out_shape[..] != [1, 1, *h, *w] {
        return Err(format!(
            "Unexpected BEN3 output dimensions {:?} (expected [1, 1, {h}, {w}]).",
            &out_shape[..]
        ));
    }
    Ok(SessionSpec {
        size: *h as u32,
        input_name: input.name().to_owned(),
        output_name: output.name().to_owned(),
    })
}

fn build_session(
    env: &Environment,
    model_path: &Path,
    use_gpu: bool,
    adapter_index: Option<i32>,
) -> Result<Session, String> {
    let threads = std::thread::available_parallelism()
        .map(|n| (n.get() / 2).max(2))
        .unwrap_or(4);

    let mut builder = Session::builder(env)
        .map_err(|e| format!("ORT SessionBuilder failed: {e}"))?
        .with_optimization_level(if use_gpu {
            GraphOptimizationLevel::Level1
        } else {
            GraphOptimizationLevel::All
        })
        .map_err(|e| format!("ORT optimization config failed: {e}"))?
        .with_intra_threads(threads)
        .map_err(|e| format!("ORT thread config failed: {e}"))?;

    if use_gpu {
        #[cfg(windows)]
        {
            let mut provider = ort::ep::DirectML::default();
            provider = if let Some(idx) = adapter_index {
                provider.with_device_id(idx)
            } else {
                provider.with_performance_preference(
                    ort::ep::directml::PerformancePreference::HighPerformance,
                )
            };
            builder = builder
                .with_memory_pattern(false)
                .map_err(|e| format!("ORT memory pattern config failed: {e}"))?
                .with_parallel_execution(false)
                .map_err(|e| format!("ORT execution config failed: {e}"))?
                .with_execution_providers([provider.build().error_on_failure()])
                .map_err(|e| format!("DirectML provider setup failed: {e}"))?;
        }
        #[cfg(not(windows))]
        {
            let _ = adapter_index;
            return Err("DirectML GPU is only supported on Windows.".into());
        }
    } else {
        builder = builder
            .with_auto_device(AutoDevicePolicy::PreferCPU)
            .map_err(|e| format!("ORT CPU device policy failed: {e}"))?;
    }

    let clean_model = strip_windows_verbatim(
        std::fs::canonicalize(model_path).unwrap_or_else(|_| model_path.to_path_buf()),
    );
    builder
        .commit_from_file(&clean_model)
        .map_err(|e| format!("Failed to load {}: {e}", clean_model.display()))
}

fn gpu_device_info(gpus: &[crate::gpu::GpuInfo], model_id: ModelId) -> ActiveDeviceInfo {
    if let Some(gpu) = gpus.first() {
        ActiveDeviceInfo {
            backend: "DirectML GPU".into(),
            name: gpu.name.clone(),
            description: format!("{} · {} ({} MB VRAM)", model_id.short_name(), gpu.vendor, gpu.vram_mb),
            is_gpu: true,
        }
    } else {
        ActiveDeviceInfo {
            backend: "DirectML GPU".into(),
            name: "High-Performance DirectML Adapter".into(),
            description: format!("{} · Windows DirectML", model_id.short_name()),
            is_gpu: true,
        }
    }
}

fn cpu_device_info(model_id: ModelId) -> ActiveDeviceInfo {
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    ActiveDeviceInfo {
        backend: "CPU".into(),
        name: format!("ONNX CPU ({cores} logical threads)"),
        description: format!("{} · Multi-core CPU", model_id.short_name()),
        is_gpu: false,
    }
}

/// Converts row-major `width x height` RGB8 to NCHW `float32[1, 3, size, size]`
/// normalized with ImageNet mean/std (matching `ben3.py` / `AlphaCut-maxxing`).
fn rgb_to_nchw_imagenet(rgb: &[u8], width: u32, height: u32, size: u32) -> Result<Vec<f32>, String> {
    let (src_buf, src_w, src_h) = if width == size && height == size {
        (None, size as usize, size as usize)
    } else {
        let resized = crate::imaging::refine::resize_rgb(rgb, width, height, size, size)?;
        (Some(resized), size as usize, size as usize)
    };
    let pixels = src_buf.as_deref().unwrap_or(rgb);
    let plane = src_w * src_h;
    let mut nchw = vec![0.0f32; 3 * plane];
    let (r_plane, rest) = nchw.split_at_mut(plane);
    let (g_plane, b_plane) = rest.split_at_mut(plane);

    let inv255 = 1.0f32 / 255.0;
    let inv_std0 = inv255 / IMAGENET_STD[0];
    let inv_std1 = inv255 / IMAGENET_STD[1];
    let inv_std2 = inv255 / IMAGENET_STD[2];
    let off0 = IMAGENET_MEAN[0] / IMAGENET_STD[0];
    let off1 = IMAGENET_MEAN[1] / IMAGENET_STD[1];
    let off2 = IMAGENET_MEAN[2] / IMAGENET_STD[2];

    r_plane
        .par_iter_mut()
        .zip(g_plane.par_iter_mut())
        .zip(b_plane.par_iter_mut())
        .zip(pixels.par_chunks_exact(3))
        .for_each(|(((r, g), b), px)| {
            *r = f32::from(px[0]) * inv_std0 - off0;
            *g = f32::from(px[1]) * inv_std1 - off1;
            *b = f32::from(px[2]) * inv_std2 - off2;
        });

    Ok(nchw)
}

fn run_ort_once(
    session: &mut Session,
    spec: &SessionSpec,
    nchw: &[f32],
) -> Result<Vec<f32>, String> {
    let size = spec.size as usize;
    let tensor = TensorRef::from_array_view(([1usize, 3, size, size], nchw))
        .map_err(|e| format!("Failed to wrap BEN3 input tensor: {e}"))?;
    let inputs = ort::inputs![spec.input_name.as_str() => tensor];
    let outputs = session
        .run(inputs)
        .map_err(|e| format!("BEN3 ONNX inference failed: {e}"))?;
    let out_val = outputs
        .get(spec.output_name.as_str())
        .ok_or_else(|| format!("Missing BEN3 output tensor '{}'", spec.output_name))?;
    let (_, values) = out_val
        .try_extract_tensor::<f32>()
        .map_err(|e| format!("Failed extracting BEN3 alpha tensor: {e}"))?;
    if !values.iter().all(|v| v.is_finite()) {
        return Err("BEN3 produced non-finite alpha values.".into());
    }
    Ok(values.iter().map(|&v| v.clamp(0.0, 1.0)).collect())
}

pub struct OnnxDmlBackend {
    env: Environment,
    model_path: PathBuf,
    model_id: ModelId,
    preference: DevicePreference,
    session: Option<Session>,
    spec: SessionSpec,
    info: ActiveDeviceInfo,
    fallback_reason: Option<String>,
}

// Safety: Session is exclusively owned behind EngineManager's Mutex.
unsafe impl Send for OnnxDmlBackend {}

impl OnnxDmlBackend {
    pub fn load(
        dll_path: &Path,
        model_path: &Path,
        model_id: ModelId,
        preference: DevicePreference,
    ) -> Result<Self, String> {
        let env = get_or_init_env(dll_path)?;
        let gpus = crate::gpu::detect_gpus();
        let adapter_index = gpus.first().map(|g| g.index as i32);

        let (session, info, fallback_reason) = match preference {
            DevicePreference::Cpu => {
                let s = build_session(&env, model_path, false, None)?;
                (s, cpu_device_info(model_id), None)
            }
            DevicePreference::Gpu => {
                let s = build_session(&env, model_path, true, adapter_index)?;
                (s, gpu_device_info(&gpus, model_id), None)
            }
            DevicePreference::Auto => match build_session(&env, model_path, true, adapter_index) {
                Ok(s) => (s, gpu_device_info(&gpus, model_id), None),
                Err(gpu_err) => {
                    let s = build_session(&env, model_path, false, None).map_err(|cpu_err| {
                        format!("DirectML failed ({gpu_err}) and CPU fallback failed ({cpu_err})")
                    })?;
                    (
                        s,
                        cpu_device_info(model_id),
                        Some(format!("DirectML unavailable ({gpu_err}); using CPU")),
                    )
                }
            },
        };

        let spec = inspect_ben3_session(&session)?;

        Ok(Self {
            env,
            model_path: model_path.to_path_buf(),
            model_id,
            preference,
            session: Some(session),
            spec,
            info,
            fallback_reason,
        })
    }
}

impl InferenceBackend for OnnxDmlBackend {
    fn predict_mask_f32(
        &mut self,
        rgb: &[u8],
        width: u32,
        height: u32,
    ) -> Result<Vec<f32>, String> {
        let expected_len = (width as usize) * (height as usize) * 3;
        if rgb.len() != expected_len {
            return Err(format!(
                "Invalid RGB buffer size: expected {expected_len}, got {}",
                rgb.len()
            ));
        }

        let nchw = rgb_to_nchw_imagenet(rgb, width, height, self.spec.size)?;
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| "BEN3 model is not loaded.".to_owned())?;

        let raw = match run_ort_once(session, &self.spec, &nchw) {
            Ok(vals) => vals,
            Err(err) if self.info.is_gpu && self.preference == DevicePreference::Auto => {
                // Runtime GPU -> CPU fallback if DirectML fails mid-inference
                self.session = None;
                let mut cpu_session = build_session(&self.env, &self.model_path, false, None)?;
                let vals = run_ort_once(&mut cpu_session, &self.spec, &nchw)?;
                self.info = cpu_device_info(self.model_id);
                self.fallback_reason = Some(format!("DirectML runtime fallback to CPU: {err}"));
                self.session = Some(cpu_session);
                vals
            }
            Err(err) => return Err(err),
        };

        if width == self.spec.size && height == self.spec.size {
            Ok(raw)
        } else {
            // Bilinear resample if caller supplied non-model size
            let u8_mask: Vec<u8> = raw
                .iter()
                .map(|&v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
                .collect();
            let resized = crate::imaging::refine::resize_alpha(
                &u8_mask,
                self.spec.size,
                self.spec.size,
                width,
                height,
            )?;
            Ok(resized.into_iter().map(|v| v as f32 * (1.0 / 255.0)).collect())
        }
    }

    fn input_size(&self) -> u32 {
        self.spec.size
    }

    fn model_id(&self) -> ModelId {
        self.model_id
    }

    fn device_info(&self) -> ActiveDeviceInfo {
        self.info.clone()
    }

    fn fallback_reason(&self) -> Option<&str> {
        self.fallback_reason.as_deref()
    }

    fn unload(&mut self) {
        self.session = None;
    }

    fn is_loaded(&self) -> bool {
        self.session.is_some()
    }
}

impl Drop for OnnxDmlBackend {
    fn drop(&mut self) {
        self.unload();
    }
}
