<script lang="ts">
  import { cn } from '$lib/utils';
  import { rise } from '$lib/motion';
  import { SlidersHorizontal } from '@lucide/svelte';

  let {
    onsettings,
    onstatus = () => {},
    onproviders,
    onusage,
    up = false,
    block = false,
    onproject
  }: {
    onsettings: () => void;
    onstatus?: () => void;
    onproviders: () => void;
    onusage: () => void;
    up?: boolean;
    block?: boolean;
    onproject?: () => void;
  } = $props();

  let moreOpen = $state(false);
  let moreBox: HTMLElement | undefined = $state();

  function go(open: () => void) {
    moreOpen = false;
    open();
  }

  $effect(() => {
    if (!moreOpen) return;
    const onPointerDown = (event: PointerEvent) => {
      if (moreBox && event.target instanceof Node && !moreBox.contains(event.target)) moreOpen = false;
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') moreOpen = false;
    };
    window.addEventListener('pointerdown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  });
</script>

<div class={cn('relative', block ? 'min-w-0 flex-1' : 'shrink-0')} bind:this={moreBox}>
  <button
    type="button"
    class={cn(
      block && 'w-full justify-between',
      onproject ? 'size-9 shrink-0 justify-center' : 'h-9 gap-1.5 px-3',
      'flex items-center rounded-lg border border-border bg-surface-1 text-[13px] hover:bg-surface-2',
      moreOpen ? 'text-fg-1' : 'text-fg-2'
    )}
    aria-label="Settings"
    aria-haspopup="menu"
    aria-expanded={moreOpen}
    onclick={() => (moreOpen = !moreOpen)}
  >
    {#if onproject}
      <SlidersHorizontal class="size-4" />
    {:else}
      Settings
      <svg viewBox="0 0 24 24" class={cn('h-4 w-4 fill-none stroke-current stroke-[1.75] transition-transform', moreOpen && 'rotate-180')} aria-hidden="true"><path d="m6 9 6 6 6-6" /></svg>
    {/if}
  </button>
  {#if moreOpen}
    <div
      role="menu"
      aria-label="Settings navigation"
      class={cn('absolute z-30 flex w-44 flex-col gap-0.5 rounded-xl border border-border bg-surface-2 p-1 shadow-lg', up ? 'bottom-full left-0 mb-2' : 'top-full right-0 mt-2')}
      transition:rise
    >
    {#if onproject}
    <button
      type="button"
      role="menuitem"
      class="row flex items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-[12px] text-fg-2 hover:text-fg-1"
      onclick={() => go(onproject)}
    >
      <SlidersHorizontal class="size-4 shrink-0" />
      Project settings
    </button>
    {/if}
    <button
      type="button"
      role="menuitem"
      class="row flex items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-[12px] text-fg-2 hover:text-fg-1"
      onclick={() => go(onusage)}
    >
      <svg viewBox="0 0 24 24" class="h-4 w-4 shrink-0 fill-none stroke-current stroke-[1.75]" aria-hidden="true"><path d="M3 3v16a2 2 0 0 0 2 2h16" /><path d="M18 17V9" /><path d="M13 17V5" /><path d="M8 17v-3" /></svg>
      Usage
    </button>
    <button
      type="button"
      role="menuitem"
      class="row flex items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-[12px] text-fg-2 hover:text-fg-1"
      onclick={() => go(onproviders)}
    >
      <svg viewBox="0 0 24 24" class="h-4 w-4 shrink-0 fill-none stroke-current stroke-[1.75]" aria-hidden="true"><path d="M6.3 20.3a2.4 2.4 0 0 0 3.4 0L12 18l-6-6-2.3 2.3a2.4 2.4 0 0 0 0 3.4Z" /><path d="m2 22 3-3" /><path d="M7.5 13.5 10 11" /><path d="M10.5 16.5 13 14" /><path d="m18 3-4 4h6l-4 4" /></svg>
      Providers
    </button>
    <button
      type="button"
      role="menuitem"
      class="row flex items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-[12px] text-fg-2 hover:text-fg-1"
      onclick={() => go(onstatus)}
    >
      <svg viewBox="0 0 24 24" class="h-4 w-4 shrink-0 fill-none stroke-current stroke-[1.75]" aria-hidden="true"><path d="M22 12h-4l-3 7-4-14-3 7H2" /></svg>
      Status
    </button>
    <button
      type="button"
      role="menuitem"
      class="row flex items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-[12px] text-fg-2 hover:text-fg-1"
      onclick={() => go(onsettings)}
    >
      <svg viewBox="0 0 24 24" class="h-4 w-4 shrink-0 fill-none stroke-current stroke-[1.75]" aria-hidden="true"><path d="M21 4h-7" /><path d="M10 4H3" /><path d="M21 12h-9" /><path d="M8 12H3" /><path d="M21 20h-5" /><path d="M12 20H3" /><path d="M14 2v4" /><path d="M8 10v4" /><path d="M16 18v4" /></svg>
      Settings
    </button>
    </div>
  {/if}
</div>

