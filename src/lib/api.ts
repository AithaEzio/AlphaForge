import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import {
  mergeSettings,
  type AppSettings,
  type BatchProgressEvent,
  type BootstrapPayload,
  type BrushStroke,
  type ComponentStatus,
  type DefringeBrushParams,
  type DownloadProgressEvent,
  type EngineRuntimeSnapshot,
  type ExportSettings,
  type FramingSettings,
  type LoadedImageSummary,
  type MagicWandParams,
  type ModelId,
  type ObjectPickMode,
  type ObjectSelectParams,
  type OpenSessionResult,
  type OperationMode,
  type ProcessResult,
  type QuickSelectParams,
  type RefineEdgeParams,
  type RefinementSettings,
  type SaveResult,
  type SessionSummary,
  type SoftenEdgeParams,
} from './types';

export const desktop = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export function thumbUrl(id: string): string {
  return `http://alphaforge.localhost/thumb/${encodeURIComponent(id)}`;
}

export function sessionThumbUrl(id: string, updatedMs: number): string {
  return `http://alphaforge.localhost/session_thumb/${encodeURIComponent(id)}?t=${updatedMs}`;
}

export function previewUrl(
  kind: 'original' | 'original_cropped' | 'cutout' | 'mask' | 'audit',
  id: string,
  revision: number
): string {
  return `http://alphaforge.localhost/preview/${kind}/${encodeURIComponent(id)}?r=${revision}`;
}

export async function getBootstrap(): Promise<BootstrapPayload> {
  if (!desktop) {
    let saved = mergeSettings();
    try {
      const raw = localStorage.getItem('alphaforge-dev-settings');
      if (raw) saved = mergeSettings(JSON.parse(raw));
    } catch {
      // ignore invalid preview storage
    }
    return {
      settings: saved,
      gpus: [{ index: 0, name: 'Preview Mode GPU', vendor: 'NVIDIA', vendorId: 0x10de, vramMb: 16384, isDiscrete: true }],
      engine: {
        activeModel: saved.activeModel,
        loadedModel: null,
        runtimeInstalled: false,
        modelInstalled: false,
        loaded: false,
        device: null,
        fallbackReason: null,
        runtimePath: 'runtime/onnxruntime/onnxruntime.dll',
        modelPath: 'models/BEN3+ToonOut',
        lastInferenceMs: null,
        lastLoadMs: null,
        models: [
          {
            id: 'hybrid',
            name: 'Hybrid Fuse (BEN3 + ToonOut)',
            shortName: 'Hybrid Fuse',
            runtimeId: 'both',
            componentId: 'hybrid',
            runtimeInstalled: false,
            modelInstalled: false,
            ready: false,
            recommended: true,
            description: 'Default topology-gated consensus combining BEN3 pocket removal with ToonOut anime lineart',
            sizeMb: 832,
            license: 'MIT + DINOv3',
          },
          {
            id: 'ben3-fp32',
            name: 'BEN3 Selected-Head (FP32)',
            shortName: 'BEN3 FP32',
            runtimeId: 'onnxruntime-dml',
            componentId: 'ben3-fp32',
            runtimeInstalled: false,
            modelInstalled: false,
            ready: false,
            recommended: false,
            description: 'DINOv3-B/16 selected-head matting model (best standalone accuracy & fine hair details)',
            sizeMb: 412,
            license: 'MIT + DINOv3',
          },
          {
            id: 'toonout',
            name: 'ToonOut (BiRefNet F16)',
            shortName: 'ToonOut',
            runtimeId: 'visioncpp',
            componentId: 'toonout',
            runtimeInstalled: false,
            modelInstalled: false,
            ready: false,
            recommended: false,
            description: 'Classic 2D anime lineart specialist via Vulkan GGUF runtime',
            sizeMb: 420,
            license: 'MIT',
          },
        ],
      },
      components: [],
      history: [],
      portableRoot: '.',
    };
  }
  return invoke<BootstrapPayload>('get_bootstrap');
}

export async function saveSettings(settings: AppSettings): Promise<AppSettings> {
  if (!desktop) {
    try {
      localStorage.setItem('alphaforge-dev-settings', JSON.stringify(settings));
    } catch {
      // ignore
    }
    return settings;
  }
  return invoke<AppSettings>('save_settings', { settings });
}

export async function getEngineStatus(): Promise<[EngineRuntimeSnapshot, ComponentStatus[]]> {
  return invoke('engine_status');
}

export async function loadEngine(modelId?: ModelId): Promise<EngineRuntimeSnapshot> {
  return invoke('engine_load', { modelId: modelId ?? null });
}

export async function unloadEngine(): Promise<EngineRuntimeSnapshot> {
  return invoke('engine_unload');
}

export async function pauseEngineDownload(): Promise<void> {
  return invoke('engine_pause_download');
}

export async function installEngineComponent(
  componentId: string,
  localImportPath?: string
): Promise<[EngineRuntimeSnapshot, ComponentStatus[]]> {
  return invoke('engine_install_component', {
    componentId,
    localImportPath: localImportPath ?? null,
  });
}

export async function pickImages(): Promise<string[] | null> {
  if (!desktop) return null;
  const chosen = await openDialog({
    multiple: true,
    title: 'Open PNG, JPG, WebP, BMP, or TIFF images',
    filters: [
      {
        name: 'Images (.png, .jpg, .webp, .bmp, .tif)',
        extensions: ['png', 'jpg', 'jpeg', 'webp', 'bmp', 'tif', 'tiff'],
      },
    ],
  });
  if (!chosen) return null;
  return Array.isArray(chosen) ? chosen : [chosen];
}

export async function pickFolder(title = 'Select image folder'): Promise<string | null> {
  if (!desktop) return null;
  const chosen = await openDialog({ directory: true, multiple: false, title });
  return typeof chosen === 'string' ? chosen : null;
}

export async function pickComponentFile(filename: string): Promise<string | null> {
  if (!desktop) return null;
  const lower = filename.toLowerCase();
  const ext = lower.endsWith('.onnx')
    ? ['onnx']
    : lower.endsWith('.nupkg')
      ? ['nupkg', 'zip']
      : lower.endsWith('.zip')
        ? ['zip']
        : ['gguf'];
  const chosen = await openDialog({
    multiple: false,
    title: `Import ${filename}`,
    filters: [{ name: filename, extensions: ext }],
  });
  return typeof chosen === 'string' ? chosen : null;
}

export async function pickSavePath(defaultName: string, extension: string): Promise<string | null> {
  if (!desktop) return null;
  const chosen = await saveDialog({
    defaultPath: `${defaultName}.${extension}`,
    filters: [{ name: extension.toUpperCase(), extensions: [extension] }],
  });
  return typeof chosen === 'string' ? chosen : null;
}

export async function importPaths(paths: string[], replaceQueue = false): Promise<LoadedImageSummary[]> {
  return invoke('import_paths', { paths, replaceQueue });
}

export async function pasteClipboard(): Promise<LoadedImageSummary[]> {
  return invoke('paste_from_clipboard');
}

export async function removeQueueItem(itemId: string): Promise<LoadedImageSummary[]> {
  return invoke('remove_queue_item', { itemId });
}

export async function clearQueue(): Promise<void> {
  return invoke('clear_queue');
}

export async function selectItem(itemId: string): Promise<LoadedImageSummary> {
  return invoke('select_item', { itemId });
}

export async function processActive(
  itemId: string,
  refinement: RefinementSettings,
  framing: FramingSettings,
  refineStudio = false
): Promise<ProcessResult> {
  return invoke('process_active', { itemId, refinement, framing, refineStudio });
}

export async function updatePreview(
  itemId: string,
  refinement: RefinementSettings,
  framing: FramingSettings,
  refineStudio = false
): Promise<ProcessResult> {
  return invoke('update_preview', { itemId, refinement, framing, refineStudio });
}

export async function applyBrushStroke(
  itemId: string,
  stroke: BrushStroke,
  refinement: RefinementSettings,
  framing: FramingSettings,
  refineStudio = true
): Promise<ProcessResult> {
  return invoke('apply_brush_stroke', { itemId, stroke, refinement, framing, refineStudio });
}

export async function undoMaskEdit(
  itemId: string,
  refinement: RefinementSettings,
  framing: FramingSettings,
  refineStudio = true
): Promise<ProcessResult> {
  return invoke('undo_mask_edit', { itemId, refinement, framing, refineStudio });
}

export async function redoMaskEdit(
  itemId: string,
  refinement: RefinementSettings,
  framing: FramingSettings,
  refineStudio = true
): Promise<ProcessResult> {
  return invoke('redo_mask_edit', { itemId, refinement, framing, refineStudio });
}

export async function previewMagicWand(
  itemId: string,
  params: MagicWandParams,
  refinement: RefinementSettings
): Promise<string> {
  return invoke('preview_magic_wand', { itemId, params, refinement });
}

export async function applyMagicWand(
  itemId: string,
  params: MagicWandParams,
  refinement: RefinementSettings,
  framing: FramingSettings,
  refineStudio = true
): Promise<ProcessResult> {
  return invoke('apply_magic_wand', { itemId, params, refinement, framing, refineStudio });
}

export async function applyQuickSelect(
  itemId: string,
  params: QuickSelectParams,
  refinement: RefinementSettings,
  framing: FramingSettings,
  refineStudio = true
): Promise<ProcessResult> {
  return invoke('apply_quick_select', { itemId, params, refinement, framing, refineStudio });
}

export async function applyObjectSelect(
  itemId: string,
  params: ObjectSelectParams,
  refinement: RefinementSettings,
  framing: FramingSettings,
  refineStudio = true
): Promise<ProcessResult> {
  return invoke('apply_object_select', { itemId, params, refinement, framing, refineStudio });
}

export async function applyPickObject(
  itemId: string,
  normX: number,
  normY: number,
  mode: ObjectPickMode,
  refinement: RefinementSettings,
  framing: FramingSettings,
  refineStudio = true
): Promise<ProcessResult> {
  return invoke('apply_pick_object', {
    itemId,
    normX,
    normY,
    mode,
    refinement,
    framing,
    refineStudio,
  });
}

export async function applyKeepMainSubject(
  itemId: string,
  refinement: RefinementSettings,
  framing: FramingSettings,
  refineStudio = true
): Promise<ProcessResult> {
  return invoke('apply_keep_main_subject', { itemId, refinement, framing, refineStudio });
}

export async function applyEraseBgColor(
  itemId: string,
  hexColor: string,
  tolerance: number,
  edgeOnly: boolean,
  refinement: RefinementSettings,
  framing: FramingSettings,
  refineStudio = true
): Promise<ProcessResult> {
  return invoke('apply_erase_bg_color', {
    itemId,
    hexColor,
    tolerance,
    edgeOnly,
    refinement,
    framing,
    refineStudio,
  });
}

export async function applySoftenEdge(
  itemId: string,
  params: SoftenEdgeParams,
  refinement: RefinementSettings,
  framing: FramingSettings,
  refineStudio = true
): Promise<ProcessResult> {
  return invoke('apply_soften_edge', { itemId, params, refinement, framing, refineStudio });
}

export async function applyRefineEdge(
  itemId: string,
  params: RefineEdgeParams,
  refinement: RefinementSettings,
  framing: FramingSettings,
  refineStudio = true
): Promise<ProcessResult> {
  return invoke('apply_refine_edge', { itemId, params, refinement, framing, refineStudio });
}

export async function applyDefringeBrush(
  itemId: string,
  params: DefringeBrushParams,
  refinement: RefinementSettings,
  framing: FramingSettings,
  refineStudio = true
): Promise<ProcessResult> {
  return invoke('apply_defringe_brush', { itemId, params, refinement, framing, refineStudio });
}

export async function applySoftenCutEdges(
  itemId: string,
  refinement: RefinementSettings,
  framing: FramingSettings,
  refineStudio = true
): Promise<ProcessResult> {
  return invoke('apply_soften_cut_edges', { itemId, refinement, framing, refineStudio });
}

export async function enterRefineStudio(
  itemId: string,
  refinement: RefinementSettings,
  framing: FramingSettings
): Promise<ProcessResult> {
  return invoke('enter_refine_studio', { itemId, refinement, framing });
}

export async function applyRefineStudio(
  itemId: string,
  refinement: RefinementSettings,
  framing: FramingSettings
): Promise<ProcessResult> {
  return invoke('apply_refine_studio', { itemId, refinement, framing });
}

export async function discardRefineStudio(
  itemId: string,
  refinement: RefinementSettings,
  framing: FramingSettings
): Promise<ProcessResult> {
  return invoke('discard_refine_studio', { itemId, refinement, framing });
}

export async function openSession(sessionId: string): Promise<OpenSessionResult> {
  return invoke('open_session', { sessionId });
}

export async function resetBrush(
  itemId: string,
  refinement: RefinementSettings,
  framing: FramingSettings,
  refineStudio = true
): Promise<ProcessResult> {
  return invoke('reset_brush', { itemId, refinement, framing, refineStudio });
}

export async function exportActive(
  itemId: string,
  mode: OperationMode,
  exportSettings: ExportSettings,
  explicitPath?: string
): Promise<SaveResult> {
  return invoke('export_active', {
    itemId,
    mode,
    export: exportSettings,
    explicitPath: explicitPath ?? null,
  });
}

export async function copyActiveToClipboard(itemId: string): Promise<void> {
  return invoke('copy_active_to_clipboard', { itemId });
}

export async function startBatch(onlyFailed = false): Promise<BatchProgressEvent> {
  return invoke('start_batch', { onlyFailed });
}

export async function pauseBatch(paused: boolean): Promise<void> {
  return invoke('batch_pause', { paused });
}

export async function cancelBatch(): Promise<void> {
  return invoke('batch_cancel');
}

export async function getHistory(): Promise<SessionSummary[]> {
  return invoke('get_history');
}

export async function deleteHistoryItem(id: string): Promise<SessionSummary[]> {
  return invoke('delete_history_item', { id });
}

export async function revealPath(path: string): Promise<void> {
  return invoke('reveal_path', { path });
}

export async function openFolderPath(path: string): Promise<void> {
  return invoke('open_folder_path', { path });
}

export async function openExternal(url: string): Promise<void> {
  return invoke('open_external', { url });
}

export async function onDownloadProgress(
  handler: (event: DownloadProgressEvent) => void
): Promise<UnlistenFn> {
  if (!desktop) return () => {};
  return listen<DownloadProgressEvent>('engine-download', (e) => handler(e.payload));
}

export async function onBatchProgress(
  handler: (event: BatchProgressEvent) => void
): Promise<UnlistenFn> {
  if (!desktop) return () => {};
  return listen<BatchProgressEvent>('batch-progress', (e) => handler(e.payload));
}

export async function onEngineState(
  handler: (snapshot: EngineRuntimeSnapshot) => void
): Promise<UnlistenFn> {
  if (!desktop) return () => {};
  return listen<EngineRuntimeSnapshot>('engine-state', (e) => handler(e.payload));
}

export async function onPreviewRefreshed(
  handler: (item: LoadedImageSummary) => void
): Promise<UnlistenFn> {
  if (!desktop) return () => {};
  return listen<LoadedImageSummary>('preview-refreshed', (e) => handler(e.payload));
}

export async function onFileDrop(handler: (paths: string[]) => void): Promise<UnlistenFn> {
  if (!desktop) return () => {};
  return listen<{ paths?: string[] }>('tauri://drag-drop', (e) => {
    if (Array.isArray(e.payload?.paths) && e.payload.paths.length > 0) {
      handler(e.payload.paths);
    }
  });
}
