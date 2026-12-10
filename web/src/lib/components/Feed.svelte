<script lang="ts">
  import { tick } from 'svelte';
  import { get } from 'svelte/store';
  import { createVirtualizer } from '@tanstack/svelte-virtual';
  import type { FeedItem, FeedState } from '$lib/feed';
  import { sessionFileBase } from '$lib/api';
  import { fileEmbeds } from '$lib/fileEmbeds';
  import { renderMarkdown } from '$lib/markdown';
  import { fadeAt, rise, slideUp } from '$lib/motion';
  import { segments } from '$lib/toolRuns';
  import Icon from './Icon.svelte';
  import WorkFold from './WorkFold.svelte';
  import SubagentReport from './SubagentReport.svelte';
  import RetryRow from './RetryRow.svelte';

  let {
    feed,
    projectId = '',
    sessionId = '',
    hasMore = false,
    loadingMore = false,
    liveThinking = true,
    onloadmore = null
  }: {
    feed: FeedState;
    projectId?: string;
    sessionId?: string;
    hasMore?: boolean;
    loadingMore?: boolean;
    liveThinking?: boolean;
    onloadmore?: (() => Promise<void>) | null;
  } = $props();
  let scroller: HTMLDivElement;
  let stick = $state(true);

  const routeLabel = (route?: string) =>
    route === 'injected'
      ? 'injected'
      : route === 'idle'
        ? 'sent at idle'
        : route === 'cap'
          ? 'reminder cap'
          : 'queued';
  const isReminder = (item: FeedItem) =>
    item.route === 'cap' || (item.text ?? '').startsWith('Reminder ');
  const isSpawnNotice = (item: FeedItem) =>
    item.kind === 'notice' &&
    (item.action === 'subagent_created' || (item.text ?? '').trimEnd().endsWith('Session opened.'));
  const isBackgroundNotice = (item: FeedItem) => item.kind === 'notice' && (item.text ?? '').startsWith('background ');
  const noticeLines = (item: FeedItem) => {
    const [title, ...rest] = (item.text ?? '').split('\n');
    return { title, detail: rest.join('\n') };
  };

  type FeedSegment =
    | ReturnType<typeof segments>[number]
    | { type: 'spawns'; id: string; items: FeedItem[] };

  const isReportSeg = (seg?: FeedSegment) =>
    seg?.type === 'item' && seg.item.kind === 'steer' && !!seg.item.report;
  const known = new Set<string>();
  let arrived = $state<Set<string>>(new Set());
  let first = true;
  $effect.pre(() => {
    const fresh = feed.items.filter((item) => !known.has(item.id));
    arrived = first || fresh.length > 2 ? new Set() : new Set(fresh.map((item) => item.id));
    fresh.forEach((item) => known.add(item.id));
    first = false;
  });

  const pendingSteer = (item: FeedItem) => item.kind === 'steer' && item.route === 'pending';
  const pinned = $derived(feed.items.filter(pendingSteer));
  const segs = $derived.by<FeedSegment[]>(() => {
    const raw = segments(feed.items.filter((item) => !pendingSteer(item)));
    const out: FeedSegment[] = [];
    for (const seg of raw) {
      if (seg.type === 'item' && isSpawnNotice(seg.item)) {
        const prev = out.at(-1);
        if (prev?.type === 'spawns') {
          prev.items.push(seg.item);
        } else {
          out.push({ type: 'spawns', id: seg.item.id, items: [seg.item] });
        }
      } else {
        out.push(seg);
      }
    }
    return out;
  });
  let opened = $state<Set<string>>(new Set());
  const toggle = (id: string) =>
    (opened = new Set(opened.has(id) ? [...opened].filter((key) => key !== id) : [...opened, id]));

  const virtualizer = createVirtualizer({
    count: 0,
    getScrollElement: () => scroller,
    estimateSize: () => 110,
    overscan: 6,
    getItemKey: (index: number) => {
      const seg = segs[index];
      return seg ? (seg.type === 'item' ? seg.item.id : seg.id) : index;
    }
  });
  const rows = $derived($virtualizer.getVirtualItems());
  const total = $derived($virtualizer.getTotalSize());

  $effect(() => {
    get(virtualizer).setOptions({ count: segs.length });
  });

  function onscroll() {
    const el = scroller;
    if (!el) return;
    stick = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
  }

  /** Register a mounted row with the virtualizer so its real height is recorded, and drop it on
   *  unmount. An action, because a row element is what the API wants, not a bindable. */
  const measureRow = (node: HTMLElement) => {
    const instance = get(virtualizer);
    instance.measureElement(node);
    return { destroy: () => instance.measureElement(null) };
  };

  function toTail() {
    stick = true;
    scroller.scrollTop = scroller.scrollHeight;
    void tick().then(() => {
      if (stick && scroller) scroller.scrollTop = scroller.scrollHeight;
    });
  }

  $effect(() => {
    if (!scroller || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => {
      if (stick && scroller) scroller.scrollTop = scroller.scrollHeight;
    });
    observer.observe(scroller);
    return () => observer.disconnect();
  });
  async function loadEarlier() {
    const el = scroller;
    if (!el || !onloadmore) return;
    stick = false;
    const before = el.scrollHeight;
    await onloadmore();
    await tick();
    el.scrollTop += el.scrollHeight - before;
  }

  $effect(() => {
    feed.items.length;
    feed.items.at(-1)?.text;
    if (stick && scroller) {
      queueMicrotask(() => {
        if (stick && scroller) scroller.scrollTop = scroller.scrollHeight;
      });
    }
  });
</script>

<div class="relative flex min-h-0 flex-1 flex-col">
  <div
    bind:this={scroller}
    {onscroll}
    data-testid="feed-scroller"
    class="min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-4 pt-4 pb-4"
  >
    {#if hasMore}
      <div class="mb-3 flex justify-center">
        <button
          class="btn text-[12px]"
          onclick={() => void loadEarlier()}
          disabled={loadingMore}
          data-testid="load-earlier"
        >
          {loadingMore ? 'Loading…' : 'Load earlier'}
        </button>
      </div>
    {/if}

    <div
      class="w-full"
      style="padding-top:{rows[0]?.start ?? 0}px;padding-bottom:{total - (rows.at(-1)?.end ?? 0)}px"
    >
      {#each rows as row (row.key)}
        {@const seg = segs[row.index]}
        {#if seg}
          <div class="flex min-w-0 flex-col pb-0.5" data-index={row.index} use:measureRow>
            {@render segRow(seg, row.index)}
          </div>
        {/if}
      {/each}
    </div>

    <div class="flex flex-col">
      {#each pinned as item, i (item.id)}
        {@render steerBubble(item, !!item.report && (!!pinned[i - 1]?.report || !!pinned[i + 1]?.report))}
      {/each}
    </div>
    {#if feed.items.length === 0}
      <p class="py-10 text-center text-[13px] text-fg-3">
        No messages yet. Send a prompt to start the Session.
      </p>
    {/if}
  </div>

  {#if !stick}
    <div class="pointer-events-none absolute inset-x-0 bottom-3 flex justify-center" transition:fadeAt>
      <button
        type="button"
        class="pointer-events-auto rounded-full border border-border bg-surface-1 px-3 py-1 text-[12px] font-medium text-fg-2 shadow-lg hover:bg-surface-2"
        onclick={toTail}
      >
        Jump to latest ↓
      </button>
    </div>
  {/if}

{#snippet segRow(seg: FeedSegment, index: number)}
  {#if seg.type === 'tools'}
    <div class="min-w-0" in:rise|global={{ skip: !arrived.has(seg.id) }}>
      <WorkFold
        runs={seg.runs}
        live={seg.running || (feed.status === 'working' && index === segs.length - 1)}
        open={opened.has(seg.id)}
        ontoggle={() => toggle(seg.id)}
        {liveThinking}
      />
    </div>
  {:else if seg.type === 'spawns'}
    {@render spawnSeg(seg)}
  {:else}
    {@render feedItemRow(seg.item, index)}
  {/if}
{/snippet}

{#snippet feedItemRow(item: FeedItem, index: number)}
  {#if item.kind === 'user'}
    {@render userBubble(item)}
  {:else if item.kind === 'assistant'}
    {@const html = renderMarkdown(item.text ?? '', sessionId ? sessionFileBase(sessionId) : '')}
    <div class="md my-1.5 min-w-0 w-full text-[15px]" in:rise|global={{ skip: !arrived.has(item.id) }} use:fileEmbeds={html}>
      {@html html}
      {#if item.live}<span class="pulse text-fg-3">▍</span>{/if}
    </div>
  {:else if item.kind === 'compression'}
    {@render compressionRow(item)}
  {:else if item.kind === 'steer'}
    {@render steerBubble(item, isReportSeg(segs[index - 1]) || isReportSeg(segs[index + 1]))}
  {:else if item.kind === 'notice' && item.route === 'retry'}
    <div in:rise|global={{ skip: !arrived.has(item.id) }}>
      <RetryRow text={item.text} retry={item.retry} />
    </div>
  {:else if isBackgroundNotice(item)}
    {@render backgroundNoticeRow(item)}
  {:else if item.kind === 'notice'}
    {@render noticeRow(item)}
  {:else if item.kind === 'error'}
    <div
      class="my-2 max-h-28 overflow-y-auto rounded-xl border border-status-failed px-3 py-2 text-[12px] whitespace-pre-wrap [overflow-wrap:anywhere]"
      style="background:var(--tool-failed-tint);color:var(--failed-fg)"
      in:rise|global={{ skip: !arrived.has(item.id) }}
    >{item.text}</div>
  {/if}
{/snippet}

{#snippet userBubble(item: FeedItem)}
  <div class="my-1.5 self-end" in:slideUp|global={{ skip: !arrived.has(item.id) }}>
    <div class="max-w-[85vw] rounded-2xl bg-surface-3 px-4 py-2.5 sm:max-w-[85%]">
      <p class="whitespace-pre-wrap [overflow-wrap:anywhere]">{item.text}</p>
      {#if item.imagesCount}
        <div class="mt-2 flex gap-2">
          <div
            class="grid h-16 w-16 place-items-center rounded-lg border border-border bg-surface-1 px-1 text-center text-[11px] text-fg-3"
          >{item.imagesCount} image{item.imagesCount === 1 ? '' : 's'}</div>
        </div>
      {/if}
    </div>
  </div>
{/snippet}

{#snippet compressionRow(item: FeedItem)}
  <div class="my-0.5" in:rise|global={{ skip: !arrived.has(item.id) }}>
    <button
      type="button"
      class="group/row flex min-h-[44px] w-full items-center gap-2.5 rounded-lg px-2 text-left select-none hover:bg-surface-2 focus-visible:ring-1 focus-visible:ring-border focus-visible:outline-none sm:min-h-[32px]"
      aria-expanded={opened.has(item.id)}
      onclick={() => toggle(item.id)}
    >
      <span class="flex h-2 w-2 shrink-0 items-center justify-center" aria-hidden="true">
        <span class="h-[5px] w-[5px] rounded-full bg-fg-4"></span>
      </span>
      <span class="shrink-0 text-[13px] text-fg-3">Context</span>
      <span class="min-w-0 flex-1 truncate font-mono text-[12px] text-fg-4">{item.text}</span>
      {#if item.meta}
        <span class="shrink-0 text-xs text-fg-4 tabular-nums">{item.meta}</span>
      {/if}
      <span
        class="shrink-0 text-[13px] leading-none text-fg-4 transition-transform duration-100 {opened.has(item.id)
          ? 'rotate-90 opacity-100'
          : 'opacity-40 group-hover/row:opacity-100'}"
        aria-hidden="true"
      >›</span>
    </button>
    {#if opened.has(item.id)}
      <div
        class="expanded-box min-w-0 max-w-full overflow-x-auto [overflow-wrap:anywhere] bg-code-bg border border-code-border rounded-lg p-2.5 my-1 font-mono text-[12px] text-fg-1 whitespace-pre-wrap"
      >{item.body || item.text || '(no details)'}</div>
    {/if}
  </div>
{/snippet}

{#snippet steerBubble(item: FeedItem, grouped = false)}
  {#if item.report}
    <SubagentReport report={item.report} route={item.route} {projectId} {grouped} />
  {:else}
  <div class="my-1.5 max-w-[85%] self-end text-right" in:slideUp|global={{ skip: !arrived.has(item.id) }}>
    <div class="inline-block rounded-2xl bg-surface-3 px-4 py-2 text-left whitespace-pre-wrap [overflow-wrap:anywhere]">
      {item.text}
      {#if item.imagesCount}
        <div class="mt-1 text-[11px] text-fg-3">
          {item.imagesCount} image{item.imagesCount === 1 ? '' : 's'}
        </div>
      {/if}
    </div>
    <div class="mt-0.5 text-[12px] text-fg-3">
      Steer ·
      <span class={item.route === 'pending' ? 'text-status-needs' : 'text-status-done'}>
        {routeLabel(item.route)}
      </span>
    </div>
  </div>
  {/if}
{/snippet}
{#snippet spawnSeg(seg: Extract<FeedSegment, { type: 'spawns' }>)}
  {#if seg.items.length === 1}
    <div
      class="my-0.5 flex min-h-[28px] items-center gap-2.5 px-2 py-0.5 text-[13px] text-fg-3"
      data-testid="spawn-notice"
      in:fadeAt|global={{ skip: !arrived.has(seg.id) }}
    >
      <span class="flex h-2 w-2 shrink-0 items-center justify-center" aria-hidden="true">
        <span class="h-[5px] w-[5px] rounded-full {seg.items[0].route === 'pending' ? 'bg-status-needs' : 'bg-fg-4'}"></span>
      </span>
      <span class="min-w-0 flex-1 truncate">{seg.items[0].text}</span>
    </div>
  {:else}
    <div class="my-0.5" data-testid="spawn-group" in:fadeAt|global={{ skip: !arrived.has(seg.id) }}>
      <button
        type="button"
        class="group/row flex min-h-[32px] w-full items-center gap-2.5 rounded-lg px-2 py-0.5 text-left select-none hover:bg-surface-2 focus-visible:ring-1 focus-visible:ring-border focus-visible:outline-none"
        aria-expanded={opened.has(seg.id)}
        onclick={() => toggle(seg.id)}
      >
        <span class="flex h-2 w-2 shrink-0 items-center justify-center" aria-hidden="true">
          <span class="h-[5px] w-[5px] rounded-full bg-fg-4"></span>
        </span>
        <span class="min-w-0 flex-1 truncate text-[13px] text-fg-3">{seg.items.length} sub-agents opened</span>
        <span
          class="shrink-0 text-[13px] leading-none text-fg-3 transition-transform duration-100 {opened.has(seg.id)
            ? 'rotate-90 opacity-100'
            : 'opacity-50 group-hover/row:opacity-100'}"
          aria-hidden="true"
        >›</span>
      </button>
      {#if opened.has(seg.id)}
        <ul class="my-0.5 ml-[11px] space-y-0.5 border-l border-border pl-3">
          {#each seg.items as child (child.id)}
            <li class="flex min-w-0 items-center gap-2 py-0.5 text-[12px] text-fg-3">
              <span class="h-[4px] w-[4px] shrink-0 rounded-full bg-fg-4" aria-hidden="true"></span>
              <span class="min-w-0 flex-1 truncate">{child.text}</span>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
{/snippet}

{#snippet backgroundNoticeRow(item: FeedItem)}
  {@const lines = noticeLines(item)}
  <div
    class="my-1 flex min-h-[32px] flex-wrap items-center gap-x-2 px-2 py-1 text-[13px] text-fg-3"
    data-testid="background-notice"
    in:fadeAt|global={{ skip: !arrived.has(item.id) }}
  >
    <span class="h-[5px] w-[5px] shrink-0 rounded-full bg-fg-4" aria-hidden="true"></span>
    <span class="shrink-0">{lines.title}</span>
    {#if lines.detail}
      <span class="min-w-0 flex-1 truncate font-mono text-[12px] text-fg-4" data-testid="background-notice-log">{lines.detail}</span>
    {/if}
    {#if item.route === 'pending'}<span class="chip shrink-0 text-status-needs">{routeLabel(item.route)}</span>{/if}
  </div>
{/snippet}

{#snippet noticeRow(item: FeedItem)}
  <div
    class="my-1.5 flex items-center gap-2 rounded-xl border bg-surface-1 px-3 py-2 text-[13px] {isReminder(
      item
    )
      ? 'border-dashed border-fg-3'
      : 'border-border'}"
    data-reminder={isReminder(item) ? 'true' : undefined}
    in:fadeAt|global={{ skip: !arrived.has(item.id) }}
  >
    <span class="min-w-0 flex-1">{item.text}</span>
    <span
      class={`chip shrink-0 whitespace-nowrap ${item.route === 'pending' ? 'text-status-needs' : 'text-status-done'}`}
    >{routeLabel(item.route)}</span>
  </div>
{/snippet}

</div>
