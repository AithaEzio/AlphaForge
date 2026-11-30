export interface HelpTopic {
  title: string;
  tag: string;
  text: string;
}

export function helpMatches(topic: HelpTopic, query: string): boolean {
  if (!query.trim()) return true;
  const hay = `${topic.title} ${topic.tag} ${topic.text}`.toLowerCase();
  return query
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .every((word) => hay.includes(word));
}

export const helpTopics: HelpTopic[] = [
  {
    title: 'Quick start: single & batch',
    tag: 'Start · Drop · Paste · Ctrl+O · Ctrl+V',
    text: 'Drop one or many .png, .jpg, or .webp images (or an entire folder) onto the canvas, click Open/Folder, or paste directly with Ctrl+V. Choose your operation mode in the top bar: Remove BG, BG + Strip Meta, or Metadata Only. Press Ctrl+Enter to process.',
  },
  {
    title: 'Three operation modes & metadata stripping',
    tag: 'Metadata · ComfyUI · Anima · Prompt · Workflow · Lossless',
    text: 'Remove BG removes the background with ToonOut while preserving your ComfyUI/A1111 prompt & workflow chunks (unless Strip Metadata is enabled in Output). BG + Strip Meta removes both the background and all prompt/workflow/EXIF/XMP text chunks in one step. Metadata Only skips AI entirely and strips text/EXIF/XMP chunks at the container level without touching or re-encoding image pixels — 100% byte-exact in under 2 ms per image.',
  },
  {
    title: 'Eliminating anime hair halos, haze & dark color rims',
    tag: 'Halos · Hair · Defringe · Linear Light · Clean Haze · Islands · Smart Choke · On Black · On White',
    text: 'Clean Haze (3% default) crushes faint background ghosts to exact 0 and snaps solid subject pixels cleanly to 255. Remove Stray Islands (0.3% default) strips floating disconnected specks while protecting hair edges. Decontaminate Colors (Linear-Light Forte 2021 Blur-Fusion) plus Halo Killer v3 and Smart Edge Choke operate in physically linear light to strip muddy brown/navy rims around blonde hair and Magic Wand pockets while keeping deep opaque subject pixels bit-exact and protecting black anime ink lines.',
  },
  {
    title: 'Refine Studio: Selection Tools & Edge Finishing Brushes',
    tag: 'Refine Studio · Brush · Magic Wand · Quick Select · Object Select · Soften · Blur · Refine Edge · Defringe · Undo · Redo',
    text: 'Click Enter Refine Studio (R) after removing a background to unlock all 8 manual tools in a distraction-free workspace. Selection row: Pan (H), Brush (B), Magic Wand (W — click or drag left/right for live Oklab tolerance, with Expand/Choke, Feather, and Smart Hair Unmix), Quick Selection (Q), and Object Selection (O — Box/Lasso GrabCut or ToonOut AI Re-Cut). Finishing row: Soften Edge (U — boundary-targeted Gaussian + staircase AA that smooths sharp Wand cuts while keeping interiors lossless), Refine Edge (G — Photoshop-style 8-ray local hair matting), and Defringe Brush (D — erases stubborn dark/colored BG leftovers with Auto, Click Seed, or Swatch sampling). Use One-Click Soften Cut Edges to anti-alias manual edits globally, Apply & Return or Discard safely, and Undo/Redo with Ctrl+Z / Ctrl+Y.',
  },
  {
    title: 'Export formats (.png, .webp, .jpg, .psd) & JPG alpha warning',
    tag: 'Export · PNG · WebP · JPG · PSD · White Background · Mask',
    text: 'PNG (Fast or Smallest oxipng) and WebP (Lossless RGBA) preserve full 32-bit transparency. PSD writes a Non-Destructive Masked PSD with your untouched original RGB layer plus an editable User Layer Mask for Photoshop, Clip Studio Paint, Krita, and Affinity Photo. Because JPG does not support transparency, AlphaForge warns you when exporting transparent cutouts to JPG and cleanly flattens alpha onto pure white (#FFFFFF) — or your chosen custom background color — never black.',
  },
  {
    title: 'Windows transparent clipboard (Ctrl+C / Ctrl+V)',
    tag: 'Clipboard · Discord · Photoshop · Copy · Paste',
    text: 'AlphaForge writes multi-format clipboard data (registered PNG stream + file drop + white-matted DIB fallback) so pasting cutouts into Discord, Photoshop, Clip Studio Paint, or browsers preserves real alpha transparency instead of turning black.',
  },
  {
    title: 'Batch queue, folders & per-item overrides',
    tag: 'Batch · Folder · Pause · Resume · Retry · Filmstrip',
    text: 'Drop multiple files or an entire folder to reveal the bottom batch filmstrip. Subfolders can be mirrored automatically in your chosen output directory. Pause, Resume, Cancel, or Retry Failed Only at any time. Click any completed thumbnail in the filmstrip to inspect it, tweak Shift Edge or brush-fix hair, and re-export just that item.',
  },
  {
    title: 'ToonOut engine, Vulkan GPU & automatic VRAM unload',
    tag: 'Engine · ToonOut · BiRefNet · Vulkan · GPU · VRAM · Memory',
    text: 'AlphaForge runs BiRefNet-ToonOut-F16.gguf natively through Acly/vision.cpp (Vulkan GPU on NVIDIA, AMD, and Intel with automatic CPU fallback) — zero Python or PyTorch. Open Settings → Engine to download and SHA-256 verify the ~15 MB runtime and 420 MiB model, or import local copies offline. After your configured idle timeout (default 60s), AlphaForge automatically unloads the model to reclaim 100% of VRAM and reloads in under 100 ms on demand.',
  },
  {
    title: 'Themes, motion & portable storage',
    tag: 'Dark · Neon · Light · Portable · Privacy',
    text: 'Switch between Dark, Neon (cyberpunk yellow & magenta glow), and Light themes from the topbar or Settings → Appearance. Neon animations automatically pause when the window is hidden or Reduced Motion is enabled. All settings, models, runtime DLLs, and history stay locally inside your portable AlphaForge folder.',
  },
  {
    title: 'Keyboard shortcuts',
    tag: 'Shortcuts · Keys · Hotkeys',
    text: 'Ctrl+O Open images · Ctrl+Shift+O Open folder · Ctrl+V Paste image · Ctrl+N New / reset workspace · Ctrl+Enter Process active/batch · Ctrl+S Quick Save · Ctrl+C Copy transparent PNG · R Toggle Refine Studio · Ctrl+Z Undo · Ctrl+Y / Ctrl+Shift+Z Redo · H Pan · B Brush · W Magic Wand · Q Quick Select · O Object Select · U Soften Edge · G Refine Edge · D Defringe Brush · K Keep · E Erase · Hold Alt Flip Keep ↔ Erase · [ / ] Brush size · S Split slider · Hold Space Flash original · L Magnifying loupe · 1/2 Dark/Light checkerboard · A On Black · B (Studio) On White · C Grayscale mask · V Ruby overlay · F Cycle view · Ctrl+0 Fit · Ctrl+1 100% · F1 Help · Escape Close drawer / return to Pan.',
  },
];
