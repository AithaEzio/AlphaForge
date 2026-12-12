# Changelog

All notable changes to **AlphaForge** are documented in this file.

## v2.0.0 — BEN3 Engine, Stage-2 Edge Reconstructor & AlphaCut Features

### Default Hybrid Fuse Engine & Multi-Model Architecture
- **Hybrid Fuse (BEN3 Selected-Head FP32 + ToonOut) as Default:** Topology-gated dual-model consensus combining **BEN3 Selected-Head (`FP32`, 412 MiB)** via Microsoft ONNX Runtime DirectML (`1.24.4`, `ort 2.0.0-rc.15`, `Level1` graph opt, DXGI discrete GPU targeting, DirectML→CPU fallback) with **ToonOut (`BiRefNet-ToonOut-F16.gguf`, 420 MiB)** via `vision.cpp` — zero Python.
- **Selectable Model Library:** Switch cleanly in `Settings → Engine`, `Settings → AI`, or the Inspector quick bar between **Hybrid Fuse (Recommended)**, **BEN3 Selected-Head FP32**, and classic **ToonOut BiRefNet F16**. v1.0 installs automatically detect existing ToonOut weights without breaking upgrades.
- **Global-Anchored HD Auto-Tile & Ultra Tile (`tiling.rs`):** Eliminates 1024px stretch blur on portrait anime renders by fusing a full-frame global pass with 1:1 overlapping square tiles using a precomputed 1D Hann window table inside eroded boundary bands.
- **2× Flip Ensemble (Horizontal TTA) & Lazy Previews:** Averages original and horizontally mirrored predictions when enabled, and lazily encodes secondary preview PNGs (`mask`, `edgeAudit`, `original_cropped`) only on demand to keep slider ticks and baseline RAM fast and lightweight.

### Stage-2 Pure-Rust Edge Reconstructor & Anime Render Controls
- **Cures Open BEN3 Edge Artifacts:** Linear-Light Dual-Scale Guided upsampling + Thin-Strand-Protected Chamfer SDF Contour Anti-Jag + Gradient-Driven Sub-Pixel AA + Ghost-Haze Gate slashes harsh `Δα > 180` cliffs by 100% (`755 -> 0`), jagged contour steps by 84.1% (`2,353 -> 375`), and outer ghost haze by 94.5% (`10,215 -> 565`) on real anime test renders while keeping the deep subject interior 100% bit-exact.
- **4 One-Click Anime Edge Presets:** **Anime Render** *(Default)*, **Fine Hair**, **Crisp Cel**, and **Raw Model**.
- **Bipolar Cutout Strength (`-100..+100`):** Smoothly recover translucent hair/mist below zero or trim stubborn fringes above zero.
- **Edge Audit Heatmap (`X`):** Toggle instant live inspection (**Cyan** = Haze `1..31`, **Green** = Smooth AA, **Red** = Harsh/Jagged).

### AlphaCut-Maxxing Pipeline & Studio Upgrades
- **EXIF Orientation, Source Alpha Preservation & BMP/TIFF:** Auto-rotates camera EXIF orientation, preserves existing source transparency (alpha channel) on PNG/WebP/TIFF inputs instead of overwriting to black, supports `.bmp` / `.tif` / `.tiff` imports, and enforces a `16384×16384` / `50 MP` memory guard.
- **1-Click Connected Subject Picker (`Object [O]`):** Click any disconnected subject to Keep Only, Remove (Erase), or `Shift+Click` to add back from the base AI matte with a 10px soft feather halo intact; plus model-aware **AI Re-Cut**.
- **Custom Inspection Backdrops:** Added **Chroma Green (`#00b140`)** and pickable **Custom Color** swatches alongside Dark/Light checkerboard, Black, White, Mask Gray, Ruby, and Edge Audit.
- **Crash-Safe Storage:** Settings and session metadata use durable `sync_all()` atomic writes, and MIT + DINOv3 license sidecars are bundled alongside BEN3 weights.

## v1.0.0 — Initial Public Release

### Background Removal & Lossless Matting
- **Local ToonOut Anime Matting:** Runs `BiRefNet-ToonOut-F16.gguf` natively through `Acly/vision.cpp` (Vulkan GPU on NVIDIA, AMD, and Intel with automatic CPU fallback) — zero Python, zero PyTorch.
- **100% Lossless Subject Interior:** Deep opaque subject pixels (`alpha == 255`) are copied bit-exact from the original RGB.
- **Linear-Light Defringing & Halo Killer v3:** Pure-Rust Edge-Band Fast Guided Filter, Linear-Light Forte 2021 Blur-Fusion color decontamination, Halo Killer v3, Smart Color Edge Choke (with thin-strand protection and Dual-Space + Dark-Luma anime ink protection), Clean Haze (`3%` default), and Remove Stray Islands (`0.3%` default).
- **Automatic Idle VRAM Unload:** Reclaims 100% of GPU VRAM after your configured idle timeout (default `60 s`) and reloads in `< 100 ms` on demand.

### Three Operation Modes (Single & Batch)
- **Remove BG:** Local ToonOut cutout while preserving ComfyUI / A1111 prompt & workflow chunks (unless Strip Metadata is enabled).
- **BG + Strip Meta:** Local ToonOut cutout + strips all prompt, workflow, EXIF, and XMP chunks in one step.
- **Metadata Only (Byte-Lossless):** Skips AI completely and strips `tEXt`/`iTXt`/`zTXt`/`eXIf` (PNG), `APP1`/`APP13`/`COM` (JPG), and `EXIF`/`XMP` (WebP) at the container level without touching or re-encoding image pixels (`< 2 ms` per image).

### Refine Studio (8-Tool Manual Suite)
- **Selection Tools:** `Pan (H)`, `Brush (B)`, upgraded Oklab `Magic Wand (W)` (live drag-to-tune tolerance, `Expand / Choke`, `Edge Feather`, and `Smart Hair / Edge Unmix`), Geodesic `Quick Selection (Q)`, and hybrid `Object Selection (O)` (Box/Lasso with instant CPU GrabCut or high-res ToonOut AI Re-Cut).
- **Edge Finishing Brushes:** `Soften Edge (U)` (boundary-targeted Gaussian + optional SDF Staircase AA), `Refine Edge (G)` (8-ray Linear-RGB local hair matting), `Defringe Brush (D)` (Auto / Click Seed / Swatch BG unmix eraser with discontiguous pocket support), and one-click **`Soften Cut Edges`**.
- **Non-Destructive Workflow:** Dirty-rect XOR-RLE Undo/Redo (`Ctrl+Z` / `Ctrl+Y`), shared `Framing & Background` live preview, per-slider `[↺]` reset icons + group `Reset` buttons everywhere, and transactional **`Apply & Return`** vs **`Discard`** rollback.

### Export, Clipboard, History & Themes
- **Formats:** `.png` (Fast or Smallest `oxipng --alpha`), `.webp` (Lossless RGBA), `.jpg` (with explicit White-BG alpha warning & clean `#FFFFFF` flattening), and Non-Destructive Masked `.psd` (untouched original RGB layer + editable User Layer Mask), plus optional grayscale `_mask.png`.
- **Windows Transparent Clipboard:** Multi-format `Ctrl+C` / `Ctrl+V` preserving real alpha transparency in Discord, Photoshop, and Clip Studio Paint.
- **Persistent Local Session History:** Saves restorable cutout sessions locally in `data/sessions/` with category tabs (`All`, `Cutouts`, `Refined`, `Metadata`), live search, and instant restore without re-running AI.
- **Three Curated Themes:** **Dark**, **Neon**, and **Light**, in a clean portable Windows x64 package.
