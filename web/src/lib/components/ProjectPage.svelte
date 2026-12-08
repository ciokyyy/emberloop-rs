<script lang="ts">
  import type { Project } from '$lib/api/types';
  import { PROJECT_TABS, projectPath, type ProjectTab } from '$lib/route';
  import { cn } from '$lib/utils';
  import McpTools from './McpTools.svelte';
  import ProjectEnv from './ProjectEnv.svelte';
  import ProjectGeneral from './ProjectGeneral.svelte';
  import ProjectRules from './ProjectRules.svelte';
  import Skills from './Skills.svelte';

  let { project, tab, onskillopen = () => {}, onupdate = () => {}, ondelete = async () => {}, sessionCount = 0 }: {
    project: Project;
    tab: ProjectTab;
    /** One Skill's page is a route, so the shell owns the navigation. */
    onskillopen?: (name: string) => void;
    /** The layout owns the Project list, so a saved rename reaches the sidebar. */
    onupdate?: (project: Project) => void;
    /** The layout owns the Project list and the routing after a delete. */
    ondelete?: (project: Project) => Promise<void>;
    sessionCount?: number;
  } = $props();

  const LABELS: Record<ProjectTab, string> = {
    general: 'General',
    rules: 'Rules',
    mcp: 'MCP tools',
    env: 'Env',
    skills: 'Skills'
  };
</script>

<div class="flex min-h-0 flex-1 flex-col">
  <div class="flex shrink-0 gap-1 border-b border-border px-4" role="tablist" aria-label="Project settings">
    {#each PROJECT_TABS as item (item)}
      <a
        href={projectPath(project.id, item)}
        role="tab"
        aria-selected={tab === item}
        class={cn(
          '-mb-px border-b-2 border-transparent pt-2.5 pb-2 text-[13px] text-fg-3 hover:text-fg-1',
          tab === item && 'border-fg-1 font-semibold text-fg-1'
        )}
      >
        {LABELS[item]}
      </a>
    {/each}
  </div>
  {#if tab === 'skills'}
    <Skills projectId={project.id} onopen={onskillopen} />
  {:else if tab === 'general'}
    {#key project.id}
      <ProjectGeneral {project} {onupdate} {ondelete} {sessionCount} />
    {/key}
  {:else if tab === 'rules'}
    {#key project.id}
      <ProjectRules {project} />
    {/key}
  {:else if tab === 'mcp'}
    {#key project.id}
      <McpTools {project} {onupdate} />
    {/key}
  {:else if tab === 'env'}
    {#key project.id}
      <ProjectEnv {project} />
    {/key}
  {:else}
    <p class="p-6 text-[13px] text-fg-3">Nothing here yet.</p>
  {/if}
</div>
