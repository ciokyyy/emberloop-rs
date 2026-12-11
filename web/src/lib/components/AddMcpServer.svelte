<script lang="ts">
  import { untrack } from 'svelte';
  import { api } from '$lib/api';
  import type { McpServer, McpServerRequest, Project } from '$lib/api/types';
  import * as AlertDialog from './ui/alert-dialog';
  import Button from './ui/button.svelte';

  let {
    open = $bindable(false),
    project,
    server = null,
    onsave = () => {}
  }: {
    open?: boolean;
    project: Project;
    server?: McpServer | null;
    onsave?: () => void;
  } = $props();

  let mode = $state<'stdio' | 'http'>('stdio');
  let name = $state('');
  let command = $state('');
  let args = $state('');
  let url = $state('');
  let headers = $state('');
  let gated = $state(true);
  let saving = $state(false);
  let testing = $state(false);
  let result = $state('');
  let failed = $state(false);
  let error = $state('');

  $effect(() => {
    if (!open) return;
    untrack(() => {
      mode = server?.kind === 'http' ? 'http' : 'stdio';
      name = server?.name ?? '';
      command = server?.command ?? '';
      args = (server?.args ?? []).join(' ');
      url = server?.url ?? '';
      headers = Object.entries(server?.headers ?? {})
        .map(([key, value]) => `${key}: ${value}`)
        .join('\n');
      gated = server?.gated ?? true;
      result = '';
      failed = false;
      error = '';
    });
  });

  function headerMap(): Record<string, string> {
    const map: Record<string, string> = {};
    for (const line of headers.split('\n')) {
      const at = line.indexOf(':');
      if (at > 0) map[line.slice(0, at).trim()] = line.slice(at + 1).trim();
    }
    return map;
  }

  function request(): McpServerRequest {
    return mode === 'stdio'
      ? { name, command, args: args.split(/\s+/).filter(Boolean), gated, project: project.id }
      : { name, url, headers: headerMap(), gated, project: project.id };
  }

  async function test() {
    testing = true;
    result = '';
    failed = false;
    try {
      const answer = await api.testMcpServer(request());
      failed = Boolean(answer.error);
      result = answer.error ?? `Connected. ${answer.tools.length} tools found.`;
    } catch (cause) {
      failed = true;
      result = cause instanceof Error ? cause.message : String(cause);
    } finally {
      testing = false;
    }
  }

  async function save() {
    saving = true;
    error = '';
    try {
      if (server) await api.updateMcpServer(server.name, request());
      else await api.addMcpServer(request());
      onsave();
      open = false;
    } catch (cause) {
      error = cause instanceof Error ? cause.message : String(cause);
    } finally {
      saving = false;
    }
  }
</script>

<AlertDialog.Root bind:open>
  <AlertDialog.Content>
    <AlertDialog.Header>
      <AlertDialog.Title>{server ? `Edit ${server.name}` : 'Add MCP server'}</AlertDialog.Title>
      <AlertDialog.Description>
        Servers are stored in mcp.json. A Project-only server is switched on per Project.
      </AlertDialog.Description>
    </AlertDialog.Header>
    <div class="flex gap-2">
      <Button variant={mode === 'stdio' ? 'primary' : 'default'} onclick={() => (mode = 'stdio')}>
        Command (stdio)
      </Button>
      <Button variant={mode === 'http' ? 'primary' : 'default'} onclick={() => (mode = 'http')}>
        HTTP
      </Button>
    </div>
    <label class="flex flex-col gap-1.5 text-[13px] text-fg-3">
      Name
      <input class="field" bind:value={name} disabled={Boolean(server)} />
    </label>
    {#if mode === 'stdio'}
      <label class="flex flex-col gap-1.5 text-[13px] text-fg-3">
        Command
        <input class="field font-mono" bind:value={command} />
      </label>
      <label class="flex flex-col gap-1.5 text-[13px] text-fg-3">
        Arguments
        <input class="field font-mono" bind:value={args} />
      </label>
    {:else}
      <label class="flex flex-col gap-1.5 text-[13px] text-fg-3">
        URL
        <input class="field font-mono" bind:value={url} />
      </label>
      <label class="flex flex-col gap-1.5 text-[13px] text-fg-3">
        Headers, one per line
        <textarea class="field font-mono" rows="3" bind:value={headers}></textarea>
      </label>
    {/if}
    <fieldset class="grid gap-2">
      <legend class="text-[13px] text-fg-3">Available to</legend>
      <label class="flex items-center gap-2 text-[13px] text-fg-1">
        <input type="radio" bind:group={gated} value={true} /> This project only
      </label>
      <label class="flex items-center gap-2 text-[13px] text-fg-1">
        <input type="radio" bind:group={gated} value={false} /> All projects (writes to mcp.json)
      </label>
    </fieldset>
    {#if result}
      <p class="text-[12px]" class:text-status-failed={failed} class:text-status-done={!failed}>
        {result}
      </p>
    {/if}
    {#if error}
      <p class="text-[12px] text-status-failed">{error}</p>
    {/if}
    <p class="text-[11px] text-fg-4">A server that needs OAuth: save it, then press Log in.</p>
    <AlertDialog.Footer>
      <Button disabled={testing || !name} onclick={test}>
        {testing ? 'Testing…' : 'Test connection'}
      </Button>
      <AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
      <Button variant="primary" disabled={saving || !name} onclick={save}>
        {server ? 'Save server' : 'Add server'}
      </Button>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>
