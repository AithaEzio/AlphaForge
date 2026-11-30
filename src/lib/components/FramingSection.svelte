<script lang="ts">
  import { Crop, RotateCcw } from 'lucide-svelte';
  import { tooltip } from '../tooltip';
  import SliderControl from './SliderControl.svelte';
  import {
    defaultFraming,
    type BackgroundKind,
    type FramingSettings,
    type LoadedImageSummary,
    type MarginUnit,
  } from '../types';

  let {
    item,
    framing,
    inRefineStudio = false,
    showHeader = true,
    onframingchange,
  }: {
    item: LoadedImageSummary | null;
    framing: FramingSettings;
    inRefineStudio?: boolean;
    showHeader?: boolean;
    onframingchange: (next: FramingSettings) => void;
  } = $props();

  const defaults = defaultFraming();

  function setFrm<K extends keyof FramingSettings>(key: K, value: FramingSettings[K]) {
    onframingchange({ ...framing, [key]: value });
  }

  function resetAll() {
    onframingchange(defaultFraming());
  }

  const marginDirty = $derived(
    Math.abs(framing.margin - defaults.margin) > 1e-4 || framing.marginUnit !== defaults.marginUnit
  );
  const bgColorDirty = $derived(
    framing.backgroundColor.toLowerCase() !== defaults.backgroundColor.toLowerCase()
  );
  const outlineColorDirty = $derived(
    framing.outlineColor.toLowerCase() !== defaults.outlineColor.toLowerCase()
  );
</script>

{#if showHeader}
  <div class="section-title">
    <span><Crop size={14} /> Framing &amp; Background</span>
    <button
      type="button"
      class="text-button"
      onclick={resetAll}
      use:tooltip={'Reset Auto-crop, margin, background fill, blur, and sticker outline to defaults.'}
    >
      Reset
    </button>
  </div>
{/if}

<label
  class="check-row"
  use:tooltip={inRefineStudio
    ? 'Tightly trims transparent padding on export. In Refine Studio, a dashed Auto-Crop guide previews the crop without hiding editable edges.'
    : 'Tightly trims empty transparent padding around the subject bounding box (true WYSIWYG dimensions).'}
>
  <input
    type="checkbox"
    checked={framing.autoCrop}
    onchange={(e) => setFrm('autoCrop', e.currentTarget.checked)}
  />
  <span>
    Auto-crop to subject
    {#if framing.autoCrop}
      {#if inRefineStudio}
        <small>Shown as dashed guide while refining</small>
      {:else if item?.outputWidth && item?.outputHeight}
        <small>Output: {item.outputWidth}×{item.outputHeight} px</small>
      {/if}
    {/if}
  </span>
</label>

{#if framing.autoCrop}
  <div class="control-row">
    <div class="control-label">
      <span>Crop margin</span>
      <span class="control-value-group">
        <b>{framing.margin}{framing.marginUnit === 'percent' ? '%' : ' px'}</b>
        <button
          type="button"
          class="slider-reset-btn"
          class:dirty={marginDirty}
          disabled={!marginDirty}
          aria-label="Reset crop margin to 0 px"
          onclick={() => onframingchange({ ...framing, margin: 0, marginUnit: 'px' })}
          use:tooltip={marginDirty ? 'Reset crop margin to default (0 px).' : 'Crop margin is at default (0 px).'}
        >
          <RotateCcw size={11} />
        </button>
      </span>
    </div>
    <div style="display: grid; grid-template-columns: 1fr 74px; gap: 6px;">
      <input
        type="number"
        min="0"
        max="500"
        value={framing.margin}
        onchange={(e) => setFrm('margin', Math.max(0, Number(e.currentTarget.value) || 0))}
        use:tooltip={'Uniform margin padding added around all 4 sides of the auto-cropped subject.'}
      />
      <select
        value={framing.marginUnit}
        onchange={(e) => setFrm('marginUnit', e.currentTarget.value as MarginUnit)}
        use:tooltip={'Choose margin units: exact pixels (px) or percentage (%) of the subject size.'}
      >
        <option value="px">px</option>
        <option value="percent">%</option>
      </select>
    </div>
  </div>
{/if}

<div class="control-row">
  <div class="control-label">
    <span>Background fill</span>
    <span class="control-value-group">
      <button
        type="button"
        class="slider-reset-btn"
        class:dirty={framing.background !== 'transparent'}
        disabled={framing.background === 'transparent'}
        aria-label="Reset background fill to Alpha"
        onclick={() => setFrm('background', 'transparent')}
        use:tooltip={framing.background !== 'transparent'
          ? 'Reset background fill to transparent Alpha.'
          : 'Background fill is at default (Alpha).'}
      >
        <RotateCcw size={11} />
      </button>
    </span>
  </div>
  <div class="seg-grid cols-3">
    {#each [
      ['transparent', 'Alpha', 'Keep transparent alpha background (32-bit RGBA).'],
      ['solid', 'Solid', 'Composite subject onto a solid color background.'],
      ['blur', 'Blur BG', 'Keep the original background softly blurred behind the subject (bokeh portrait effect).'],
    ] as [val, label, tip]}
      <button
        type="button"
        class="seg-btn"
        class:active={framing.background === val}
        onclick={() => setFrm('background', val as BackgroundKind)}
        use:tooltip={tip}
      >
        {label}
      </button>
    {/each}
  </div>
</div>

{#if framing.background === 'solid'}
  <div class="control-row">
    <div class="control-label">
      <span>Background color</span>
      <span class="control-value-group">
        <b>{framing.backgroundColor.toUpperCase()}</b>
        <button
          type="button"
          class="slider-reset-btn"
          class:dirty={bgColorDirty}
          disabled={!bgColorDirty}
          aria-label="Reset background color to #ffffff"
          onclick={() => setFrm('backgroundColor', defaults.backgroundColor)}
          use:tooltip={bgColorDirty ? 'Reset background color to #FFFFFF.' : 'Background color is at default (#FFFFFF).'}
        >
          <RotateCcw size={11} />
        </button>
      </span>
    </div>
    <div style="display: flex; align-items: center; gap: 8px;">
      <input
        type="color"
        value={framing.backgroundColor}
        oninput={(e) => setFrm('backgroundColor', e.currentTarget.value)}
        style="width: 38px; height: 32px; padding: 2px; border-radius: 6px; border: 1px solid var(--line); background: var(--deep);"
        use:tooltip={'Pick a solid background fill color.'}
      />
      <input
        type="text"
        value={framing.backgroundColor}
        onchange={(e) => setFrm('backgroundColor', e.currentTarget.value)}
        use:tooltip={'Enter a hex background color (e.g. #ffffff or #181a24).'}
      />
    </div>
  </div>
{:else if framing.background === 'blur'}
  <SliderControl
    label="Blur strength"
    value={framing.blurRadius}
    defaultValue={defaults.blurRadius}
    min={2}
    max={48}
    step={2}
    display={`${framing.blurRadius} px`}
    defaultDisplay={`${defaults.blurRadius} px`}
    hint="Gaussian-style bokeh blur radius applied to the original background behind the cutout."
    onchange={(v) => setFrm('blurRadius', v)}
  />
{/if}

<SliderControl
  label="Sticker outline"
  value={framing.outlineWidth}
  defaultValue={defaults.outlineWidth}
  min={0}
  max={24}
  step={1}
  display={framing.outlineWidth === 0 ? 'Off' : `${framing.outlineWidth} px`}
  defaultDisplay="Off"
  hint="Adds a crisp colored sticker border cleanly behind the subject silhouette."
  onchange={(v) => setFrm('outlineWidth', v)}
/>

{#if framing.outlineWidth > 0}
  <div class="control-row">
    <div class="control-label">
      <span>Outline color</span>
      <span class="control-value-group">
        <b>{framing.outlineColor.toUpperCase()}</b>
        <button
          type="button"
          class="slider-reset-btn"
          class:dirty={outlineColorDirty}
          disabled={!outlineColorDirty}
          aria-label="Reset outline color to #ffffff"
          onclick={() => setFrm('outlineColor', defaults.outlineColor)}
          use:tooltip={outlineColorDirty ? 'Reset sticker outline color to #FFFFFF.' : 'Outline color is at default (#FFFFFF).'}
        >
          <RotateCcw size={11} />
        </button>
      </span>
    </div>
    <div style="display: flex; align-items: center; gap: 8px;">
      <input
        type="color"
        value={framing.outlineColor}
        oninput={(e) => setFrm('outlineColor', e.currentTarget.value)}
        style="width: 38px; height: 32px; padding: 2px; border-radius: 6px; border: 1px solid var(--line); background: var(--deep);"
        use:tooltip={'Pick a color for the sticker outline border.'}
      />
      <input
        type="text"
        value={framing.outlineColor}
        onchange={(e) => setFrm('outlineColor', e.currentTarget.value)}
        use:tooltip={'Enter a hex sticker outline color (e.g. #ffffff).'}
      />
    </div>
  </div>
{/if}
