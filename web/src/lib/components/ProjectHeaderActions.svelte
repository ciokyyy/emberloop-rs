<script lang="ts">
  import { PanelsTopLeft, SlidersHorizontal } from '@lucide/svelte';

  let { onopenproject, ontools }: { onopenproject: () => void; ontools: () => void } = $props();
</script>

<button
  type="button"
  class="grid size-8 shrink-0 place-items-center rounded-xl border border-border bg-surface-1 text-fg-2 hover:bg-surface-3 hover:text-fg-1"
  aria-label="Project tools"
  title="Project tools"
  onclick={ontools}
>
  <PanelsTopLeft class="size-4" />
</button>
<button
  type="button"
  class="grid size-8 shrink-0 place-items-center rounded-xl border border-border bg-surface-1 text-fg-2 hover:bg-surface-3 hover:text-fg-1"
  aria-label="Project settings"
  title="Project settings"
  onclick={onopenproject}
>
  <SlidersHorizontal class="size-4" />
</button>
