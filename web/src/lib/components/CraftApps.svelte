<script lang="ts">
  import { onMount } from 'svelte';
  import {
    Aperture, ArrowUpRight, AudioLines, FileText, FileType, Grid3x3, Image, LayoutTemplate,
    Palette, PenTool, Plug, Presentation, Ruler, Shapes, Sparkles, Spline, Table
  } from '@lucide/svelte';
  import { api } from '$lib/api';
  import type { CraftApp, Project } from '../api/types';
  import Switch from './ui/switch.svelte';

  let { project, onupdate, onopendesign }: {
    project: Project;
    onupdate: (project: Project) => void;
    onopendesign: () => void;
  } = $props();

  let busy = $state(false);
  let error = $state('');
  let craft = $state<CraftApp[]>([]);

  onMount(async () => {
    try {
      craft = await api.listCraft();
    } catch (problem) {
      craft = [{ name: 'figcraft', label: 'FigCraft', summary: '', url: '', web: '', installed: true }];
      error = problem instanceof Error ? problem.message : String(problem);
    }
  });

  const marks: Record<string, typeof PenTool> = {
    figcraft: PenTool,
    cadcraft: Ruler,
    craftanything: Shapes,
    deckcraft: Presentation,
    designcraft: LayoutTemplate,
    effectcraft: Sparkles,
    gridcraft: Table,
    lightcraft: Aperture,
    materialcraft: Palette,
    pdfcraft: FileText,
    photocraft: Image,
    soundcraft: AudioLines,
    texturecraft: Grid3x3,
    vectorcraft: Spline,
    wordcraft: FileType
  };
  const mark = (name: string) => marks[name] ?? Plug;

  const apps = $derived([...craft].sort((a, b) => Number(b.name === 'figcraft') - Number(a.name === 'figcraft')));
  const entry = (name: string) => project.tools.find((tool) => tool.name === name);

  async function save(tools: Project['tools']) {
    if (busy) return;
    busy = true;
    error = '';
    try {
      onupdate(await api.updateProject(project.id, { tools }));
    } catch (problem) {
      error = problem instanceof Error ? problem.message : String(problem);
    } finally {
      busy = false;
    }
  }

  function toggleCraft(name: string) {
    const tool = entry(name);
    void save(
      tool
        ? project.tools.map((other) => (other.name === name ? { ...other, enabled: !other.enabled } : other))
        : [...project.tools, { name, url: '', enabled: true }]
    );
  }
</script>

<section class="grid w-full gap-3">
  <h2 class="text-[14px] font-semibold text-fg-1">Craft apps</h2>
  <ul class="divide-y divide-border overflow-hidden rounded-xl border border-border bg-surface-1">
    {#each apps as app (app.name)}
      {@const Mark = mark(app.name)}
      <li class="flex w-full min-w-0 items-center gap-2 px-3 py-2">
        <span class="grid size-7 shrink-0 place-items-center rounded-lg border border-border bg-surface-2 text-fg-2">
          <Mark class="size-4" />
        </span>
        <span class="min-w-0 flex-1">
          <span class="block truncate text-[13px] text-fg-1">{app.label}</span>
          <span class="block truncate text-[10px] text-fg-3">{app.summary}</span>
        </span>
        {#if !app.installed}
          <span class="shrink-0 rounded-full border border-border px-1.5 py-px text-[10px] text-fg-3">not installed</span>
        {/if}
        {#if app.name === 'figcraft'}
          <button
            type="button"
            class="shrink-0 text-fg-3 hover:text-fg-1"
            aria-label="Open FigCraft"
            title="Open the design view"
            onclick={onopendesign}
          >
            <ArrowUpRight class="size-4" />
          </button>
        {:else if app.web || app.url}
          <a
            class="shrink-0 text-fg-3 hover:text-fg-1"
            href={app.web || app.url}
            target="_blank"
            rel="noopener"
            aria-label={`Open ${app.label}`}
            title={app.web ? `Open the ${app.label} editor` : `Open ${app.label} on getartcraft.com`}
          >
            <ArrowUpRight class="size-4" />
          </a>
        {/if}
        <Switch
          label={`${app.label} enabled`}
          checked={entry(app.name)?.enabled ?? false}
          disabled={busy}
          onchange={() => toggleCraft(app.name)}
        />
      </li>
    {/each}
  </ul>
  <p class="text-[11px] text-fg-4">Craft apps bring an MCP server to new Sessions.</p>
  {#if error}<p role="alert" class="text-[12px] text-status-failed">{error}</p>{/if}
</section>
