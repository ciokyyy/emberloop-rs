<script lang="ts">
  import { collapse } from '$lib/motion';
  import { foldLabel, liveLine } from '$lib/workFold';
  import type { ToolRun } from '$lib/toolRuns';
  import ToolFeed from './ToolFeed.svelte';

  let {
    runs,
    live,
    open,
    ontoggle,
    liveThinking = true
  }: { runs: ToolRun[]; live: boolean; open: boolean; ontoggle: () => void; liveThinking?: boolean } = $props();

  let now = $state(Date.now());
  $effect(() => {
    if (!live) return;
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });

  const line = $derived(liveLine(runs));
  const fold = $derived(foldLabel(runs));
  const startedAt = $derived(runs.find((run) => run.startedAt)?.startedAt);
  const elapsed = $derived.by(() => {
    const done = runs.reduce((sum, run) => sum + (run.status === 'running' ? 0 : run.elapsedMs || 0), 0);
    const secs = Math.round((startedAt ? Math.max(0, now - startedAt) : done) / 1000);
    return `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, '0')}`;
  });
  const rowClass =
    'group/row flex min-h-[44px] w-full items-center gap-2.5 rounded-lg px-2 text-left select-none hover:bg-surface-2 focus-visible:ring-1 focus-visible:ring-border focus-visible:outline-none sm:min-h-[28px]';
  const dotTone = $derived(line.failed ? 'bg-status-failed' : 'running-dot bg-status-working');
  const liveTone = $derived(line.failed ? 'text-status-failed' : 'text-status-working');
</script>

<button
  type="button"
  class={rowClass}
  data-testid={live ? 'live-line' : 'work-fold'}
  aria-expanded={open}
  onclick={ontoggle}
>
  {#if live}
    <span class="h-[5px] w-[5px] shrink-0 rounded-full {dotTone}" aria-hidden="true"></span>
    {#if line.wrap}
      <span class="min-w-0 flex-1">
        <span class="block whitespace-pre-line text-[13px] [overflow-wrap:anywhere] {line.failed ? 'text-status-failed' : 'text-fg-1'}">{line.intent}</span>
        {#if line.call}<span class="block truncate font-mono text-[12px] text-fg-4">{line.call}</span>{/if}
      </span>
    {:else}
      <span class="min-w-0 truncate text-[13px] {line.failed ? 'text-status-failed' : 'text-fg-1'}">{line.intent}</span>
      <span class="min-w-0 flex-1 truncate font-mono text-[12px] text-fg-4">{line.call ? `· ${line.call}` : ''}</span>
    {/if}
    <span class="shrink-0 text-xs tabular-nums {liveTone}">{elapsed}</span>
  {:else}
    <span class="h-px w-6 shrink-0 bg-border" aria-hidden="true"></span>
    <span class="min-w-0 truncate text-xs {fold.failed ? 'text-status-failed' : 'text-fg-3'}">{fold.text}</span>
    <span class="shrink-0 text-[13px] leading-none text-fg-4 transition-transform duration-100 {open ? 'rotate-90' : ''}" aria-hidden="true">›</span>
    <span class="h-px min-w-0 flex-1 bg-border" aria-hidden="true"></span>
  {/if}
</button>
{#if open}
  <div transition:collapse|global class="min-w-0">
    <ToolFeed {runs} {liveThinking} />
  </div>
{/if}
