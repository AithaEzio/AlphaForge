<script lang="ts">
  export type EngineLightState = 'ready' | 'standby' | 'running' | 'checking' | 'attention';
  let { state: status, label }: { state: EngineLightState; label: string } = $props();
</script>

<span class="engine-indicator" data-state={status}>
  <span class="engine-light" aria-hidden="true"></span>
  <span class="engine-label">{label}</span>
</span>
