//! Windows DXGI GPU enumeration via direct `dxgi.dll` ABI (zero bloat, no external CLI).

use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuInfo {
    pub index: u32,
    pub name: String,
    pub vendor: String,
    pub vendor_id: u32,
    pub vram_mb: u64,
    pub is_discrete: bool,
}

fn vendor_name(id: u32) -> &'static str {
    match id {
        0x10DE => "NVIDIA",
        0x1002 | 0x1022 => "AMD",
        0x8086 => "Intel",
        0x1414 => "Microsoft",
        _ => "Unknown",
    }
}

#[cfg(windows)]
pub fn detect_gpus() -> Vec<GpuInfo> {
    use std::ffi::c_void;

    #[repr(C)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    struct Luid {
        low_part: u32,
        high_part: i32,
    }

    #[repr(C)]
    struct DxgiAdapterDesc1 {
        description: [u16; 128],
        vendor_id: u32,
        device_id: u32,
        sub_sys_id: u32,
        revision: u32,
        dedicated_video_memory: usize,
        dedicated_system_memory: usize,
        shared_system_memory: usize,
        adapter_luid: Luid,
        flags: u32,
    }

    const DXGI_ADAPTER_FLAG_SOFTWARE: u32 = 2;
    const IID_IDXGIFACTORY1: Guid = Guid {
        data1: 0x770a_ae78,
        data2: 0xf26f,
        data3: 0x4dba,
        data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
    };

    #[link(name = "dxgi")]
    extern "system" {
        fn CreateDXGIFactory1(riid: *const Guid, factory: *mut *mut c_void) -> i32;
    }

    type ReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;
    type EnumAdapters1Fn = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
    type GetDesc1Fn = unsafe extern "system" fn(*mut c_void, *mut DxgiAdapterDesc1) -> i32;

    let mut factory: *mut c_void = std::ptr::null_mut();
    let hr = unsafe { CreateDXGIFactory1(&IID_IDXGIFACTORY1, &mut factory) };
    if hr < 0 || factory.is_null() {
        return Vec::new();
    }

    let mut gpus = Vec::new();
    unsafe {
        let factory_vtbl = *(factory as *const *const usize);
        let enum_adapters1: EnumAdapters1Fn = std::mem::transmute(*factory_vtbl.add(12));
        let release_factory: ReleaseFn = std::mem::transmute(*factory_vtbl.add(2));

        let mut i = 0u32;
        loop {
            let mut adapter: *mut c_void = std::ptr::null_mut();
            let hr = enum_adapters1(factory, i, &mut adapter);
            if hr < 0 || adapter.is_null() {
                break;
            }
            let adapter_vtbl = *(adapter as *const *const usize);
            let get_desc1: GetDesc1Fn = std::mem::transmute(*adapter_vtbl.add(10));
            let release_adapter: ReleaseFn = std::mem::transmute(*adapter_vtbl.add(2));

            let mut desc: DxgiAdapterDesc1 = std::mem::zeroed();
            if get_desc1(adapter, &mut desc) >= 0 {
                let is_software = (desc.flags & DXGI_ADAPTER_FLAG_SOFTWARE) != 0;
                if !is_software {
                    let end = desc
                        .description
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(desc.description.len());
                    let name = String::from_utf16_lossy(&desc.description[..end])
                        .trim()
                        .to_owned();
                    let vram_mb = (desc.dedicated_video_memory as u64) / (1024 * 1024);
                    let is_discrete = desc.vendor_id == 0x10DE
                        || (desc.vendor_id == 0x1002 && vram_mb >= 1024)
                        || vram_mb >= 2048;
                    gpus.push(GpuInfo {
                        index: i,
                        name,
                        vendor: vendor_name(desc.vendor_id).to_owned(),
                        vendor_id: desc.vendor_id,
                        vram_mb,
                        is_discrete,
                    });
                }
            }
            release_adapter(adapter);
            i += 1;
        }
        release_factory(factory);
    }

    gpus.sort_by(|a, b| b.is_discrete.cmp(&a.is_discrete).then(b.vram_mb.cmp(&a.vram_mb)));
    gpus
}

#[cfg(not(windows))]
pub fn detect_gpus() -> Vec<GpuInfo> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_hardware_adapters_without_crashing() {
        let gpus = detect_gpus();
        for gpu in &gpus {
            assert!(!gpu.name.is_empty());
        }
    }
}
