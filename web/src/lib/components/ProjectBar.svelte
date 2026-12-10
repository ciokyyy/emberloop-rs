<script lang="ts">
  import type { Project } from '$lib/api/types';
  import SettingsMenu from './SettingsMenu.svelte';
  import ProjectSwitcher from './ProjectSwitcher.svelte';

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

  const projectOf = (id: string | null) => projects.find((project) => project.id === id);
</script>

<div class="flex min-w-0 flex-1 items-center gap-3">
  <ProjectSwitcher {projects} {projectId} class="shrink lg:hidden" {onselectproject} {onnewproject} />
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
