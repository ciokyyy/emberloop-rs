import { fireEvent, render, screen } from '@testing-library/svelte';
import { beforeEach, expect, it, vi } from 'vitest';
import { api } from '$lib/api';
import McpTools from './McpTools.svelte';

vi.mock('$lib/api', () => ({ api: { listMcpServers: vi.fn(), updateProject: vi.fn() } }));

const project = { id: 'p1', name: 'emberloop-rs', root: '/project', tools: [] };

beforeEach(() => {
  vi.mocked(api.listMcpServers).mockResolvedValue([
    { name: 'box', kind: 'http', summary: 'Tailnet box', scope: 'global', gated: false, enabled: true },
    { name: 'shell', kind: 'stdio', summary: '', scope: 'project', gated: true, enabled: false }
  ]);
});

it('lists each server with its kind, summary and scope for the Project', async () => {
  render(McpTools, { project, onupdate: vi.fn() });

  expect(await screen.findByText('box')).toBeTruthy();
  expect(api.listMcpServers).toHaveBeenCalledWith('p1');
  expect(screen.getByText('http · Tailnet box')).toBeTruthy();
  expect(screen.getByText('stdio')).toBeTruthy();
  expect(screen.getByText('global')).toBeTruthy();
  expect(screen.getByText('project')).toBeTruthy();
  expect(screen.getByRole('switch', { name: 'box enabled' }).getAttribute('disabled')).not.toBeNull();
  expect(screen.getByRole('switch', { name: 'shell enabled' }).getAttribute('aria-checked')).toBe(
    'false'
  );
});

it('switches an unlisted server on by adding it to the Project tools', async () => {
  const onupdate = vi.fn();
  vi.mocked(api.updateProject).mockResolvedValue({
    ...project,
    tools: [{ name: 'shell', url: '', enabled: true }]
  });
  render(McpTools, { project, onupdate });

  await fireEvent.click(await screen.findByRole('switch', { name: 'shell enabled' }));

  await vi.waitFor(() =>
    expect(api.updateProject).toHaveBeenCalledWith('p1', {
      tools: [{ name: 'shell', url: '', enabled: true }]
    })
  );
  await vi.waitFor(() => expect(onupdate).toHaveBeenCalled());
  await vi.waitFor(() =>
    expect(screen.getByRole('switch', { name: 'shell enabled' }).getAttribute('aria-checked')).toBe(
      'true'
    )
  );
});

it('flips a listed server in place and keeps its url', async () => {
  const onupdate = vi.fn();
  vi.mocked(api.listMcpServers).mockResolvedValue([
    { name: 'box', kind: 'http', summary: 'Tailnet box', scope: 'project', gated: true, enabled: true }
  ]);
  const listed = {
    ...project,
    tools: [{ name: 'box', url: 'https://box.ts.net/mcp', enabled: true }]
  };
  vi.mocked(api.updateProject).mockResolvedValue({
    ...listed,
    tools: [{ name: 'box', url: 'https://box.ts.net/mcp', enabled: false }]
  });
  render(McpTools, { project: listed, onupdate });

  await fireEvent.click(await screen.findByRole('switch', { name: 'box enabled' }));

  await vi.waitFor(() =>
    expect(api.updateProject).toHaveBeenCalledWith('p1', {
      tools: [{ name: 'box', url: 'https://box.ts.net/mcp', enabled: false }]
    })
  );
  await vi.waitFor(() =>
    expect(screen.getByRole('switch', { name: 'box enabled' }).getAttribute('aria-checked')).toBe(
      'false'
    )
  );
});

it('shows a failed save and keeps the switch where it was', async () => {
  vi.mocked(api.listMcpServers).mockResolvedValue([
    { name: 'box', kind: 'http', summary: 'Tailnet box', scope: 'project', gated: true, enabled: true }
  ]);
  vi.mocked(api.updateProject).mockRejectedValue(new Error('Project is busy'));
  render(McpTools, { project, onupdate: vi.fn() });

  await fireEvent.click(await screen.findByRole('switch', { name: 'box enabled' }));

  expect(await screen.findByText('Project is busy')).toBeTruthy();
  expect(screen.getByRole('switch', { name: 'box enabled' }).getAttribute('aria-checked')).toBe(
    'true'
  );
});

it('shows a failed server list instead of the empty state', async () => {
  vi.mocked(api.listMcpServers).mockRejectedValue(new Error('mcp.json unreadable'));
  render(McpTools, { project, onupdate: vi.fn() });

  expect(await screen.findByText('mcp.json unreadable')).toBeTruthy();
  expect(screen.queryByText('No MCP servers are configured.')).toBeNull();
});

it('says when the daemon has no MCP server', async () => {
  vi.mocked(api.listMcpServers).mockResolvedValue([]);
  render(McpTools, { project, onupdate: vi.fn() });

  expect(await screen.findByText('No MCP servers are configured.')).toBeTruthy();
});
