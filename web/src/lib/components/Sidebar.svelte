<script lang="ts">
  import type { BuildSummary, Model, Project, Session, SessionStatus } from '$lib/api/types';
  import { SlidersHorizontal } from '@lucide/svelte';
  import Select from './Select.svelte';
  import SessionList from './SessionList.svelte';
  import SettingsMenu from './SettingsMenu.svelte';

  let {
    projects,
    projectId = null,
    selectedId = null,
    models = [],
    sessions,
    statuses,
    builds = new Map<string, BuildSummary>(),
    onselect,
    onrename,
    ondelete,
    onselectproject,
    onnew,
    onnewproject,
    onprojectsettings,
    onsettings,
    onstatus = () => {},
    onproviders,
    onusage
  }: {
    projects: Project[];
    projectId?: string | null;
    selectedId?: string | null;
    models?: Model[];
    sessions: Session[];
    statuses: Record<string, SessionStatus>;
    builds?: Map<string, BuildSummary>;
    onselect: (id: string) => void;
    onrename: (session: Session, title: string) => void;
    ondelete: (session: Session) => void;
    onselectproject: (id: string) => void;
    onnew: () => void;
    onnewproject: () => void;
    onprojectsettings: () => void;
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

<!-- Wide screens only: phones reach the same Sessions through the Project screen. -->
<aside class="hidden w-[280px] shrink-0 flex-col border-r border-border bg-sidebar lg:flex" aria-label="Sessions sidebar">
  <div class="flex h-14 shrink-0 items-center gap-2 border-b border-border px-3">
    <Select label="Project" placeholder="Select a Project"
      class="h-9 min-w-0 flex-1 rounded-lg border-border bg-surface-1 px-3 hover:bg-surface-2"
      value={projectId ?? ''} onchange={pick}
      options={[{ value: ADD, label: '+ Add project' }, ...projects.map((project) => ({ value: project.id, label: `${project.name} — ${project.root}` }))]}>
      {#snippet trigger(name: string)}
        <span class="truncate text-[14px] font-semibold text-fg-1">{projectOf(projectId)?.name ?? name}</span>
        <svg viewBox="0 0 24 24" class="h-4 w-4 shrink-0 fill-none stroke-current stroke-[1.75] text-fg-3" aria-hidden="true"><path d="m6 9 6 6 6-6" /></svg>
      {/snippet}
    </Select>
  </div>
  <div class="shrink-0 px-3 pt-3">
    <button
      type="button"
      class="h-9 w-full rounded-lg bg-fg-1 px-3 text-[13px] font-medium text-surface-0 transition-opacity hover:opacity-90"
      aria-label="New session"
      onclick={onnew}
    >
      + New session
    </button>
  </div>
  <div class="min-h-0 flex-1 overflow-y-auto">
    <SessionList compact {projects} {projectId} {selectedId} {models} {sessions} {statuses} {builds} {onselect} {onrename} {ondelete} />
  </div>
  <div class="flex shrink-0 items-center gap-2 border-t border-border p-3">
    <button
      type="button"
      class="flex h-9 min-w-0 flex-1 items-center gap-2 rounded-lg border border-border bg-surface-1 px-3 text-[13px] text-fg-2 hover:bg-surface-2 hover:text-fg-1"
      aria-label="Project settings"
      onclick={onprojectsettings}
    >
      <SlidersHorizontal class="size-4 shrink-0" />
      <span class="truncate">Project settings</span>
    </button>
    <SettingsMenu up {onsettings} {onstatus} {onproviders} {onusage} />
  </div>
</aside>
