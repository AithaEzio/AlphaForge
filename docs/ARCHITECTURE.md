# AlphaForge Architecture

AlphaForge is a portable, zero-Python Windows desktop application built with **Tauri 2 (Rust)** and **Svelte 5 (TypeScript)**.

## Design Principles
1. **Lossless Subject Guarantee:** Source RGB pixels where `alpha == 255` are copied bit-exact verbatim; semi-transparent edges (`0 < alpha < 255`) pass through Stage-2 Pure-Rust Edge Reconstruction and Forte 2021 Blur-Fusion foreground estimation in Linear Light, and `alpha == 0` pixels are zeroed.
2. **Byte-Lossless Metadata Stripping:** In `Metadata Only` mode, `img-parts` drops ancillary metadata chunks (`tEXt`/`iTXt`/`zTXt`/`eXIf` for PNG, `APP1`/`APP13`/`COM` for JPEG, `EXIF`/`XMP` for WebP) without decoding or re-encoding pixel streams (`IDAT`/DCT/VP8L).
3. **Zero-Python Multi-Engine Matting & Auto VRAM Unload:** Default **Hybrid Fuse** blends **BEN3 Selected-Head FP32** (dynamic `onnxruntime.dll` via DirectML GPU + CPU fallback) with **ToonOut F16** (`visioncpp.dll` via Vulkan GPU + CPU fallback); either engine also runs standalone and unloads cleanly to `0 MB` VRAM after idle timeout.
4. **Zero-Copy Lazy Previews:** Custom async URI scheme `http://alphaforge.localhost/...` (`original`, `original_cropped`, `cutout`, `mask`, and `audit`) with `Cache-Control: no-store` streams thumbnails (bounded 32 MB LRU) and lazily encodes secondary inspection PNGs (`mask`, `audit`, `original_cropped`) on demand without base64/JSON bloat.
5. **Portable Directory Layout:** `data/` (settings, engagement, history), `models/` (`BEN3-Selected-FP32.onnx`, `BiRefNet-ToonOut-F16.gguf`), `runtime/onnxruntime/`, `runtime/visioncpp/`, `licenses/`, `logs/`, and `temp/` stay beside `AlphaForge.exe`.

## Module Map
- `src-tauri/src/metadata/`: Chunk inspector, byte-lossless stripper, selective PNG/WebP/JPG metadata splicer.
- `src-tauri/src/imaging/`: Decode (`16384×16384` / `50 MP` guard, EXIF orientation, source alpha preservation, BMP/TIFF), `tiling.rs` (HD Auto-Tile + `2× Flip Ensemble`), `edge_reconstruct.rs` (4-stage Linear Guided + SDF Anti-Jag + Sub-Pixel AA + Ghost Gate), `cleanup.rs` (1-click connected-component Object Picker, Oklab swatches), `defringe.rs`, `refine.rs` (`Cutout Strength`, `Edge Audit` heatmap), encoders (`.png`, `.webp`, `.jpg`, Masked `.psd`).
- `src-tauri/src/engine/`: `InferenceBackend` trait, `OnnxDmlBackend` (`onnx_dml.rs`), `VisionCppBackend` (`vision_cpp.rs`), sequential `ModelId` switching, and idle VRAM watchdog (`mod.rs`).
- `src-tauri/src/batch.rs`: Streaming batch processor with Pause/Resume/Cancel, recursive folder mirror, adaptive HD tiling, per-item override.
- `src-tauri/src/download.rs` & `gpu.rs`: DXGI GPU detection + resumable SHA-256 verified engine downloads, safe NuGet DirectML DLL staging, and bundled license sidecar emission.
- `src-tauri/src/clipboard.rs`, `shell.rs`, `external.rs`, `engagement.rs`, `sessions.rs`: Multi-format Windows transparent PNG clipboard, Explorer reveal, taskbar progress, HTTPS browser opener, PoseSnap-style local support service, and durable `sync_all()` session persistence.
- `src/`: Svelte 5 Studio UI with Dark / Neon / Light themes, Model Library & presets, tooltip portal, canvas studio (`Green`, `Custom`, `Edge Audit`), Refine Studio (`Click`/`Box`/`Lasso`), inspector, batch filmstrip, drawers, and support system.
