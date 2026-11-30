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
    onload: () => void;
    onunload: () => void;
  } = $props();

  const allInstalled = $derived(engine.runtimeInstalled && engine.modelInstalled);
  const overviewState = $derived<'ready' | 'standby' | 'running' | 'attention'>(
    downloading || loadingEngine
      ? 'running'
      : allInstalled && engine.loaded
        ? 'ready'
        : allInstalled
          ? 'standby'
          : 'attention'
  );
</script>

<div class="engine-overview" data-state={overviewState}>
  <Cpu size={20} />
  <div style="flex: 1; min-width: 0;">
    <strong>
      {#if downloading}
        Setting up local ToonOut engine…
      {:else if allInstalled && engine.loaded}
        ToonOut Loaded · {engine.device?.backend ?? 'Ready'} ({engine.device?.name ?? 'Local'})
      {:else if allInstalled}
        ToonOut Engine Ready (Unloaded · 0 MB VRAM)
      {:else}
        Engine Setup Needed (~435 MiB total)
      {/if}
    </strong>
    <p style="font-size: 11px; color: var(--muted); margin-top: 5px; line-height: 1.55;">
      {#if gpus.length > 0}
        Detected GPU: <strong>{gpus[0].name}</strong> ({(gpus[0].vramMb / 1024).toFixed(1)} GB VRAM) ·
        Vulkan GPU supported with automatic CPU fallback.
      {:else}
        Runs locally via vision.cpp (Vulkan GPU or CPU). Zero Python or PyTorch required.
      {/if}
    </p>
    {#if engine.lastInferenceMs !== null}
      <p style="font-size: 10.5px; color: var(--muted); margin-top: 4px;">
        Last load: <b>{formatMs(engine.lastLoadMs)}</b> · Last inference: <b>{formatMs(engine.lastInferenceMs)}</b>
      </p>
    {/if}

    <div class="component-actions">
      {#if !allInstalled && !downloading}
        <button
          class="primary"
          disabled={!isDesktop}
          onclick={() => oninstall()}
          use:tooltip={'Download and SHA-256 verify both vision.cpp runtime (~15 MB) and ToonOut F16 GGUF (420 MiB).'}
        >
          <Download size={14} /> Set up ToonOut Engine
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
      {#if allInstalled && !engine.loaded}
        <button
          class="secondary"
          disabled={loadingEngine || !isDesktop}
          onclick={onload}
          use:tooltip={'Preload BiRefNet-ToonOut-F16.gguf into GPU VRAM (<100 ms).'}
        >
          <Play size={14} /> {loadingEngine ? 'Loading…' : 'Load into VRAM'}
        </button>
      {/if}
      {#if engine.loaded}
        <button
          class="secondary"
          onclick={onunload}
          use:tooltip={'Immediately free GPU VRAM & model RAM. Reloads automatically in <100 ms on next cutout.'}
        >
          <Power size={14} /> Unload VRAM
        </button>
      {/if}
    </div>
  </div>
</div>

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
