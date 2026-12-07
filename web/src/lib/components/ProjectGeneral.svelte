<script lang="ts">
  import { untrack } from 'svelte';
  import { api } from '$lib/api';
  import * as AlertDialog from './ui/alert-dialog';
  import FolderPicker from './FolderPicker.svelte';
  import type { Project } from '$lib/api/types';

  let { project, onupdate = () => {}, ondelete = async () => {}, sessionCount = 0 }: {
    project: Project;
    /** The layout owns the Project list, so the sidebar follows a save. */
    onupdate?: (project: Project) => void;
    /** The layout owns the Project list and the routing after a delete. */
    ondelete?: (project: Project) => Promise<void>;
    sessionCount?: number;
  } = $props();

  let name = $state(untrack(() => project.name));
  let root = $state(untrack(() => project.root));
  let saving = $state(false);
  let rootError = $state('');
  let confirmOpen = $state(false);
  let typed = $state('');
  let pickerOpen = $state(false);
  let deleting = $state(false);
  let deleteError = $state('');

  const dirty = $derived(name !== project.name || root !== project.root);

  async function save() {
    saving = true;
    rootError = '';
    try {
      const updated = await api.updateProject(project.id, { name, root });
      name = updated.name;
      root = updated.root;
      onupdate(updated);
    } catch (cause) {
      rootError = cause instanceof Error ? cause.message : String(cause);
    } finally {
      saving = false;
    }
  }

  function revert() {
    name = project.name;
    root = project.root;
    rootError = '';
  }

  async function remove() {
    deleting = true;
    deleteError = '';
    try {
      await ondelete(project);
      confirmOpen = false;
    } catch (cause) {
      deleteError = cause instanceof Error ? cause.message : String(cause);
    } finally {
      deleting = false;
    }
  }
</script>

<div class="flex min-h-0 flex-1 flex-col overflow-auto p-6">
  <section class="grid w-full max-w-2xl gap-4">
    <h2 class="text-[14px] font-semibold text-fg-1">Project</h2>
    <div class="grid gap-1.5">
      <label class="flex flex-col gap-1.5 text-[13px] text-fg-3">
        Name
        <input class="field" bind:value={name} />
      </label>
      <span class="text-[12px] text-fg-4">Shown in the switcher and Session list. Does not rename the folder.</span>
    </div>
    <div class="grid gap-1.5">
      <div class="flex items-end gap-2">
        <label class="flex min-w-0 flex-1 flex-col gap-1.5 text-[13px] text-fg-3">
          Root folder
          <input class="field font-mono" bind:value={root} />
        </label>
        <button class="btn shrink-0" type="button" onclick={() => (pickerOpen = true)}>Browse…</button>
      </div>
      {#if rootError}
        <span class="text-[12px] text-status-failed">{rootError}</span>
      {:else}
        <span class="text-[12px] text-fg-4">Sessions keep their history. Project rules and design file are read from the new root.</span>
      {/if}
    </div>
    <div class="flex items-center gap-2">
      {#if dirty}
        <span class="text-[12px] text-fg-3">Unsaved changes</span>
      {/if}
      <span class="flex-1"></span>
      <button class="btn" type="button" disabled={!dirty || saving} onclick={revert}>Revert</button>
      <button class="btn btn-pri" type="button" disabled={!dirty || saving} onclick={save}>Save changes</button>
    </div>
  </section>
  <section class="mt-8 grid w-full max-w-2xl gap-3 rounded-xl border border-border p-4">
    <h2 class="text-[13px] font-semibold text-status-failed">Danger zone</h2>
    <p class="text-[12px] text-fg-3">Deleting removes the Project from the list. Its Sessions stay stored on disk.</p>
    <button class="btn w-fit" type="button" onclick={() => {
      typed = '';
      deleteError = '';
      confirmOpen = true;
    }}>Delete project</button>
  </section>
</div>

<AlertDialog.Root bind:open={confirmOpen}>
  <AlertDialog.Content>
    <AlertDialog.Header>
      <AlertDialog.Title>Delete {project.name}?</AlertDialog.Title>
      <AlertDialog.Description>
        <span class="font-mono">{project.root}</span> · {sessionCount} {sessionCount === 1 ? 'Session' : 'Sessions'}.
        They stay stored on disk but are no longer listed, and files in the folder are never touched.
      </AlertDialog.Description>
    </AlertDialog.Header>
    <label class="flex flex-col gap-1.5 text-[13px] text-fg-3">
      Project name
      <input class="field" bind:value={typed} />
    </label>
    {#if deleteError}
      <p class="text-[12px] text-status-failed">{deleteError}</p>
    {/if}
    <AlertDialog.Footer>
      <AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
      <button class="btn btn-pri" type="button" disabled={typed !== project.name || deleting} onclick={remove}>Delete</button>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>

<FolderPicker bind:open={pickerOpen} start={root} onchoose={(path) => (root = path)} />
