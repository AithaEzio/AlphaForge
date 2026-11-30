<script lang="ts">
  import { onMount, type Snippet } from 'svelte';
  import { X, ChevronDown } from 'lucide-svelte';
  import { tooltip } from '../tooltip';

  let {
    title,
    subtitle = '',
    onclose,
    children,
    navigation,
    reveal = 0,
  }: {
    title: string;
    subtitle?: string;
    onclose: () => void;
    children: Snippet;
    navigation?: Snippet;
    reveal?: number;
  } = $props();

  let heading: HTMLHeadingElement;
  let collapsed = $state(false);

  $effect(() => {
    void reveal;
    collapsed = false;
  });

  onMount(() => {
    heading?.focus();
  });
</script>

<div class="drawer" class:collapsed role="dialog" aria-modal="false" aria-label={title} tabindex="-1">
  <div class="drawer-heading">
    <div>
      <h2 bind:this={heading} tabindex="-1">{title}</h2>
      {#if subtitle}<p>{subtitle}</p>{/if}
    </div>
    <div class="drawer-buttons">
      <button
        class="icon-button"
        aria-label={(collapsed ? 'Expand ' : 'Collapse ') + title}
        aria-expanded={!collapsed}
        use:tooltip={(collapsed ? 'Expand ' : 'Collapse ') + title + ' without closing it.'}
        onclick={() => (collapsed = !collapsed)}
      >
        <ChevronDown size={16} />
      </button>
      <button
        class="icon-button"
        aria-label={'Close ' + title}
        use:tooltip={'Close ' + title + ' · Escape'}
        onclick={onclose}
      >
        <X size={18} />
      </button>
    </div>
  </div>
  {#if navigation && !collapsed}
    <div class="drawer-navigation">{@render navigation()}</div>
  {/if}
  {#if !collapsed}
    <div class="drawer-body">{@render children()}</div>
  {/if}
</div>
