<script lang="ts">
  import { onMount, tick } from 'svelte';
  import type { SessionSummary } from '../types';

  let {
    item,
    busy,
    onconfirm,
    oncancel,
  }: {
    item: SessionSummary;
    busy: boolean;
    onconfirm: () => Promise<boolean>;
    oncancel: () => void;
  } = $props();

  let cancelBtn = $state<HTMLButtonElement | undefined>(undefined);
  let pending = $state(false);
  let failure = $state('');

  const scope = $derived(
    item.mode === 'metadataOnly'
      ? 'This saved metadata-strip session will be removed from local history. Your original and stripped files on disk are kept.'
      : item.manualEditCount > 0
        ? `This cached cutout session and its ${item.manualEditCount} saved manual mask edit(s) will be deleted. Your original and exported files on disk are kept.`
        : 'This cached cutout session and its saved mask will be deleted. Your original and exported files on disk are kept.'
  );

  async function confirm() {
    if (pending || busy) return;
    pending = true;
    failure = '';
    try {
      if (!(await onconfirm())) {
        failure = 'Removal could not be confirmed. Try again.';
      }
    } catch (e) {
      failure = String(e);
    } finally {
      pending = false;
    }
  }

  onMount(() => {
    const trigger = document.activeElement as HTMLElement | null;
    cancelBtn?.focus();
    return () => {
      void tick().then(() => {
        const target = trigger?.isConnected
          ? trigger
          : document.querySelector<HTMLElement>('[aria-label="Search history sessions"]');
        if (target && !target.closest('[inert]')) target.focus();
      });
    };
  });
</script>

<div
  class="history-removal"
  role="alertdialog"
  tabindex="-1"
  aria-labelledby="history-removal-title"
  aria-describedby="history-removal-scope"
>
  <h3 id="history-removal-title">Remove {item.name}?</h3>
  <p id="history-removal-scope">{scope} This cannot be undone.</p>
  {#if failure}
    <p class="removal-error" role="alert">{failure}</p>
  {/if}
  <div class="removal-actions">
    <button bind:this={cancelBtn} class="secondary" disabled={busy || pending} onclick={oncancel}>
      Keep it
    </button>
    <button class="secondary discard-btn" disabled={busy || pending} onclick={confirm}>
      {pending ? 'Removing…' : 'Remove from history'}
    </button>
  </div>
</div>
