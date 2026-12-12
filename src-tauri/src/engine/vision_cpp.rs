//! Dynamic FFI binding to Acly/vision.cpp (`visioncpp.dll`) for BiRefNet-ToonOut GGUF inference.
//! Zero compile-time C++ dependency; loads prebuilt `visioncpp.dll` + `ggml-*.dll` at runtime.

use super::{ActiveDeviceInfo, DevicePreference, InferenceBackend, ModelId};
use libloading::{Library, Symbol};
use std::{
    ffi::{c_char, c_void, CStr, CString},
    path::Path,
};

const VISP_BACKEND_AUTO: i32 = 0;
const VISP_BACKEND_CPU: i32 = 1;
const VISP_BACKEND_GPU_FLAG: i32 = 2;
const VISP_BACKEND_VULKAN: i32 = 2 | (1 << 8);

const VISP_MODEL_FAMILY_BIREFNET: i32 = 1;
const VISP_IMAGE_FORMAT_RGB_U8: i32 = 3;
const VISP_IMAGE_FORMAT_ALPHA_U8: i32 = 4;

#[repr(C)]
struct VispImageView {
    width: i32,
    height: i32,
    stride: i32,
    format: i32,
    data: *mut c_void,
}

type FnGetLastError = unsafe extern "C" fn() -> *const c_char;
type FnBackendLoadAll = unsafe extern "C" fn(*const c_char) -> i32;
type FnDeviceInit = unsafe extern "C" fn(i32, *mut *mut c_void) -> i32;
type FnDeviceDestroy = unsafe extern "C" fn(*mut c_void);
type FnDeviceType = unsafe extern "C" fn(*const c_void) -> i32;
type FnDeviceName = unsafe extern "C" fn(*const c_void) -> *const c_char;
type FnDeviceDescription = unsafe extern "C" fn(*const c_void) -> *const c_char;
type FnModelLoad = unsafe extern "C" fn(*const c_char, *const c_void, i32, *mut *mut c_void) -> i32;
type FnModelDestroy = unsafe extern "C" fn(*mut c_void, i32);
type FnModelCompute = unsafe extern "C" fn(
    *mut c_void,
    i32,
    *mut VispImageView,
    i32,
    *mut i32,
    i32,
    *mut VispImageView,
    *mut *mut c_void,
) -> i32;
type FnImageDestroy = unsafe extern "C" fn(*mut c_void);

pub struct VisionCppBackend {
    lib: Library,
    device: *mut c_void,
    model: *mut c_void,
    info: ActiveDeviceInfo,
}

// Safety: VisionCppBackend is always exclusively owned behind EngineManager's Mutex.
unsafe impl Send for VisionCppBackend {}

#[cfg(windows)]
fn load_library_with_deps(dll_path: &Path) -> Result<Library, String> {
    use windows_sys::Win32::System::LibraryLoader::SetDllDirectoryW;
    if let Some(dir) = dll_path.parent() {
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
    unsafe { Library::new(dll_path) }
        .map_err(|e| format!("Failed to load {}: {e}", dll_path.display()))
}

#[cfg(not(windows))]
fn load_library_with_deps(dll_path: &Path) -> Result<Library, String> {
    unsafe { Library::new(dll_path) }
        .map_err(|e| format!("Failed to load {}: {e}", dll_path.display()))
}

fn cstr_to_string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}

impl VisionCppBackend {
    fn last_error(lib: &Library) -> String {
        unsafe {
            if let Ok(f) = lib.get::<FnGetLastError>(b"visp_get_last_error\0") {
                let s = cstr_to_string(f());
                if !s.is_empty() {
                    return s;
                }
            }
        }
        "Unknown vision.cpp error".into()
    }

    pub fn load(
        dll_path: &Path,
        model_path: &Path,
        preference: DevicePreference,
    ) -> Result<Self, String> {
        let lib = load_library_with_deps(dll_path)?;

        let dir_cstr = CString::new(
            dll_path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .to_string_lossy()
                .as_ref(),
        )
        .map_err(|_| "Runtime path contains an invalid null byte")?;

        let model_cstr = CString::new(model_path.to_string_lossy().as_ref())
            .map_err(|_| "Model path contains an invalid null byte")?;

        unsafe {
            let load_all: Symbol<FnBackendLoadAll> = lib
                .get(b"visp_backend_load_all\0")
                .map_err(|e| format!("Incompatible visioncpp.dll (missing visp_backend_load_all): {e}"))?;
            let reg_count = load_all(dir_cstr.as_ptr());
            if reg_count <= 0 {
                return Err(
                    "vision.cpp found no ggml compute backends in runtime directory. Reinstall the runtime in Settings → Engine."
                        .into(),
                );
            }

            let device_init: Symbol<FnDeviceInit> = lib
                .get(b"visp_device_init\0")
                .map_err(|e| format!("Missing visp_device_init: {e}"))?;
            let device_destroy: Symbol<FnDeviceDestroy> = lib
                .get(b"visp_device_destroy\0")
                .map_err(|e| format!("Missing visp_device_destroy: {e}"))?;
            let device_type_fn: Symbol<FnDeviceType> = lib
                .get(b"visp_device_type\0")
                .map_err(|e| format!("Missing visp_device_type: {e}"))?;
            let device_name_fn: Symbol<FnDeviceName> = lib
                .get(b"visp_device_name\0")
                .map_err(|e| format!("Missing visp_device_name: {e}"))?;
            let device_desc_fn: Symbol<FnDeviceDescription> = lib
                .get(b"visp_device_description\0")
                .map_err(|e| format!("Missing visp_device_description: {e}"))?;
            let model_load: Symbol<FnModelLoad> = lib
                .get(b"visp_model_load\0")
                .map_err(|e| format!("Missing visp_model_load: {e}"))?;

            let requested = match preference {
                DevicePreference::Auto => VISP_BACKEND_AUTO,
                DevicePreference::Gpu => VISP_BACKEND_VULKAN,
                DevicePreference::Cpu => VISP_BACKEND_CPU,
            };

            let mut device: *mut c_void = std::ptr::null_mut();
            let mut ok = device_init(requested, &mut device);
            if ok == 0 && preference == DevicePreference::Gpu {
                // Graceful fallback to CPU if Vulkan initialization fails
                ok = device_init(VISP_BACKEND_CPU, &mut device);
            }
            if ok == 0 || device.is_null() {
                return Err(format!(
                    "Failed to initialize compute device: {}",
                    Self::last_error(&lib)
                ));
            }

            let actual_type = device_type_fn(device);
            let is_gpu = (actual_type & VISP_BACKEND_GPU_FLAG) != 0;
            let name = cstr_to_string(device_name_fn(device));
            let description = cstr_to_string(device_desc_fn(device));
            let backend_label = if is_gpu { "Vulkan GPU" } else { "CPU" }.to_owned();

            let mut model: *mut c_void = std::ptr::null_mut();
            if model_load(
                model_cstr.as_ptr(),
                device,
                VISP_MODEL_FAMILY_BIREFNET,
                &mut model,
            ) == 0
                || model.is_null()
            {
                let err = Self::last_error(&lib);
                device_destroy(device);
                return Err(format!("Failed to load ToonOut model: {err}"));
            }

            Ok(Self {
                lib,
                device,
                model,
                info: ActiveDeviceInfo {
                    backend: backend_label,
                    name,
                    description,
                    is_gpu,
                },
            })
        }
    }
}

impl InferenceBackend for VisionCppBackend {
    fn predict_mask_f32(
        &mut self,
        rgb: &[u8],
        width: u32,
        height: u32,
    ) -> Result<Vec<f32>, String> {
        if self.model.is_null() || self.device.is_null() {
            return Err("ToonOut model is not loaded.".into());
        }
        let expected_len = (width as usize) * (height as usize) * 3;
        if rgb.len() != expected_len {
            return Err(format!(
                "Invalid RGB buffer size: expected {expected_len}, got {}",
                rgb.len()
            ));
        }

        let mut input = VispImageView {
            width: width as i32,
            height: height as i32,
            stride: (width * 3) as i32,
            format: VISP_IMAGE_FORMAT_RGB_U8,
            data: rgb.as_ptr() as *mut c_void,
        };
        let mut out_view = VispImageView {
            width: 0,
            height: 0,
            stride: 0,
            format: 0,
            data: std::ptr::null_mut(),
        };
        let mut out_owner: *mut c_void = std::ptr::null_mut();

        unsafe {
            let compute: Symbol<FnModelCompute> = self
                .lib
                .get(b"visp_model_compute\0")
                .map_err(|e| format!("Missing visp_model_compute: {e}"))?;
            let image_destroy: Symbol<FnImageDestroy> = self
                .lib
                .get(b"visp_image_destroy\0")
                .map_err(|e| format!("Missing visp_image_destroy: {e}"))?;

            let ok = compute(
                self.model,
                VISP_MODEL_FAMILY_BIREFNET,
                &mut input,
                1,
                std::ptr::null_mut(),
                0,
                &mut out_view,
                &mut out_owner,
            );
            if ok == 0 || out_view.data.is_null() {
                if !out_owner.is_null() {
                    image_destroy(out_owner);
                }
                return Err(format!(
                    "ToonOut inference failed: {}",
                    Self::last_error(&self.lib)
                ));
            }

            let out_w = out_view.width.max(0) as usize;
            let out_h = out_view.height.max(0) as usize;
            let stride = out_view.stride.max(0) as usize;
            let mut result = vec![0u8; out_w * out_h];

            if out_view.format == VISP_IMAGE_FORMAT_ALPHA_U8 && stride >= out_w {
                let src_base = out_view.data as *const u8;
                for y in 0..out_h {
                    let row = std::slice::from_raw_parts(src_base.add(y * stride), out_w);
                    result[y * out_w..(y + 1) * out_w].copy_from_slice(row);
                }
                image_destroy(out_owner);
                Ok(result.into_iter().map(|v| v as f32 * (1.0 / 255.0)).collect())
            } else {
                let fmt = out_view.format;
                image_destroy(out_owner);
                Err(format!("Unexpected vision.cpp output mask format: {fmt}"))
            }
        }
    }

    fn input_size(&self) -> u32 {
        1024
    }

    fn model_id(&self) -> ModelId {
        ModelId::ToonOut
    }

    fn device_info(&self) -> ActiveDeviceInfo {
        self.info.clone()
    }

    fn fallback_reason(&self) -> Option<&str> {
        None
    }

    fn unload(&mut self) {
        unsafe {
            if !self.model.is_null() {
                if let Ok(destroy) = self.lib.get::<FnModelDestroy>(b"visp_model_destroy\0") {
                    destroy(self.model, VISP_MODEL_FAMILY_BIREFNET);
                }
                self.model = std::ptr::null_mut();
            }
            if !self.device.is_null() {
                if let Ok(destroy) = self.lib.get::<FnDeviceDestroy>(b"visp_device_destroy\0") {
                    destroy(self.device);
                }
                self.device = std::ptr::null_mut();
            }
        }
    }

    fn is_loaded(&self) -> bool {
        !self.model.is_null() && !self.device.is_null()
    }
}

impl Drop for VisionCppBackend {
    fn drop(&mut self) {
        self.unload();
    }
}
