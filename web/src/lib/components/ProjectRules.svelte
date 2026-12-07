<script lang="ts">
  import { api } from '$lib/api';
  import Button from './ui/button.svelte';
  import type { Project } from '$lib/api/types';

  let { project }: { project: Project } = $props();

  const MAX = 8192;
  const SCOPES = [
    { id: 'project', label: 'This project' },
    { id: 'global', label: 'Global' }
  ] as const;
  type Scope = (typeof SCOPES)[number]['id'];
  let text = $state('');
  let scope = $state<Scope>('project');
  let draft = $state('');
  let saving = $state(false);
  let error = $state('');

  const bytes = $derived(new TextEncoder().encode(draft).length);
  const dirty = $derived(draft !== text);
  const tooLong = $derived(bytes > MAX);
  const lines = $derived(draft.split('\n').length);
  const numbers = $derived(Array.from({ length: lines }, (_, index) => index + 1).join('\n'));

  $effect(() => {
    const current = scope;
    let cancelled = false;
    error = '';
    text = '';
    draft = '';
    void (async () => {
      try {
        const rules =
          current === 'global' ? await api.getRules() : await api.getProjectRules(project.id);
        if (cancelled) return;
        text = rules.text;
        draft = rules.text;
      } catch (cause) {
        if (cancelled) return;
        error = cause instanceof Error ? cause.message : String(cause);
      }
    })();
    return () => {
      cancelled = true;
    };
  });

  async function save() {
    saving = true;
    error = '';
    try {
      if (scope === 'global') await api.putRules(draft);
      else await api.putProjectRules(project.id, draft);
      text = draft;
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    } finally {
      saving = false;
    }
  }
</script>

<div class="flex min-h-0 flex-1 flex-col overflow-auto p-6">
  <section class="grid w-full max-w-2xl gap-3">
    <div class="flex items-baseline gap-3">
      <h2 class="text-[14px] font-semibold text-fg-1">Rules</h2>
      <span class="flex-1"></span>
      <span class="truncate font-mono text-[11px] text-fg-4">
        {scope === 'global' ? 'Every project' : `${project.root}/RULES.md`}
      </span>
    </div>
    <p class="text-[12px] text-fg-3">Sent to the model with every turn, after the system prompt. Edits apply on the next turn.</p>
    <div
      aria-label="Rules scope"
      class="flex w-fit gap-1 rounded-xl border border-border bg-surface-1 p-1"
      role="group">
      {#each SCOPES as item}
        <button
          aria-pressed={scope === item.id}
          class="btn {scope === item.id ? 'btn-pri' : ''}"
          onclick={() => (scope = item.id)}
          type="button">{item.label}</button>
      {/each}
    </div>
    <div class="flex overflow-hidden rounded-xl border border-border bg-surface-1 focus-within:border-fg-3">
      <pre
        aria-hidden="true"
        class="shrink-0 select-none py-3 pr-2 pl-3 text-right font-mono text-[12px] leading-5 text-fg-4">{numbers}</pre>
      <textarea
        aria-label={scope === 'global' ? 'Global rules' : 'Project rules'}
        class="min-w-0 flex-1 resize-none bg-transparent py-3 pr-3 font-mono text-[12px] leading-5 text-fg-1 outline-none"
        rows={Math.max(lines, 18)}
        wrap="off"
        bind:value={draft}
      ></textarea>
    </div>
    <div class="flex items-center gap-2">
      <span class={tooLong ? 'text-[11px] text-status-failed' : 'text-[11px] text-fg-3'}>
        {bytes.toLocaleString('en-US')} / {MAX.toLocaleString('en-US')} bytes
      </span>
      <span class="flex-1"></span>
      <Button disabled={!dirty || saving} onclick={() => (draft = text)}>Revert</Button>
      <Button variant="primary" disabled={!dirty || saving || tooLong} onclick={save}>Save rules</Button>
    </div>
    <p class="text-[11px] text-fg-4">Global rules load first, project rules last. Over 8 KiB is cut with a marker.</p>
    {#if error}
      <p class="text-[12px] text-status-failed">{error}</p>
    {/if}
  </section>
</div>
