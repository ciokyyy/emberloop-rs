<script lang="ts">
  import { api } from '$lib/api';
  import type { BuildDetail } from '$lib/api/types';
  import * as Table from './ui/table';

  let { sessionId }: { sessionId: string } = $props();

  let detail = $state<BuildDetail | null>(null);
  let failure = $state('');
  let missing = $state(false);

  $effect(() => {
    const id = sessionId;
    let current = true;
    failure = '';
    api
      .sessionBuild(id)
      .then((loaded) => {
        if (!current) return;
        detail = loaded;
        missing = false;
      })
      .catch((cause: unknown) => {
        if (!current) return;
        const message = cause instanceof Error ? cause.message : String(cause);
        if (message === '404' || message.startsWith('404 ')) {
          detail = null;
          missing = true;
        } else {
          failure = message;
          missing = false;
        }
      });
    return () => {
      current = false;
    };
  });

  const banners: Record<BuildDetail['state'], string> = {
    live: '',
    ended: 'Build ended',
    complete: 'All tickets done or parked',
    superseded: 'Another Session builds this spec',
    unreadable: 'Spec files unreadable',
    quiet: ''
  };
  const banner = $derived(
    detail
      ? detail.state === 'quiet'
        ? `No activity for ${Math.floor(detail.ageMs / 60_000)} min`
        : banners[detail.state]
      : ''
  );
  const parked = $derived(detail?.tickets.filter((ticket) => ticket.parked) ?? []);
</script>

<div class="min-h-0 flex-1 overflow-y-auto px-4 py-4">
<div class="mx-auto flex max-w-[760px] flex-col gap-4">
<h2 class="text-[17px] font-semibold tracking-[-0.01em]">{detail ? `Spec ${detail.spec}` : 'Spec'}</h2>
{#if failure}
  <div class="p-4 text-[13px]" role="alert" style="color:var(--failed-fg)">{failure}</div>
{/if}
{#if banner}
  <p class="rounded-xl border border-border bg-surface-1 p-4 text-[13px]" role="status">{banner}</p>
{:else if missing}
  <p class="rounded-xl border border-dashed border-border p-4 text-[13px] text-fg-3" role="status">
    No build linked
  </p>
{:else if detail === null && !failure}
  <div class="grid flex-1 place-items-center text-[13px] text-fg-3" role="status">Loading…</div>
{/if}
{#if detail}
  {#if detail.tickets.length > 0}
    <Table.Root class="text-[13px]">
      <Table.Header>
        <Table.Row class="text-[12px] text-fg-3">
          <Table.Head>Number</Table.Head>
          <Table.Head>Status</Table.Head>
          <Table.Head>Blockers</Table.Head>
          <Table.Head>Title</Table.Head>
        </Table.Row>
      </Table.Header>
      <Table.Body>
        {#each detail.tickets as ticket (ticket.number)}
          <Table.Row>
            <Table.Cell class="font-mono tabular-nums">{ticket.number}</Table.Cell>
            <Table.Cell>{ticket.status}</Table.Cell>
            <Table.Cell class="font-mono tabular-nums">{ticket.blockedBy.join(', ') || '–'}</Table.Cell>
            <Table.Cell class="whitespace-normal">{ticket.title}</Table.Cell>
          </Table.Row>
        {/each}
      </Table.Body>
    </Table.Root>
  {/if}
  {#if parked.length > 0}
    <section class="flex flex-col gap-2">
      <h3 class="text-[13px] font-semibold">Parked questions</h3>
      {#each parked as ticket (ticket.number)}
        <p class="rounded-xl border border-border bg-surface-1 p-4 text-[13px]">
          <span class="font-mono text-fg-3">{ticket.number}</span>
          {ticket.parked}
        </p>
      {/each}
    </section>
  {/if}
  {#if detail.logTail}
    <section class="flex flex-col gap-2">
      <h3 class="text-[13px] font-semibold">Build log</h3>
      <pre class="overflow-x-auto rounded-xl border border-border bg-surface-1 p-4 font-mono text-[12px] whitespace-pre-wrap" data-testid="log-tail">{detail.logTail}</pre>
    </section>
  {/if}
{/if}
</div>
</div>
