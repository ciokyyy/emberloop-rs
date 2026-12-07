<script lang="ts">
  import { untrack } from 'svelte';
  import { api } from '$lib/api';
  import type { Folder } from '$lib/api/types';
  import * as AlertDialog from './ui/alert-dialog';
  import Switch from './ui/switch.svelte';

  let { open = $bindable(false), start = '', onchoose = () => {} }: {
    open?: boolean;
    /** The folder the field already holds; the picker opens there. */
    start?: string;
    onchoose?: (path: string) => void;
  } = $props();

  let path = $state<string | null>(null);
  let entries = $state<Folder[]>([]);
  let hidden = $state(false);
  let error = $state('');
  let newName = $state('');
  let loading = $state(false);

  async function load(target: string | null) {
    loading = true;
    error = '';
    try {
      entries = await api.listFolders(target ?? undefined, hidden);
      path = target;
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
      if (target) {
        const roots = await api.listFolders(undefined, hidden).catch(() => null);
        if (roots) {
          entries = roots;
          path = null;
          error = '';
        }
      }
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    if (!open) return;
    untrack(() => void load(start || null));
  });

  const parent = $derived(path ? path.replace(/\/[^/]+\/?$/, '') || '/' : null);

  async function create() {
    if (!path || !newName.trim()) return;
    error = '';
    try {
      const made = await api.makeFolder(path, newName.trim());
      newName = '';
      await load(made.path);
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    }
  }

  function choose() {
    if (!path) return;
    onchoose(path);
    open = false;
  }
</script>

<AlertDialog.Root bind:open>
  <AlertDialog.Content>
    <AlertDialog.Header>
      <AlertDialog.Title>Choose folder</AlertDialog.Title>
      <AlertDialog.Description>
        Folders on the machine that runs the daemon, inside the allowed roots.
      </AlertDialog.Description>
    </AlertDialog.Header>
    <div class="flex items-center gap-2">
      <span class="min-w-0 flex-1 truncate font-mono text-[12px] text-fg-2">{path ?? 'Allowed roots'}</span>
      <span class="flex items-center gap-1.5 text-[12px] text-fg-3">
        Show hidden
        <Switch
          checked={hidden}
          label="Show hidden"
          onchange={(value) => {
            hidden = value;
            void load(path);
          }}
        />
      </span>
    </div>
    <div class="max-h-[45vh] min-h-24 overflow-auto rounded-lg border border-border">
      {#if path}
        <button
          class="row flex h-8 w-full items-center px-2 text-left text-[13px] text-fg-2"
          type="button"
          onclick={() => void load(parent)}
        >
          ..
        </button>
      {/if}
      {#each entries as entry (entry.path)}
        <button
          class="row flex h-8 w-full items-center gap-2 px-2 text-left text-[13px]"
          type="button"
          onclick={() => void load(entry.path)}
        >
          <span class="min-w-0 flex-1 truncate">{entry.name}</span>
          {#if entry.isGit}
            <span class="shrink-0 rounded-full border border-border px-2 py-0.5 text-[11px] text-fg-3">git</span>
          {/if}
          {#if entry.isProject}
            <span class="shrink-0 rounded-full border border-border px-2 py-0.5 text-[11px] text-fg-3">added</span>
          {/if}
        </button>
      {:else}
        <p class="px-2 py-3 text-[13px] text-fg-3">{loading ? 'Loading…' : 'No folders here.'}</p>
      {/each}
    </div>
    {#if error}
      <p class="text-[12px] text-status-failed">{error}</p>
    {/if}
    <div class="flex gap-2">
      <input class="field" placeholder="New folder" aria-label="New folder name" bind:value={newName} />
      <button class="btn shrink-0" type="button" disabled={!path || !newName.trim()} onclick={create}>Create</button>
    </div>
    <AlertDialog.Footer>
      <AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
      <button class="btn btn-pri" type="button" disabled={!path} onclick={choose}>Choose this folder</button>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>
