<script lang="ts">
  import { onMount } from 'svelte';
  import {
    ImagePlus,
    FolderOpen,
    ClipboardPaste,
    Columns2,
    Eye,
    Search,
    ZoomIn,
    ZoomOut,
    Maximize2,
    Copy,
    Save,
    Tag,
    X,
    LoaderCircle,
    Paintbrush,
    Eraser,
    WandSparkles,
    Sparkles,
    BoxSelect,
    Droplets,
    Feather,
    Contrast,
    Undo2,
    Redo2,
    Check,
    Layers,
    Activity,
    AlertCircle,
    CheckCircle2,
  } from 'lucide-svelte';
  import { tooltip } from '../tooltip';
  import { previewUrl } from '../api';
  import { computeFitScale, zoomAroundPoint } from '../zoom';
  import {
    formatBytes,
    formatMs,
    type BackdropMode,
    type BrushStroke,
    type CompareMode,
    type DefringeBrushParams,
    type DefringeSampleMode,
    type LoadedImageSummary,
    type MagicWandParams,
    type ObjectPickMode,
    type ObjectSelectParams,
    type ObjectShape,
    type ObjectSolver,
    type OperationMode,
    type QuickSelectParams,
    type RefineEdgeParams,
    type SelectionTool,
    type SoftenEdgeParams,
    type ToolAction,
  } from '../types';

  let {
    item,
    mode,
    refineStudio = false,
    stripMetadata,
    backdrop = $bindable<BackdropMode>('checkerDark'),
    customBackdropColor = $bindable('#1e293b'),
    compare = $bindable<CompareMode>('result'),
    loupe = $bindable(false),
    activeTool = $bindable<SelectionTool>('pan'),
    toolAction = $bindable<ToolAction>('erase'),
    effectiveAction = 'erase',
    brushSize = $bindable(28),
    brushHardness = 0.75,
    brushOpacity = 1.0,
    wandTolerance = $bindable(24),
    wandContiguous = true,
    wandAntiAlias = true,
    wandRespectCutout = true,
    wandSampleAvg = true,
    wandExpand = 1.0,
    wandFeather = 1.0,
    wandSmartUnmix = true,
    quickEdgeSnap = 0.65,
    quickAutoEnhance = true,
    objectShape = 'box',
    objectSolver = 'grabcut',
    softenSigma = 1.4,
    softenStrength = 0.75,
    softenHardness = 0.5,
    softenEdgeOnly = true,
    softenStaircase = false,
    refineEdgeStrength = 0.85,
    refineEdgeSearchRadius = 36,
    refineEdgeProtectInk = true,
    defringeBrushStrength = 0.8,
    defringeSampleMode = 'auto',
    defringeTargetHex = null,
    defringeDiscontiguous = true,
    defringeProtectInk = true,
    bgFade = 0.25,
    inspectorCollapsed = false,
    busy,
    busyLabel,
    dragOver,
    flashOriginal = false,
    demoOriginalSrc = '',
    demoCutoutSrc = '',
    demoMaskSrc = '',
    notice = '',
    error = '',
    lastSavedPath = null,
    onopenfiles,
    onopenfolder,
    onpaste,
    onstroke,
    onwand,
    onwandpreview,
    onquickselect,
    onobjectselect,
    onpickobject,
    onsoftenedge,
    onrefineedge,
    ondefringebrush,
    onundo,
    onredo,
    onenterrefine,
    onapplyrefine,
    ondiscardrefine,
    oncopy,
    onsave,
    onreveal,
    ondismissnotice,
    ondismisserror,
    onnoticehover,
  }: {
    item: LoadedImageSummary | null;
    mode: OperationMode;
    refineStudio?: boolean;
    stripMetadata: boolean;
    backdrop: BackdropMode;
    customBackdropColor?: string;
    compare: CompareMode;
    loupe: boolean;
    activeTool: SelectionTool;
    toolAction: ToolAction;
    effectiveAction?: ToolAction;
    brushSize: number;
    brushHardness: number;
    brushOpacity: number;
    wandTolerance: number;
    wandContiguous: boolean;
    wandAntiAlias: boolean;
    wandRespectCutout: boolean;
    wandSampleAvg: boolean;
    wandExpand: number;
    wandFeather: number;
    wandSmartUnmix: boolean;
    quickEdgeSnap: number;
    quickAutoEnhance: boolean;
    objectShape: ObjectShape;
    objectSolver: ObjectSolver;
    softenSigma: number;
    softenStrength: number;
    softenHardness: number;
    softenEdgeOnly: boolean;
    softenStaircase: boolean;
    refineEdgeStrength: number;
    refineEdgeSearchRadius: number;
    refineEdgeProtectInk: boolean;
    defringeBrushStrength: number;
    defringeSampleMode: DefringeSampleMode;
    defringeTargetHex: string | null;
    defringeDiscontiguous: boolean;
    defringeProtectInk: boolean;
    bgFade: number;
    inspectorCollapsed?: boolean;
    busy: boolean;
    busyLabel: string;
    dragOver: boolean;
    flashOriginal?: boolean;
    demoOriginalSrc?: string;
    demoCutoutSrc?: string;
    demoMaskSrc?: string;
    notice?: string;
    error?: string;
    lastSavedPath?: string | null;
    onopenfiles: () => void;
    onopenfolder: () => void;
    onpaste: () => void;
    onstroke: (stroke: BrushStroke) => void;
    onwand: (params: MagicWandParams) => void;
    onwandpreview: (params: MagicWandParams) => Promise<string | null>;
    onquickselect: (params: QuickSelectParams) => void;
    onobjectselect: (params: ObjectSelectParams) => void;
    onpickobject: (normX: number, normY: number, mode: ObjectPickMode) => void;
    onsoftenedge: (params: SoftenEdgeParams) => void;
    onrefineedge: (params: RefineEdgeParams) => void;
    ondefringebrush: (params: DefringeBrushParams) => void;
    onundo: () => void;
    onredo: () => void;
    onenterrefine: () => void;
    onapplyrefine: () => void;
    ondiscardrefine: () => void;
    oncopy: () => void;
    onsave: () => void;
    onreveal: (path: string) => void;
    ondismissnotice: () => void;
    ondismisserror: () => void;
    onnoticehover: (hovered: boolean) => void;
  } = $props();

  // True pixel scale (1.0 = exact 100% 1:1 native pixels!)
  let scale = $state(1);
  let panX = $state(0);
  let panY = $state(0);
  let viewW = $state(900);
  let viewH = $state(640);
  let splitPos = $state(0.5);
  let draggingSplit = $state(false);
  let panning = $state(false);
  let panStart = { x: 0, y: 0, px: 0, py: 0 };
  let metaOpen = $state(false);
  let stageEl = $state<HTMLDivElement | undefined>(undefined);
  let frameEl = $state<HTMLDivElement | undefined>(undefined);

  // Loupe & tool cursor tracking
  let pointerIn = $state(false);
  let cursorX = $state(0);
  let cursorY = $state(0);
  let normX = $state(0.5);
  let normY = $state(0.5);

  // Stroke capture (Brush & Quick Selection)
  let drawingStroke = $state(false);
  let strokePoints: [number, number][] = [];
  let strokeCanvas = $state<HTMLCanvasElement | undefined>(undefined);

  // Magic Wand live drag tolerance state
  let wandDragging = $state(false);
  let wandSeed: [number, number] | null = null;
  let wandStartClientX = 0;
  let wandStartTol = 24;
  let wandLiveTol = $state(24);
  let wandDidDrag = $state(false);
  let wandOverlayUrl = $state<string | null>(null);
  let wandPreviewBusy = false;
  let wandPendingTol: number | null = null;

  // Object Selection Box & Lasso marquee state
  let objectDragging = $state(false);
  let boxStart: [number, number] | null = null;
  let boxEnd = $state<[number, number] | null>(null);
  let lassoPts = $state<[number, number][]>([]);

  const willStrip = $derived(mode !== 'removeBg' || stripMetadata);
  const showingOriginalOnly = $derived(
    flashOriginal || compare === 'original' || !item?.hasCutout || mode === 'metadataOnly'
  );
  const isCroppedDisplay = $derived(
    !refineStudio &&
      !showingOriginalOnly &&
      Boolean(item?.hasCutout) &&
      Boolean(item?.cropRect) &&
      Boolean(item?.outputWidth) &&
      Boolean(item?.outputHeight)
  );

  const displayW = $derived(
    item
      ? isCroppedDisplay && item.outputWidth
        ? item.outputWidth
        : item.width
      : 0
  );
  const displayH = $derived(
    item
      ? isCroppedDisplay && item.outputHeight
        ? item.outputHeight
        : item.height
      : 0
  );

  const originalSrc = $derived(
    demoOriginalSrc || (item ? previewUrl('original', item.id, item.revision) : '')
  );
  const alignedOriginalSrc = $derived(
    demoOriginalSrc ||
      (item
        ? previewUrl(isCroppedDisplay ? 'original_cropped' : 'original', item.id, item.revision)
        : '')
  );
  const cutoutSrc = $derived(
    demoCutoutSrc || (item && item.hasCutout ? previewUrl('cutout', item.id, item.revision) : '')
  );
  const maskSrc = $derived(
    demoMaskSrc || (item && item.hasCutout ? previewUrl('mask', item.id, item.revision) : '')
  );
  const auditSrc = $derived(
    demoCutoutSrc || (item && item.hasCutout ? previewUrl('audit', item.id, item.revision) : '')
  );

  const stageBgClass = $derived(
    backdrop === 'checkerLight'
      ? 'bg-checker-light'
      : backdrop === 'black' || backdrop === 'maskGray'
        ? 'bg-solid-black'
        : backdrop === 'white'
          ? 'bg-solid-white'
          : backdrop === 'green'
            ? 'bg-solid-green'
            : backdrop === 'custom'
              ? ''
              : 'bg-checker-dark'
  );
  const stageBgStyle = $derived(
    backdrop === 'custom' ? `background: ${customBackdropColor};` : ''
  );

  // True layout dimensions (avoids Chromium's blurry CSS transform:scale rasterization & fixes Auto-Crop aspect!)
  const renderW = $derived(displayW > 0 ? Math.max(1, Math.round(displayW * scale)) : 0);
  const renderH = $derived(displayH > 0 ? Math.max(1, Math.round(displayH * scale)) : 0);
  const pixelatedZoom = $derived(scale >= 3.0);

  const isStrokeBrushTool = $derived(
    activeTool === 'brush' ||
      activeTool === 'quick' ||
      activeTool === 'soften' ||
      activeTool === 'refineEdge' ||
      activeTool === 'defringe'
  );
  const isKeepEraseTool = $derived(
    activeTool === 'brush' || activeTool === 'wand' || activeTool === 'quick' || activeTool === 'object'
  );
  const canEditOnCanvas = $derived(
    refineStudio && activeTool !== 'pan' && Boolean(item?.hasCutout) && mode !== 'metadataOnly'
  );
  const showBrushCursor = $derived(canEditOnCanvas && isStrokeBrushTool);
  const brushCursorVariant = $derived(
    activeTool === 'soften'
      ? 'soften'
      : activeTool === 'refineEdge'
        ? 'refineEdge'
        : activeTool === 'defringe'
          ? 'defringe'
          : effectiveAction
  );
  const frameCursor = $derived(
    panning
      ? 'grabbing'
      : showBrushCursor
        ? 'none'
        : canEditOnCanvas
          ? 'crosshair'
          : 'grab'
  );

  const undo = $derived(
    item?.undoState ?? {
      canUndo: false,
      canRedo: false,
      undoCount: 0,
      redoCount: 0,
      undoLabel: null,
      redoLabel: null,
    }
  );

  // Auto-Crop dashed guide box in Refine Studio (shown when Auto-Crop is checked!)
  const cropGuideStyle = $derived.by(() => {
    if (!refineStudio || !item?.cropRect || item.width <= 0 || item.height <= 0) return '';
    const c = item.cropRect;
    const x0 = Math.max(0, c.minX - c.pad);
    const y0 = Math.max(0, c.minY - c.pad);
    const x1 = Math.min(item.width, c.minX + c.cropW + c.pad);
    const y1 = Math.min(item.height, c.minY + c.cropH + c.pad);
    return `left: ${(x0 / item.width) * 100}%; top: ${(y0 / item.height) * 100}%; width: ${((x1 - x0) / item.width) * 100}%; height: ${((y1 - y0) / item.height) * 100}%;`;
  });

  // Live Object Selection Box rectangle CSS
  const boxMarqueeStyle = $derived.by(() => {
    if (!objectDragging || objectShape !== 'box' || !boxStart || !boxEnd) return '';
    const x0 = Math.min(boxStart[0], boxEnd[0]) * 100;
    const y0 = Math.min(boxStart[1], boxEnd[1]) * 100;
    const w = Math.abs(boxEnd[0] - boxStart[0]) * 100;
    const h = Math.abs(boxEnd[1] - boxStart[1]) * 100;
    return `left: ${x0}%; top: ${y0}%; width: ${w}%; height: ${h}%;`;
  });

  const lassoSvgPoints = $derived(
    lassoPts.map(([x, y]) => `${(x * 1000).toFixed(1)},${(y * 1000).toFixed(1)}`).join(' ')
  );

  onMount(() => {
    if (!stageEl) return;
    const ro = new ResizeObserver((entries) => {
      const r = entries[0]?.contentRect;
      if (r && r.width > 0 && r.height > 0) {
        viewW = r.width;
        viewH = r.height;
      }
    });
    ro.observe(stageEl);
    return () => ro.disconnect();
  });

  // Fit cleanly whenever a new image is selected
  let lastItemId = '';
  $effect(() => {
    const cur = item?.id ?? '';
    if (cur && cur !== lastItemId && item) {
      lastItemId = cur;
      scale = computeFitScale(displayW || item.width, displayH || item.height, viewW, viewH);
      panX = 0;
      panY = 0;
      metaOpen = false;
    } else if (!cur) {
      lastItemId = '';
      metaOpen = false;
    }
  });

  export function fitView() {
    if (!item) return;
    scale = computeFitScale(displayW || item.width, displayH || item.height, viewW, viewH);
    panX = 0;
    panY = 0;
  }

  export function actualSizeView() {
    if (!item) return;
    scale = 1;
    panX = 0;
    panY = 0;
  }

  function stepZoom(factor: number) {
    if (!item) return;
    const next = zoomAroundPoint(scale, panX, panY, scale * factor, 0, 0);
    scale = next.scale;
    panX = next.panX;
    panY = next.panY;
  }

  function handleWheel(e: WheelEvent) {
    if (!item || !stageEl) return;
    e.preventDefault();
    const sr = stageEl.getBoundingClientRect();
    const cx = e.clientX - (sr.left + sr.width / 2);
    const cy = e.clientY - (sr.top + sr.height / 2);
    const factor = e.deltaY < 0 ? 1.15 : 1 / 1.15;
    const next = zoomAroundPoint(scale, panX, panY, scale * factor, cx, cy);
    scale = next.scale;
    panX = next.panX;
    panY = next.panY;
  }

  function getNormalizedPoint(e: PointerEvent): [number, number] | null {
    if (!frameEl) return null;
    const r = frameEl.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) return null;
    const nx = (e.clientX - r.left) / r.width;
    const ny = (e.clientY - r.top) / r.height;
    return [Math.max(0, Math.min(1, nx)), Math.max(0, Math.min(1, ny))];
  }

  async function requestWandPreview(tol: number) {
    if (!wandSeed) return;
    if (wandPreviewBusy) {
      wandPendingTol = tol;
      return;
    }
    wandPreviewBusy = true;
    try {
      const url = await onwandpreview({
        tool: effectiveAction,
        x: wandSeed[0],
        y: wandSeed[1],
        tolerance: tol,
        contiguous: wandContiguous,
        antiAlias: wandAntiAlias,
        respectCutout: wandRespectCutout,
        sampleAvg: wandSampleAvg,
        expandPx: wandExpand,
        featherPx: wandFeather,
        smartUnmix: wandSmartUnmix,
      });
      if (wandDragging) {
        wandOverlayUrl = url;
      }
    } finally {
      wandPreviewBusy = false;
      if (wandDragging && wandPendingTol !== null) {
        const next = wandPendingTol;
        wandPendingTol = null;
        void requestWandPreview(next);
      }
    }
  }

  function onPointerDown(e: PointerEvent) {
    if (!item) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest('.viewport-toolbar, .meta-pill, .meta-popover, .floating-toast, button, input')) {
      return;
    }

    // Middle click, or primary click when Panning (note: Alt flips Keep↔Erase in Refine Studio!)
    if (e.button === 1 || (e.button === 0 && !canEditOnCanvas && !draggingSplit)) {
      if (compare === 'split' && frameEl && e.button === 0) {
        const r = frameEl.getBoundingClientRect();
        const sx = r.left + r.width * splitPos;
        if (Math.abs(e.clientX - sx) < 18) {
          draggingSplit = true;
          (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
          return;
        }
      }
      panning = true;
      panStart = { x: e.clientX, y: e.clientY, px: panX, py: panY };
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
      return;
    }

    if (e.button !== 0 || !canEditOnCanvas || busy) return;
    const pt = getNormalizedPoint(e);
    if (!pt) return;

    if (isStrokeBrushTool) {
      drawingStroke = true;
      strokePoints = [pt];
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
      drawOverlayStroke();
    } else if (activeTool === 'wand') {
      wandDragging = true;
      wandSeed = pt;
      wandStartClientX = e.clientX;
      wandStartTol = wandTolerance;
      wandLiveTol = wandTolerance;
      wandDidDrag = false;
      wandOverlayUrl = null;
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    } else if (activeTool === 'object') {
      if (objectShape === 'click') {
        onpickobject(
          pt[0],
          pt[1],
          e.shiftKey ? 'addFromBase' : effectiveAction === 'erase' ? 'remove' : 'keepOnly'
        );
        return;
      }
      objectDragging = true;
      if (objectShape === 'box') {
        boxStart = pt;
        boxEnd = pt;
      } else {
        lassoPts = [pt];
      }
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    }
  }

  function onPointerMove(e: PointerEvent) {
    if (stageEl) {
      const sr = stageEl.getBoundingClientRect();
      cursorX = e.clientX - sr.left;
      cursorY = e.clientY - sr.top;
    }
    if (frameEl) {
      const fr = frameEl.getBoundingClientRect();
      if (fr.width > 0 && fr.height > 0) {
        normX = Math.max(0, Math.min(1, (e.clientX - fr.left) / fr.width));
        normY = Math.max(0, Math.min(1, (e.clientY - fr.top) / fr.height));
      }
    }
    pointerIn = true;

    if (draggingSplit && frameEl) {
      const r = frameEl.getBoundingClientRect();
      splitPos = Math.max(0.02, Math.min(0.98, (e.clientX - r.left) / r.width));
      return;
    }
    if (panning) {
      panX = panStart.px + (e.clientX - panStart.x);
      panY = panStart.py + (e.clientY - panStart.y);
      return;
    }
    if (drawingStroke) {
      const pt = getNormalizedPoint(e);
      if (pt) {
        strokePoints.push(pt);
        drawOverlayStroke();
      }
      return;
    }
    if (wandDragging && wandSeed) {
      const dx = e.clientX - wandStartClientX;
      if (Math.abs(dx) > 6) {
        wandDidDrag = true;
      }
      if (wandDidDrag) {
        const nextTol = Math.max(2, Math.min(100, Math.round(wandStartTol + dx * 0.25)));
        if (nextTol !== wandLiveTol) {
          wandLiveTol = nextTol;
          void requestWandPreview(nextTol);
        } else if (!wandOverlayUrl && !wandPreviewBusy) {
          void requestWandPreview(nextTol);
        }
      }
      return;
    }
    if (objectDragging) {
      const pt = getNormalizedPoint(e);
      if (!pt) return;
      if (objectShape === 'box') {
        boxEnd = pt;
      } else {
        const last = lassoPts[lassoPts.length - 1];
        if (!last || Math.hypot(pt[0] - last[0], pt[1] - last[1]) > 0.004) {
          lassoPts = [...lassoPts, pt];
        }
      }
    }
  }

  function onPointerUp() {
    if (draggingSplit) {
      draggingSplit = false;
      return;
    }
    if (panning) {
      panning = false;
      return;
    }
    if (drawingStroke && strokePoints.length > 0) {
      const pts = strokePoints;
      const tool = activeTool;
      const act = effectiveAction;
      drawingStroke = false;
      strokePoints = [];
      clearOverlayStroke();
      if (tool === 'quick') {
        onquickselect({
          tool: act,
          points: pts,
          radiusPx: brushSize,
          edgeSnap: quickEdgeSnap,
          autoEnhance: quickAutoEnhance,
        });
      } else if (tool === 'soften') {
        onsoftenedge({
          points: pts,
          radiusPx: brushSize,
          softnessPx: softenSigma,
          strength: softenStrength,
          hardness: softenHardness,
          edgeOnly: softenEdgeOnly,
          smoothStaircase: softenStaircase,
        });
      } else if (tool === 'refineEdge') {
        onrefineedge({
          points: pts,
          radiusPx: brushSize,
          strength: refineEdgeStrength,
          searchRadius: refineEdgeSearchRadius,
          protectInk: refineEdgeProtectInk,
        });
      } else if (tool === 'defringe') {
        ondefringebrush({
          points: pts,
          radiusPx: brushSize,
          strength: defringeBrushStrength,
          sampleMode: defringeSampleMode,
          targetHex:
            defringeSampleMode === 'swatch'
              ? defringeTargetHex ?? item?.bgSwatches[0] ?? null
              : null,
          discontiguous: defringeDiscontiguous,
          protectInk: defringeProtectInk,
        });
      } else {
        onstroke({
          tool: act,
          points: pts,
          radiusPx: brushSize,
          hardness: brushHardness,
          opacity: brushOpacity,
        });
      }
      return;
    }
    if (wandDragging && wandSeed) {
      const seed = wandSeed;
      const finalTol = wandDidDrag ? wandLiveTol : wandTolerance;
      const act = effectiveAction;
      if (wandDidDrag) {
        wandTolerance = finalTol;
      }
      wandDragging = false;
      wandSeed = null;
      wandOverlayUrl = null;
      wandPendingTol = null;
      onwand({
        tool: act,
        x: seed[0],
        y: seed[1],
        tolerance: finalTol,
        contiguous: wandContiguous,
        antiAlias: wandAntiAlias,
        respectCutout: wandRespectCutout,
        sampleAvg: wandSampleAvg,
        expandPx: wandExpand,
        featherPx: wandFeather,
        smartUnmix: wandSmartUnmix,
      });
      return;
    }
    if (objectDragging) {
      const shape = objectShape;
      const solver = objectSolver;
      const act = effectiveAction;
      const b0 = boxStart;
      const b1 = boxEnd;
      const lpts = lassoPts;
      objectDragging = false;
      boxStart = null;
      boxEnd = null;
      lassoPts = [];
      if (shape === 'box' && b0 && b1) {
        if (Math.abs(b1[0] - b0[0]) > 0.008 && Math.abs(b1[1] - b0[1]) > 0.008) {
          onobjectselect({
            tool: act,
            shape: 'box',
            solver,
            boxRect: [b0[0], b0[1], b1[0], b1[1]],
            lassoPoints: [],
          });
        }
      } else if (shape === 'lasso' && lpts.length >= 4) {
        onobjectselect({
          tool: act,
          shape: 'lasso',
          solver,
          boxRect: null,
          lassoPoints: lpts,
        });
      }
    }
  }

  function drawOverlayStroke() {
    if (!strokeCanvas || !item) return;
    const ctx = strokeCanvas.getContext('2d');
    if (!ctx) return;
    const w = strokeCanvas.width;
    const h = strokeCanvas.height;
    ctx.clearRect(0, 0, w, h);
    if (strokePoints.length === 0) return;
    const s = w / Math.max(displayW || item.width, 1);
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    ctx.lineWidth = Math.max(2, brushSize * 2 * s);
    ctx.strokeStyle =
      activeTool === 'soften'
        ? 'rgba(56, 189, 248, 0.55)'
        : activeTool === 'refineEdge'
          ? 'rgba(192, 132, 252, 0.55)'
          : activeTool === 'defringe'
            ? 'rgba(244, 114, 182, 0.55)'
            : effectiveAction === 'keep'
              ? 'rgba(74, 222, 128, 0.55)'
              : 'rgba(251, 113, 133, 0.55)';
    ctx.beginPath();
    strokePoints.forEach(([x, y], idx) => {
      if (idx === 0) ctx.moveTo(x * w, y * h);
      else ctx.lineTo(x * w, y * h);
    });
    if (strokePoints.length === 1) {
      ctx.lineTo(strokePoints[0][0] * w + 0.5, strokePoints[0][1] * h + 0.5);
    }
    ctx.stroke();
  }

  function clearOverlayStroke() {
    if (!strokeCanvas) return;
    const ctx = strokeCanvas.getContext('2d');
    ctx?.clearRect(0, 0, strokeCanvas.width, strokeCanvas.height);
  }

  function toggleRefineTool(t: Exclude<SelectionTool, 'pan'>) {
    activeTool = activeTool === t ? 'pan' : t;
    if (activeTool !== 'pan') loupe = false;
  }

  const displayBrushPx = $derived(Math.max(8, brushSize * 2 * scale));
</script>

<section class="stage-panel" class:drag-over={dragOver} class:refine-active={refineStudio}>
  <div class="panel-heading">
    <div>
      <span class="step-number">01</span>
      <h2>
        {#if refineStudio}
          Refine Studio
        {:else if mode === 'metadataOnly'}
          Metadata Inspector &amp; Preview
        {:else}
          Cutout Studio
        {/if}
      </h2>
      {#if refineStudio}
        <span class="refine-badge">MANUAL EDIT</span>
      {/if}
      {#if item}
        <span class="panel-detail" title={item.path}>
          {item.name} · {item.width}×{item.height}{#if isCroppedDisplay && item.outputWidth && item.outputHeight} → {item.outputWidth}×{item.outputHeight}{/if} · {formatBytes(item.fileBytes)}
        </span>
      {/if}
    </div>
    <div>
      {#if item?.hasCutout && mode !== 'metadataOnly'}
        <div class="header-compare" role="group" aria-label="Compare mode">
          <button
            class:active={compare === 'result' && !flashOriginal}
            onclick={() => (compare = 'result')}
            use:tooltip={'Show cutout result.'}
          >
            Result
          </button>
          <button
            class:active={compare === 'split'}
            onclick={() => (compare = compare === 'split' ? 'result' : 'split')}
            use:tooltip={'Draggable Before / After split slider · S'}
          >
            <Columns2 size={12} /> Split
          </button>
          <button
            class:active={compare === 'original' || flashOriginal}
            onclick={() => (compare = compare === 'original' ? 'result' : 'original')}
            use:tooltip={'Toggle original image (or hold Space anytime to flash original).'}
          >
            <Eye size={12} /> Orig
          </button>
        </div>

        <button
          class="compact-button"
          style="height: 28px; padding: 0 8px; font-size: 10.5px;"
          class:active={loupe}
          onclick={() => {
            loupe = !loupe;
            if (loupe) activeTool = 'pan';
          }}
          use:tooltip={'Toggle 400% Magnifying Loupe for anime linework inspection · L'}
        >
          <Search size={12} /> Loupe
        </button>
      {/if}

      {#if refineStudio}
        <button
          class="secondary discard-btn"
          style="min-height: 28px; padding: 0 9px; font-size: 11px; border-radius: 7px;"
          disabled={busy}
          onclick={ondiscardrefine}
          use:tooltip={'Discard all changes made in this Refine Studio visit and return to Cutout Studio.'}
        >
          <X size={13} /> Discard
        </button>
        <button
          class="primary"
          style="min-height: 28px; padding: 0 11px; font-size: 11px; border-radius: 7px;"
          disabled={busy}
          onclick={onapplyrefine}
          use:tooltip={'Apply manual edits and return to Cutout Studio for Framing & Export · R'}
        >
          <Check size={13} /> Apply
        </button>
      {:else}
        {#if item?.inferenceMs}
          <span class="state-tag ok" use:tooltip={'Local AI neural inference latency.'}>
            {formatMs(item.inferenceMs)}
          </span>
        {/if}
        {#if item?.hasCutout && mode !== 'metadataOnly'}
          <span class="state-tag" use:tooltip={'Deep opaque subject pixels are preserved bit-exact from the original image.'}>
            Lossless RGB
          </span>
        {/if}
      {/if}
    </div>
  </div>

  <!-- Non-shifting Floating Toast -->
  {#if error}
    <div class="floating-toast error" role="alert">
      <AlertCircle size={15} />
      <span>{error}</span>
      <button class="icon-button" aria-label="Dismiss error" onclick={ondismisserror}>
        <X size={14} />
      </button>
    </div>
  {:else if notice}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="floating-toast"
      role="status"
      onmouseenter={() => onnoticehover(true)}
      onmouseleave={() => onnoticehover(false)}
    >
      <CheckCircle2 size={15} />
      <span>{notice}</span>
      {#if lastSavedPath}
        <button
          class="text-button"
          style="display: inline-flex; align-items: center; gap: 4px; flex-shrink: 0;"
          onclick={() => lastSavedPath && onreveal(lastSavedPath)}
        >
          <FolderOpen size={13} /> Reveal
        </button>
      {/if}
      <button class="icon-button" aria-label="Dismiss notice" onclick={ondismissnotice}>
        <X size={14} />
      </button>
    </div>
  {/if}

  <!-- Metadata Badge & Popover (siblings OUTSIDE pan surface so clicks always work!) -->
  {#if item && !refineStudio}
    <button
      class="meta-pill"
      onclick={() => (metaOpen = !metaOpen)}
      use:tooltip={'Inspect detected PNG/JPG/WebP metadata chunks (ComfyUI prompts, workflows, EXIF, ICC profile).'}
    >
      <Tag size={13} />
      {#if item.metadata.hasAnyMetadata}
        <span>{item.metadata.sourceTag ?? 'Metadata'} · {formatBytes(item.metadata.totalMetadataBytes)}</span>
        <span class={willStrip ? 'tag-strip' : 'tag-keep'}>
          {willStrip ? 'Will Strip' : 'Preserved'}
        </span>
      {:else}
        <span>No prompt metadata</span>
      {/if}
    </button>

    {#if metaOpen}
      <div class="meta-popover" role="dialog" aria-label="Detected metadata chunks">
        <div class="meta-popover-head">
          <h3>Detected Metadata ({item.metadata.format.toUpperCase()})</h3>
          <button class="icon-button" aria-label="Close metadata inspector" onclick={() => (metaOpen = false)}>
            <X size={15} />
          </button>
        </div>
        <p style="font-size: 11px; color: var(--muted); margin-bottom: 10px;">
          ICC Color Profile: <b>{item.metadata.hasColorProfile ? 'Present' : 'None'}</b> ·
          Policy: <b>{willStrip ? 'Strip prompt/EXIF chunks on export' : 'Preserve on PNG export'}</b>
        </p>
        {#if item.metadata.entries.length === 0}
          <p style="font-size: 11.5px; color: var(--muted);">
            Clean file — no text, workflow, or EXIF metadata chunks were found.
          </p>
        {:else}
          {#each item.metadata.entries as entry}
            <div class="meta-entry">
              <div class="meta-entry-head">
                <strong>{entry.key || entry.chunkType} <small style="color: var(--muted);">({entry.chunkType})</small></strong>
                <span style="color: var(--accent);">{formatBytes(entry.byteLen)}</span>
              </div>
              <pre>{entry.preview}</pre>
            </div>
          {/each}
        {/if}
      </div>
    {/if}
  {/if}

  <!-- Interactive Pan / Zoom / Selection Canvas Surface -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    bind:this={stageEl}
    class="stage-viewport {item ? stageBgClass : ''}"
    style={item ? stageBgStyle : ''}
    onwheel={handleWheel}
    onpointerdown={onPointerDown}
    onpointermove={onPointerMove}
    onpointerup={onPointerUp}
    onpointerleave={() => {
      pointerIn = false;
      onPointerUp();
    }}
  >
    {#if !item}
      <div class="drop-zone">
        <div class="drop-showcase">
          <img src="/logo-secondary.png" alt="AlphaForge Forged Cut showcase" />
        </div>
        <h1>Drop images to <span>forge clean alpha</span></h1>
        <p class="drop-subtitle">
          {#if mode === 'metadataOnly'}
            <strong>Metadata Only mode:</strong> strips ComfyUI prompts, workflows, and EXIF chunks byte-losslessly.<br />
            Image pixels are <strong>never decoded or re-encoded</strong>.
          {:else if mode === 'bgAndStripMeta'}
            <strong>BG + Strip Meta mode:</strong> runs local BEN3 / ToonOut background removal.<br />
            Strips all prompt/workflow metadata while keeping subject pixels <strong>100% lossless</strong>.
          {:else}
            Drop CircleStone Anima illustrations, folders, or paste with <kbd>Ctrl+V</kbd>.<br />
            Original subject pixels stay <strong>100% lossless</strong>.
          {/if}
        </p>
        <div class="drop-actions">
          <button
            class="primary"
            onclick={onopenfiles}
            use:tooltip={'Choose PNG, JPG, WebP, BMP, or TIFF files from disk · Ctrl+O'}
          >
            <ImagePlus size={16} /> Open images
          </button>
          <button
            class="secondary"
            onclick={onopenfolder}
            use:tooltip={'Scan an entire folder (and subfolders) for batch processing · Ctrl+Shift+O'}
          >
            <FolderOpen size={16} /> Open folder
          </button>
          <button
            class="secondary"
            onclick={onpaste}
            use:tooltip={'Import an image directly from the Windows clipboard · Ctrl+V'}
          >
            <ClipboardPaste size={16} /> Paste clipboard
          </button>
        </div>
        <div class="format-pills">
          <span>Import: .PNG · .JPG · .WEBP · .BMP · .TIFF</span>
          <span>Export: .PNG · .WEBP · .JPG · .PSD</span>
          <span>100% Local · BEN3 + ToonOut</span>
        </div>
      </div>
    {:else}
      <!-- True-Pixel WYSIWYG Layout Frame (matches exact cropped dimensions — zero widening!) -->
      <div
        bind:this={frameEl}
        class="image-frame"
        class:pixelated={pixelatedZoom}
        style="width: {renderW}px; height: {renderH}px; transform: translate({panX}px, {panY}px); cursor: {frameCursor};"
      >
        {#if refineStudio && item.hasCutout && bgFade > 0.01 && !showingOriginalOnly && backdrop !== 'maskGray'}
          <img
            src={originalSrc}
            alt=""
            class="layer-img"
            style="opacity: {bgFade}; pointer-events: none;"
            draggable="false"
          />
        {/if}

        {#if showingOriginalOnly}
          <img src={originalSrc} alt={item.name} class="layer-img" draggable="false" />
        {:else if backdrop === 'maskGray'}
          <img src={maskSrc} alt="Alpha mask" class="layer-img" draggable="false" />
        {:else if backdrop === 'maskRuby'}
          <img src={alignedOriginalSrc} alt={item.name} class="layer-img" draggable="false" />
          <div
            class="ruby-overlay"
            style="-webkit-mask-image: url('{maskSrc}'); mask-image: url('{maskSrc}');"
          ></div>
        {:else if backdrop === 'edgeAudit'}
          <img src={auditSrc} alt="Edge audit overlay" class="layer-img" draggable="false" />
        {:else if compare === 'split'}
          <img src={cutoutSrc} alt="Cutout preview" class="layer-img" draggable="false" />
          <div class="split-before" style="clip-path: inset(0 {(1 - splitPos) * 100}% 0 0);">
            <img src={alignedOriginalSrc} alt="Original" class="layer-img" draggable="false" />
          </div>
          <div class="split-handle" style="left: {splitPos * 100}%;">
            <span>↔</span>
          </div>
        {:else}
          <img src={cutoutSrc} alt="Cutout preview" class="layer-img" draggable="false" />
        {/if}

        <!-- Subtle Auto-Crop Preview Guide inside Refine Studio (so you can freely restore cropped-out areas!) -->
        {#if cropGuideStyle}
          <div class="crop-guide-box" style={cropGuideStyle}>
            <span>Auto-Crop</span>
          </div>
        {/if}

        <!-- Live Brush / Quick Selection Stroke Canvas -->
        {#if showBrushCursor}
          <canvas
            bind:this={strokeCanvas}
            class="stroke-canvas"
            width={Math.min(item.width, 1024)}
            height={Math.min(item.height, 1024)}
          ></canvas>
        {/if}

        <!-- Live Magic Wand Drag-Tolerance Overlay -->
        {#if wandDragging && wandOverlayUrl}
          <img src={wandOverlayUrl} alt="" class="layer-img wand-overlay" draggable="false" />
        {/if}

        <!-- Live Object Selection Box Marquee -->
        {#if boxMarqueeStyle}
          <div class="marquee-box {effectiveAction}" style={boxMarqueeStyle}></div>
        {/if}

        <!-- Live Object Selection Freehand Lasso -->
        {#if objectDragging && objectShape === 'lasso' && lassoPts.length > 1}
          <svg class="lasso-svg {effectiveAction}" viewBox="0 0 1000 1000" preserveAspectRatio="none">
            <polygon points={lassoSvgPoints} />
          </svg>
        {/if}
      </div>

      <!-- Live Circular Brush / Edge Finishing Cursor -->
      {#if pointerIn && showBrushCursor && !busy}
        <div
          class="brush-cursor {brushCursorVariant}"
          style="left: {cursorX}px; top: {cursorY}px; width: {displayBrushPx}px; height: {displayBrushPx}px;"
        ></div>
      {/if}

      <!-- Live Magic Wand Tolerance HUD Pill during drag -->
      {#if wandDragging && wandDidDrag}
        <div class="wand-hud" style="left: {Math.min(viewW - 140, cursorX + 14)}px; top: {Math.max(12, cursorY - 34)}px;">
          Tolerance: <b>{wandLiveTol}%</b>
        </div>
      {/if}

      <!-- Edge Audit Floating Legend -->
      {#if item.hasCutout && backdrop === 'edgeAudit' && !showingOriginalOnly && mode !== 'metadataOnly'}
        <div class="edge-audit-legend" role="status" aria-label="Edge audit legend">
          <span class="leg-item"><i class="haze"></i> Haze</span>
          <span class="leg-item"><i class="aa"></i> Smooth AA</span>
          <span class="leg-item"><i class="harsh"></i> Harsh / Jagged</span>
        </div>
      {/if}

      <!-- 400% Magnifying Loupe -->
      {#if pointerIn && loupe && !canEditOnCanvas && !panning && !draggingSplit}
        <div
          class="loupe-lens {stageBgClass}"
          style="left: {Math.min(viewW - 160, cursorX + 18)}px; top: {Math.max(12, cursorY - 156)}px;{stageBgStyle}"
        >
          <div
            class="loupe-img"
            style="background-image: url('{showingOriginalOnly ? originalSrc : backdrop === 'maskGray' ? maskSrc : backdrop === 'edgeAudit' ? auditSrc : cutoutSrc}'); background-position: {normX * 100}% {normY * 100}%; background-size: 400%;"
          ></div>
          <span class="loupe-tag">400%</span>
        </div>
      {/if}

      {#if busy}
        <div class="stage-busy">
          <LoaderCircle size={24} class="spin" />
          <span>{busyLabel || 'Processing locally…'}</span>
        </div>
      {/if}
    {/if}
  </div>

  <!-- Compact Single-Row Floating Bottom Toolbar (OUTSIDE pan surface -> clicks ALWAYS fire, ZERO scrollbar!) -->
  {#if item}
    <div class="viewport-toolbar" role="toolbar" aria-label="Viewport tools">
      {#if item.hasCutout && mode !== 'metadataOnly'}
        <button
          class="swatch-btn"
          aria-label="Dark checkerboard backdrop"
          class:active={backdrop === 'checkerDark'}
          onclick={() => (backdrop = 'checkerDark')}
          use:tooltip={'Dark checkerboard backdrop · 1'}
        >
          <span class="swatch-dot bg-checker-dark"></span>
        </button>
        <button
          class="swatch-btn"
          aria-label="Light checkerboard backdrop"
          class:active={backdrop === 'checkerLight'}
          onclick={() => (backdrop = 'checkerLight')}
          use:tooltip={'Light checkerboard backdrop · 2'}
        >
          <span class="swatch-dot bg-checker-light"></span>
        </button>
        <button
          class="swatch-btn"
          aria-label="Pure black backdrop"
          class:active={backdrop === 'black'}
          onclick={() => (backdrop = 'black')}
          use:tooltip={'Inspect on pure Black (exposes light/cyan anime hair halos) · A'}
        >
          <span class="swatch-dot" style="background: #000000;"></span>
        </button>
        <button
          class="swatch-btn"
          aria-label="Pure white backdrop"
          class:active={backdrop === 'white'}
          onclick={() => (backdrop = 'white')}
          use:tooltip={'Inspect on pure White (exposes dark fringes & JPG export look) · B (Studio)'}
        >
          <span class="swatch-dot" style="background: #ffffff;"></span>
        </button>
        <button
          class="swatch-btn"
          aria-label="Chroma green backdrop"
          class:active={backdrop === 'green'}
          onclick={() => (backdrop = 'green')}
          use:tooltip={'Inspect on Chroma Green (#00b140) to spot fine semi-transparent wisps'}
        >
          <span class="swatch-dot" style="background: #00b140;"></span>
        </button>
        <label
          class="custom-swatch-wrap"
          class:active={backdrop === 'custom'}
          use:tooltip={`Custom inspection color (${customBackdropColor}) · Click to pick any hue`}
        >
          <input
            type="color"
            aria-label="Custom inspection backdrop color"
            bind:value={customBackdropColor}
            oninput={() => (backdrop = 'custom')}
            onclick={() => (backdrop = 'custom')}
          />
          <span class="swatch-dot" style="background: {customBackdropColor};"></span>
        </label>
        <button
          class="swatch-btn"
          aria-label="Grayscale alpha mask view"
          class:active={backdrop === 'maskGray'}
          onclick={() => (backdrop = 'maskGray')}
          use:tooltip={'Pure 8-bit grayscale alpha mask view · C'}
        >
          <Layers size={14} />
        </button>
        <button
          class="swatch-btn"
          aria-label="Ruby mask overlay"
          class:active={backdrop === 'maskRuby'}
          onclick={() => (backdrop = 'maskRuby')}
          use:tooltip={'Ruby mask overlay over original image · V'}
        >
          <span class="swatch-dot" style="background: #ff3fa4;"></span>
        </button>
        <button
          class="swatch-btn"
          aria-label="Edge Audit heatmap"
          class:active={backdrop === 'edgeAudit'}
          onclick={() => (backdrop = backdrop === 'edgeAudit' ? 'checkerDark' : 'edgeAudit')}
          use:tooltip={'Edge Audit diagnostic (Cyan = Haze · Green = Smooth AA · Red = Harsh/Jagged) · X'}
        >
          <Activity size={14} />
        </button>

        <div class="divider"></div>

        {#if refineStudio}
          <!-- Compact Refine Studio Tool Strip -->
          <button
            class="tool-icon-btn"
            aria-label="Brush tool"
            class:active={activeTool === 'brush'}
            onclick={() => toggleRefineTool('brush')}
            use:tooltip={'Brush tool (click again for Pan) · B'}
          >
            <Paintbrush size={13} />
          </button>
          <button
            class="tool-icon-btn"
            aria-label="Magic Wand tool"
            class:active={activeTool === 'wand'}
            onclick={() => toggleRefineTool('wand')}
            use:tooltip={'Magic Wand (click or drag for live tolerance) · W'}
          >
            <WandSparkles size={13} />
          </button>
          <button
            class="tool-icon-btn"
            aria-label="Quick Selection tool"
            class:active={activeTool === 'quick'}
            onclick={() => toggleRefineTool('quick')}
            use:tooltip={'Quick Selection edge-snapping brush · Q'}
          >
            <Sparkles size={13} />
          </button>
          <button
            class="tool-icon-btn"
            aria-label="Object Selection tool"
            class:active={activeTool === 'object'}
            onclick={() => toggleRefineTool('object')}
            use:tooltip={'Object Selection (Box / Lasso GrabCut or AI Re-Cut) · O'}
          >
            <BoxSelect size={13} />
          </button>
          <button
            class="tool-icon-btn"
            aria-label="Soften Edge Brush"
            class:active={activeTool === 'soften'}
            onclick={() => toggleRefineTool('soften')}
            use:tooltip={'Soften Edge Brush: smooth crisp Magic Wand cuts while keeping interior bit-exact · U'}
          >
            <Droplets size={13} />
          </button>
          <button
            class="tool-icon-btn"
            aria-label="Refine Edge Hair Brush"
            class:active={activeTool === 'refineEdge'}
            onclick={() => toggleRefineTool('refineEdge')}
            use:tooltip={'Refine Edge Brush: local hair matting for dark rims & flyaway strands · G'}
          >
            <Feather size={13} />
          </button>
          <button
            class="tool-icon-btn"
            aria-label="Defringe Brush"
            class:active={activeTool === 'defringe'}
            onclick={() => toggleRefineTool('defringe')}
            use:tooltip={'Defringe Brush: erase stubborn dark/colored BG spill around hair · D'}
          >
            <Contrast size={13} />
          </button>

          {#if isKeepEraseTool}
            <button
              class="action-pill {effectiveAction}"
              onclick={() => (toolAction = toolAction === 'keep' ? 'erase' : 'keep')}
              use:tooltip={'Toggle Keep Subject (green) vs Erase BG (red) · Hold Alt to flip temporarily'}
            >
              {#if effectiveAction === 'keep'}
                <Paintbrush size={11} /> Keep
              {:else}
                <Eraser size={11} /> Erase
              {/if}
            </button>
          {/if}

          <div class="divider"></div>

          <button
            aria-label="Undo manual edit"
            disabled={busy || !undo.canUndo}
            onclick={onundo}
            use:tooltip={undo.undoLabel ? `Undo ${undo.undoLabel} · Ctrl+Z` : 'Undo · Ctrl+Z'}
          >
            <Undo2 size={13} />
          </button>
          <button
            aria-label="Redo manual edit"
            disabled={busy || !undo.canRedo}
            onclick={onredo}
            use:tooltip={undo.redoLabel ? `Redo ${undo.redoLabel} · Ctrl+Y` : 'Redo · Ctrl+Y'}
          >
            <Redo2 size={13} />
          </button>
        {:else}
          <button
            class="refine-launch-btn"
            onclick={onenterrefine}
            use:tooltip={'Open Refine Studio for manual Brush, Magic Wand, Quick Select, Object Selection & Undo · R'}
          >
            <WandSparkles size={13} /> Refine Studio
          </button>
        {/if}

        <div class="divider"></div>
      {/if}

      <button aria-label="Zoom out" onclick={() => stepZoom(1 / 1.25)} use:tooltip={'Zoom out'}>
        <ZoomOut size={13} />
      </button>
      <button
        style="min-width: 46px; font-variant-numeric: tabular-nums;"
        onclick={fitView}
        use:tooltip={'Current pixel zoom · Click to fit image cleanly in viewport (Ctrl+0)'}
      >
        {Math.round(scale * 100)}%
      </button>
      <button aria-label="Zoom in" onclick={() => stepZoom(1.25)} use:tooltip={'Zoom in'}>
        <ZoomIn size={13} />
      </button>
      <button aria-label="Actual size 100%" onclick={actualSizeView} use:tooltip={'View 100% 1:1 native pixels · Ctrl+1'}>
        <Maximize2 size={13} /> 1:1
      </button>

      {#if inspectorCollapsed}
        <div class="divider"></div>
        {#if item.hasCutout && mode !== 'metadataOnly'}
          <button aria-label="Copy PNG" onclick={oncopy} use:tooltip={'Copy lossless transparent PNG · Ctrl+C'}>
            <Copy size={13} />
          </button>
        {/if}
        <button aria-label="Save" onclick={onsave} use:tooltip={'Quick Save · Ctrl+S'}>
          <Save size={13} /> Save
        </button>
      {/if}
    </div>
  {/if}
</section>

<style>
  .drop-subtitle {
    font-size: 12.5px;
    line-height: 1.75;
    color: var(--muted);
    margin: 12px 0 20px;
  }
  .image-frame {
    position: relative;
    flex-shrink: 0;
    box-shadow: 0 12px 44px #0006;
    border-radius: 4px;
    overflow: hidden;
  }
  .image-frame.pixelated .layer-img {
    image-rendering: pixelated;
  }
  .layer-img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: fill;
    user-select: none;
  }
  .wand-overlay {
    pointer-events: none;
    z-index: 6;
  }
  .ruby-overlay {
    position: absolute;
    inset: 0;
    background: rgba(255, 45, 130, 0.52);
    pointer-events: none;
    -webkit-mask-size: 100% 100%;
    mask-size: 100% 100%;
  }
  .split-before {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }
  .split-handle {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 2px;
    background: var(--accent);
    box-shadow: 0 0 10px var(--accent-glow);
    pointer-events: none;
    transform: translateX(-1px);
  }
  .split-handle span {
    position: absolute;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    width: 26px;
    height: 26px;
    border-radius: 50%;
    background: var(--accent);
    color: var(--accent-ink);
    display: grid;
    place-items: center;
    font-size: 12px;
    font-weight: 800;
    box-shadow: 0 4px 12px #0008;
  }
  .stroke-canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
    z-index: 5;
  }
  .crop-guide-box {
    position: absolute;
    border: 1.5px dashed color-mix(in srgb, var(--accent) 80%, white);
    box-shadow: 0 0 0 9999px rgba(0, 0, 0, 0.16);
    pointer-events: none;
    z-index: 4;
  }
  .crop-guide-box span {
    position: absolute;
    top: 4px;
    left: 6px;
    font-size: 9.5px;
    font-weight: 700;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    padding: 1px 5px;
    border-radius: 4px;
    background: rgba(0, 0, 0, 0.65);
    color: #fff;
  }
  .marquee-box {
    position: absolute;
    border: 2px dashed;
    pointer-events: none;
    z-index: 7;
  }
  .marquee-box.keep {
    border-color: var(--ok);
    background: color-mix(in srgb, var(--ok) 14%, transparent);
  }
  .marquee-box.erase {
    border-color: var(--danger);
    background: color-mix(in srgb, var(--danger) 14%, transparent);
  }
  .lasso-svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
    z-index: 7;
  }
  .lasso-svg polygon {
    stroke-width: 3;
    stroke-dasharray: 10 6;
    vector-effect: non-scaling-stroke;
  }
  .lasso-svg.keep polygon {
    stroke: var(--ok);
    fill: color-mix(in srgb, var(--ok) 15%, transparent);
  }
  .lasso-svg.erase polygon {
    stroke: var(--danger);
    fill: color-mix(in srgb, var(--danger) 15%, transparent);
  }
  .wand-hud {
    position: absolute;
    z-index: 16;
    padding: 4px 9px;
    border-radius: 7px;
    background: color-mix(in srgb, var(--surface) 94%, transparent);
    border: 1px solid var(--accent);
    color: var(--text);
    font-size: 11px;
    box-shadow: var(--shadow);
    pointer-events: none;
    white-space: nowrap;
  }
  .wand-hud b {
    color: var(--accent);
    font-variant-numeric: tabular-nums;
  }
  .brush-cursor {
    position: absolute;
    transform: translate(-50%, -50%);
    border-radius: 50%;
    border: 2px solid;
    pointer-events: none;
    z-index: 12;
  }
  .brush-cursor.keep {
    border-color: var(--ok);
    background: color-mix(in srgb, var(--ok) 15%, transparent);
  }
  .brush-cursor.erase {
    border-color: var(--danger);
    background: color-mix(in srgb, var(--danger) 15%, transparent);
  }
  .brush-cursor.soften {
    border-color: #38bdf8;
    background: rgba(56, 189, 248, 0.14);
  }
  .brush-cursor.refineEdge {
    border-color: #c084fc;
    background: rgba(192, 132, 252, 0.14);
  }
  .brush-cursor.defringe {
    border-color: #f472b6;
    background: rgba(244, 114, 182, 0.14);
  }
  .loupe-lens {
    position: absolute;
    width: 144px;
    height: 144px;
    border-radius: 50%;
    border: 2px solid var(--accent);
    box-shadow: 0 10px 28px #000a, 0 0 18px var(--accent-glow);
    overflow: hidden;
    pointer-events: none;
    z-index: 15;
  }
  .loupe-img {
    width: 100%;
    height: 100%;
    background-repeat: no-repeat;
  }
  .loupe-tag {
    position: absolute;
    bottom: 6px;
    left: 50%;
    transform: translateX(-50%);
    padding: 1px 6px;
    border-radius: 999px;
    background: #000b;
    color: #fff;
    font-size: 9.5px;
    font-weight: 700;
  }
  .stage-busy {
    position: absolute;
    inset: 0;
    z-index: 25;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    background: rgba(8, 10, 18, 0.56);
    backdrop-filter: blur(4px);
    color: var(--text);
    font-size: 13px;
    font-weight: 600;
  }
  :global(.spin) {
    animation: spin 1s linear infinite;
  }
</style>
