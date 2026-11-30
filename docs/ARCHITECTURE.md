# AlphaForge Architecture

AlphaForge is a portable, zero-Python Windows desktop application built with **Tauri 2 (Rust)** and **Svelte 5 (TypeScript)**.

## Design Principles
1. **Lossless Subject Guarantee:** Source RGB pixels where `alpha == 255` are copied bit-exact verbatim; semi-transparent edges (`0 < alpha < 255`) optionally use Forte 2021 Blur-Fusion foreground estimation to remove color halos, and `alpha == 0` pixels are zeroed.
2. **Byte-Lossless Metadata Stripping:** In `Metadata Only` mode, `img-parts` drops ancillary metadata chunks (`tEXt`/`iTXt`/`zTXt`/`eXIf` for PNG, `APP1`/`APP13`/`COM` for JPEG, `EXIF`/`XMP` for WebP) without decoding or re-encoding pixel streams (`IDAT`/DCT/VP8L).
3. **Low Memory & Instant Reload:** `Acly/vision.cpp` (`visioncpp.dll`, Vulkan GPU + CPU fallback) runs `BiRefNet-ToonOut-F16.gguf` in ~150-210 ms, loads in <100 ms, and auto-unloads after idle timeout to keep idle VRAM at 0 MB.
4. **Zero-Copy Previews:** Custom async URI scheme `http://alphaforge.localhost/...` with `Cache-Control: no-store` streams thumbnails (bounded 64 MB LRU) and active previews without base64/JSON bloat.
5. **Portable Directory Layout:** `data/` (settings, engagement, history), `models/` (`BiRefNet-ToonOut-F16.gguf`), `runtime/visioncpp/` (`visioncpp.dll`, `ggml-*.dll`), `logs/`, and `temp/` stay beside `AlphaForge.exe`.

## Module Map
- `src-tauri/src/metadata/`: Chunk inspector, byte-lossless stripper, selective PNG/WebP/JPG metadata splicer.
- `src-tauri/src/imaging/`: Fast decode, SIMD resize, Fast Guided Filter upsampling, Forte Blur-Fusion FFCE, mask refinement, Auto-Crop + margin, encoders (`.png`, `.webp`, `.jpg` white-BG safe flatten, `.psd` non-destructive editable layer mask).
- `src-tauri/src/engine/`: `InferenceBackend` trait + `VisionCppBackend` dynamic FFI loader with idle VRAM unload.
- `src-tauri/src/batch.rs`: Streaming batch processor with Pause/Resume/Cancel, recursive folder mirror, per-item override.
- `src-tauri/src/download.rs` & `gpu.rs`: DXGI GPU detection + resumable SHA-256 verified HuggingFace/GitHub engine setup.
- `src-tauri/src/clipboard.rs`, `shell.rs`, `external.rs`, `engagement.rs`: Multi-format Windows transparent PNG clipboard, Explorer reveal, taskbar progress, HTTPS browser opener, PoseSnap-style local support service.
- `src/`: Svelte 5 UI with Dark / Neon / Light themes, tooltip portal, canvas studio, inspector, batch filmstrip, drawers, and support system.
