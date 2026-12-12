<div align="center">
  <img src="public/logo.png" width="96" alt="AlphaForge logo" />
  <h1>AlphaForge</h1>
  <p><strong>Lossless local AI anime background removal &amp; byte-lossless metadata stripping — on your own PC.</strong></p>
  <p>Portable Windows x64 · Hybrid Fuse: BEN3 (DirectML GPU) + ToonOut (Vulkan GPU) · Zero Python</p>

  <p>
    <a href="https://github.com/AithaEzio/AlphaForge/releases/latest">
      <img src="https://img.shields.io/badge/download-AlphaForge_v2.0.0-8B5CF6?style=for-the-badge" alt="Download AlphaForge v2.0.0" />
    </a>
  </p>

  <p>
    <img src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-0078D6?style=flat-square" alt="Windows 10 | 11 x64" />
    <img src="https://img.shields.io/badge/stack-Tauri_2_%2B_Rust_%2B_Svelte_5-F97316?style=flat-square" alt="Tauri 2 + Rust + Svelte 5" />
    <img src="https://img.shields.io/badge/version-2.0.0-8B5CF6?style=flat-square" alt="Version 2.0.0" />
    <img src="https://img.shields.io/badge/portable_zip-~5.1_MB-10B981?style=flat-square" alt="Portable ZIP ~5.1 MB" />
    <img src="https://img.shields.io/badge/license-MIT_%2B_DINOv3-22C55E?style=flat-square" alt="MIT + DINOv3 License" />
  </p>

  <p>
    <a href="#get-started"><strong>Get started</strong></a> ·
    <a href="#features">Features</a> ·
    <a href="#screenshots">Screenshots</a> ·
    <a href="#what-do-i-need">Requirements</a> ·
    <a href="#keyboard-shortcuts">Shortcuts</a> ·
    <a href="#under-the-hood">Under the hood</a>
  </p>

  <img src="docs/media/hero-cutout-studio.png" width="100%" alt="AlphaForge Cutout Studio showing lossless transparent anime cutout on checkerboard with Auto Cleanup & Edge Quality controls" />
</div>

---

**AlphaForge v2.0.0** is a fast, portable Windows desktop studio built for anime illustrations, 3D/hybrid renders, CircleStone Anima / ComfyUI artwork, and clean transparent exports. By default it runs **Hybrid Fuse** — topology-gated dual-model consensus combining **`BEN3 Selected-Head (FP32)`** (`DINOv3 ViT-B/16` via ONNX Runtime DirectML GPU) and **`ToonOut` (`BiRefNet-ToonOut-F16.gguf` via `vision.cpp` Vulkan GPU)** with automatic CPU fallback, or you can switch to either model standalone anytime — **zero Python, zero PyTorch, and zero cloud uploads**.

Deep opaque subject pixels (`alpha == 255`) are preserved **100% bit-exact**, our **Stage-2 Pure-Rust Edge Reconstructor** eliminates BEN3 harsh edge cliffs (`-100%`), jagged contours (`-84.1%`), and outer ghost haze (`-94.5%`) in Linear Light while protecting fine 1–4px hair wisps, and **Metadata Only** mode strips ComfyUI prompts, workflows, EXIF, and XMP chunks at the container level without touching image pixels.

---

## Get started

1. Download **`AlphaForge-2.0.0-Windows-x64.zip`** from the [latest release](https://github.com/AithaEzio/AlphaForge/releases/latest) *(pick the `Windows-x64.zip` package, not GitHub's `Source code` archive)*.
2. Extract the ZIP into a writable folder of your choice (e.g., `D:\Apps\AlphaForge\`) and keep the folder contents together.
3. Run **`AlphaForge.exe`**.
   - **Metadata Only** mode works immediately with **zero extra downloads**.
   - For 1-click AI cutouts, click **Setup Hybrid Fuse** in the top bar (`Settings → Engine`) and click **Set up Hybrid Engine (~859 MiB)** to download and SHA-256 verify ONNX Runtime DirectML (`12.46 MB`), **BEN3 Selected-Head FP32 (`412 MiB`)**, `vision.cpp` (`14.75 MB`), and **ToonOut F16 (`420 MiB`)**, or import local copies offline. You can also install or switch to standalone **BEN3 FP32** or **ToonOut** individually in the Model Library.
4. Drop images (`.png`, `.jpg`, `.webp`, `.bmp`, `.tiff`), drop an entire folder, or press `Ctrl+V` to paste from clipboard.

---

## Features

### Multi-Model AI Engine & HD Auto-Tile Matting
- **Default 1-Click Hybrid Fuse (BEN3 + ToonOut):** Topology-gated consensus fusing **BEN3 Selected-Head FP32** (clean enclosed pockets & DINOv3 global semantics) with **ToonOut BiRefNet F16** (razor-sharp anime lineart), accelerated via DirectML + Vulkan GPUs with automatic CPU fallback and idle VRAM unload (`0 MB` idle).
- **Selectable Model Library:** Switch anytime between **Hybrid Fuse (Recommended)**, **BEN3 Selected-Head FP32 (412 MiB)**, and classic **ToonOut BiRefNet F16 (420 MiB)**.
- **Global-Anchored HD Auto-Tile & Ultra Tile:** Prevents 1024px stretch blur on tall anime portraits and high-res renders by stitching undistorted 1:1 overlapping square tiles with 2D Hann weights, guided by an eroded global core.
- **2× Flip Ensemble (Horizontal TTA):** Averages standard and horizontally mirrored inference passes to smooth asymmetric flyaway strands and ribbons.

### Three Operation Modes (Single & Batch)
- **Remove BG:** Runs active AI matting while preserving ComfyUI / A1111 prompt & workflow chunks (unless Strip Metadata is enabled in Output).
- **BG + Strip Meta:** Removes both the background and all prompt, workflow, EXIF, and XMP metadata chunks in one pass.
- **Metadata Only (Byte-Lossless):** Skips AI entirely and removes `tEXt`/`iTXt`/`zTXt`/`eXIf` (PNG), `APP1`/`APP13`/`COM` (JPG), and `EXIF`/`XMP` (WebP) at the container level — **pixel streams (`IDAT` / DCT / VP8L) are never decoded or re-encoded** (`< 2 ms` per image).

### Stage-2 Edge Reconstructor, 4 Anime Presets & Lossless Interiors
- **Bit-Exact Subject Core:** Deep opaque subject pixels (`alpha == 255`) copy verbatim from the original RGB.
- **Stage-2 Pure-Rust Edge Reconstructor (`edge_reconstruct.rs`):** Linear-Light Dual-Scale Guided upsampling + Thin-Strand-Protected Chamfer SDF Anti-Jag + Gradient-Driven Sub-Pixel AA + Ghost-Haze Gate — eliminates harsh `Δα > 180` cliffs, staircase edges, and outer halos while safeguarding 1–4px hair wisps.
- **4 Anime Render Edge Presets:** **Anime Render** *(Default)*, **Fine Hair**, **Crisp Cel**, and **Raw Model**.
- **Bipolar Cutout Strength (`-100..+100`):** Negative values recover delicate translucent hair & fabric mist; positive values tighten matte boundaries to bite cleanly past stubborn fringes.
- **Linear-Light Defringing & Halo Killer v3:** Strips colored rims while **Dual-Space + Dark-Luma Ink Protection** keeps authentic black anime ink lines intact.
- **Edge Audit View (`X`):** Real-time diagnostic overlay (**Cyan** = Ghost Haze `1..31`, **Green** = Smooth AA, **Red** = Harsh/Jagged edge pixels).

### Refine Studio — 8-Tool Manual Selection & Edge Finishing Suite
Enter **Refine Studio (`R`)** anytime after a cutout to work in a distraction-free manual editing workspace with **Dirty-Rect XOR-RLE Undo/Redo (`Ctrl+Z` / `Ctrl+Y`)**, **Original Ghost Fade**, live **Framing & Background** preview, per-slider `[↺]` reset icons, and transactional **`Apply & Return`** vs **`Discard`** rollback:

- **Selection Row:** `Pan (H)`, `Brush (B)`, **Oklab Magic Wand (`W`)** (click or drag left/right for live tolerance + **Expand / Choke**, **Edge Feather**, and **Smart Hair / Edge Unmix**), Geodesic **Quick Selection (`Q`)** that snaps to anime ink lines, and **Object Selection (`O`)** — **1-Click Connected Subject Picker** (Keep Only / Erase / `Shift+Click` Add Back from AI matte with 10px soft halo intact) plus Box/Lasso GrabCut and model-aware **AI Re-Cut**.
- **Edge Finishing Row:**
  - **Soften Edge Brush (`U`):** Boundary-targeted separable Gaussian softener (keeps solid interior 100% lossless) + optional **Smooth Jagged Staircase AA**.
  - **Refine Edge Brush (`G`):** Photoshop-style 8-ray Linear-RGB local hair matting + 5×5 neighborhood consensus + ROI Guided Filter.
  - **Defringe Brush (`D`):** Local Linear-RGB background unmix eraser with **Auto**, **Click Seed**, and **Detected BG Swatch** sampling + discontiguous pocket support.
- **One-Click Cleanup:** Auto-detected background color swatches, **Soften Cut Edges** (anti-aliases crisp manual cuts in one undoable click), and **Keep Main Subject Only**.

### Export Formats, Transparent Clipboard, History & Batch Queue
- **Import:** `.png`, `.jpg` / `.jpeg`, `.webp`, `.bmp`, `.tif` / `.tiff` (EXIF auto-orientation, **existing source-alpha preservation**, `16384×16384` / `50 MP` guard, recursive folders, drag-and-drop, clipboard `Ctrl+V`).
- **Export:**
  - **`.png`** — 32-bit Lossless (`Fast` or `Smallest oxipng --alpha`) with optional ICC/metadata preservation.
  - **`.webp`** — 32-bit Lossless RGBA.
  - **`.jpg`** — High-quality JPEG with an explicit **White-BG alpha warning** and clean `#FFFFFF` (or custom color) flattening — never black.
  - **`.psd`** — Pure-Rust **Non-Destructive Masked PSD** (untouched original RGB layer + editable User Layer Mask for Photoshop, Clip Studio Paint, Krita, and Affinity Photo).
  - Optional companion grayscale **`_mask.png`**.
- **Windows Transparent Clipboard (`Ctrl+C`):** Writes multi-format clipboard data (registered PNG stream + file drop + white-matted DIB fallback) so pasting into Discord, Photoshop, or Clip Studio Paint keeps real transparency.
- **Local Session History:** Automatically saves restorable cutout sessions locally in `data/sessions/` with category tabs (`All`, `Cutouts`, `Refined`, `Metadata`), search, and instant restore without re-running AI.
- **Batch Filmstrip:** Mirror folder structures, Pause / Resume / Cancel, Retry Failed Only, and tweak individual items before re-exporting.

---

## Screenshots

<table>
  <tr>
    <td width="50%" align="center">
      <img src="docs/media/refine-studio.png" width="100%" alt="AlphaForge Refine Studio with 4x2 Selection and Edge Finishing tools" />
      <br />
      <strong>Refine Studio — 4×2 Selection &amp; Edge Finishing Tools</strong>
    </td>
    <td width="50%" align="center">
      <img src="docs/media/metadata-stripper.png" width="100%" alt="AlphaForge Metadata Only mode and ComfyUI chunk inspector" />
      <br />
      <strong>Byte-Lossless Metadata Stripper &amp; Chunk Inspector</strong>
    </td>
  </tr>
  <tr>
    <td colspan="2" align="center">
      <img src="docs/media/history-drawer.png" width="52%" alt="AlphaForge Local Session History drawer with category tabs and search" />
      <br />
      <strong>Persistent Local Session History (Instant Restore, Zero AI Re-Run)</strong>
    </td>
  </tr>
</table>

### Themes

<table>
  <tr>
    <td width="33.3%" align="center">
      <img src="docs/media/theme-dark.png" width="100%" alt="AlphaForge Dark theme" />
      <br />
      <strong>Dark</strong>
    </td>
    <td width="33.3%" align="center">
      <img src="docs/media/theme-neon.png" width="100%" alt="AlphaForge Neon theme" />
      <br />
      <strong>Neon</strong>
    </td>
    <td width="33.3%" align="center">
      <img src="docs/media/theme-light.png" width="100%" alt="AlphaForge Light theme" />
      <br />
      <strong>Light</strong>
    </td>
  </tr>
</table>

---

## What do I need?

| Use | Requirements |
| :--- | :--- |
| **Operating System** | Windows 10 or Windows 11 (64-bit, with WebView2 Runtime — pre-installed on Windows 11) |
| **Metadata Only Mode** | Any 64-bit Windows PC (no GPU, no extra downloads) |
| **AI Background Removal** | DirectML GPU (NVIDIA, AMD, or Intel) or Vulkan GPU, with automatic CPU fallback |
| **VRAM / Memory** | ~1.5 GB VRAM while active; **0 MB VRAM** after idle auto-unload (default `60 s`) |

### Verified Engine & Model Downloads (via `Settings → Engine`)

| Component | Source | Approximate Size | Verification |
| :--- | :--- | :--- | :--- |
| **ONNX Runtime DirectML (`1.24.4`)** | NuGet `Microsoft.ML.OnnxRuntime.DirectML` | `12.46 MB` | Strict SHA-256 + NuGet safe staging |
| **BEN3 Selected-Head (`FP32`)** | `StudioYebisu-ship-it/AlphaCut-maxxing-ONNX` | `412 MiB` | Strict SHA-256 + offline import |
| **vision.cpp Runtime (`v0.3.0`)** | `Acly/vision.cpp` | `14.75 MB` | Strict SHA-256 + resumable HTTP Range |
| **ToonOut Model (`BiRefNet-ToonOut-F16.gguf`)** | `Acly/BiRefNet-toonout-GGUF` | `420 MiB` | Strict SHA-256 + offline import |

---

## Your work stays local

- **Portable Layout:** Everything stays inside your extracted AlphaForge folder (`data/`, `models/`, `runtime/onnxruntime/`, `runtime/visioncpp/`, `licenses/`, `logs/`, `temp/`). Nothing is uploaded to any server; downloads only fetch the verified engine components when you click **Set up Hybrid Engine**.
- **Windows SmartScreen:** `AlphaForge.exe` is an unsigned independent open-source binary, so Windows SmartScreen may show *"Windows protected your PC"* on first launch. Click **More info → Run anyway** (or build directly from source below).
- **Verifying a release download:** Compare the SHA-256 hash against the `.sha256` file attached to the release:

```powershell
Get-FileHash .\AlphaForge-2.0.0-Windows-x64.zip -Algorithm SHA256
```

---

## Keyboard shortcuts

| Context | Shortcuts |
| :--- | :--- |
| **Files & Export** | `Ctrl+O` Open images · `Ctrl+Shift+O` Open folder · `Ctrl+V` Paste · `Ctrl+N` New workspace · `Ctrl+Enter` Process · `Ctrl+S` Quick Save · `Ctrl+C` Copy transparent PNG |
| **Inspection** | `S` Split slider · Hold `Space` Flash original · `L` 400% Loupe · `1`/`2` Dark/Light checkerboard · `A` On Black · `B` *(Studio)* On White · `C` Grayscale mask · `V` Ruby overlay · `X` Edge Audit heatmap · `F` Cycle backdrop · `Ctrl+0` Fit · `Ctrl+1` 100% |
| **Refine Studio** | `R` Enter / Apply Refine Studio · `Ctrl+Z` Undo · `Ctrl+Y` / `Ctrl+Shift+Z` Redo · `H` Pan · `B` Brush · `W` Magic Wand · `Q` Quick Select · `O` Object Select · `U` Soften Edge · `G` Refine Edge · `D` Defringe Brush · `K` Keep · `E` Erase · Hold `Alt` Flip Keep ↔ Erase · `[` / `]` Brush size · `Esc` Pan / Close |

---

## Under the hood

<details>
<summary><strong>Architecture, Linear-Light Matting &amp; Verification Details</strong></summary>

- **Zero-Python Dynamic Multi-Engine Inference (`src-tauri/src/engine/`):** `OnnxDmlBackend` loads Microsoft `onnxruntime.dll` dynamically (`ort 2.0.0-rc.15`) with DirectML GPU (`Level1` graph opt, disabled memory pattern/parallel exec, DXGI discrete adapter targeting) and CPU fallback, alongside `VisionCppBackend` (`visioncpp.dll`) for optional ToonOut GGUF and automatic idle VRAM unload.
- **Stage-2 Edge Reconstructor & HD Auto-Tile (`tiling.rs`, `edge_reconstruct.rs`, `refine.rs`):** Combines global-anchored 1:1 overlapping square tiles (2D Hann windowing) + `2× Flip Ensemble` with Linear-Light Dual-Scale Guided Matting, Thin-Strand-Protected Chamfer SDF Anti-Jag, Sub-Pixel AA, Ghost-Haze Gate, Bipolar Cutout Strength (`-100..+100`), and Dual-Space Ink Protection.
- **Linear-Light Defringing &amp; Smart Choke (`oklab.rs`, `defringe.rs`, `refine.rs`):** Exact sRGB ↔ Linear-RGB LUTs power Forte 2021 Two-Pass Blur-Fusion, Halo Killer v3, and Smart Color Edge Choke. Dual-Space (`min(perp_lin, perp_srgb)`) + Dark-Luma ink protection prevents authentic black anime lineart from eroding while stripping muddy brown/navy rims around blonde hair and Magic Wand pockets.
- **Refine Studio Brushes (`selection.rs`, `edge_brushes.rs`, `history.rs`):** All manual edits write to a base-referenced `i8` delta mask compressed with Dirty-Rect XOR-RLE in `MaskHistory` (and PackBits-RLE in `data/sessions/{id}/delta.rle`). Soften Edge uses boundary-targeted separable Gaussian + optional smoothed Chamfer SDF AA; Refine Edge uses 8-ray Linear-RGB Shared Local Sampling + 5×5 neighborhood consensus + ROI Fast Guided Filter; Object Selection pairs SNIC + GMM + Dinic GrabCut with optional zoomed ToonOut AI Re-Cut.
- **Byte-Lossless Metadata Stripping (`metadata/mod.rs`):** Uses `img-parts` to strip PNG/JPG/WebP metadata chunks at the container boundary with unit-test-verified bit-exact `IDAT` preservation.
- **Non-Destructive Masked PSD (`imaging/psd.rs`):** Pure-Rust PSD writer producing an untouched RGB `Subject` layer + editable User Layer Mask (`-2`) + PackBits RLE + ICC profile + merged composite, verified by an independent PSD parser in `cargo test`.

See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) for the full module map.

</details>

---

## Building & tests

**Prerequisites:** Node.js 20+, Rust stable (`1.80+`), and Windows MSVC build tools.

```powershell
# Install frontend dependencies
npm install

# Type-check & run frontend unit tests (Vitest)
npm run check
npm test

# Run Rust lints & full 47-test suite
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml

# Build & package portable Windows x64 folder + release ZIP + SHA-256
pwsh -NoProfile -File .\scripts\package-portable.ps1
```

---

## Changelog

See [`CHANGELOG.md`](CHANGELOG.md) for full release notes.

---

## Credits & License

- **BEN3** ([`PramaLLC/BEN3`](https://huggingface.co/PramaLLC/BEN3)) — MIT License + [Meta DINOv3 License](src-tauri/licenses/DINOv3.md)
- **AlphaCut-maxxing** ([`yebisu0529-ship-it/AlphaCut-maxxing`](https://github.com/yebisu0529-ship-it/AlphaCut-maxxing)) — Selected-head `BEN3` FP32 ONNX export & UX inspiration
- **ONNX Runtime DirectML** (Microsoft) — MIT
- **ToonOut** ([`MatteoKartoon/BiRefNet`](https://github.com/MatteoKartoon/BiRefNet) / `joelseytre/toonout`) — MIT
- **vision.cpp &amp; BiRefNet-ToonOut-F16.gguf** ([`Acly/vision.cpp`](https://github.com/Acly/vision.cpp) / [`Acly/BiRefNet-toonout-GGUF`](https://huggingface.co/Acly/BiRefNet-toonout-GGUF)) — MIT
- **Stage-2 Edge Reconstruction &amp; Defringing** inspired by Forte &amp; Pitié (2021) *Approximate Fast Foreground Colour Estimation* and He &amp; Sun *Fast Guided Filter*.

Licensed under the **[MIT License](LICENSE)** — free to use, modify, and distribute with the copyright notice intact (subject to Meta's DINOv3 license terms bundled alongside BEN3 weights).

---

## Support the creator

Made by **Aitha** &amp; AI. If AlphaForge helps your workflow, consider supporting Aitha on **[Ko-fi](https://ko-fi.com/aithaezio)** or exploring Aitha's other projects on **[GitHub](https://github.com/AithaEzio?tab=repositories)**.
