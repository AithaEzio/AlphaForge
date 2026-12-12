export type Theme = 'dark' | 'neon' | 'light';
export type MotionPreference = 'auto' | 'reduced';
export type PreviewQuality = 'native' | 'balanced' | 'fast';
export type OperationMode = 'removeBg' | 'bgAndStripMeta' | 'metadataOnly';
export type DevicePreference = 'auto' | 'gpu' | 'cpu';
export type ModelId = 'hybrid' | 'ben3-fp32' | 'toonout';
export type InferenceQuality = 'standard' | 'hd-auto-tile' | 'ultra-tile';
export type EdgePresetId = 'animeRender' | 'fineHair' | 'crispCel' | 'rawModel';
export type ExportFormat = 'png' | 'webp' | 'jpg' | 'psd';
export type PngCompression = 'fast' | 'smallest';
export type AspectMode = 'stretch' | 'letterbox';
export type BackgroundKind = 'transparent' | 'solid' | 'blur';
export type MarginUnit = 'px' | 'percent';
export type BackdropMode =
  | 'checkerDark'
  | 'checkerLight'
  | 'black'
  | 'white'
  | 'green'
  | 'custom'
  | 'maskGray'
  | 'maskRuby'
  | 'edgeAudit';
export type CompareMode = 'result' | 'split' | 'original';
export type SelectionTool =
  | 'pan'
  | 'brush'
  | 'wand'
  | 'quick'
  | 'object'
  | 'soften'
  | 'refineEdge'
  | 'defringe';
export type ToolAction = 'keep' | 'erase';
export type ObjectShape = 'click' | 'box' | 'lasso';
export type ObjectSolver = 'grabcut' | 'ai';
export type ObjectPickMode = 'keepOnly' | 'addFromBase' | 'remove';
export type DefringeSampleMode = 'auto' | 'seed' | 'swatch';

export interface CropRect {
  minX: number;
  minY: number;
  cropW: number;
  cropH: number;
  pad: number;
}

export interface UndoState {
  canUndo: boolean;
  canRedo: boolean;
  undoCount: number;
  redoCount: number;
  undoLabel: string | null;
  redoLabel: string | null;
}

export interface RefinementSettings {
  defringeEnabled: boolean;
  defringeStrength: number;
  haloKiller: number;
  smartChoke: number;
  cleanHaze: number;
  removeIslands: number;
  guidedUpsample: boolean;
  edgeReconstruct: number;
  detailPreserve: number;
  antiJag: number;
  cutoutStrength: number;
  inferenceQuality: InferenceQuality;
  flipEnsemble: boolean;
  shiftEdge: number;
  feather: number;
  smooth: number;
  contrast: number;
  aspectMode: AspectMode;
}

export interface FramingSettings {
  autoCrop: boolean;
  margin: number;
  marginUnit: MarginUnit;
  background: BackgroundKind;
  backgroundColor: string;
  blurRadius: number;
  outlineWidth: number;
  outlineColor: string;
}

export interface ExportSettings {
  format: ExportFormat;
  pngCompression: PngCompression;
  jpgQuality: number;
  alsoSaveMask: boolean;
  namingTemplate: string;
  metadataOnlyTemplate: string;
  keepColorProfile: boolean;
  stripMetadata: boolean;
  outputDir: string;
  mirrorSubfolders: boolean;
  allowOverwrite: boolean;
}

export interface AppSettings {
  theme: Theme;
  motion: MotionPreference;
  showCurtain: boolean;
  onboarded: boolean;
  autoCloseNotices: boolean;
  noticeDurationSecs: number;
  previewQuality: PreviewQuality;
  mode: OperationMode;
  activeModel: ModelId;
  device: DevicePreference;
  idleUnloadSecs: number;
  refinement: RefinementSettings;
  framing: FramingSettings;
  export: ExportSettings;
}

export interface GpuInfo {
  index: number;
  name: string;
  vendor: string;
  vendorId: number;
  vramMb: number;
  isDiscrete: boolean;
}

export interface ActiveDeviceInfo {
  backend: string;
  name: string;
  description: string;
  isGpu: boolean;
}

export interface ModelStatus {
  id: ModelId;
  name: string;
  shortName: string;
  runtimeId: string;
  componentId: string;
  runtimeInstalled: boolean;
  modelInstalled: boolean;
  ready: boolean;
  recommended: boolean;
  description: string;
  sizeMb: number;
  license: string;
}

export interface EngineRuntimeSnapshot {
  activeModel: ModelId;
  loadedModel: ModelId | null;
  runtimeInstalled: boolean;
  modelInstalled: boolean;
  loaded: boolean;
  device: ActiveDeviceInfo | null;
  fallbackReason: string | null;
  runtimePath: string;
  modelPath: string;
  lastInferenceMs: number | null;
  lastLoadMs: number | null;
  models: ModelStatus[];
}

export interface ComponentSpec {
  id: string;
  name: string;
  description: string;
  filename: string;
  size: number;
  sha256: string;
  url: string;
  homepage: string;
  license: string;
  kind: string;
}

export interface ComponentStatus {
  spec: ComponentSpec;
  installed: boolean;
  partialBytes: number;
  location: string;
}

export interface DownloadProgressEvent {
  componentId: string;
  phase: 'downloading' | 'verifying' | 'extracting' | 'done' | 'error';
  received: number;
  total: number;
  bytesPerSec: number;
  message: string;
}

export interface MetadataEntry {
  chunkType: string;
  key: string;
  preview: string;
  byteLen: number;
  isAiGeneration: boolean;
}

export interface MetadataReport {
  format: string;
  sourceTag: string | null;
  hasAiMetadata: boolean;
  hasAnyMetadata: boolean;
  hasColorProfile: boolean;
  totalMetadataBytes: number;
  entries: MetadataEntry[];
}

export interface LoadedImageSummary {
  id: string;
  name: string;
  path: string;
  width: number;
  height: number;
  outputWidth: number | null;
  outputHeight: number | null;
  cropRect: CropRect | null;
  bgSwatches: string[];
  undoState: UndoState;
  fileBytes: number;
  metadata: MetadataReport;
  hasCutout: boolean;
  status: 'queued' | 'processing' | 'done' | 'edited' | 'failed';
  outputPath: string | null;
  error: string | null;
  relativeSubdir: string | null;
  inferenceMs: number | null;
  modelUsed?: string | null;
  revision: number;
}

export interface SessionSummary {
  id: string;
  name: string;
  sourcePath: string;
  outputPath: string | null;
  mode: OperationMode;
  format: string;
  width: number;
  height: number;
  outputWidth: number | null;
  outputHeight: number | null;
  hasCutout: boolean;
  manualEditCount: number;
  metadataStripped: boolean;
  inferenceMs: number | null;
  modelId?: string | null;
  hasThumb: boolean;
  createdMs: number;
  updatedMs: number;
}

export type HistoryItem = SessionSummary;

export interface OpenSessionResult {
  queue: LoadedImageSummary[];
  activeId: string;
  settings: AppSettings;
}

export interface BootstrapPayload {
  settings: AppSettings;
  gpus: GpuInfo[];
  engine: EngineRuntimeSnapshot;
  components: ComponentStatus[];
  history: SessionSummary[];
  portableRoot: string;
}

export interface ProcessResult {
  item: LoadedImageSummary;
  inferenceMs: number | null;
  deviceLabel: string | null;
  outputWidth: number;
  outputHeight: number;
}

export interface SaveResult {
  outputPath: string;
  maskPath: string | null;
  bytesWritten: number;
  chunksStripped: number | null;
}

export interface BatchProgressEvent {
  itemId: string;
  itemName: string;
  status: string;
  completed: number;
  total: number;
  failed: number;
  elapsedMs: number;
  etaMs: number | null;
  outputPath: string | null;
  error: string | null;
  inferenceMs: number | null;
  paused: boolean;
  finished: boolean;
}

export interface BrushStroke {
  tool: ToolAction;
  points: [number, number][];
  radiusPx: number;
  hardness: number;
  opacity: number;
}

export interface MagicWandParams {
  tool: ToolAction;
  x: number;
  y: number;
  tolerance: number;
  contiguous: boolean;
  antiAlias: boolean;
  respectCutout: boolean;
  sampleAvg: boolean;
  expandPx: number;
  featherPx: number;
  smartUnmix: boolean;
}

export interface SoftenEdgeParams {
  points: [number, number][];
  radiusPx: number;
  softnessPx: number;
  strength: number;
  hardness: number;
  edgeOnly: boolean;
  smoothStaircase: boolean;
}

export interface RefineEdgeParams {
  points: [number, number][];
  radiusPx: number;
  strength: number;
  searchRadius: number;
  protectInk: boolean;
}

export interface DefringeBrushParams {
  points: [number, number][];
  radiusPx: number;
  strength: number;
  sampleMode: DefringeSampleMode;
  targetHex: string | null;
  discontiguous: boolean;
  protectInk: boolean;
}

export interface QuickSelectParams {
  tool: ToolAction;
  points: [number, number][];
  radiusPx: number;
  edgeSnap: number;
  autoEnhance: boolean;
}

export interface ObjectSelectParams {
  tool: ToolAction;
  shape: ObjectShape;
  solver: ObjectSolver;
  boxRect: [number, number, number, number] | null;
  lassoPoints: [number, number][];
}

export function emptyUndoState(): UndoState {
  return {
    canUndo: false,
    canRedo: false,
    undoCount: 0,
    redoCount: 0,
    undoLabel: null,
    redoLabel: null,
  };
}

export const EDGE_PRESETS: Record<
  EdgePresetId,
  {
    label: string;
    hint: string;
    patch: Partial<RefinementSettings>;
  }
> = {
  animeRender: {
    label: 'Anime Render',
    hint: 'Balanced Stage-2 reconstruction for glossy anime illustrations & 3D renders',
    patch: {
      defringeEnabled: true,
      defringeStrength: 0.85,
      haloKiller: 0.45,
      smartChoke: 0,
      cleanHaze: 0.04,
      removeIslands: 0.3,
      edgeReconstruct: 0.7,
      detailPreserve: 0.75,
      antiJag: 0.55,
      cutoutStrength: 0,
      shiftEdge: 0,
      feather: 0,
      smooth: 0,
      contrast: 0,
    },
  },
  fineHair: {
    label: 'Fine Hair',
    hint: 'Protects delicate 1-4px stray strands, ribbons, and soft backlit hair tips',
    patch: {
      defringeEnabled: true,
      defringeStrength: 0.9,
      haloKiller: 0.5,
      smartChoke: 0,
      cleanHaze: 0.02,
      removeIslands: 0.15,
      edgeReconstruct: 0.85,
      detailPreserve: 0.95,
      antiJag: 0.4,
      cutoutStrength: -18,
      shiftEdge: 0,
      feather: 0,
      smooth: 0,
      contrast: -0.05,
    },
  },
  crispCel: {
    label: 'Crisp Cel',
    hint: 'Razor-clean smooth cel-shaded vector contours with zero outer ghost haze',
    patch: {
      defringeEnabled: true,
      defringeStrength: 0.85,
      haloKiller: 0.55,
      smartChoke: 0.15,
      cleanHaze: 0.07,
      removeIslands: 0.45,
      edgeReconstruct: 0.65,
      detailPreserve: 0.55,
      antiJag: 0.75,
      cutoutStrength: 22,
      shiftEdge: -0.25,
      feather: 0,
      smooth: 0,
      contrast: 0.25,
    },
  },
  rawModel: {
    label: 'Raw Model',
    hint: 'Unfiltered base AI matte with all Stage-2 smoothing and haze cleanup bypassed',
    patch: {
      defringeEnabled: false,
      defringeStrength: 0,
      haloKiller: 0,
      smartChoke: 0,
      cleanHaze: 0,
      removeIslands: 0,
      edgeReconstruct: 0,
      detailPreserve: 0.5,
      antiJag: 0,
      cutoutStrength: 0,
      shiftEdge: 0,
      feather: 0,
      smooth: 0,
      contrast: 0,
    },
  },
};

export function defaultRefinement(): RefinementSettings {
  return {
    defringeEnabled: true,
    defringeStrength: 0.85,
    haloKiller: 0.45,
    smartChoke: 0,
    cleanHaze: 0.04,
    removeIslands: 0.3,
    guidedUpsample: true,
    edgeReconstruct: 0.7,
    detailPreserve: 0.75,
    antiJag: 0.55,
    cutoutStrength: 0,
    inferenceQuality: 'hd-auto-tile',
    flipEnsemble: false,
    shiftEdge: 0,
    feather: 0,
    smooth: 0,
    contrast: 0,
    aspectMode: 'stretch',
  };
}

export function defaultFraming(): FramingSettings {
  return {
    autoCrop: false,
    margin: 0,
    marginUnit: 'px',
    background: 'transparent',
    backgroundColor: '#ffffff',
    blurRadius: 16,
    outlineWidth: 0,
    outlineColor: '#ffffff',
  };
}

export function defaultExport(): ExportSettings {
  return {
    format: 'png',
    pngCompression: 'fast',
    jpgQuality: 95,
    alsoSaveMask: false,
    namingTemplate: '{name}_alpha',
    metadataOnlyTemplate: '{name}_clean',
    keepColorProfile: true,
    stripMetadata: false,
    outputDir: '',
    mirrorSubfolders: true,
    allowOverwrite: false,
  };
}

export function defaultSettings(): AppSettings {
  return {
    theme: 'dark',
    motion: 'auto',
    showCurtain: true,
    onboarded: false,
    autoCloseNotices: true,
    noticeDurationSecs: 10,
    previewQuality: 'native',
    mode: 'removeBg',
    activeModel: 'hybrid',
    device: 'auto',
    idleUnloadSecs: 60,
    refinement: defaultRefinement(),
    framing: defaultFraming(),
    export: defaultExport(),
  };
}

export function mergeSettings(partial?: Partial<AppSettings> | null): AppSettings {
  const base = defaultSettings();
  if (!partial) return base;
  return {
    ...base,
    ...partial,
    refinement: { ...base.refinement, ...(partial.refinement ?? {}) },
    framing: { ...base.framing, ...(partial.framing ?? {}) },
    export: { ...base.export, ...(partial.export ?? {}) },
  };
}

/** True when exporting a transparent cutout to a non-alpha format (.jpg) that will flatten to white BG. */
export function isJpgAlphaWarningActive(
  mode: OperationMode,
  format: ExportFormat,
  background: BackgroundKind
): boolean {
  return mode !== 'metadataOnly' && format === 'jpg' && background === 'transparent';
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function formatMs(ms: number | null | undefined): string {
  if (ms === null || ms === undefined) return '—';
  if (ms < 1000) return `${ms} ms`;
  return `${(ms / 1000).toFixed(2)} s`;
}
