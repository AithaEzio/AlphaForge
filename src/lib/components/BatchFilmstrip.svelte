<script lang="ts">
  import {
    Layers,
    Play,
    Pause,
    X,
    RotateCcw,
    Trash2,
    CheckCircle2,
    AlertCircle,
    LoaderCircle,
    Edit3,
    Clock,
  } from 'lucide-svelte';
  import { tooltip } from '../tooltip';
  import { thumbUrl } from '../api';
  import { formatMs, type BatchProgressEvent, type LoadedImageSummary, type OperationMode } from '../types';

  let {
    queue,
    selectedId,
    mode,
    batchRunning,
    batchPaused,
    batchProgress,
    engineReady,
    onselect,
    onremove,
    onclear,
    onstart,
    onpause,
    oncancel,
    onretryfailed,
  }: {
    queue: LoadedImageSummary[];
    selectedId: string | null;
    mode: OperationMode;
    batchRunning: boolean;
    batchPaused: boolean;
    batchProgress: BatchProgressEvent | null;
    engineReady: boolean;
    onselect: (id: string) => void;
    onremove: (id: string) => void;
    onclear: () => void;
    onstart: () => void;
    onpause: (paused: boolean) => void;
    oncancel: () => void;
    onretryfailed: () => void;
  } = $props();

  let filter = $state<'all' | 'done' | 'edited' | 'failed'>('all');
  const doneCount = $derived(queue.filter((i) => i.status === 'done' || i.status === 'edited').length);
  const failedCount = $derived(queue.filter((i) => i.status === 'failed').length);
  const editedCount = $derived(queue.filter((i) => i.status === 'edited').length);
  const filtered = $derived(
    queue.filter((i) => {
      if (filter === 'all') return true;
      if (filter === 'done') return i.status === 'done' || i.status === 'edited';
      return i.status === filter;
    })
  );
</script>

<section class="batch-dock" aria-label="Batch queue filmstrip">
  <div class="batch-head">
    <span class="title">
      <Layers size={14} style="color: var(--accent);" />
      Batch Queue ({queue.length})
    </span>

    <div class="batch-filters">
      <button class:active={filter === 'all'} onclick={() => (filter = 'all')}>All {queue.length}</button>
      <button class:active={filter === 'done'} onclick={() => (filter = 'done')}>Done {doneCount}</button>
      {#if editedCount > 0}
        <button class:active={filter === 'edited'} onclick={() => (filter = 'edited')}>Edited {editedCount}</button>
      {/if}
      {#if failedCount > 0}
        <button class:active={filter === 'failed'} onclick={() => (filter = 'failed')}>Failed {failedCount}</button>
      {/if}
    </div>

    {#if batchRunning && batchProgress}
      <span style="font-size: 11px; color: var(--muted); display: inline-flex; align-items: center; gap: 6px;">
        <Clock size={12} />
        {batchProgress.completed}/{batchProgress.total}
        {#if batchProgress.etaMs}· ETA {formatMs(batchProgress.etaMs)}{/if}
      </span>
    {/if}

    <div class="batch-actions">
      {#if batchRunning}
        <button
          class="secondary"
          style="min-height: 30px; padding: 4px 10px;"
          onclick={() => onpause(!batchPaused)}
          use:tooltip={batchPaused ? 'Resume batch processing.' : 'Pause after the current image finishes.'}
        >
          {#if batchPaused}<Play size={13} /> Resume{:else}<Pause size={13} /> Pause{/if}
        </button>
        <button
          class="secondary cancel-button"
          style="min-height: 30px; padding: 4px 10px;"
          onclick={oncancel}
          use:tooltip={'Stop batch processing cleanly.'}
        >
          <X size={13} /> Cancel
        </button>
      {:else}
        {#if failedCount > 0}
          <button
            class="secondary"
            style="min-height: 30px; padding: 4px 10px;"
            onclick={onretryfailed}
            use:tooltip={'Retry only the items that failed.'}
          >
            <RotateCcw size={13} /> Retry failed ({failedCount})
          </button>
        {/if}
        <button
          class="primary"
          style="min-height: 30px; padding: 4px 12px;"
          disabled={mode !== 'metadataOnly' && !engineReady}
          onclick={onstart}
          use:tooltip={mode === 'metadataOnly'
            ? 'Byte-losslessly strip metadata across all queued images.'
            : 'Run active AI engine batch export across all queued images.'}
        >
          <Play size={13} />
          {mode === 'metadataOnly'
            ? `Strip All (${queue.length})`
            : `Process Batch (${queue.length})`}
        </button>
        <button
          class="icon-button"
          aria-label="Clear batch queue"
          onclick={onclear}
          use:tooltip={'Clear all images from the queue (does not delete files on disk).'}
        >
          <Trash2 size={14} />
        </button>
      {/if}
    </div>
  </div>

  {#if batchRunning && batchProgress}
    <progress max={batchProgress.total || 1} value={batchProgress.completed}></progress>
  {/if}

  <div class="batch-strip">
    {#each filtered as item (item.id)}
      <div
        class="thumb-card"
        class:selected={selectedId === item.id}
        role="button"
        tabindex="0"
        onclick={() => onselect(item.id)}
        onkeydown={(e) => {
          if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault();
            onselect(item.id);
          }
        }}
        use:tooltip={`${item.name} (${item.width}×${item.height}) · Click to inspect, brush-fix, or re-export individually.`}
      >
        <div class="thumb-img">
          <img src={thumbUrl(item.id)} alt={item.name} loading="lazy" />
          {#if item.status === 'done'}
            <span class="thumb-badge done"><CheckCircle2 size={12} /></span>
          {:else if item.status === 'edited'}
            <span class="thumb-badge edited"><Edit3 size={11} /></span>
          {:else if item.status === 'failed'}
            <span class="thumb-badge failed"><AlertCircle size={12} /></span>
          {:else if item.status === 'processing'}
            <span class="thumb-badge processing"><LoaderCircle size={12} class="spin" /></span>
          {/if}
          {#if !batchRunning}
            <button
              class="thumb-remove"
              aria-label={`Remove ${item.name}`}
              onclick={(e) => {
                e.stopPropagation();
                onremove(item.id);
              }}
            >
              <X size={11} />
            </button>
          {/if}
        </div>
        <span class="thumb-name">{item.name}</span>
      </div>
    {/each}
  </div>
</section>
