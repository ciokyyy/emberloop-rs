<script lang="ts">
  import { onMount } from 'svelte';
  import { Pencil, Plug, Plus, Trash2 } from '@lucide/svelte';
  import { api } from '$lib/api';
  import type { McpServer, Project } from '$lib/api/types';
  import AddMcpServer from './AddMcpServer.svelte';
  import Button from './ui/button.svelte';
  import Switch from './ui/switch.svelte';

  let { project, onupdate }: { project: Project; onupdate: (project: Project) => void } = $props();

  let servers = $state<McpServer[]>([]);
  let craftNames = $state<string[]>([]);
  let loading = $state(true);
  let busy = $state('');
  let error = $state('');
  /** Bumped after a failed save so the Switch remounts and shows the stored value again. */
  let revision = $state(0);
  let dialogOpen = $state(false);
  let editing = $state<McpServer | null>(null);

  async function reload() {
    try {
      const [list, craft] = await Promise.all([
        api.listMcpServers(project.id),
        api.listCraft().catch(() => [])
      ]);
      servers = list;
      craftNames = craft.map((app) => app.name);
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    } finally {
      loading = false;
    }
  }

  const shown = $derived(servers.filter((server) => !craftNames.includes(server.name)));
  const detail = (server: McpServer) =>
    [server.kind, server.command ? [server.command, ...server.args].join(' ') : server.url]
      .filter(Boolean)
      .join(' · ');

  async function saved() {
    await reload();
    try {
      const fresh = (await api.listProjects()).find((it) => it.id === project.id);
      if (fresh) onupdate(fresh);
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    }
  }

  onMount(() => {
    reload();
    const refresh = () => document.visibilityState === 'visible' && reload();
    document.addEventListener('visibilitychange', refresh);
    return () => document.removeEventListener('visibilitychange', refresh);
  });

  function add() {
    editing = null;
    dialogOpen = true;
  }

  function edit(server: McpServer) {
    editing = server;
    dialogOpen = true;
  }

  async function remove(server: McpServer) {
    if (busy) return;
    busy = server.name;
    error = '';
    try {
      await api.removeMcpServer(server.name);
      await reload();
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    } finally {
      busy = '';
    }
  }

  async function login(server: McpServer) {
    if (busy) return;
    const tab = window.open('', '_blank');
    if (!tab) {
      error = 'Allow pop-ups for this page, then press Log in again.';
      return;
    }
    busy = server.name;
    error = '';
    try {
      const { url } = await api.mcpLogin(server.name);
      tab.opener = null;
      tab.location.href = url;
    } catch (cause) {
      tab.close();
      error = cause instanceof Error ? cause.message : String(cause);
    } finally {
      busy = '';
    }
  }

  async function logout(server: McpServer) {
    if (busy) return;
    busy = server.name;
    error = '';
    try {
      await api.mcpLogout(server.name);
      await reload();
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    } finally {
      busy = '';
    }
  }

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

<div class="flex shrink-0 flex-col p-6">
  <section class="grid w-full max-w-2xl gap-3">
    <div class="flex items-center gap-2">
      <h2 class="text-[14px] font-semibold text-fg-1">MCP servers</h2>
      <span class="flex-1"></span>
      <Button variant="primary" onclick={add}>
        <Plus class="size-3.5" />
        Add MCP server
      </Button>
    </div>
    {#if loading}
      <p class="text-[12px] text-fg-3">Loading…</p>
    {:else if shown.length}
      <ul class="divide-y divide-border overflow-hidden rounded-xl border border-border bg-surface-1">
        {#each shown as server (`${server.name}:${revision}`)}
          <li class="flex w-full min-w-0 items-center gap-2 px-3 py-2">
            <span
              class="grid size-7 shrink-0 place-items-center rounded-lg border border-border bg-surface-2 text-fg-2"
            >
              <Plug class="size-4" />
            </span>
            <span class="min-w-0 flex-1">
              <span class="block truncate text-[13px] text-fg-1">{server.name}</span>
              <span class="block truncate font-mono text-[10px] text-fg-3" title={server.summary}>
                {detail(server)}
              </span>
            </span>
            <span
              class="shrink-0 rounded-full border border-border px-1.5 py-px text-[10px] text-fg-3"
            >
              {server.scope}
            </span>
            {#if server.can_login}
              <button
                class="shrink-0 rounded-md border border-border px-2 py-0.5 text-[11px] text-fg-2 hover:text-fg-1 disabled:opacity-50"
                type="button"
                disabled={busy !== ''}
                aria-label={`${server.logged_in ? 'Log out of' : 'Log in to'} ${server.name}`}
                onclick={() => (server.logged_in ? logout(server) : login(server))}
              >
                {server.logged_in ? 'Log out' : 'Log in'}
              </button>
            {/if}
            <Switch
              label={`${server.name} enabled`}
              title={server.gated
                ? undefined
                : 'On for every Project. Edit it and choose "This project only" to switch it per Project.'}
              checked={server.enabled}
              disabled={busy !== '' || !server.gated}
              onchange={() => toggle(server)}
            />
            <button
              class="shrink-0 text-fg-3 hover:text-fg-1"
              type="button"
              aria-label={`Edit ${server.name}`}
              onclick={() => edit(server)}
            >
              <Pencil class="size-3.5" />
            </button>
            {#if server.gated}
              <button
                class="shrink-0 text-fg-3 hover:text-status-failed"
                type="button"
                aria-label={`Remove ${server.name}`}
                onclick={() => remove(server)}
              >
                <Trash2 class="size-3.5" />
              </button>
            {/if}
          </li>
        {/each}
      </ul>
    {:else if !error}
      <p class="text-[12px] text-fg-3">No MCP servers are configured.</p>
    {/if}
    <p class="text-[11px] text-fg-4">
      Global servers are on for every Project and are read from mcp.json at the daemon's config
      root. Project servers are switched on per Project.
    </p>
    {#if error}
      <p class="text-[12px] text-status-failed">{error}</p>
    {/if}
  </section>
</div>

<AddMcpServer bind:open={dialogOpen} {project} server={editing} onsave={saved} />
