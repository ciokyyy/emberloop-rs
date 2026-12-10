<script lang="ts">
  import type { Project } from '$lib/api/types';
  import SettingsMenu from './SettingsMenu.svelte';
  import Select from './Select.svelte';

  let {
    projects,
    projectId = null,
    onselectproject,
    onnew,
    onnewproject,
    onsettings,
    onstatus = () => {},
    onproviders,
    onusage
  }: {
    projects: Project[];
    projectId?: string | null;
    onselectproject: (id: string) => void;
    onnew: () => void;
    onnewproject: () => void;
    onsettings: () => void;
    onstatus?: () => void;
    onproviders: () => void;
    onusage: () => void;
  } = $props();

  const ADD = '__new__';
  const projectOf = (id: string | null) => projects.find((project) => project.id === id);
  function pick(value: string) {
    if (value === ADD) onnewproject();
    else if (value !== projectId) onselectproject(value);
  }
</script>

<div class="flex min-w-0 flex-1 items-center gap-3">
  <Select label="Project" placeholder="Select a Project"
    class="h-9 min-w-0 shrink rounded-lg border-border bg-surface-1 px-3 hover:bg-surface-2 lg:hidden"
    value={projectId ?? ''} onchange={pick}
    options={[{ value: ADD, label: '+ Add project' }, ...projects.map((project) => ({ value: project.id, label: `${project.name} — ${project.root}` }))]}>
    {#snippet trigger(name: string)}
      <span class="truncate text-[14px] font-semibold text-fg-1">{projectOf(projectId)?.name ?? name}</span>
      <svg viewBox="0 0 24 24" class="h-4 w-4 shrink-0 fill-none stroke-current stroke-[1.75] text-fg-3" aria-hidden="true"><path d="m6 9 6 6 6-6" /></svg>
    {/snippet}
  </Select>
  <span class="hidden min-w-0 truncate font-mono text-[12px] text-fg-3 md:block">{projectOf(projectId)?.root ?? ''}</span>
  <span class="flex-1"></span>
  <button
    type="button"
    class="h-9 shrink-0 rounded-lg bg-fg-1 px-3 text-[13px] font-medium text-surface-0 transition-opacity hover:opacity-90"
    aria-label="New session"
    onclick={onnew}
  >
    + New session
  </button>
  <div class="lg:hidden"><SettingsMenu {onsettings} {onstatus} {onproviders} {onusage} /></div>
</div>
