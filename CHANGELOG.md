# Changelog

All notable changes to **AlphaForge** are documented in this file.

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
