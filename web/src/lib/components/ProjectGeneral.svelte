<script lang="ts">
  import { untrack } from 'svelte';
  import { api } from '$lib/api';
  import type { Project } from '$lib/api/types';

  let { project, onupdate = () => {} }: {
    project: Project;
    /** The layout owns the Project list, so the sidebar follows a save. */
    onupdate?: (project: Project) => void;
  } = $props();

  let name = $state(untrack(() => project.name));
  let root = $state(untrack(() => project.root));
  let saving = $state(false);
  let rootError = $state('');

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
      <label class="flex flex-col gap-1.5 text-[13px] text-fg-3">
        Root folder
        <input class="field font-mono" bind:value={root} />
      </label>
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
</div>
