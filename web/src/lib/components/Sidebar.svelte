<script lang="ts">
  import type { BuildSummary, Model, Project, Session, SessionStatus } from '$lib/api/types';
  import { SlidersHorizontal } from '@lucide/svelte';
  import ProjectSwitcher from './ProjectSwitcher.svelte';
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
</script>

<!-- Wide screens only: phones reach the same Sessions through the Project screen. -->
<aside class="hidden w-[280px] shrink-0 flex-col border-r border-border bg-sidebar lg:flex" aria-label="Sessions sidebar">
  <div class="flex h-14 shrink-0 items-center gap-2 border-b border-border px-3">
    <ProjectSwitcher {projects} {projectId} class="flex-1" {onselectproject} {onnewproject} />
    <button
      type="button"
      class="grid size-9 shrink-0 place-items-center rounded-lg border border-border bg-surface-1 text-fg-2 hover:bg-surface-2 hover:text-fg-1"
      aria-label="Project settings"
      title="Project settings"
      onclick={onprojectsettings}
    >
      <SlidersHorizontal class="size-4" />
    </button>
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
  <div class="flex shrink-0 border-t border-border p-3">
    <SettingsMenu up block {onsettings} {onstatus} {onproviders} {onusage} />
  </div>
</aside>
