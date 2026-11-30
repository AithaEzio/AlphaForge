<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { ArrowRight } from 'lucide-svelte';
  import { dismissTooltips } from '../tooltip';
  import { appVersion } from '../version';

  let {
    workspaceReady = false,
    engineReady = false,
    engineLabel = 'Checking components',
    attention = false,
    reduced = false,
    onclose,
  }: {
    workspaceReady?: boolean;
    engineReady?: boolean;
    engineLabel?: string;
    attention?: boolean;
    reduced?: boolean;
    onclose: () => void;
  } = $props();

  let revealing = $state(false);
  let entered = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let entryTimer: ReturnType<typeof setTimeout> | undefined;
  let skip: HTMLButtonElement;

  const progress = $derived(workspaceReady ? (engineReady || attention ? 100 : 65) : 25);

  onMount(() => {
    dismissTooltips();
    skip?.focus();
    entryTimer = setTimeout(() => (entered = true), 1600);
  });

  $effect(() => {
    if (workspaceReady && engineReady && entered && !revealing) {
      revealing = true;
      timer = setTimeout(
        onclose,
        reduced || matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 480
      );
    }
  });

  onDestroy(() => {
    clearTimeout(timer);
    clearTimeout(entryTimer);
  });
</script>

<div class="curtain" class:revealing role="dialog" aria-modal="true" aria-label="Starting AlphaForge">
  <div class="curtain-pane left"></div>
  <div class="curtain-pane right"></div>
  <div class="curtain-content">
    <div class="curtain-brand">
      <div class="curtain-logo"><img src="/logo.png" alt="AlphaForge" /></div>
      <h1>Alpha<span>Forge</span></h1>
      <p>Lossless cutouts. Zero bloat. Local speed.</p>
    </div>
    <div class="curtain-launch">
      <span class="eyebrow">LOCAL ANIME MATTING STUDIO</span>
      <div class="startup-progress" role="status" aria-live="polite">
        <span>{attention ? 'ToonOut engine setup available' : workspaceReady ? 'Ready to forge clean alpha' : 'Opening your workspace…'}</span>
        <progress max="100" value={progress} aria-label="Startup checks"></progress>
      </div>
      <div class="startup-checks">
        <span class:complete={workspaceReady}><i></i>Workspace <b>{workspaceReady ? 'Ready' : 'Preparing'}</b></span>
        <span class:complete={engineReady} class:attention><i></i>ToonOut Engine <b>{engineLabel}</b></span>
      </div>
      <button class="curtain-skip" bind:this={skip} onclick={onclose}>
        {attention ? 'Open workspace (Setup in Engine)' : 'Open workspace'}
        <ArrowRight size={15} />
        <kbd>Esc</kbd>
      </button>
      <p class="curtain-credit">Made by <strong>Aitha</strong> and AI<span>💕</span>.</p>
      <small style="color: var(--muted); font-size: 10px;">v{appVersion} · Everything stays on your PC</small>
    </div>
  </div>
</div>
