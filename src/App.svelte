<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { ShieldCheck } from 'lucide-svelte';
  import * as api from './lib/api';
  import { appVersion, developmentBuild } from './lib/version';
  import { tooltip } from './lib/tooltip';
  import { handleExternalLink } from './lib/externalLinks';
  import { recordCreation } from './lib/support';
  import { isTypingTarget, nextBackdrop } from './lib/shortcuts';
  import type { EngineLightState } from './lib/components/EngineLight.svelte';
  import {
    defaultSettings,
    emptyUndoState,
    mergeSettings,
    type AppSettings,
    type BackdropMode,
    type BatchProgressEvent,
    type BrushStroke,
    type CompareMode,
    type ComponentStatus,
    type DefringeBrushParams,
    type DefringeSampleMode,
    type DownloadProgressEvent,
    type EngineRuntimeSnapshot,
    type FramingSettings,
    type GpuInfo,
    type LoadedImageSummary,
    type MagicWandParams,
    type ModelId,
    type ObjectPickMode,
    type ObjectSelectParams,
    type ObjectShape,
    type ObjectSolver,
    type OperationMode,
    type QuickSelectParams,
    type RefineEdgeParams,
    type RefinementSettings,
    type SelectionTool,
    type SessionSummary,
    type SoftenEdgeParams,
    type Theme,
    type ToolAction,
  } from './lib/types';

  import Topbar from './lib/components/Topbar.svelte';
  import CanvasStage from './lib/components/CanvasStage.svelte';
  import InspectorPanel from './lib/components/InspectorPanel.svelte';
  import RefinePanel from './lib/components/RefinePanel.svelte';
  import BatchFilmstrip from './lib/components/BatchFilmstrip.svelte';
  import Drawer from './lib/components/Drawer.svelte';
  import SettingsDrawer, { type SettingsTab } from './lib/components/SettingsDrawer.svelte';
  import HelpDrawer from './lib/components/HelpDrawer.svelte';
  import HistoryDrawer from './lib/components/HistoryDrawer.svelte';
  import Curtain from './lib/components/Curtain.svelte';
  import SupportSystem from './lib/components/SupportSystem.svelte';

  let settings = $state<AppSettings>(defaultSettings());
  let gpus = $state<GpuInfo[]>([]);
  let portableRoot = $state('.');
  let engine = $state<EngineRuntimeSnapshot>({
    activeModel: 'hybrid',
    loadedModel: null,
    runtimeInstalled: false,
    modelInstalled: false,
    loaded: false,
    device: null,
    fallbackReason: null,
    runtimePath: '',
    modelPath: '',
    lastInferenceMs: null,
    lastLoadMs: null,
    models: [],
  });
  let components = $state<ComponentStatus[]>([]);
  let history = $state<SessionSummary[]>([]);

  let queue = $state<LoadedImageSummary[]>([]);
  let selectedId = $state<string | null>(null);
  let backdrop = $state<BackdropMode>('checkerDark');
  let customBackdropColor = $state<string>(
    typeof localStorage !== 'undefined'
      ? localStorage.getItem('alphaforge-custom-bg') || '#1e293b'
      : '#1e293b'
  );
  let compare = $state<CompareMode>('result');
  let loupe = $state(false);
  let refineStudio = $state(false);
  let activeTool = $state<SelectionTool>('pan');
  let lastRefineTool = $state<SelectionTool>('brush');
  let toolAction = $state<ToolAction>('erase');
  let altPressed = $state(false);
  let brushSize = $state(28);
  let brushHardness = $state(0.75);
  let brushOpacity = $state(1.0);
  let wandTolerance = $state(24);
  let wandContiguous = $state(true);
  let wandAntiAlias = $state(true);
  let wandRespectCutout = $state(true);
  let wandSampleAvg = $state(true);
  let wandExpand = $state(1.0);
  let wandFeather = $state(1.0);
  let wandSmartUnmix = $state(true);
  let quickEdgeSnap = $state(0.65);
  let quickAutoEnhance = $state(true);
  let objectShape = $state<ObjectShape>('box');
  let objectSolver = $state<ObjectSolver>('grabcut');
  let softenSigma = $state(1.4);
  let softenStrength = $state(0.75);
  let softenHardness = $state(0.5);
  let softenEdgeOnly = $state(true);
  let softenStaircase = $state(false);
  let refineEdgeStrength = $state(0.85);
  let refineEdgeSearchRadius = $state(36);
  let refineEdgeProtectInk = $state(true);
  let defringeBrushStrength = $state(0.8);
  let defringeSampleMode = $state<DefringeSampleMode>('auto');
  let defringeTargetHex = $state<string | null>(null);
  let defringeDiscontiguous = $state(true);
  let defringeProtectInk = $state(true);
  let bgEraserEdgeOnly = $state(true);
  let bgFade = $state(0.25);
  let inspectorCollapsed = $state(false);
  let flashOriginal = $state(false);
  let dragOver = $state(false);

  // Entry snapshot for transactional Refine Studio Apply vs Discard
  let refineEntryRefinement: RefinementSettings | null = null;
  let refineEntryFraming: FramingSettings | null = null;
  let demoEntryUndo: string[] = [];
  let demoEntryRedo: string[] = [];

  // Dev-only demo undo stack for interactive browser verification
  let demoUndoStack = $state<string[]>([]);
  let demoRedoStack = $state<string[]>([]);

  const effectiveAction = $derived<ToolAction>(
    altPressed ? (toolAction === 'keep' ? 'erase' : 'keep') : toolAction
  );

  // Dev-only demo preview URLs (tree-shaken out of production desktop builds)
  let demoOriginalSrc = $state('');
  let demoCutoutSrc = $state('');
  let demoMaskSrc = $state('');

  let busy = $state(false);
  let busyLabel = $state('');
  let batchRunning = $state(false);
  let batchPaused = $state(false);
  let batchProgress = $state<BatchProgressEvent | null>(null);
  let downloading = $state(false);
  let loadingEngine = $state(false);
  let downloadProgress = $state<DownloadProgressEvent | null>(null);

  let drawer = $state<'settings' | 'help' | 'history' | null>(null);
  let settingsTab = $state<SettingsTab>('appearance');
  let drawerReveal = $state(0);
  let curtain = $state(true);
  let workspaceReady = $state(false);
  let visible = $state(true);
  let supportOpen = $state(false);
  let notice = $state('');
  let noticeHovered = $state(false);
  let lastSavedPath = $state<string | null>(null);
  let error = $state('');

  let stageRef: CanvasStage | undefined;
  let previewDebounce: ReturnType<typeof setTimeout> | undefined;
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;
  let unlistenFns: (() => void)[] = [];

  const activeItem = $derived(queue.find((i) => i.id === selectedId) ?? null);
  const activeModelMeta = $derived(
    engine.models.find((m) => m.id === settings.activeModel) ?? null
  );
  const activeModelShort = $derived(
    activeModelMeta?.shortName ??
      (settings.activeModel === 'hybrid'
        ? 'Hybrid Fuse'
        : settings.activeModel === 'ben3-fp32'
          ? 'BEN3 FP32'
          : 'ToonOut')
  );
  const engineReady = $derived(
    activeModelMeta ? activeModelMeta.ready : engine.runtimeInstalled && engine.modelInstalled
  );

  const engineState = $derived<EngineLightState>(
    !workspaceReady
      ? 'checking'
      : busy || batchRunning || downloading || loadingEngine
        ? 'running'
        : engineReady
          ? engine.loaded
            ? 'ready'
            : 'standby'
          : 'attention'
  );

  const engineLabel = $derived(
    !workspaceReady
      ? 'Checking'
      : downloading
        ? 'Downloading'
        : loadingEngine
          ? 'Loading…'
          : busy || batchRunning
            ? 'Processing'
            : engineReady
              ? engine.loaded
                ? `${activeModelShort} · ${engine.device?.backend ?? 'GPU'}`
                : `${activeModelShort} · Unloaded`
              : `Setup ${activeModelShort}`
  );

  const engineHint = $derived(
    !engineReady
      ? `${activeModelShort} engine needs setup. Click to open Settings → Engine.`
      : engine.loaded
        ? `${activeModelShort} is loaded (${engine.device?.backend ?? 'GPU'} · ${engine.device?.name ?? ''}). Click to manage or unload.`
        : `${activeModelShort} is installed and unloaded (0 MB idle VRAM). Reloads automatically on next cutout. Click to manage.`
  );

  $effect(() => {
    try {
      localStorage.setItem('alphaforge-custom-bg', customBackdropColor);
    } catch {
      // ignore storage errors
    }
  });

  // Auto-close info notices cleanly when enabled (pauses while hovered!)
  $effect(() => {
    clearTimeout(noticeTimer);
    if (!notice || !settings.autoCloseNotices || noticeHovered) return;
    const ms = Math.max(2, settings.noticeDurationSecs || 10) * 1000;
    noticeTimer = setTimeout(() => {
      notice = '';
      lastSavedPath = null;
    }, ms);
    return () => clearTimeout(noticeTimer);
  });

  function showNotice(text: string, savedPath: string | null = null) {
    notice = text;
    lastSavedPath = savedPath;
  }

  function dismissNotice() {
    clearTimeout(noticeTimer);
    notice = '';
    lastSavedPath = null;
    noticeHovered = false;
  }

  onMount(async () => {
    try {
      const boot = await api.getBootstrap();
      settings = mergeSettings(boot.settings);
      gpus = boot.gpus;
      engine = boot.engine;
      components = boot.components;
      history = boot.history;
      portableRoot = boot.portableRoot;
      if (!settings.showCurtain) curtain = false;

      // Dev-only interactive preview fixture (?demo=1) using real Ref/Test Image.png
      if (import.meta.env.DEV && !api.desktop && new URLSearchParams(location.search).has('demo')) {
        curtain = false;
        engine = {
          ...engine,
          activeModel: settings.activeModel,
          loadedModel: settings.activeModel,
          runtimeInstalled: true,
          modelInstalled: true,
          loaded: true,
          device: { backend: 'DirectML GPU', name: 'RTX 5070 Ti', description: 'DirectML', isGpu: true },
          models: engine.models.map((m) => ({
            ...m,
            runtimeInstalled: true,
            modelInstalled: true,
            ready: true,
          })),
        };
        demoOriginalSrc = '/__dev_ref_test_image.png';
        demoCutoutSrc = '/__dev_ref_test_cutout.png';
        demoMaskSrc = '/logo.png';
        queue = [
          {
            id: 'demo-1',
            name: 'Test Image.png',
            path: 'Ref/Test Image.png',
            width: 1024,
            height: 1536,
            outputWidth: 1024,
            outputHeight: 1536,
            cropRect: null,
            bgSwatches: ['#0f243b', '#1b3552', '#0b1829'],
            undoState: emptyUndoState(),
            fileBytes: 1_312_723,
            metadata: {
              format: 'png',
              sourceTag: 'ComfyUI · Anima',
              hasAiMetadata: true,
              hasAnyMetadata: true,
              hasColorProfile: true,
              totalMetadataBytes: 3480,
              entries: [
                {
                  chunkType: 'tEXt',
                  key: 'prompt',
                  preview: '{"1":{"class_type":"CircleStoneAnima"}}',
                  byteLen: 1480,
                  isAiGeneration: true,
                },
                {
                  chunkType: 'tEXt',
                  key: 'workflow',
                  preview: '{"nodes":["AnimaLoader","KSampler"]}',
                  byteLen: 2000,
                  isAiGeneration: true,
                },
              ],
            },
            hasCutout: true,
            status: 'done',
            outputPath: null,
            error: null,
            relativeSubdir: null,
            inferenceMs: 184,
            modelUsed: 'Hybrid Fuse (BEN3 + ToonOut)',
            revision: 2,
          },
        ];
        history = [
          {
            id: 'demo-sess-1',
            name: 'Test Image.png',
            sourcePath: 'Ref/Test Image.png',
            outputPath: 'Ref/Test Image_alpha.png',
            mode: 'removeBg',
            format: 'png',
            width: 1024,
            height: 1536,
            outputWidth: 620,
            outputHeight: 1448,
            hasCutout: true,
            manualEditCount: 3,
            metadataStripped: false,
            inferenceMs: 184,
            modelId: 'Hybrid Fuse',
            hasThumb: true,
            createdMs: Date.now() - 180_000,
            updatedMs: Date.now() - 60_000,
          },
          {
            id: 'demo-sess-2',
            name: 'Test Image (Clean Meta).png',
            sourcePath: 'Ref/Test Image.png',
            outputPath: 'Ref/Test Image_clean.png',
            mode: 'metadataOnly',
            format: 'png',
            width: 1024,
            height: 1536,
            outputWidth: 1024,
            outputHeight: 1536,
            hasCutout: false,
            manualEditCount: 0,
            metadataStripped: true,
            inferenceMs: null,
            modelId: null,
            hasThumb: true,
            createdMs: Date.now() - 900_000,
            updatedMs: Date.now() - 900_000,
          },
        ];
        selectedId = 'demo-1';
        showNotice('Demo cutout ready (Test Image.png · 1024x1536) in 184 ms · DirectML + Vulkan (Hybrid Fuse)');
      }
    } catch (e) {
      error = String(e);
    } finally {
      workspaceReady = true;
    }

    unlistenFns.push(
      await api.onDownloadProgress((ev) => {
        downloadProgress = ev;
      }),
      await api.onEngineState((snap) => {
        engine = snap;
      }),
      await api.onPreviewRefreshed((updatedItem) => {
        queue = queue.map((q) => (q.id === updatedItem.id ? updatedItem : q));
      }),
      await api.onBatchProgress((ev) => {
        batchProgress = ev;
        if (ev.itemId) {
          queue = queue.map((item) =>
            item.id === ev.itemId
              ? {
                  ...item,
                  status: ev.status as LoadedImageSummary['status'],
                  outputPath: ev.outputPath ?? item.outputPath,
                  error: ev.error,
                  inferenceMs: ev.inferenceMs ?? item.inferenceMs,
                  hasCutout:
                    ev.status === 'done' && settings.mode !== 'metadataOnly'
                      ? true
                      : item.hasCutout,
                }
              : item
          );
        }
        if (ev.finished) {
          batchRunning = false;
          batchPaused = false;
          void refreshHistory();
          if (ev.completed > ev.failed) {
            recordCreation(`batch-${Date.now()}`, Math.min(10, ev.completed - ev.failed));
          }
          showNotice(
            `Batch finished: ${ev.completed - ev.failed}/${ev.total} succeeded${ev.failed > 0 ? `, ${ev.failed} failed` : ''}.`
          );
        }
      }),
      await api.onFileDrop((paths) => {
        dragOver = false;
        void handleImportPaths(paths);
      })
    );

    const onVisibility = () => (visible = document.visibilityState === 'visible');
    document.addEventListener('visibilitychange', onVisibility);
    unlistenFns.push(() => document.removeEventListener('visibilitychange', onVisibility));
  });

  onDestroy(() => {
    clearTimeout(previewDebounce);
    clearTimeout(noticeTimer);
    for (const u of unlistenFns) u();
  });

  async function persistSettings(next: AppSettings) {
    settings = next;
    try {
      settings = await api.saveSettings(next);
    } catch (e) {
      error = String(e);
    }
  }

  async function refreshHistory() {
    if (api.desktop) {
      try {
        history = await api.getHistory();
      } catch {
        // ignore
      }
    }
  }

  function openSettings(tab: SettingsTab = 'appearance') {
    settingsTab = tab;
    drawer = 'settings';
    drawerReveal++;
  }

  function toggleDrawer(target: 'settings' | 'help' | 'history') {
    if (drawer === target) drawer = null;
    else {
      drawer = target;
      drawerReveal++;
    }
  }

  function cycleTheme() {
    const order: Theme[] = ['dark', 'neon', 'light'];
    const next = order[(order.indexOf(settings.theme) + 1) % order.length];
    void persistSettings({ ...settings, theme: next });
  }

  function changeMode(nextMode: OperationMode) {
    if (nextMode === 'metadataOnly' && refineStudio) {
      void applyRefineStudio();
    }
    const strip = nextMode === 'bgAndStripMeta' ? true : settings.export.stripMetadata;
    void persistSettings({
      ...settings,
      mode: nextMode,
      export: { ...settings.export, stripMetadata: strip },
    });
  }

  async function enterRefineStudio() {
    if (!activeItem?.hasCutout || settings.mode === 'metadataOnly' || busy) return;
    refineEntryRefinement = { ...settings.refinement };
    refineEntryFraming = { ...settings.framing };
    demoEntryUndo = [...demoUndoStack];
    demoEntryRedo = [...demoRedoStack];
    refineStudio = true;
    activeTool = lastRefineTool === 'pan' ? 'brush' : lastRefineTool;
    loupe = false;
    if (api.desktop) {
      try {
        const res = await api.enterRefineStudio(
          activeItem.id,
          settings.refinement,
          settings.framing
        );
        queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
      } catch (e) {
        error = String(e);
      }
    } else if (settings.framing.autoCrop) {
      queue = queue.map((q) =>
        q.id === activeItem.id
          ? {
              ...q,
              outputWidth: q.width,
              outputHeight: q.height,
              cropRect: {
                minX: 202,
                minY: 44,
                cropW: 620,
                cropH: 1448,
                pad: Math.round(settings.framing.margin),
              },
            }
          : q
      );
    }
  }

  async function applyRefineStudio() {
    if (!refineStudio) return;
    if (activeTool !== 'pan') lastRefineTool = activeTool;
    refineStudio = false;
    activeTool = 'pan';
    altPressed = false;
    refineEntryRefinement = null;
    refineEntryFraming = null;
    if (activeItem?.hasCutout) {
      if (api.desktop) {
        try {
          const res = await api.applyRefineStudio(
            activeItem.id,
            settings.refinement,
            settings.framing
          );
          queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
          await refreshHistory();
        } catch (e) {
          error = String(e);
        }
      } else {
        const pad = Math.round(settings.framing.margin);
        queue = queue.map((q) =>
          q.id === activeItem.id
            ? {
                ...q,
                outputWidth: settings.framing.autoCrop ? 620 + pad * 2 : q.width,
                outputHeight: settings.framing.autoCrop ? 1448 + pad * 2 : q.height,
                cropRect: settings.framing.autoCrop
                  ? { minX: 202, minY: 44, cropW: 620, cropH: 1448, pad }
                  : null,
              }
            : q
        );
        // Update demo session card edit count
        const edits = activeItem.undoState.undoCount;
        history = history.map((h) =>
          h.id === 'demo-sess-1' ? { ...h, manualEditCount: edits, updatedMs: Date.now() } : h
        );
      }
    }
  }

  async function discardRefineStudio() {
    if (!refineStudio) return;
    const prevRef = refineEntryRefinement ?? settings.refinement;
    const prevFrm = refineEntryFraming ?? settings.framing;
    refineStudio = false;
    activeTool = 'pan';
    altPressed = false;
    refineEntryRefinement = null;
    refineEntryFraming = null;

    await persistSettings({
      ...settings,
      refinement: prevRef,
      framing: prevFrm,
    });

    if (activeItem?.hasCutout) {
      if (api.desktop) {
        try {
          const res = await api.discardRefineStudio(activeItem.id, prevRef, prevFrm);
          queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
        } catch (e) {
          error = String(e);
        }
      } else {
        demoUndoStack = [...demoEntryUndo];
        demoRedoStack = [...demoEntryRedo];
        const pad = Math.round(prevFrm.margin);
        queue = queue.map((q) =>
          q.id === activeItem.id
            ? {
                ...q,
                outputWidth: prevFrm.autoCrop ? 620 + pad * 2 : q.width,
                outputHeight: prevFrm.autoCrop ? 1448 + pad * 2 : q.height,
                cropRect: prevFrm.autoCrop
                  ? { minX: 202, minY: 44, cropW: 620, cropH: 1448, pad }
                  : null,
                undoState: {
                  canUndo: demoUndoStack.length > 0,
                  canRedo: demoRedoStack.length > 0,
                  undoCount: demoUndoStack.length,
                  redoCount: demoRedoStack.length,
                  undoLabel: demoUndoStack.at(-1) ?? null,
                  redoLabel: demoRedoStack.at(-1) ?? null,
                },
              }
            : q
        );
      }
    }
    showNotice('Discarded Refine Studio changes.');
  }

  async function handleOpenSession(session: SessionSummary) {
    if (busy || batchRunning) return;
    if (refineStudio) {
      await discardRefineStudio();
    }
    drawer = null;
    error = '';
    if (!api.desktop) {
      demoOriginalSrc = '/__dev_ref_test_image.png';
      demoCutoutSrc = '/__dev_ref_test_image.png';
      demoUndoStack = Array.from({ length: session.manualEditCount }, (_, i) => `Saved Edit ${i + 1}`);
      demoRedoStack = [];
      settings = { ...settings, mode: session.mode };
      queue = [
        {
          id: `restored-${session.id}`,
          name: session.name,
          path: session.sourcePath,
          width: session.width,
          height: session.height,
          outputWidth: session.outputWidth ?? session.width,
          outputHeight: session.outputHeight ?? session.height,
          cropRect: null,
          bgSwatches: ['#0f243b', '#1b3552', '#0b1829'],
          undoState: {
            canUndo: demoUndoStack.length > 0,
            canRedo: false,
            undoCount: demoUndoStack.length,
            redoCount: 0,
            undoLabel: demoUndoStack.at(-1) ?? null,
            redoLabel: null,
          },
          fileBytes: 1_312_723,
          metadata: {
            format: session.format,
            sourceTag: 'ComfyUI · Anima',
            hasAiMetadata: !session.metadataStripped,
            hasAnyMetadata: !session.metadataStripped,
            hasColorProfile: true,
            totalMetadataBytes: session.metadataStripped ? 0 : 3480,
            entries: [],
          },
          hasCutout: session.hasCutout,
          status: 'done',
          outputPath: session.outputPath,
          error: null,
          relativeSubdir: null,
          inferenceMs: session.inferenceMs,
          revision: Date.now(),
        },
      ];
      selectedId = `restored-${session.id}`;
      showNotice(`Restored saved session: ${session.name}`);
      return;
    }

    busy = true;
    busyLabel = `Restoring ${session.name}…`;
    try {
      const res = await api.openSession(session.id);
      settings = mergeSettings(res.settings);
      queue = res.queue;
      selectedId = res.activeId;
      compare = 'result';
      showNotice(
        session.hasCutout
          ? `Restored session "${session.name}" with saved mask & settings.`
          : `Reopened "${session.name}" from local history.`
      );
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
      busyLabel = '';
    }
  }

  function applyDemoEdit(label: string) {
    if (!activeItem) return;
    demoUndoStack = [...demoUndoStack, label];
    demoRedoStack = [];
    queue = queue.map((q) =>
      q.id === activeItem.id
        ? {
            ...q,
            status: 'edited',
            revision: q.revision + 1,
            undoState: {
              canUndo: demoUndoStack.length > 0,
              canRedo: false,
              undoCount: demoUndoStack.length,
              redoCount: 0,
              undoLabel: demoUndoStack.at(-1) ?? null,
              redoLabel: null,
            },
          }
        : q
    );
    showNotice(`Applied ${label}`);
  }

  async function handleNew() {
    if (busy || batchRunning) return;
    if (api.desktop) {
      try {
        await api.clearQueue();
      } catch {
        // ignore
      }
    }
    queue = [];
    selectedId = null;
    demoOriginalSrc = '';
    demoCutoutSrc = '';
    demoMaskSrc = '';
    demoUndoStack = [];
    demoRedoStack = [];
    refineStudio = false;
    activeTool = 'pan';
    altPressed = false;
    compare = 'result';
    loupe = false;
    backdrop = 'checkerDark';
    error = '';
    dismissNotice();
  }

  async function handleImportPaths(paths: string[]) {
    if (!api.desktop) {
      error = 'Launch the Windows desktop app to import and process local files.';
      return;
    }
    error = '';
    dismissNotice();
    try {
      const updated = await api.importPaths(paths, false);
      queue = updated;
      if (updated.length > 0 && (!selectedId || !updated.some((i) => i.id === selectedId))) {
        await handleSelectItem(updated[0].id);
      }
    } catch (e) {
      error = String(e);
    }
  }

  async function handleOpenFiles() {
    const paths = await api.pickImages();
    if (paths && paths.length > 0) await handleImportPaths(paths);
  }

  async function handleOpenFolder() {
    const folder = await api.pickFolder('Select folder of PNG, JPG, WebP, BMP, or TIFF images');
    if (folder) await handleImportPaths([folder]);
  }

  async function handlePaste() {
    if (!api.desktop) {
      error = 'Clipboard paste requires the desktop app.';
      return;
    }
    error = '';
    try {
      const updated = await api.pasteClipboard();
      queue = updated;
      const last = updated.at(-1);
      if (last) await handleSelectItem(last.id);
      showNotice('Pasted image from Windows clipboard.');
    } catch (e) {
      error = String(e);
    }
  }

  async function handleSelectItem(id: string) {
    error = '';
    if (!api.desktop) {
      selectedId = id;
      return;
    }
    try {
      // Await Rust ActiveSession decode BEFORE mounting <img> so preview NEVER 404s!
      const summary = await api.selectItem(id);
      queue = queue.map((q) => (q.id === id ? summary : q));
      selectedId = id;
    } catch (e) {
      error = String(e);
    }
  }

  async function handleRemoveItem(id: string) {
    queue = await api.removeQueueItem(id);
    if (selectedId === id) {
      const next = queue[0]?.id ?? null;
      if (next) await handleSelectItem(next);
      else selectedId = null;
    }
  }

  async function handleProcessActive() {
    if (!activeItem || busy) return;
    if (settings.mode === 'metadataOnly') {
      await handleSaveActive();
      return;
    }
    if (!engineReady) {
      openSettings('engine');
      return;
    }
    busy = true;
    busyLabel = `Running ${activeModelShort} locally…`;
    error = '';
    dismissNotice();
    try {
      const res = await api.processActive(
        activeItem.id,
        settings.refinement,
        settings.framing,
        refineStudio
      );
      queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
      const [eng, comps] = await api.getEngineStatus();
      engine = eng;
      components = comps;
      await refreshHistory();
      showNotice(
        `Cutout ready (${res.outputWidth}×${res.outputHeight})${res.inferenceMs ? ` in ${res.inferenceMs} ms` : ''}${res.deviceLabel ? ` · ${res.deviceLabel}` : ''}.`
      );
      recordCreation(`cutout-${Date.now()}`, 1);
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
      busyLabel = '';
    }
  }

  function scheduleLivePreview(nextRef: RefinementSettings, nextFrm: FramingSettings) {
    void persistSettings({ ...settings, refinement: nextRef, framing: nextFrm });
    if (!activeItem?.hasCutout || settings.mode === 'metadataOnly') return;
    if (!api.desktop) {
      // Dev demo WYSIWYG Auto-Crop simulation
      const pad = Math.round(nextFrm.margin || 0);
      queue = queue.map((q) =>
        q.id === activeItem.id
          ? {
              ...q,
              outputWidth: nextFrm.autoCrop && !refineStudio ? 620 + pad * 2 : q.width,
              outputHeight: nextFrm.autoCrop && !refineStudio ? 1448 + pad * 2 : q.height,
              cropRect: nextFrm.autoCrop
                ? { minX: 202, minY: 44, cropW: 620, cropH: 1448, pad }
                : null,
            }
          : q
      );
      return;
    }
    clearTimeout(previewDebounce);
    const id = activeItem.id;
    const inRefine = refineStudio;
    previewDebounce = setTimeout(async () => {
      try {
        const res = await api.updatePreview(id, nextRef, nextFrm, inRefine);
        queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
      } catch (e) {
        error = String(e);
      }
    }, 85);
  }

  async function handleBrushStroke(stroke: BrushStroke) {
    if (!activeItem?.hasCutout) return;
    if (!api.desktop) {
      applyDemoEdit(stroke.tool === 'erase' ? 'Erase Brush' : 'Keep Brush');
      return;
    }
    try {
      const res = await api.applyBrushStroke(
        activeItem.id,
        stroke,
        settings.refinement,
        settings.framing,
        refineStudio
      );
      queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
    } catch (e) {
      error = String(e);
    }
  }

  async function handleMagicWandPreview(params: MagicWandParams): Promise<string | null> {
    if (!activeItem?.hasCutout || !api.desktop) return null;
    try {
      return await api.previewMagicWand(activeItem.id, params, settings.refinement);
    } catch {
      return null;
    }
  }

  async function handleMagicWand(params: MagicWandParams) {
    if (!activeItem?.hasCutout) return;
    if (!api.desktop) {
      applyDemoEdit(params.tool === 'erase' ? 'Erase Magic Wand' : 'Keep Magic Wand');
      return;
    }
    try {
      const res = await api.applyMagicWand(
        activeItem.id,
        params,
        settings.refinement,
        settings.framing,
        refineStudio
      );
      queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
    } catch (e) {
      error = String(e);
    }
  }

  async function handleQuickSelect(params: QuickSelectParams) {
    if (!activeItem?.hasCutout) return;
    if (!api.desktop) {
      applyDemoEdit(params.tool === 'erase' ? 'Erase Quick Select' : 'Keep Quick Select');
      return;
    }
    try {
      const res = await api.applyQuickSelect(
        activeItem.id,
        params,
        settings.refinement,
        settings.framing,
        refineStudio
      );
      queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
    } catch (e) {
      error = String(e);
    }
  }

  async function handleObjectSelect(params: ObjectSelectParams) {
    if (!activeItem?.hasCutout) return;
    if (!api.desktop) {
      applyDemoEdit(
        params.solver === 'ai'
          ? params.tool === 'erase'
            ? 'AI Erase Object'
            : 'AI Re-Cut Object'
          : params.tool === 'erase'
            ? 'Erase Object'
            : 'Keep Object'
      );
      return;
    }
    if (params.solver === 'ai') {
      busy = true;
      busyLabel = `Running high-res ${activeModelShort} AI Re-Cut…`;
    }
    try {
      const res = await api.applyObjectSelect(
        activeItem.id,
        params,
        settings.refinement,
        settings.framing,
        refineStudio
      );
      queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
    } catch (e) {
      error = String(e);
    } finally {
      if (params.solver === 'ai') {
        busy = false;
        busyLabel = '';
      }
    }
  }

  async function handlePickObject(normX: number, normY: number, pickMode: ObjectPickMode) {
    if (!activeItem?.hasCutout) return;
    if (!api.desktop) {
      applyDemoEdit(
        pickMode === 'remove'
          ? '1-Click Remove Subject'
          : pickMode === 'addFromBase'
            ? '1-Click Add Subject'
            : '1-Click Isolate Subject'
      );
      return;
    }
    try {
      const res = await api.applyPickObject(
        activeItem.id,
        normX,
        normY,
        pickMode,
        settings.refinement,
        settings.framing,
        refineStudio
      );
      queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
      showNotice(
        pickMode === 'remove'
          ? 'Removed clicked object component (Ctrl+Z to undo).'
          : pickMode === 'addFromBase'
            ? 'Restored clicked subject from AI matte (Ctrl+Z to undo).'
            : 'Isolated clicked subject component (Ctrl+Z to undo).'
      );
    } catch (e) {
      error = String(e);
    }
  }

  async function handleUndo() {
    if (!activeItem?.hasCutout || busy || !activeItem.undoState.canUndo) return;
    if (!api.desktop) {
      const undone = demoUndoStack.at(-1);
      if (!undone) return;
      demoUndoStack = demoUndoStack.slice(0, -1);
      demoRedoStack = [...demoRedoStack, undone];
      queue = queue.map((q) =>
        q.id === activeItem.id
          ? {
              ...q,
              undoState: {
                canUndo: demoUndoStack.length > 0,
                canRedo: demoRedoStack.length > 0,
                undoCount: demoUndoStack.length,
                redoCount: demoRedoStack.length,
                undoLabel: demoUndoStack.at(-1) ?? null,
                redoLabel: demoRedoStack.at(-1) ?? null,
              },
            }
          : q
      );
      showNotice(`Undid ${undone}`);
      return;
    }
    try {
      const prevLabel = activeItem.undoState.undoLabel;
      const res = await api.undoMaskEdit(
        activeItem.id,
        settings.refinement,
        settings.framing,
        refineStudio
      );
      queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
      if (prevLabel) showNotice(`Undid ${prevLabel}`);
    } catch (e) {
      error = String(e);
    }
  }

  async function handleRedo() {
    if (!activeItem?.hasCutout || busy || !activeItem.undoState.canRedo) return;
    if (!api.desktop) {
      const redone = demoRedoStack.at(-1);
      if (!redone) return;
      demoRedoStack = demoRedoStack.slice(0, -1);
      demoUndoStack = [...demoUndoStack, redone];
      queue = queue.map((q) =>
        q.id === activeItem.id
          ? {
              ...q,
              undoState: {
                canUndo: demoUndoStack.length > 0,
                canRedo: demoRedoStack.length > 0,
                undoCount: demoUndoStack.length,
                redoCount: demoRedoStack.length,
                undoLabel: demoUndoStack.at(-1) ?? null,
                redoLabel: demoRedoStack.at(-1) ?? null,
              },
            }
          : q
      );
      showNotice(`Redid ${redone}`);
      return;
    }
    try {
      const nextLabel = activeItem.undoState.redoLabel;
      const res = await api.redoMaskEdit(
        activeItem.id,
        settings.refinement,
        settings.framing,
        refineStudio
      );
      queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
      if (nextLabel) showNotice(`Redid ${nextLabel}`);
    } catch (e) {
      error = String(e);
    }
  }

  async function handleKeepMainSubject() {
    if (!activeItem?.hasCutout || busy) return;
    if (!api.desktop) {
      applyDemoEdit('Keep Main Subject');
      return;
    }
    try {
      const res = await api.applyKeepMainSubject(
        activeItem.id,
        settings.refinement,
        settings.framing,
        refineStudio
      );
      queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
      showNotice('Kept main subject only (Ctrl+Z to undo).');
    } catch (e) {
      error = String(e);
    }
  }

  async function handleEraseBgColor(hexColor: string) {
    if (!activeItem?.hasCutout || busy) return;
    if (!api.desktop) {
      applyDemoEdit(`Erase BG ${hexColor}`);
      return;
    }
    try {
      const res = await api.applyEraseBgColor(
        activeItem.id,
        hexColor,
        wandTolerance,
        bgEraserEdgeOnly,
        settings.refinement,
        settings.framing,
        refineStudio
      );
      queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
      showNotice(`Erased residual ${hexColor} background pixels (Ctrl+Z to undo).`);
    } catch (e) {
      error = String(e);
    }
  }

  async function handleSoftenEdge(params: SoftenEdgeParams) {
    if (!activeItem?.hasCutout || busy) return;
    if (!api.desktop) {
      applyDemoEdit('Soften Edge Brush');
      return;
    }
    try {
      const res = await api.applySoftenEdge(
        activeItem.id,
        params,
        settings.refinement,
        settings.framing,
        refineStudio
      );
      queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
    } catch (e) {
      error = String(e);
    }
  }

  async function handleRefineEdge(params: RefineEdgeParams) {
    if (!activeItem?.hasCutout || busy) return;
    if (!api.desktop) {
      applyDemoEdit('Refine Edge Brush');
      return;
    }
    try {
      const res = await api.applyRefineEdge(
        activeItem.id,
        params,
        settings.refinement,
        settings.framing,
        refineStudio
      );
      queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
    } catch (e) {
      error = String(e);
    }
  }

  async function handleDefringeBrush(params: DefringeBrushParams) {
    if (!activeItem?.hasCutout || busy) return;
    if (!api.desktop) {
      applyDemoEdit('Defringe Brush');
      return;
    }
    try {
      const res = await api.applyDefringeBrush(
        activeItem.id,
        params,
        settings.refinement,
        settings.framing,
        refineStudio
      );
      queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
    } catch (e) {
      error = String(e);
    }
  }

  async function handleSoftenCutEdges() {
    if (!activeItem?.hasCutout || busy) return;
    if (!api.desktop) {
      applyDemoEdit('Soften Cut Edges');
      return;
    }
    try {
      const res = await api.applySoftenCutEdges(
        activeItem.id,
        settings.refinement,
        settings.framing,
        refineStudio
      );
      queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
      showNotice('Anti-aliased crisp manual cut edges (Ctrl+Z to undo).');
    } catch (e) {
      error = String(e);
    }
  }

  async function handleResetBrush() {
    if (!activeItem?.hasCutout) return;
    if (!api.desktop) {
      applyDemoEdit('Clear Edits');
      return;
    }
    try {
      const res = await api.resetBrush(
        activeItem.id,
        settings.refinement,
        settings.framing,
        refineStudio
      );
      queue = queue.map((q) => (q.id === res.item.id ? res.item : q));
      showNotice('Manual edits cleared (Ctrl+Z to undo).');
    } catch (e) {
      error = String(e);
    }
  }

  async function handleSaveActive(explicitPath?: string) {
    if (!activeItem || busy) return;
    if (!api.desktop) {
      showNotice('Export requires running the Windows desktop app.');
      return;
    }
    busy = true;
    busyLabel =
      settings.mode === 'metadataOnly'
        ? 'Stripping metadata losslessly…'
        : 'Encoding lossless export…';
    error = '';
    try {
      const res = await api.exportActive(activeItem.id, settings.mode, settings.export, explicitPath);
      showNotice(
        res.chunksStripped !== null
          ? `Stripped ${res.chunksStripped} metadata chunk(s) byte-losslessly → ${res.outputPath}`
          : `Saved → ${res.outputPath}${res.maskPath ? ' (+ mask PNG)' : ''}`,
        res.outputPath
      );
      await refreshHistory();
      if (settings.mode === 'metadataOnly') {
        recordCreation(`meta-${Date.now()}`, 1);
      }
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
      busyLabel = '';
    }
  }

  async function handleSaveAs() {
    if (!activeItem) return;
    const stem = activeItem.name.replace(/\.[^.]+$/, '');
    const ext =
      settings.mode === 'metadataOnly'
        ? activeItem.metadata.format || 'png'
        : settings.export.format;
    const picked = await api.pickSavePath(
      `${stem}_${settings.mode === 'metadataOnly' ? 'clean' : 'alpha'}`,
      ext
    );
    if (picked) await handleSaveActive(picked);
  }

  async function handleCopy() {
    if (!activeItem?.hasCutout || !api.desktop) return;
    try {
      await api.copyActiveToClipboard(activeItem.id);
      showNotice(
        'Copied lossless transparent PNG to Windows clipboard (ready for Discord, Photoshop, CSP).'
      );
    } catch (e) {
      error = String(e);
    }
  }

  async function handleStartBatch(onlyFailed = false) {
    if (batchRunning) return;
    batchRunning = true;
    batchPaused = false;
    error = '';
    try {
      await api.startBatch(onlyFailed);
    } catch (e) {
      error = String(e);
      batchRunning = false;
    }
  }

  async function handleInstallEngine(componentId?: string) {
    if (downloading) return;
    downloading = true;
    error = '';
    const requestedIds = !componentId
      ? ['onnxruntime-dml', 'ben3-fp32', 'visioncpp', 'toonout']
      : componentId === 'ben3-fp32'
        ? ['onnxruntime-dml', 'ben3-fp32']
        : componentId === 'toonout'
          ? ['visioncpp', 'toonout']
          : [componentId];
    const installedSet = new Set(components.filter((c) => c.installed).map((c) => c.spec.id));
    const targets = componentId && ['onnxruntime-dml', 'visioncpp'].includes(componentId)
      ? [componentId]
      : requestedIds.filter((id) => !installedSet.has(id));
    try {
      for (const id of targets) {
        const [eng, comps] = await api.installEngineComponent(id);
        engine = eng;
        components = comps;
      }
      showNotice(
        componentId
          ? 'Engine component verified and ready locally.'
          : 'Hybrid Fuse engine (BEN3 FP32 + ToonOut) verified and ready locally.'
      );
    } catch (e) {
      error = String(e);
      try {
        const [eng, comps] = await api.getEngineStatus();
        engine = eng;
        components = comps;
      } catch {
        // ignore
      }
    } finally {
      downloading = false;
      downloadProgress = null;
    }
  }

  async function handleSelectModel(modelId: ModelId) {
    await persistSettings({ ...settings, activeModel: modelId });
    engine = { ...engine, activeModel: modelId };
  }

  async function handleImportComponent(id: string, filename: string) {
    const picked = await api.pickComponentFile(filename);
    if (!picked) return;
    downloading = true;
    error = '';
    try {
      const [eng, comps] = await api.installEngineComponent(id, picked);
      engine = eng;
      components = comps;
      showNotice(`Imported and verified ${filename}.`);
    } catch (e) {
      error = String(e);
    } finally {
      downloading = false;
      downloadProgress = null;
    }
  }

  async function handleLoadEngine(modelId?: ModelId) {
    loadingEngine = true;
    error = '';
    try {
      engine = await api.loadEngine(modelId ?? settings.activeModel);
      showNotice(
        `${activeModelShort} loaded on ${engine.device?.backend ?? 'local device'} (${engine.device?.name ?? ''}).`
      );
    } catch (e) {
      error = String(e);
    } finally {
      loadingEngine = false;
    }
  }

  async function handleUnloadEngine() {
    engine = await api.unloadEngine();
    showNotice('Model unloaded · GPU VRAM reclaimed (0 MB).');
  }

  async function handlePickOutputFolder() {
    const dir = await api.pickFolder('Select default output folder');
    if (dir) {
      void persistSettings({ ...settings, export: { ...settings.export, outputDir: dir } });
    }
  }

  /** Suppress WebView2 browser right-click context menus everywhere except text inputs & readable metadata blocks. */
  function handleContextMenu(e: MouseEvent) {
    const target = e.target as HTMLElement | null;
    if (target?.closest('input[type="text"], input[type="number"], textarea, pre')) {
      return;
    }
    e.preventDefault();
  }

  function handleKeyDown(e: KeyboardEvent) {
    if (e.key === 'Alt') {
      altPressed = true;
    }

    // Suppress default browser refresh/print shortcuts inside the desktop shell
    if (e.key === 'F5' || (e.ctrlKey && ['r', 'p'].includes(e.key.toLowerCase()))) {
      e.preventDefault();
      return;
    }

    if (e.key === 'Escape') {
      if (curtain) {
        curtain = false;
        return;
      }
      if (drawer) {
        drawer = null;
        return;
      }
      if (refineStudio && activeTool !== 'pan') {
        activeTool = 'pan';
        return;
      }
      if (refineStudio) {
        void discardRefineStudio();
        return;
      }
    }
    if (curtain || supportOpen) return;

    if (e.key === 'F1') {
      e.preventDefault();
      toggleDrawer('help');
      return;
    }
    if (e.ctrlKey && !e.altKey) {
      const k = e.key.toLowerCase();
      if (k === 'z' && !isTypingTarget(e.target) && activeItem?.hasCutout) {
        e.preventDefault();
        if (e.shiftKey) void handleRedo();
        else void handleUndo();
        return;
      }
      if (k === 'y' && !isTypingTarget(e.target) && activeItem?.hasCutout) {
        e.preventDefault();
        void handleRedo();
        return;
      }
      if (k === 'n') {
        e.preventDefault();
        void handleNew();
        return;
      }
      if (k === 'o' && e.shiftKey) {
        e.preventDefault();
        void handleOpenFolder();
        return;
      }
      if (k === 'o') {
        e.preventDefault();
        void handleOpenFiles();
        return;
      }
      if (k === 'v' && !isTypingTarget(e.target)) {
        e.preventDefault();
        void handlePaste();
        return;
      }
      if (k === 'c' && !isTypingTarget(e.target) && activeItem?.hasCutout) {
        e.preventDefault();
        void handleCopy();
        return;
      }
      if (k === 's') {
        e.preventDefault();
        void handleSaveActive();
        return;
      }
      if (k === 'enter') {
        e.preventDefault();
        if (queue.length > 1) void handleStartBatch(false);
        else void handleProcessActive();
        return;
      }
      if (k === '0') {
        e.preventDefault();
        stageRef?.fitView();
        return;
      }
      if (k === '1') {
        e.preventDefault();
        stageRef?.actualSizeView();
        return;
      }
    }

    if (isTypingTarget(e.target) || e.ctrlKey || e.metaKey || e.altKey) return;

    if (e.code === 'Space' && activeItem?.hasCutout) {
      e.preventDefault();
      flashOriginal = true;
      return;
    }

    const k = e.key.toLowerCase();
    if (k === 'r' && activeItem?.hasCutout && settings.mode !== 'metadataOnly') {
      if (refineStudio) void applyRefineStudio();
      else void enterRefineStudio();
      return;
    }
    if (k === '1') backdrop = 'checkerDark';
    else if (k === '2') backdrop = 'checkerLight';
    else if (k === 'a') backdrop = 'black';
    else if (k === 'b' && !refineStudio) backdrop = 'white';
    else if (k === 'c') backdrop = 'maskGray';
    else if (k === 'v') backdrop = 'maskRuby';
    else if (k === 'x') backdrop = backdrop === 'edgeAudit' ? 'checkerDark' : 'edgeAudit';
    else if (k === 'f') backdrop = nextBackdrop(backdrop);
    else if (k === 's' && activeItem?.hasCutout) compare = compare === 'split' ? 'result' : 'split';
    else if (k === 'l') {
      loupe = !loupe;
      if (loupe) activeTool = 'pan';
    } else if (refineStudio && activeItem?.hasCutout) {
      if (k === 'h') activeTool = 'pan';
      else if (k === 'b') activeTool = 'brush';
      else if (k === 'w') activeTool = 'wand';
      else if (k === 'q') activeTool = 'quick';
      else if (k === 'o') activeTool = 'object';
      else if (k === 'u') activeTool = 'soften';
      else if (k === 'g') activeTool = 'refineEdge';
      else if (k === 'd') activeTool = 'defringe';
      else if (k === 'k') {
        toolAction = 'keep';
        if (activeTool === 'pan') activeTool = 'brush';
      } else if (k === 'e') {
        toolAction = 'erase';
        if (activeTool === 'pan') activeTool = 'brush';
      } else if (k === '[') brushSize = Math.max(4, brushSize - 6);
      else if (k === ']') brushSize = Math.min(160, brushSize + 6);
    }
  }

  function handleKeyUp(e: KeyboardEvent) {
    if (e.code === 'Space') flashOriginal = false;
    if (e.key === 'Alt') altPressed = false;
  }
</script>

<svelte:window onkeydown={handleKeyDown} onkeyup={handleKeyUp} oncontextmenu={handleContextMenu} />

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="app"
  data-theme={settings.theme}
  data-motion={settings.motion}
  data-visible={visible ? 'true' : 'false'}
  onclick={(e) => void handleExternalLink(e, api.desktop, api.openExternal, (err) => (error = String(err)))}
  ondragover={(e) => {
    e.preventDefault();
    dragOver = true;
  }}
  ondragleave={() => (dragOver = false)}
  ondrop={(e) => {
    e.preventDefault();
    dragOver = false;
  }}
>
  <div class="app-shell">
    <Topbar
      mode={settings.mode}
      theme={settings.theme}
      {engineState}
      {engineLabel}
      {engineHint}
      historyCount={history.length}
      hasItems={queue.length > 0}
      busy={busy || batchRunning}
      activeDrawer={drawer}
      onopenfiles={handleOpenFiles}
      onopenfolder={handleOpenFolder}
      onpaste={handlePaste}
      onnew={handleNew}
      onmode={changeMode}
      ontheme={cycleTheme}
      ondrawer={toggleDrawer}
      onengine={() => openSettings('engine')}
    />

    <main class="workspace">
      <div class="studio-row">
        <CanvasStage
          bind:this={stageRef}
          item={activeItem}
          mode={settings.mode}
          {refineStudio}
          stripMetadata={settings.export.stripMetadata}
          bind:backdrop
          bind:customBackdropColor
          bind:compare
          bind:loupe
          bind:activeTool
          bind:toolAction
          {effectiveAction}
          bind:brushSize
          {brushHardness}
          {brushOpacity}
          bind:wandTolerance
          {wandContiguous}
          {wandAntiAlias}
          {wandRespectCutout}
          {wandSampleAvg}
          {wandExpand}
          {wandFeather}
          {wandSmartUnmix}
          {quickEdgeSnap}
          {quickAutoEnhance}
          {objectShape}
          {objectSolver}
          {softenSigma}
          {softenStrength}
          {softenHardness}
          {softenEdgeOnly}
          {softenStaircase}
          {refineEdgeStrength}
          {refineEdgeSearchRadius}
          {refineEdgeProtectInk}
          {defringeBrushStrength}
          {defringeSampleMode}
          {defringeTargetHex}
          {defringeDiscontiguous}
          {defringeProtectInk}
          {bgFade}
          {inspectorCollapsed}
          {busy}
          {busyLabel}
          {dragOver}
          {flashOriginal}
          {demoOriginalSrc}
          {demoCutoutSrc}
          {demoMaskSrc}
          {notice}
          {error}
          {lastSavedPath}
          onopenfiles={handleOpenFiles}
          onopenfolder={handleOpenFolder}
          onpaste={handlePaste}
          onstroke={handleBrushStroke}
          onwand={handleMagicWand}
          onwandpreview={handleMagicWandPreview}
          onquickselect={handleQuickSelect}
          onobjectselect={handleObjectSelect}
          onpickobject={handlePickObject}
          onsoftenedge={handleSoftenEdge}
          onrefineedge={handleRefineEdge}
          ondefringebrush={handleDefringeBrush}
          onundo={() => void handleUndo()}
          onredo={() => void handleRedo()}
          onenterrefine={() => void enterRefineStudio()}
          onapplyrefine={() => void applyRefineStudio()}
          ondiscardrefine={() => void discardRefineStudio()}
          oncopy={handleCopy}
          onsave={() => void handleSaveActive()}
          onreveal={(p) => void api.revealPath(p).catch((e) => (error = String(e)))}
          ondismissnotice={dismissNotice}
          ondismisserror={() => (error = '')}
          onnoticehover={(h) => (noticeHovered = h)}
        />

        {#if refineStudio}
          <RefinePanel
            item={activeItem}
            refinement={settings.refinement}
            framing={settings.framing}
            bind:activeTool
            bind:toolAction
            {effectiveAction}
            bind:brushSize
            bind:brushHardness
            bind:brushOpacity
            bind:wandTolerance
            bind:wandContiguous
            bind:wandAntiAlias
            bind:wandRespectCutout
            bind:wandSampleAvg
            bind:wandExpand
            bind:wandFeather
            bind:wandSmartUnmix
            bind:quickEdgeSnap
            bind:quickAutoEnhance
            bind:objectShape
            bind:objectSolver
            bind:softenSigma
            bind:softenStrength
            bind:softenHardness
            bind:softenEdgeOnly
            bind:softenStaircase
            bind:refineEdgeStrength
            bind:refineEdgeSearchRadius
            bind:refineEdgeProtectInk
            bind:defringeBrushStrength
            bind:defringeSampleMode
            bind:defringeTargetHex
            bind:defringeDiscontiguous
            bind:defringeProtectInk
            bind:bgEraserEdgeOnly
            bind:bgFade
            bind:collapsed={inspectorCollapsed}
            busy={busy || batchRunning}
            {engineReady}
            onundo={() => void handleUndo()}
            onredo={() => void handleRedo()}
            onclear={() => void handleResetBrush()}
            onkeepmain={() => void handleKeepMainSubject()}
            onsoftencutedges={() => void handleSoftenCutEdges()}
            onerasebg={(hex) => void handleEraseBgColor(hex)}
            onrefinechange={(r) => scheduleLivePreview(r, settings.framing)}
            onframingchange={(f) => scheduleLivePreview(settings.refinement, f)}
            onapply={() => void applyRefineStudio()}
            ondiscard={() => void discardRefineStudio()}
            oncopy={handleCopy}
            onsave={() => void handleSaveActive()}
          />
        {:else}
          <InspectorPanel
            item={activeItem}
            mode={settings.mode}
            activeModel={settings.activeModel}
            refinement={settings.refinement}
            framing={settings.framing}
            exportCfg={settings.export}
            bind:collapsed={inspectorCollapsed}
            busy={busy || batchRunning}
            {engineReady}
            onrefinechange={(r) => scheduleLivePreview(r, settings.framing)}
            onframingchange={(f) => scheduleLivePreview(settings.refinement, f)}
            onexportchange={(ex) => void persistSettings({ ...settings, export: ex })}
            onselectmodel={(m) => void handleSelectModel(m)}
            onenterrefine={() => void enterRefineStudio()}
            onprocess={handleProcessActive}
            onsave={() => void handleSaveActive()}
            onsaveas={handleSaveAs}
            oncopy={handleCopy}
            onpreviewwhite={() => {
              backdrop = 'white';
              compare = 'result';
            }}
            onpickfolder={handlePickOutputFolder}
          />
        {/if}
      </div>

      {#if queue.length > 1 && !refineStudio}
        <BatchFilmstrip
          {queue}
          {selectedId}
          mode={settings.mode}
          {batchRunning}
          {batchPaused}
          {batchProgress}
          {engineReady}
          onselect={handleSelectItem}
          onremove={handleRemoveItem}
          onclear={handleNew}
          onstart={() => void handleStartBatch(false)}
          onpause={(p) => {
            batchPaused = p;
            void api.pauseBatch(p);
          }}
          oncancel={() => void api.cancelBatch()}
          onretryfailed={() => void handleStartBatch(true)}
        />
      {/if}
    </main>

    <!-- PoseSnap-matched App Footer -->
    <footer class="app-footer">
      <span use:tooltip={'Images, neural inference, metadata stripping and local history remain on this PC.'}>
        <ShieldCheck size={12} /> Local &amp; private
      </span>
      <span class="creator">Made by Aitha and AI💕.</span>
      <span use:tooltip={`AlphaForge v${appVersion} · Company: Aitha`}>
        v{appVersion}{developmentBuild ? ' · Development' : ''}
      </span>
    </footer>

    {#if drawer}
      <Drawer
        title={drawer === 'help' ? 'Help' : drawer === 'history' ? 'History' : 'Settings'}
        subtitle={drawer === 'help'
          ? 'Everything you need, right here.'
          : drawer === 'history'
            ? 'Cutout sessions and saved edits, stored locally.'
            : 'Make AlphaForge yours.'}
        reveal={drawerReveal}
        onclose={() => (drawer = null)}
      >
        {#if drawer === 'help'}
          <HelpDrawer onclose={() => (drawer = null)} />
        {:else if drawer === 'history'}
          <HistoryDrawer
            items={history}
            busy={busy || batchRunning}
            demoThumbSrc={demoOriginalSrc}
            onopen={(item) => void handleOpenSession(item)}
            onreveal={(p) => void api.revealPath(p).catch((e) => (error = String(e)))}
            ondelete={async (id) => {
              if (!api.desktop) {
                history = history.filter((h) => h.id !== id);
                return true;
              }
              history = await api.deleteHistoryItem(id);
              return true;
            }}
          />
        {:else}
          <SettingsDrawer
            bind:tab={settingsTab}
            {settings}
            {engine}
            {components}
            {gpus}
            {portableRoot}
            {downloadProgress}
            {downloading}
            {loadingEngine}
            isDesktop={api.desktop}
            onupdate={persistSettings}
            onpickfolder={handlePickOutputFolder}
            oninstall={handleInstallEngine}
            onimport={handleImportComponent}
            onpause={() => void api.pauseEngineDownload()}
            onload={handleLoadEngine}
            onunload={handleUnloadEngine}
            onselectmodel={(m) => void handleSelectModel(m)}
          />
        {/if}
      </Drawer>
    {/if}
  </div>

  {#if curtain}
    <Curtain
      {workspaceReady}
      {engineReady}
      engineLabel={engineReady ? 'Ready' : 'Setup needed'}
      attention={workspaceReady && !engineReady}
      reduced={settings.motion === 'reduced'}
      onclose={() => (curtain = false)}
    />
  {/if}

  <SupportSystem
    ready={!curtain && workspaceReady}
    blocked={busy || batchRunning || downloading || loadingEngine || !!drawer || !!error || dragOver || refineStudio}
    bind:open={supportOpen}
  />
</div>
