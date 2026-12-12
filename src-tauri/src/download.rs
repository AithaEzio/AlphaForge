//! Bounded, resumable HTTP Range transfers with strict SHA-256 verification
//! and zip-slip-safe archive extraction for AlphaForge engine components.

use reqwest::{
    blocking::Client,
    header::{CONTENT_RANGE, RANGE},
    StatusCode,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const BEN3_MIT_LICENSE: &str = include_str!("../licenses/BEN3-MIT.txt");
const DINOV3_LICENSE: &str = include_str!("../licenses/DINOv3.md");

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub filename: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    pub url: &'static str,
    pub homepage: &'static str,
    pub license: &'static str,
    pub kind: &'static str, // "runtime-zip" | "model-onnx" | "model-gguf"
    pub runtime_id: &'static str,
    pub model_id: Option<&'static str>,
    pub recommended: bool,
    pub precision: &'static str,
}

pub const COMPONENTS: &[ComponentSpec] = &[
    ComponentSpec {
        id: "onnxruntime-dml",
        name: "ONNX Runtime (DirectML GPU + CPU)",
        description: "Microsoft MIT ~12.5 MB native inference runtime using Windows DirectML (NVIDIA/AMD/Intel GPU) + multi-core CPU.",
        filename: "microsoft.ml.onnxruntime.directml.1.24.4.nupkg",
        size: 12_458_649,
        sha256: "57e9f11b73437bef7a309496135d4c1f96b1a8e9ddba60013fa27bfc1d788681",
        url: "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime.directml/1.24.4/microsoft.ml.onnxruntime.directml.1.24.4.nupkg",
        homepage: "https://github.com/microsoft/onnxruntime",
        license: "MIT",
        kind: "runtime-zip",
        runtime_id: "onnxruntime-dml",
        model_id: None,
        recommended: true,
        precision: "Runtime",
    },
    ComponentSpec {
        id: "ben3-fp32",
        name: "BEN3 Selected-Head (FP32)",
        description: "PramaLLC/BEN3 DINOv3 model with selected-head ArgMax+Gather optimization (412 MiB · max precision for Hybrid Fuse & standalone mode).",
        filename: "BEN3-Selected-FP32.onnx",
        size: 431_653_403,
        sha256: "015cdaa68d4c49b190b8fa8746a10f49229f5ea4b2e6eea539b42bd79d9ee9f6",
        url: "https://huggingface.co/StudioYebisu-ship-it/AlphaCut-maxxing-ONNX/resolve/4b95dcdb51caeb3fe01eab35a1a69029bf9a0ccc/ben3-1024.onnx",
        homepage: "https://huggingface.co/PramaLLC/BEN3",
        license: "MIT / DINOv3",
        kind: "model-onnx",
        runtime_id: "onnxruntime-dml",
        model_id: Some("ben3-fp32"),
        recommended: true,
        precision: "FP32",
    },
    ComponentSpec {
        id: "visioncpp",
        name: "vision.cpp Runtime (Vulkan + CPU)",
        description: "Lightweight ~15 MB Vulkan + CPU native runtime for ToonOut and Hybrid Fusion.",
        filename: "visioncpp-windows-x64-0.3.0.zip",
        size: 15_470_513,
        sha256: "2d2d424da8b835f15e86bbda69892eaa5d4eb362b104e7e9cf108f83b1b52e26",
        url: "https://github.com/Acly/vision.cpp/releases/download/v0.3.0/visioncpp-windows-x64-0.3.0.zip",
        homepage: "https://github.com/Acly/vision.cpp",
        license: "MIT",
        kind: "runtime-zip",
        runtime_id: "visioncpp",
        model_id: None,
        recommended: true,
        precision: "Runtime",
    },
    ComponentSpec {
        id: "toonout",
        name: "ToonOut (BiRefNet Anime F16)",
        description: "BiRefNet Swin-L weights specialized for crisp 2D anime lineart & Hybrid Fusion (420 MiB).",
        filename: "BiRefNet-ToonOut-F16.gguf",
        size: 440_372_864,
        sha256: "0ee521ea2a66d84f5f2b0196acaace8d2c3081bec49d725efe774f3465687689",
        url: "https://huggingface.co/Acly/BiRefNet-toonout-GGUF/resolve/main/BiRefNet-ToonOut-F16.gguf",
        homepage: "https://huggingface.co/Acly/BiRefNet-toonout-GGUF",
        license: "MIT",
        kind: "model-gguf",
        runtime_id: "visioncpp",
        model_id: Some("toonout"),
        recommended: true,
        precision: "F16",
    },
];

pub fn component_by_id(id: &str) -> Option<&'static ComponentSpec> {
    COMPONENTS.iter().find(|c| c.id == id)
}

pub fn cancelled(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err("Paused. Downloaded bytes are kept for Resume.".into())
    } else {
        Ok(())
    }
}

pub fn hash_file(path: &Path, cancel: &AtomicBool) -> Result<String, String> {
    let mut input = File::open(path).map_err(|e| format!("Cannot read file: {e}"))?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 512 * 1024];
    loop {
        cancelled(cancel)?;
        let count = input
            .read(&mut buffer)
            .map_err(|e| format!("Checksum read failed: {e}"))?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub fn client(allow_http_for_tests: bool) -> Result<Client, String> {
    let builder = if allow_http_for_tests {
        Client::builder().no_proxy()
    } else {
        Client::builder()
    };
    builder
        .https_only(!allow_http_for_tests)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::limited(10))
        .user_agent("AlphaForge/2.0 component-download")
        .build()
        .map_err(|e| e.to_string())
}

fn range_matches(header: &str, offset: u64, size: u64) -> bool {
    let Some(value) = header.strip_prefix("bytes ") else {
        return false;
    };
    let Some((bounds, total)) = value.split_once('/') else {
        return false;
    };
    let Some((start, end)) = bounds.split_once('-') else {
        return false;
    };
    start.parse::<u64>().ok() == Some(offset)
        && total.parse::<u64>().ok() == Some(size)
        && end.parse::<u64>().ok() == size.checked_sub(1)
}

pub fn fetch(
    client: &Client,
    url: &str,
    part_path: &Path,
    size: u64,
    expected_sha256: &str,
    cancel: &AtomicBool,
    progress: &(dyn Fn(u64, u64) + Sync),
) -> Result<(), String> {
    if let Some(parent) = part_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut last_err = "Download unavailable".to_owned();
    for attempt in 0..3 {
        cancelled(cancel)?;
        let start = Instant::now();
        let initial = fs::metadata(part_path).map(|m| m.len()).unwrap_or(0);
        if initial > size {
            let _ = fs::remove_file(part_path);
        }
        let offset = fs::metadata(part_path).map(|m| m.len()).unwrap_or(0);
        let attempt_res = (|| -> Result<(), String> {
            if offset == size && part_path.is_file() {
                progress(size, 0);
                return Ok(());
            }
            let mut req = client.get(url).header("Accept-Encoding", "identity");
            if offset > 0 {
                req = req.header(RANGE, format!("bytes={offset}-"));
            }
            let mut resp = req
                .send()
                .map_err(|e| format!("Connection failed: {e}"))?;
            if resp.status() == StatusCode::UNAUTHORIZED || resp.status() == StatusCode::FORBIDDEN {
                return Err(
                    "The download source denied access. Download the file manually and use Import from disk."
                        .into(),
                );
            }
            if !resp.status().is_success() {
                return Err(format!("Source returned HTTP {}", resp.status()));
            }
            let resumed = resp.status() == StatusCode::PARTIAL_CONTENT;
            if resumed {
                let cr = resp
                    .headers()
                    .get(CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                if !range_matches(cr, offset, size) {
                    return Err("Server returned an invalid Content-Range header.".into());
                }
            } else if resp.status() != StatusCode::OK {
                return Err(format!("Unexpected HTTP status {}", resp.status()));
            }
            let base = if resumed { offset } else { 0 };
            if resp
                .content_length()
                .is_some_and(|len| len != size.saturating_sub(base))
            {
                return Err(
                    "Remote file size does not match pinned specification. Use Import from disk."
                        .into(),
                );
            }
            let mut out = OpenOptions::new()
                .write(true)
                .create(true)
                .append(resumed)
                .truncate(!resumed)
                .open(part_path)
                .map_err(|e| e.to_string())?;

            let mut received = base;
            let mut buf = vec![0u8; 256 * 1024];
            let mut last_tick = Instant::now();
            loop {
                cancelled(cancel)?;
                let n = resp
                    .read(&mut buf)
                    .map_err(|e| format!("Transfer interrupted: {e}"))?;
                if n == 0 {
                    break;
                }
                received += n as u64;
                if received > size {
                    return Err("Download exceeded pinned file size.".into());
                }
                out.write_all(&buf[..n])
                    .map_err(|e| format!("Could not write download: {e}"))?;
                if last_tick.elapsed() >= Duration::from_millis(160) {
                    let speed = ((received - base) as f64
                        / start.elapsed().as_secs_f64().max(0.001)) as u64;
                    progress(received, speed);
                    last_tick = Instant::now();
                }
            }
            out.sync_all().map_err(|e| e.to_string())?;
            progress(received, 0);
            if received != size {
                return Err("Connection closed before the full file arrived.".into());
            }
            Ok(())
        })();

        match attempt_res {
            Ok(()) => {
                let actual = hash_file(part_path, cancel)?;
                if actual.eq_ignore_ascii_case(expected_sha256) {
                    return Ok(());
                }
                let _ = fs::remove_file(part_path);
                last_err = format!(
                    "SHA-256 verification failed (got {}...). Rejected download.",
                    &actual[..12.min(actual.len())]
                );
            }
            Err(err) => last_err = err,
        }
        cancelled(cancel)?;
        if attempt < 2 {
            for _ in 0..(5 << attempt) {
                cancelled(cancel)?;
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    Err(last_err)
}

/// Safely extracts a ZIP archive into `dest`, rejecting path traversal ("zip slip")
/// and returning extracted file paths.
pub fn extract_zip_safe(zip_path: &Path, dest: &Path) -> Result<Vec<PathBuf>, String> {
    let file = File::open(zip_path).map_err(|e| format!("Cannot open archive: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Invalid ZIP archive: {e}"))?;
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let mut extracted = Vec::new();
    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| format!("Archive read failed: {e}"))?;
        let raw_name = entry.name().to_owned();
        let rel = Path::new(&raw_name);
        if rel.is_absolute()
            || rel
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_) | Component::RootDir))
        {
            return Err(format!("Rejected unsafe archive entry: {raw_name}"));
        }
        let target = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut out = File::create(&target).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
            extracted.push(target);
        }
    }
    Ok(extracted)
}

/// Safely extracts only Windows x64 native DLLs and `LICENSE` from the NuGet `.nupkg`
/// directly into `dest`, rejecting any path traversal ("zip slip").
pub fn extract_onnxruntime_nupkg_safe(nupkg_path: &Path, dest: &Path) -> Result<Vec<PathBuf>, String> {
    let file = File::open(nupkg_path).map_err(|e| format!("Cannot open package: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Invalid NuGet archive: {e}"))?;
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let mut extracted = Vec::new();
    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| format!("Package read failed: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let raw_name = entry.name().replace('\\', "/");
        let rel = Path::new(&raw_name);
        if rel.is_absolute()
            || rel
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_) | Component::RootDir))
        {
            return Err(format!("Rejected unsafe package entry: {raw_name}"));
        }
        let target_name = if raw_name.eq_ignore_ascii_case("LICENSE")
            || raw_name.eq_ignore_ascii_case("LICENSE.txt")
        {
            Some("LICENSE.txt")
        } else {
            raw_name
                .strip_prefix("runtimes/win-x64/native/")
                .filter(|&file_part| {
                    file_part.to_ascii_lowercase().ends_with(".dll") && !file_part.contains('/')
                })
        };
        if let Some(name) = target_name {
            let target = dest.join(name);
            let mut out = File::create(&target).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
            out.sync_all().map_err(|e| e.to_string())?;
            extracted.push(target);
        }
    }
    Ok(extracted)
}

/// Stages BEN3 MIT & Meta DINOv3 license notices beside downloaded/imported BEN3 ONNX weights.
pub fn ensure_ben3_license_sidecars(models_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(models_dir).map_err(|e| e.to_string())?;
    for (name, body) in [
        ("BEN3-MIT.txt", BEN3_MIT_LICENSE),
        ("DINOv3.md", DINOV3_LICENSE),
    ] {
        let path = models_dir.join(name);
        if !path.is_file() {
            fs::write(&path, body.as_bytes()).map_err(|e| format!("Failed writing {name}: {e}"))?;
        }
    }
    Ok(())
}

/// Locate `onnxruntime.dll` inside `ort_runtime_dir`.
pub fn find_onnxruntime_dll(runtime_dir: &Path) -> Option<PathBuf> {
    let direct = runtime_dir.join("onnxruntime.dll");
    if direct.is_file() {
        return Some(direct);
    }
    let nested = runtime_dir
        .join("runtimes")
        .join("win-x64")
        .join("native")
        .join("onnxruntime.dll");
    if nested.is_file() {
        return Some(nested);
    }
    None
}

/// Locate `visioncpp.dll` inside `runtime_dir` (handles nested `bin/` folders inside release ZIPs).
pub fn find_visioncpp_dll(runtime_dir: &Path) -> Option<PathBuf> {
    let direct = runtime_dir.join("visioncpp.dll");
    if direct.is_file() {
        return Some(direct);
    }
    let bin = runtime_dir.join("bin").join("visioncpp.dll");
    if bin.is_file() {
        return Some(bin);
    }
    // Check one directory level down (e.g., visioncpp-windows-x64-0.3.0/bin/visioncpp.dll)
    if let Ok(entries) = fs::read_dir(runtime_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let c1 = p.join("visioncpp.dll");
                if c1.is_file() {
                    return Some(c1);
                }
                let c2 = p.join("bin").join("visioncpp.dll");
                if c2.is_file() {
                    return Some(c2);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::tempdir;

    #[test]
    fn range_header_validation_is_strict() {
        assert!(range_matches("bytes 100-199/200", 100, 200));
        assert!(!range_matches("bytes 101-199/200", 100, 200));
        assert!(!range_matches("bytes 100-198/200", 100, 200));
        assert!(!range_matches("items 100-199/200", 100, 200));
    }

    #[test]
    fn zip_extraction_rejects_path_traversal() {
        let dir = tempdir().unwrap();
        let zip_path = dir.path().join("bad.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("../escape.txt", opts).unwrap();
            zw.write_all(b"nope").unwrap();
            zw.finish().unwrap();
        }
        let dest = dir.path().join("out");
        assert!(extract_zip_safe(&zip_path, &dest).is_err());
    }

    #[test]
    fn sha256_hash_matches_known_digest() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("sample.bin");
        fs::write(&file, b"AlphaForge").unwrap();
        let digest = hash_file(&file, &AtomicBool::new(false)).unwrap();
        assert_eq!(digest.len(), 64);
        assert_eq!(
            digest,
            format!("{:x}", Sha256::digest(b"AlphaForge"))
        );
    }

    #[test]
    fn nupkg_extraction_stages_win_x64_dlls_only() {
        let dir = tempdir().unwrap();
        let pkg = dir.path().join("ort.nupkg");
        {
            let f = File::create(&pkg).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("runtimes/win-x64/native/onnxruntime.dll", opts)
                .unwrap();
            zw.write_all(b"dll1").unwrap();
            zw.start_file("runtimes/win-x64/native/onnxruntime_providers_shared.dll", opts)
                .unwrap();
            zw.write_all(b"dll2").unwrap();
            zw.start_file("runtimes/win-x64/native/onnxruntime.lib", opts)
                .unwrap();
            zw.write_all(b"skip").unwrap();
            zw.start_file("LICENSE", opts).unwrap();
            zw.write_all(b"MIT").unwrap();
            zw.finish().unwrap();
        }
        let dest = dir.path().join("ort");
        let extracted = extract_onnxruntime_nupkg_safe(&pkg, &dest).unwrap();
        assert_eq!(extracted.len(), 3);
        assert!(find_onnxruntime_dll(&dest).is_some());
        assert!(!dest.join("onnxruntime.lib").exists());
    }
}
