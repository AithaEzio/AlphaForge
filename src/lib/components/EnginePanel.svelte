<script lang="ts">
  import {
    Cpu,
    Download,
    FolderInput,
    CheckCircle2,
    AlertCircle,
    Pause,
    Power,
    Play,
    ExternalLink,
    HardDrive,
  } from 'lucide-svelte';
  import { tooltip } from '../tooltip';
  import {
    formatBytes,
    formatMs,
    type ComponentStatus,
    type DownloadProgressEvent,
    type EngineRuntimeSnapshot,
    type GpuInfo,
    type ModelId,
  } from '../types';

  let {
    engine,
    components,
    gpus,
    downloadProgress,
    downloading,
    loadingEngine,
    isDesktop,
    oninstall,
    onimport,
    onpause,
    onload,
    onunload,
    onselectmodel,
  }: {
    engine: EngineRuntimeSnapshot;
    components: ComponentStatus[];
    gpus: GpuInfo[];
    downloadProgress: DownloadProgressEvent | null;
    downloading: boolean;
    loadingEngine: boolean;
    isDesktop: boolean;
    oninstall: (id?: string) => void;
    onimport: (id: string, filename: string) => void;
    onpause: () => void;
    onload: (modelId?: ModelId) => void;
    onunload: () => void;
    onselectmodel?: (modelId: ModelId) => void;
  } = $props();

  const activeEntry = $derived(
    engine.models.find((m) => m.id === engine.activeModel) ?? engine.models[0] ?? null
  );
  const hybridReady = $derived(
    Boolean(engine.models.find((m) => m.id === 'hybrid')?.ready)
  );
  const activeInstalled = $derived(
    activeEntry ? activeEntry.ready : engine.runtimeInstalled && engine.modelInstalled
  );
  const overviewState = $derived<'ready' | 'standby' | 'running' | 'attention'>(
    downloading || loadingEngine
      ? 'running'
      : activeInstalled && engine.loaded
        ? 'ready'
        : activeInstalled
          ? 'standby'
          : 'attention'
  );
</script>

<div class="engine-overview" data-state={overviewState}>
  <Cpu size={20} />
  <div style="flex: 1; min-width: 0;">
    <strong>
      {#if downloading}
        Setting up local AI engine…
      {:else if activeInstalled && engine.loaded}
        {activeEntry?.shortName ?? 'Hybrid Fuse'} Loaded · {engine.device?.backend ?? 'Ready'} ({engine.device?.name ?? 'Local'})
      {:else if activeInstalled}
        {activeEntry?.shortName ?? 'Hybrid Fuse'} Ready (Unloaded · 0 MB VRAM)
      {:else}
        Hybrid Fuse Setup Needed (~859 MiB)
      {/if}
    </strong>
    <p style="font-size: 11px; color: var(--muted); margin-top: 5px; line-height: 1.55;">
      {#if gpus.length > 0}
        Detected GPU: <strong>{gpus[0].name}</strong> ({(gpus[0].vramMb / 1024).toFixed(1)} GB VRAM) ·
        DirectML GPU · Vulkan GPU · CPU automatic fallback.
      {:else}
        Runs locally via ONNX Runtime DirectML or vision.cpp Vulkan/CPU. Zero Python or PyTorch.
      {/if}
    </p>
    {#if engine.fallbackReason}
      <p style="font-size: 10.5px; color: var(--warn); margin-top: 4px;">
        Notice: {engine.fallbackReason}
      </p>
    {/if}
    {#if engine.lastInferenceMs !== null}
      <p style="font-size: 10.5px; color: var(--muted); margin-top: 4px;">
        Last load: <b>{formatMs(engine.lastLoadMs)}</b> · Last inference: <b>{formatMs(engine.lastInferenceMs)}</b>
      </p>
    {/if}

    <div class="component-actions">
      {#if !hybridReady && !downloading}
        <button
          class="primary"
          disabled={!isDesktop}
          onclick={() => oninstall()}
          use:tooltip={'Download and SHA-256 verify all Hybrid Fuse components (ONNX Runtime DirectML, BEN3 FP32, vision.cpp, and ToonOut).'}
        >
          <Download size={14} /> Set up Hybrid Engine (~859 MiB)
        </button>
      {/if}
      {#if downloading}
        <button
          class="secondary"
          onclick={onpause}
          use:tooltip={'Pause download cleanly; partial bytes are preserved for Resume.'}
        >
          <Pause size={14} /> Pause download
        </button>
      {/if}
      {#if activeInstalled && (!engine.loaded || engine.loadedModel !== engine.activeModel)}
        <button
          class="secondary"
          disabled={loadingEngine || !isDesktop}
          onclick={() => onload(engine.activeModel)}
          use:tooltip={`Preload ${activeEntry?.name ?? 'active model'} into memory/VRAM.`}
        >
          <Play size={14} /> {loadingEngine ? 'Loading…' : `Load ${activeEntry?.shortName ?? 'Model'}`}
        </button>
      {/if}
      {#if engine.loaded}
        <button
          class="secondary"
          onclick={onunload}
          use:tooltip={'Immediately free GPU VRAM & model RAM (0 MB idle). Reloads automatically on next cutout.'}
        >
          <Power size={14} /> Unload VRAM
        </button>
      {/if}
    </div>
  </div>
</div>

{#if engine.models.length > 0}
  <div class="model-lib-grid" aria-label="AI model library">
    {#each engine.models as model (model.id)}
      {@const isActive = engine.activeModel === model.id}
      <div class="model-lib-card" class:active={isActive}>
        <div class="model-lib-head">
          <strong>
            {model.name}
            {#if model.recommended}<span class="badge-rec">Recommended</span>{/if}
            {#if model.ready}<span class="badge-ready">Ready</span>{/if}
          </strong>
          <small style="color: var(--subtle); font-size: 10px;">~{model.sizeMb} MiB · {model.license}</small>
        </div>
        <p style="font-size: 11px; color: var(--muted); line-height: 1.45;">{model.description}</p>
        <div class="component-actions" style="margin-top: 2px;">
          {#if isActive}
            <span class="state-tag ok">Selected Active</span>
          {:else if model.ready}
            <button
              class="secondary"
              disabled={loadingEngine || downloading}
              onclick={() => {
                onselectmodel?.(model.id);
                if (isDesktop) onload(model.id);
              }}
              use:tooltip={`Switch active cutout engine to ${model.name}.`}
            >
              Use {model.shortName}
            </button>
          {:else}
            <button
              class="secondary"
              disabled={downloading || !isDesktop}
              onclick={() => {
                onselectmodel?.(model.id);
                if (model.id === 'hybrid') {
                  oninstall();
                } else {
                  oninstall(model.componentId);
                }
              }}
              use:tooltip={`Install ${model.name} (~${model.sizeMb} MiB).`}
            >
              <Download size={13} /> Install {model.shortName}
            </button>
          {/if}
        </div>
      </div>
    {/each}
  </div>
{/if}

{#if downloadProgress && downloading}
  <div class="engine-component">
    <div class="component-heading">
      <strong>{downloadProgress.message}</strong>
      <span class="component-state">
        {formatBytes(downloadProgress.received)} / {formatBytes(downloadProgress.total)}
        {#if downloadProgress.bytesPerSec > 0}
          · {formatBytes(downloadProgress.bytesPerSec)}/s
        {/if}
      </span>
    </div>
    <progress
      max={downloadProgress.total || 100}
      value={downloadProgress.phase === 'verifying' || downloadProgress.phase === 'extracting'
        ? undefined
        : downloadProgress.received}
    ></progress>
  </div>
{/if}

{#each components as comp (comp.spec.id)}
  <div class="engine-component" data-state={comp.installed ? 'installed' : 'missing'}>
    <div class="component-heading">
      <strong>{comp.spec.name}</strong>
      <span class="component-state">
        {#if comp.installed}
          <CheckCircle2 size={13} /> Installed
        {:else if comp.partialBytes > 0}
          <AlertCircle size={13} /> Paused ({formatBytes(comp.partialBytes)})
        {:else}
          <AlertCircle size={13} /> Missing
        {/if}
      </span>
    </div>
    <p style="font-size: 11px; color: var(--muted); line-height: 1.55; margin: 4px 0;">
      {comp.spec.description}
    </p>
    <small style="display: block; font-size: 10px; color: var(--subtle);">
      {comp.spec.filename} · {formatBytes(comp.spec.size)} · {comp.spec.license} · SHA-256 pinned
    </small>
    <div class="component-actions">
      <button
        class="secondary"
        disabled={downloading || !isDesktop}
        onclick={() => oninstall(comp.spec.id)}
        use:tooltip={comp.partialBytes > 0
          ? 'Resume HTTP Range download from saved partial bytes.'
          : comp.installed
            ? 'Re-download and verify SHA-256.'
            : 'Download and verify SHA-256.'}
      >
        <Download size={13} />
        {comp.partialBytes > 0 ? 'Resume' : comp.installed ? 'Reinstall' : 'Download'}
      </button>
      <button
        class="secondary"
        disabled={downloading || !isDesktop}
        onclick={() => onimport(comp.spec.id, comp.spec.filename)}
        use:tooltip={'Import an already-downloaded file from disk (verifies SHA-256 locally, offline).'}
      >
        <FolderInput size={13} /> Import from disk
      </button>
      <a
        class="secondary"
        style="text-decoration: none; font-size: 11px; min-height: 32px; padding: 6px 10px; display: inline-flex; align-items: center; gap: 5px;"
        href={comp.spec.homepage}
        target="_blank"
        rel="noreferrer"
        use:tooltip={'Open upstream source repository in your default browser.'}
      >
        Source <ExternalLink size={12} />
      </a>
    </div>
    <details style="margin-top: 8px; font-size: 10.5px; color: var(--muted);">
      <summary style="cursor: pointer; display: inline-flex; align-items: center; gap: 5px;">
        <HardDrive size={12} /> Local path &amp; checksum
      </summary>
      <code style="display: block; margin-top: 5px; padding: 6px; border-radius: 6px; background: var(--deep); word-break: break-all;">
        {comp.location}
      </code>
      <code style="display: block; margin-top: 4px; padding: 6px; border-radius: 6px; background: var(--deep); word-break: break-all;">
        SHA-256: {comp.spec.sha256}
      </code>
    </details>
  </div>
{/each}
