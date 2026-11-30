<script lang="ts">
  import { Search, ChevronDown, ArrowRight } from 'lucide-svelte';
  import { helpTopics, helpMatches } from '../help';
  import { tooltip } from '../tooltip';

  let { onclose }: { onclose: () => void } = $props();
  let query = $state('');
  const filtered = $derived(helpTopics.filter((t) => helpMatches(t, query)));
</script>

<div class="drawer-search">
  <Search size={15} />
  <input
    aria-label="Search Help"
    placeholder="Search features, halos, metadata, shortcuts…"
    bind:value={query}
    use:tooltip={'Filter help topics by keyword.'}
  />
</div>

{#if !query.trim()}
  <div class="quick-start-card">
    <span class="eyebrow">QUICK START</span>
    <h3>Drop anime art. Forge clean alpha.</h3>
    <ol>
      <li>Drop PNG, JPG, or WebP files (or a whole folder) or press <kbd>Ctrl+V</kbd></li>
      <li>Choose <b>Remove BG</b>, <b>BG + Strip Meta</b>, or <b>Metadata Only</b></li>
      <li>Inspect hair on Black (<kbd>A</kbd>) / White (<kbd>B</kbd>) and fine-tune edge sliders or Keep/Erase brush</li>
      <li>Copy transparent PNG (<kbd>Ctrl+C</kbd>) or export lossless PNG / WebP / Masked PSD / JPG (<kbd>Ctrl+S</kbd>)</li>
    </ol>
    <button class="secondary" onclick={onclose}>
      Got it, let’s forge <ArrowRight size={14} />
    </button>
  </div>
{/if}

{#each filtered as topic}
  <details class="help-topic">
    <summary>
      <div>
        <strong>{topic.title}</strong>
        <small>{topic.tag}</small>
      </div>
      <ChevronDown size={15} />
    </summary>
    <p>{topic.text}</p>
  </details>
{/each}

{#if filtered.length === 0}
  <p style="font-size: 12px; color: var(--muted); text-align: center; padding: 24px 8px;">
    No matching topic. Try “halo”, “metadata”, “JPG”, “PSD”, or “Vulkan”.
  </p>
{/if}
