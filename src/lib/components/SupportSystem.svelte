<script lang="ts">
  import { onMount } from 'svelte';
  import { desktop } from '../api';
  import { idleForReminder, supportEvent, type SupportClaim } from '../support';
  import SupportDialog from './SupportDialog.svelte';

  let {
    ready,
    blocked,
    open = $bindable(false),
  }: { ready: boolean; blocked: boolean; open?: boolean } = $props();

  let claim = $state<SupportClaim | null>(null);

  onMount(() => {
    if (!desktop) return;
    let disposed = false;
    let checking = false;
    let opened = false;
    let disabled = false;
    let lastActivity = performance.now();
    let nextCheck = 0;
    let wasBlocked = true;
    const pointers = new Set<number>();

    const activity = () => (lastActivity = performance.now());
    const down = (event: PointerEvent) => {
      pointers.add(event.pointerId);
      activity();
    };
    const up = (event: PointerEvent) => {
      pointers.delete(event.pointerId);
      activity();
    };
    const blur = () => {
      pointers.clear();
      activity();
    };

    async function check() {
      const now = performance.now();
      const input =
        document.activeElement?.matches('input,textarea,select,[contenteditable="true"]') ?? false;
      const unavailable =
        !ready ||
        blocked ||
        input ||
        pointers.size > 0 ||
        document.visibilityState !== 'visible' ||
        !document.hasFocus();
      if (unavailable || wasBlocked) lastActivity = now;
      wasBlocked = unavailable;
      if (disposed || checking || disabled || !ready || now < nextCheck) return;
      checking = true;
      nextCheck = now + 5000;
      try {
        if (!opened) {
          await supportEvent({ kind: 'workspace' });
          opened = true;
        }
        const status = await supportEvent({ kind: 'status' });
        if (disposed) return;
        if (status.disabled) {
          disabled = true;
          claim = null;
          open = false;
          return;
        }
        if (
          claim ||
          !status.pending ||
          status.waitMs > 0 ||
          !idleForReminder(
            lastActivity,
            performance.now(),
            blocked || input || pointers.size > 0,
            document.visibilityState === 'visible' && document.hasFocus()
          )
        ) {
          return;
        }
        const result = await supportEvent({ kind: 'claim' });
        if (result.claim) {
          if (
            disposed ||
            !idleForReminder(
              lastActivity,
              performance.now(),
              blocked || pointers.size > 0,
              document.visibilityState === 'visible' && document.hasFocus()
            )
          ) {
            const id = result.claim.id;
            setTimeout(() => void supportEvent({ kind: 'dismiss', claimId: id }).catch(() => {}), 5000);
            return;
          }
          claim = result.claim;
          open = true;
        }
      } catch {
        // Optional reminder service never surfaces as an app error.
      } finally {
        checking = false;
      }
    }

    const timer = setInterval(() => void check(), 1000);
    window.addEventListener('pointerdown', down, true);
    window.addEventListener('pointerup', up, true);
    window.addEventListener('pointercancel', up, true);
    window.addEventListener('keydown', activity, true);
    window.addEventListener('wheel', activity, { passive: true, capture: true });
    window.addEventListener('blur', blur);
    document.addEventListener('visibilitychange', activity);
    return () => {
      disposed = true;
      clearInterval(timer);
      window.removeEventListener('pointerdown', down, true);
      window.removeEventListener('pointerup', up, true);
      window.removeEventListener('pointercancel', up, true);
      window.removeEventListener('keydown', activity, true);
      window.removeEventListener('wheel', activity, true);
      window.removeEventListener('blur', blur);
      document.removeEventListener('visibilitychange', activity);
    };
  });

  async function dismiss() {
    const id = claim?.id;
    if (!id) return;
    try {
      await supportEvent({ kind: 'dismiss', claimId: id });
    } catch {
      // Durable claim prevents repeats
    }
    claim = null;
    open = false;
  }
</script>

{#if claim}
  <SupportDialog kind={claim.kind} ondismiss={dismiss} />
{/if}
