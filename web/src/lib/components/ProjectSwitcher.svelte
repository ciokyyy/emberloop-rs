<script lang="ts">
  import type { Project } from '$lib/api/types';
  import PlusIcon from '@lucide/svelte/icons/plus';
  import Select from './Select.svelte';
  import { cn } from '$lib/utils';

  let { projects, projectId = null, class: className, onselectproject, onnewproject }: {
    projects: Project[];
    projectId?: string | null;
    class?: string;
    onselectproject: (id: string) => void;
    onnewproject: () => void;
  } = $props();

  const ADD = '__new__';
  const projectOf = (id: string | null) => projects.find((project) => project.id === id);
  const hue = (id: string) => [...id].reduce((sum, char) => (sum * 31 + char.charCodeAt(0)) % 360, 7);
  const tint = (id: string) => `background: hsl(${hue(id)} 45% 50% / 0.22); color: hsl(${hue(id)} 70% 72%)`;
  function pick(value: string) {
    if (value === ADD) onnewproject();
    else if (value !== projectId) onselectproject(value);
  }
</script>

{#snippet mark(project: Project, size: string)}
  <span class={cn('grid shrink-0 place-items-center rounded-md font-semibold uppercase', size)} style={tint(project.id)} aria-hidden="true">{project.name.charAt(0)}</span>
{/snippet}

<Select label="Project" placeholder="Select a Project"
  class={cn('h-9 min-w-0 rounded-lg border-border bg-surface-1 px-2 hover:bg-surface-2', className)}
  contentClass="max-h-[min(70dvh,560px)] w-[min(340px,calc(100vw-1.5rem))]"
  value={projectId ?? ''} onchange={pick}
  options={[...[...projects].sort((a, b) => Number(b.id === projectId) - Number(a.id === projectId)).map((project) => ({ value: project.id, label: `${project.name} — ${project.root}` })), { value: ADD, label: 'Add project', divider: true }]}>
  {#snippet trigger(name: string)}
    {@const current = projectOf(projectId)}
    {#if current}{@render mark(current, 'size-6 text-[12px] max-sm:hidden')}{/if}
    <span class="min-w-0 flex-1 truncate text-[14px] font-semibold text-fg-1">{current?.name ?? name}</span>
    <svg viewBox="0 0 24 24" class="h-4 w-4 shrink-0 fill-none stroke-current stroke-[1.75] text-fg-3" aria-hidden="true"><path d="m6 9 6 6 6-6" /></svg>
  {/snippet}
  {#snippet item(option)}
    {@const project = projectOf(option.value)}
    {#if project}
      {@render mark(project, 'size-8 text-[14px]')}
      <span class="ml-2.5 min-w-0 flex-1">
        <span class="block truncate text-[13px] font-medium">{project.name}</span>
        <span class="block truncate font-mono text-[11px] text-fg-3">{project.root}</span>
      </span>
    {:else}
      <span class="grid size-8 shrink-0 place-items-center rounded-md border border-dashed border-border text-fg-2"><PlusIcon class="size-4" /></span>
      <span class="ml-2.5 text-[13px] font-medium">{option.label}</span>
    {/if}
  {/snippet}
</Select>
