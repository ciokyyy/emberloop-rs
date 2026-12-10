<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { Project } from '$lib/api/types';
  import { PROJECT_TABS, projectPath, type ProjectTab } from '$lib/route';
  import { rise } from '$lib/motion';
  import { cn } from '$lib/utils';
  import McpTools from './McpTools.svelte';
  import CraftApps from './CraftApps.svelte';
  import ProjectEnv from './ProjectEnv.svelte';
  import ProjectGeneral from './ProjectGeneral.svelte';
  import ProjectRules from './ProjectRules.svelte';
  import Skills from './Skills.svelte';

  let { project, tab, children, onskillopen = () => {}, onupdate = () => {}, ondelete = async () => {}, onopendesign = () => {}, sessionCount = 0 }: {
    project: Project;
    tab: ProjectTab;
    children?: Snippet;
    onskillopen?: (name: string) => void;
    onopendesign?: () => void;
    onupdate?: (project: Project) => void;
    ondelete?: (project: Project) => Promise<void>;
    sessionCount?: number;
  } = $props();

  const LABELS: Record<ProjectTab, string> = {
    sessions: 'Sessions',
    general: 'General',
    rules: 'Rules',
    mcp: 'MCP tools',
    env: 'Env',
    skills: 'Skills'
  };

  let tabEls: Partial<Record<ProjectTab, HTMLElement>> = $state({});
  let bar = $state({ x: 0, width: 0 });
  $effect(() => {
    const el = tabEls[tab];
    if (el) bar = { x: el.offsetLeft, width: el.offsetWidth };
  });
  const activeTabClass = (item: ProjectTab) =>
    cn(
      'py-3 text-[13px] whitespace-nowrap text-fg-3 transition-colors duration-[var(--dur-instant)] hover:text-fg-1',
      tab === item && 'font-semibold text-fg-1'
    );
</script>

<div class="flex min-h-0 flex-1 flex-col">
  <div class="shrink-0 border-b border-border">
    <div class="relative mx-auto flex w-full max-w-[720px] gap-4 overflow-x-auto px-4 sm:gap-10 sm:px-6" role="tablist" aria-label="Project settings">
      {#each PROJECT_TABS as item (item)}
        <a bind:this={tabEls[item]} href={projectPath(project.id, item)} role="tab" aria-selected={tab === item} class={cn(activeTabClass(item), item === 'sessions' && 'lg:hidden')}>
          {LABELS[item]}
        </a>
      {/each}
      <span
        class="tab-bar pointer-events-none absolute bottom-0 left-0 h-0.5 bg-fg-1"
        style:transform={`translateX(${bar.x}px)`}
        style:width={`${bar.width}px`}
        aria-hidden="true"
      ></span>
    </div>
  </div>
  {#key tab}
    <div class="flex min-h-0 flex-1 flex-col overflow-y-auto" in:rise={{ step: 'standard' }}>
      <div class="mx-auto flex min-h-0 w-full max-w-[720px] flex-1 flex-col">
        {@render tabPanel()}
      </div>
    </div>
  {/key}
</div>

{#snippet tabPanel()}
  {#if tab === 'sessions'}
    {@render children?.()}
  {:else if tab === 'skills'}
    <Skills projectId={project.id} onopen={onskillopen} />
  {:else if tab === 'general'}
    {#key project.id}<ProjectGeneral {project} {onupdate} {ondelete} {sessionCount} />{/key}
  {:else if tab === 'rules'}
    {#key project.id}<ProjectRules {project} />{/key}
  {:else if tab === 'mcp'}
    {#key project.id}
      <div class="shrink-0 px-6 pt-6"><CraftApps {project} {onupdate} {onopendesign} /></div>
      <McpTools {project} {onupdate} />
    {/key}
  {:else if tab === 'env'}
    {#key project.id}<ProjectEnv {project} />{/key}
  {:else}
    <p class="p-6 text-[13px] text-fg-3">Nothing here yet.</p>
  {/if}
{/snippet}

<style>
  .tab-bar {
    transition:
      transform var(--dur-standard) var(--ease-smooth),
      width var(--dur-standard) var(--ease-smooth);
  }
</style>
