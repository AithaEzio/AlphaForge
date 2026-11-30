<script lang="ts">
  import { RotateCcw } from 'lucide-svelte';
  import { tooltip } from '../tooltip';

  let {
    label,
    value,
    defaultValue,
    min,
    max,
    step,
    display,
    defaultDisplay,
    hint,
    disabled = false,
    onchange,
  }: {
    label: string;
    value: number;
    defaultValue: number;
    min: number;
    max: number;
    step: number;
    display: string;
    defaultDisplay: string;
    hint: string;
    disabled?: boolean;
    onchange: (next: number) => void;
  } = $props();

  const dirty = $derived(Math.abs(value - defaultValue) > 1e-4);

  function reset() {
    if (!disabled && dirty) onchange(defaultValue);
  }
</script>

<div class="control-row">
  <div class="control-label">
    <span>{label}</span>
    <span class="control-value-group">
      <b>{display}</b>
      <button
        type="button"
        class="slider-reset-btn"
        class:dirty
        disabled={disabled || !dirty}
        aria-label={`Reset ${label} to ${defaultDisplay}`}
        onclick={reset}
        use:tooltip={dirty
          ? `Reset ${label} to default (${defaultDisplay}).`
          : `${label} is at default (${defaultDisplay}).`}
      >
        <RotateCcw size={11} />
      </button>
    </span>
  </div>
  <input
    type="range"
    {min}
    {max}
    {step}
    {value}
    {disabled}
    oninput={(e) => onchange(Number(e.currentTarget.value))}
    ondblclick={reset}
    use:tooltip={`${hint} (Double-click slider or click ↺ to reset to ${defaultDisplay}.)`}
  />
</div>
