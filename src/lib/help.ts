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
    tag: 'Start · Drop · Paste · Ctrl+O · Ctrl+V · BMP · TIFF',
    text: 'Drop one or many .png, .jpg, .webp, .bmp, or .tiff images (or an entire folder) onto the canvas, click Open/Folder, or paste directly with Ctrl+V. EXIF camera orientation is applied automatically, and existing source transparency is preserved instead of overwritten black. Press Ctrl+Enter to process.',
  },
  {
    title: 'Three operation modes & metadata stripping',
    tag: 'Metadata · ComfyUI · Anima · Prompt · Workflow · Lossless',
    text: 'Remove BG removes the background with BEN3 (or ToonOut / Hybrid) while preserving your ComfyUI/A1111 prompt & workflow chunks (unless Strip Metadata is enabled in Output). BG + Strip Meta removes both the background and all prompt/workflow/EXIF/XMP text chunks in one step. Metadata Only skips AI entirely and strips text/EXIF/XMP chunks at the container level without touching or re-encoding image pixels — 100% byte-exact in under 2 ms per image.',
  },
  {
    title: 'Stage-2 Edge Reconstruction, Anime Presets & Bipolar Strength',
    tag: 'BEN3 · Edges · Anti-Jag · Hair · Presets · Cutout Strength · Halos · Haze · Edge Audit',
    text: 'Pick a one-click Anime Edge Preset (Anime Render, Fine Hair, Crisp Cel, or Raw Model) or tune live: Edge Reconstruction rebuilds sub-pixel hair contours in linear light, Hair & Detail Protect shields fine 1-4px strands from contour smoothing, Anti-Jag Smoothing eliminates staircase steps, and Cutout Strength (-100 to +100) swings smoothly from recovering translucent wisps (<0) to biting cleanly past stubborn fringes (>0). Press X to toggle Edge Audit view (Cyan = haze, Green = smooth AA, Red = harsh/jagged).',
  },
  {
    title: 'Refine Studio: 1-Click Object Picker & Edge Brushes',
    tag: 'Refine Studio · Click · Brush · Magic Wand · Quick Select · Object Select · Soften · Refine Edge · Defringe · Undo · Redo',
    text: 'Click Enter Refine Studio (R) after removing a background to unlock all 8 manual tools in a distraction-free workspace. Selection row: Pan (H), Brush (B), Magic Wand (W — click or drag left/right for live Oklab tolerance, with Expand/Choke, Feather, and Smart Hair Unmix), Quick Selection (Q), and Object Selection (O — 1-Click Keep/Remove/Shift+Click Add with soft halo preserved, Box/Lasso GrabCut, or active AI Re-Cut). Finishing row: Soften Edge (U), Refine Edge (G), and Defringe Brush (D).',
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
    title: 'Hybrid Fuse, BEN3 DirectML, ToonOut, HD Auto-Tile & 2x Flip',
    tag: 'Engine · Hybrid · BEN3 · DINOv3 · DirectML · ToonOut · HD Tiling · GPU · VRAM',
    text: 'AlphaForge defaults to Hybrid Fuse (BEN3 Selected-Head FP32 + ToonOut consensus) running natively on DirectML GPU + Vulkan GPU with automatic CPU fallback — zero Python or PyTorch. Open Settings → Engine to run 1-click setup or switch anytime to standalone BEN3 FP32 (412 MiB) or ToonOut (420 MiB). HD Auto-Tile keeps fine 1-2px details sharp on tall/HD portraits, and 2x Flip Ensemble averages mirrored passes for silky asymmetric hair.',
  },
  {
    title: 'Themes, motion & portable storage',
    tag: 'Dark · Neon · Light · Portable · Privacy',
    text: 'Switch between Dark, Neon (cyberpunk yellow & magenta glow), and Light themes from the topbar or Settings → Appearance. Neon animations automatically pause when the window is hidden or Reduced Motion is enabled. All settings, models, runtime DLLs, and history stay locally inside your portable AlphaForge folder.',
  },
  {
    title: 'Keyboard shortcuts',
    tag: 'Shortcuts · Keys · Hotkeys · Edge Audit · Green',
    text: 'Ctrl+O Open images · Ctrl+Shift+O Open folder · Ctrl+V Paste image · Ctrl+N New / reset workspace · Ctrl+Enter Process active/batch · Ctrl+S Quick Save · Ctrl+C Copy transparent PNG · R Toggle Refine Studio · Ctrl+Z Undo · Ctrl+Y / Ctrl+Shift+Z Redo · H Pan · B Brush · W Magic Wand · Q Quick Select · O Object Select · U Soften Edge · G Refine Edge · D Defringe Brush · K Keep · E Erase · Hold Alt Flip Keep ↔ Erase · [ / ] Brush size · S Split slider · Hold Space Flash original · L Magnifying loupe · 1/2 Dark/Light checkerboard · A On Black · B (Studio) On White · C Grayscale mask · V Ruby overlay · X Edge Audit · F Cycle view · Ctrl+0 Fit · Ctrl+1 100% · F1 Help · Escape Close drawer / return to Pan.',
  },
];
