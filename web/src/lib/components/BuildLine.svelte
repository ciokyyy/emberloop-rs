<script lang="ts">
  import type { BuildSummary } from '$lib/api/types';
  import { cn } from '$lib/utils';

  let {
    build,
    working = false,
    href
  }: { build: BuildSummary; working?: boolean; href: string } = $props();

  const QUIET_MS = 5 * 60 * 1000;
  const dimmed = $derived(!working && build.ageMs > QUIET_MS);
  const percent = $derived(build.total > 0 ? Math.round((build.done / build.total) * 100) : 0);
  const minutes = $derived(Math.floor(build.ageMs / 60_000));
</script>

<a
  class="flex h-6 items-center gap-2 pr-2 pl-5 text-[10px] leading-none"
  data-testid="build-line"
  data-dimmed={dimmed ? 'true' : 'false'}
  aria-label={`Spec ${build.spec}: ${build.done} of ${build.total} done`}
  {href}
>
  <span class="h-[3px] w-[120px] shrink-0 overflow-hidden rounded-full bg-track">
    <span
      class={cn('block h-full rounded-full', !dimmed && build.building ? 'bg-status-working' : 'bg-fg-4')}
      style:width={`${percent}%`}
      data-testid="build-bar"
    ></span>
  </span>
  <span class="font-mono tabular-nums text-fg-3">{build.done}/{build.total}</span>
  <span class={cn(dimmed ? 'text-fg-4' : build.building ? 'text-status-working' : 'text-fg-3')}>
    {build.building ? 'building' : 'idle'}
  </span>
  {#if build.parked > 0}
    <span class="text-status-needs">· {build.parked} parked</span>
  {/if}
  {#if minutes >= 5}
    <span class="ml-auto text-fg-4">{minutes}m</span>
  {/if}
</a>
