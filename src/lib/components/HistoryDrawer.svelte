<script lang="ts">
  import {
    FolderOpen,
    Trash2,
    History as HistoryIcon,
    ShieldOff,
    Scissors,
    Search,
    WandSparkles,
  } from 'lucide-svelte';
  import { tooltip } from '../tooltip';
  import { desktop, sessionThumbUrl } from '../api';
  import HistoryRemoval from './HistoryRemoval.svelte';
  import type { SessionSummary } from '../types';

  type HistoryTab = 'all' | 'cutouts' | 'refined' | 'metadata';

  let {
    items,
    busy = false,
    demoThumbSrc = '',
    onopen,
    onreveal,
    ondelete,
  }: {
    items: SessionSummary[];
    busy?: boolean;
    demoThumbSrc?: string;
    onopen: (item: SessionSummary) => void;
    onreveal: (path: string) => void;
    ondelete: (id: string) => Promise<boolean>;
  } = $props();

  let tab = $state<HistoryTab>('all');
  let query = $state('');
  let removing = $state<SessionSummary | null>(null);

  const tabs: { id: HistoryTab; label: string; tip: string }[] = [
    { id: 'all', label: 'All', tip: 'Show every locally saved cutout, refined edit, and metadata session.' },
    { id: 'cutouts', label: 'Cutouts', tip: 'Saved AI background-removal sessions.' },
    { id: 'refined', label: 'Refined', tip: 'Sessions with saved Refine Studio manual mask edits.' },
    { id: 'metadata', label: 'Metadata', tip: 'Byte-lossless metadata-stripped sessions.' },
  ];

  function matchesTab(item: SessionSummary, t: HistoryTab): boolean {
    if (t === 'all') return true;
    if (t === 'metadata') return item.mode === 'metadataOnly';
    if (t === 'refined') return item.mode !== 'metadataOnly' && item.manualEditCount > 0;
    return item.mode !== 'metadataOnly';
  }

  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return items.filter((item) => {
      if (!matchesTab(item, tab)) return false;
      if (!q) return true;
      const hay = `${item.name} ${item.format} ${item.mode} ${item.outputPath ?? ''}`.toLowerCase();
      return hay.includes(q);
    });
  });

  function tabCount(t: HistoryTab): number {
    return items.filter((i) => matchesTab(i, t)).length;
  }

  function handleTabKey(e: KeyboardEvent) {
    if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key)) return;
    e.preventDefault();
    const order: HistoryTab[] = ['all', 'cutouts', 'refined', 'metadata'];
    const idx = order.indexOf(tab);
    const next =
      e.key === 'Home'
        ? order[0]
        : e.key === 'End'
          ? order[order.length - 1]
          : order[(idx + (e.key === 'ArrowRight' ? 1 : order.length - 1)) % order.length];
    tab = next;
    (e.currentTarget as HTMLElement)
      .parentElement
      ?.querySelector<HTMLButtonElement>(`#history-tab-${next}`)
      ?.focus();
  }

  function thumbFor(item: SessionSummary): string | null {
    if (!item.hasThumb) return null;
    if (!desktop) return demoThumbSrc || null;
    return sessionThumbUrl(item.id, item.updatedMs);
  }

  function formatRelativeTime(ms: number): string {
    if (!ms) return '';
    const diffSec = Math.max(0, Math.floor((Date.now() - ms) / 1000));
    if (diffSec < 60) return 'Just now';
    if (diffSec < 3600) return `${Math.floor(diffSec / 60)}m ago`;
    if (diffSec < 86400) return `${Math.floor(diffSec / 3600)}h ago`;
    return `${Math.floor(diffSec / 86400)}d ago`;
  }
</script>

<div class="history-tabs" role="tablist" aria-label="Session history categories">
  {#each tabs as t}
    <button
      id={`history-tab-${t.id}`}
      role="tab"
      aria-selected={tab === t.id}
      aria-controls="history-session-list"
      tabindex={tab === t.id ? 0 : -1}
      class:active={tab === t.id}
      onclick={() => (tab = t.id)}
      onkeydown={handleTabKey}
      use:tooltip={t.tip}
    >
      {t.label}
      <span>{tabCount(t.id)}</span>
    </button>
  {/each}
</div>

<div class="history-search">
  <Search size={14} />
  <input
    type="text"
    aria-label="Search history sessions"
    placeholder={`Search ${tabs.find((t) => t.id === tab)?.label.toLowerCase()} sessions…`}
    bind:value={query}
    use:tooltip={'Filter saved sessions by filename, export format, or mode.'}
  />
</div>

{#if removing}
  <HistoryRemoval
    item={removing}
    {busy}
    oncancel={() => (removing = null)}
    onconfirm={async () => {
      const target = removing!;
      const ok = await ondelete(target.id);
      if (ok) removing = null;
      return ok;
    }}
  />
{/if}

<div id="history-session-list" inert={Boolean(removing)} role="tabpanel" aria-labelledby={`history-tab-${tab}`}>
  {#if filtered.length === 0}
    <div style="text-align: center; padding: 44px 16px; color: var(--muted);">
      <HistoryIcon size={28} style="margin: 0 auto 10px; color: var(--accent);" />
      <h3 style="font-size: 13.5px; color: var(--text); margin-bottom: 6px;">
        {query.trim() ? 'No matching sessions' : 'No saved sessions here yet'}
      </h3>
      <p style="font-size: 11.5px; line-height: 1.6;">
        {query.trim()
          ? 'Try another filename or switch category tabs.'
          : 'Processed cutouts, Refine Studio edits, and metadata strips are saved locally as restorable sessions. Click any session to resume without re-running AI.'}
      </p>
    </div>
  {:else}
    {#each filtered as item (item.id)}
      {@const thumb = thumbFor(item)}
      <article class="history-session-card">
        <button
          class="history-open"
          disabled={busy}
          onclick={() => onopen(item)}
          use:tooltip={item.hasCutout
            ? `Restore "${item.name}" with its saved AI mask, manual edits, and slider settings (instant, zero AI re-run).`
            : `Reopen "${item.name}" in the workspace with its saved settings.`}
        >
          <span class="history-thumb">
            {#if thumb}
              <img src={thumb} alt="" />
            {:else if item.mode === 'metadataOnly'}
              <ShieldOff size={18} />
            {:else}
              <Scissors size={18} />
            {/if}
          </span>
          <span class="history-copy">
            <strong title={item.sourcePath}>{item.name}</strong>
            <small>
              {item.outputWidth ?? item.width}×{item.outputHeight ?? item.height} · {item.format.toUpperCase()}
              {#if item.updatedMs}· {formatRelativeTime(item.updatedMs)}{/if}
            </small>
            <span class="history-badges">
              {#if item.mode === 'metadataOnly'}
                <span class="h-badge">Metadata stripped</span>
              {:else}
                <span class="h-badge ok">Cutout</span>
                {#if item.modelId}
                  <span class="h-badge">{item.modelId}</span>
                {/if}
                {#if item.manualEditCount > 0}
                  <span class="h-badge accent">
                    <WandSparkles size={9} /> {item.manualEditCount} {item.manualEditCount === 1 ? 'edit' : 'edits'}
                  </span>
                {/if}
                {#if item.outputPath}
                  <span class="h-badge">Exported</span>
                {/if}
              {/if}
            </span>
          </span>
        </button>

        <div class="history-card-actions">
          {#if item.outputPath}
            <button
              class="icon-button"
              aria-label={`Reveal exported ${item.name} in Explorer`}
              onclick={() => item.outputPath && onreveal(item.outputPath)}
              use:tooltip={'Reveal exported file in Windows Explorer.'}
            >
              <FolderOpen size={14} />
            </button>
          {/if}
          <button
            class="icon-button"
            aria-label={`Remove ${item.name} from local history`}
            disabled={busy}
            onclick={() => {
              if (!busy) removing = item;
            }}
            use:tooltip={'Remove this cached session from local history (your original and exported files stay untouched).'}
          >
            <Trash2 size={14} />
          </button>
        </div>
      </article>
    {/each}
  {/if}
</div>
