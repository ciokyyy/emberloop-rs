import { fireEvent, render, screen } from '@testing-library/svelte';
import { beforeEach, expect, it, vi } from 'vitest';
import { api } from '$lib/api';
import McpTools from './McpTools.svelte';

vi.mock('$lib/api', () => ({
  api: {
    listMcpServers: vi.fn(),
    listCraft: vi.fn(),
    updateProject: vi.fn(),
    listProjects: vi.fn(),
    addMcpServer: vi.fn(),
    removeMcpServer: vi.fn()
  }
}));

const project = { id: 'p1', name: 'emberloop-rs', root: '/project', tools: [] };

beforeEach(() => {
  vi.mocked(api.listCraft).mockResolvedValue([]);
  vi.mocked(api.listMcpServers).mockResolvedValue([
    { name: 'box', kind: 'http', summary: 'Tailnet box', scope: 'global', gated: false, enabled: true, url: 'https://box.ts.net/mcp', args: [], headers: {} },
    { name: 'shell', kind: 'stdio', summary: '', scope: 'project', gated: true, enabled: false, command: 'node', args: ['index.js'], headers: {} }
  ]);
});

it('lists each server with its kind, command or url and scope for the Project', async () => {
  render(McpTools, { project, onupdate: vi.fn() });

  expect(await screen.findByText('box')).toBeTruthy();
  expect(api.listMcpServers).toHaveBeenCalledWith('p1');
  expect(screen.getByText('http · https://box.ts.net/mcp')).toBeTruthy();
  expect(screen.getByText('stdio · node index.js')).toBeTruthy();
  expect(screen.getByText('global')).toBeTruthy();
  expect(screen.getByText('project')).toBeTruthy();
  const box = screen.getByRole('switch', { name: 'box enabled' });
  expect(box.getAttribute('disabled')).not.toBeNull();
  expect(box.getAttribute('title')).toContain('On for every Project');
  expect(screen.getByRole('button', { name: 'Edit box' })).toBeTruthy();
  expect(screen.queryByRole('button', { name: 'Remove box' })).toBeNull();
  expect(screen.getByRole('switch', { name: 'shell enabled' }).getAttribute('aria-checked')).toBe(
    'false'
  );
});

it('leaves Craft app servers to the Craft apps card', async () => {
  vi.mocked(api.listCraft).mockResolvedValue([
    { name: 'shell', label: 'Shell', summary: '', url: '', web: '', installed: true }
  ]);
  render(McpTools, { project, onupdate: vi.fn() });

  expect(await screen.findByText('box')).toBeTruthy();
  expect(screen.queryByText('shell')).toBeNull();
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
    { name: 'box', kind: 'http', summary: 'Tailnet box', scope: 'project', gated: true, enabled: true, headers: {}, args: [] }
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
    { name: 'box', kind: 'http', summary: 'Tailnet box', scope: 'project', gated: true, enabled: true, headers: {}, args: [] }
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

it('reads the Project again after a server is added', async () => {
  const onupdate = vi.fn();
  vi.mocked(api.addMcpServer).mockResolvedValue(undefined);
  const fresh = { ...project, tools: [{ name: 'demo', url: '', enabled: true }] };
  vi.mocked(api.listProjects).mockResolvedValue([fresh]);
  render(McpTools, { project, onupdate });

  await fireEvent.click(await screen.findByRole('button', { name: 'Add MCP server' }));
  await fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'demo' } });
  await fireEvent.input(screen.getByLabelText('Command'), { target: { value: 'npx' } });
  await fireEvent.click(screen.getByRole('button', { name: 'Add server' }));

  await vi.waitFor(() => expect(api.listProjects).toHaveBeenCalled());
  await vi.waitFor(() => expect(onupdate).toHaveBeenCalledWith(fresh));
});

it('opens a server for editing', async () => {
  render(McpTools, { project, onupdate: vi.fn() });

  await fireEvent.click(await screen.findByRole('button', { name: 'Edit shell' }));

  expect(await screen.findByText('Edit shell')).toBeTruthy();
});

it('removes a server and lists them again', async () => {
  vi.mocked(api.removeMcpServer).mockResolvedValue(undefined);
  render(McpTools, { project, onupdate: vi.fn() });
  const calls = vi.mocked(api.listMcpServers).mock.calls.length;

  await fireEvent.click(await screen.findByRole('button', { name: 'Remove shell' }));

  await vi.waitFor(() => expect(api.removeMcpServer).toHaveBeenCalledWith('shell'));
  await vi.waitFor(() => expect(vi.mocked(api.listMcpServers).mock.calls.length).toBe(calls + 1));
});

it('shows a failed remove', async () => {
  vi.mocked(api.removeMcpServer).mockRejectedValue(new Error('mcp.json is locked'));
  render(McpTools, { project, onupdate: vi.fn() });

  await fireEvent.click(await screen.findByRole('button', { name: 'Remove shell' }));

  expect(await screen.findByText('mcp.json is locked')).toBeTruthy();
});
