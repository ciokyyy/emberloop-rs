<script lang="ts">
  import { api } from '$lib/api';
  import type { UsageView } from '$lib/api/types';

  let { provider, working = false }: { provider: string | null; working?: boolean } = $props();

  let windows = $state<UsageView['windows']>([]);
  let picked = $state('');

  const shown = $derived(
    windows.find((entry) => entry.label === picked) ??
      windows.find((entry) => entry.label.endsWith('5-hour')) ??
      windows[0]
  );
  const tone = (percent: number) => (percent >= 90 ? 'bg-status-failed' : percent >= 70 ? 'bg-status-needs' : 'bg-status-done');

  function resets(value: string | null | undefined) {
    const at = new Date(value && /^\d+$/.test(value) ? Number(value) * 1000 : (value ?? NaN));
    const minutes = Math.round((at.getTime() - Date.now()) / 60000);
    if (Number.isNaN(minutes) || minutes <= 0) return '';
    return minutes < 60 ? `resets in ${minutes}m` : `resets in ${Math.floor(minutes / 60)}h ${minutes % 60}m`;
  }

  function next() {
    if (!shown) return;
    picked = windows[(windows.indexOf(shown) + 1) % windows.length].label;
  }

  $effect(() => {
    const id = provider;
    if (!id || working) return;
    let stale = false;
    api.providerUsage(id).then(
      (view) => { if (!stale) windows = view.windows; },
      () => { if (!stale) windows = []; }
    );
    return () => { stale = true; };
  });
</script>

{#if provider && shown}
  <button
    type="button"
    class="flex h-6 w-full shrink-0 items-center gap-2 border-b border-border px-4 text-[11px] text-fg-3 hover:bg-surface-2"
    title="Show the next quota window"
    onclick={next}
  >
    <span>{shown.label}</span>
    <span class="font-mono text-fg-2">{Math.round(shown.usedPercent)}%</span>
    <span class="h-[3px] max-w-40 flex-1 overflow-hidden rounded-full bg-surface-3">
      <span class="block h-full {tone(shown.usedPercent)}" style="width:{Math.min(100, shown.usedPercent)}%"></span>
    </span>
    <span class="truncate">{resets(shown.resetsAt)}</span>
  </button>
{/if}
