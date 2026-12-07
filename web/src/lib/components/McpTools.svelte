<script lang="ts">
  import { onMount } from 'svelte';
  import { Plug } from '@lucide/svelte';
  import { api } from '$lib/api';
  import type { McpServer, Project } from '$lib/api/types';
  import Switch from './ui/switch.svelte';

  let { project, onupdate }: { project: Project; onupdate: (project: Project) => void } = $props();

  let servers = $state<McpServer[]>([]);
  let loading = $state(true);
  let busy = $state('');
  let error = $state('');
  /** Bumped after a failed save so the Switch remounts and shows the stored value again. */
  let revision = $state(0);

  onMount(async () => {
    try {
      servers = await api.listMcpServers(project.id);
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    } finally {
      loading = false;
    }
  });

  async function toggle(server: McpServer) {
    if (busy) return;
    busy = server.name;
    error = '';
    const tools = project.tools.some((tool) => tool.name === server.name)
      ? project.tools.map((tool) =>
          tool.name === server.name ? { ...tool, enabled: !tool.enabled } : tool
        )
      : [...project.tools, { name: server.name, url: '', enabled: !server.enabled }];
    try {
      onupdate(await api.updateProject(project.id, { tools }));
      servers = servers.map((other) =>
        other.name === server.name ? { ...other, enabled: !other.enabled } : other
      );
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
      revision += 1;
    } finally {
      busy = '';
    }
  }
</script>

<div class="flex min-h-0 flex-1 flex-col overflow-auto p-6">
  <section class="grid w-full max-w-2xl gap-3">
    <h2 class="text-[14px] font-semibold text-fg-1">MCP servers</h2>
    <p class="text-[12px] text-fg-3">Switch on the servers this Project may use.</p>
    {#if loading}
      <p class="text-[12px] text-fg-3">Loading…</p>
    {:else if servers.length}
      <ul class="divide-y divide-border overflow-hidden rounded-xl border border-border bg-surface-1">
        {#each servers as server (`${server.name}:${revision}`)}
          <li class="flex w-full min-w-0 items-center gap-2 px-3 py-2">
            <span
              class="grid size-7 shrink-0 place-items-center rounded-lg border border-border bg-surface-2 text-fg-2"
            >
              <Plug class="size-4" />
            </span>
            <span class="min-w-0 flex-1">
              <span class="block truncate text-[13px] text-fg-1">{server.name}</span>
              <span class="block truncate font-mono text-[10px] text-fg-3">
                {[server.kind, server.summary].filter(Boolean).join(' · ')}
              </span>
            </span>
            <span
              class="shrink-0 rounded-full border border-border px-1.5 py-px text-[10px] text-fg-3"
            >
              {server.scope}
            </span>
            <Switch
              label={`${server.name} enabled`}
              checked={server.enabled}
              disabled={busy !== '' || !server.gated}
              onchange={() => toggle(server)}
            />
          </li>
        {/each}
      </ul>
    {:else if !error}
      <p class="text-[12px] text-fg-3">No MCP servers are configured.</p>
    {/if}
    <p class="text-[11px] text-fg-4">
      Servers are read from mcp.json at the daemon's config root. The switches are stored with this
      Project.
    </p>
    {#if error}
      <p class="text-[12px] text-status-failed">{error}</p>
    {/if}
  </section>
</div>
