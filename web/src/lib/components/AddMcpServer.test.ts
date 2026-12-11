import { fireEvent, render, screen } from '@testing-library/svelte';
import { expect, it, vi } from 'vitest';
import { api } from '$lib/api';
import AddMcpServer from './AddMcpServer.svelte';

vi.mock('$lib/api', () => ({
  api: { addMcpServer: vi.fn(), updateMcpServer: vi.fn(), testMcpServer: vi.fn() }
}));

const project = { id: 'p1', name: 'emberloop-rs', root: '/project', tools: [] };

it('adds a stdio server to this Project', async () => {
  const onsave = vi.fn();
  vi.mocked(api.addMcpServer).mockResolvedValue(undefined);
  render(AddMcpServer, { open: true, project, onsave });

  await fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'demo' } });
  await fireEvent.input(screen.getByLabelText('Command'), { target: { value: 'npx' } });
  await fireEvent.input(screen.getByLabelText('Arguments'), { target: { value: '-y server' } });
  await fireEvent.click(screen.getByRole('button', { name: 'Add server' }));

  await vi.waitFor(() =>
    expect(api.addMcpServer).toHaveBeenCalledWith({
      name: 'demo',
      command: 'npx',
      args: ['-y', 'server'],
      gated: true,
      project: 'p1'
    })
  );
  await vi.waitFor(() => expect(onsave).toHaveBeenCalled());
});

it('adds an HTTP server to every project with its headers', async () => {
  vi.mocked(api.addMcpServer).mockResolvedValue(undefined);
  render(AddMcpServer, { open: true, project, onsave: vi.fn() });

  await fireEvent.click(screen.getByRole('button', { name: 'HTTP' }));
  await fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'box' } });
  await fireEvent.input(screen.getByLabelText('URL'), {
    target: { value: 'https://box.tail.ts.net/mcp' }
  });
  await fireEvent.input(screen.getByLabelText('Headers, one per line'), {
    target: { value: 'Authorization: Bearer t\nX-Trace: 1' }
  });
  await fireEvent.click(screen.getByRole('radio', { name: 'All projects (writes to mcp.json)' }));
  await fireEvent.click(screen.getByRole('button', { name: 'Add server' }));

  await vi.waitFor(() =>
    expect(api.addMcpServer).toHaveBeenCalledWith({
      name: 'box',
      url: 'https://box.tail.ts.net/mcp',
      headers: { Authorization: 'Bearer t', 'X-Trace': '1' },
      gated: false,
      project: 'p1'
    })
  );
});

it('tests the entry and shows how many tools answered', async () => {
  vi.mocked(api.testMcpServer).mockResolvedValue({ tools: ['search', 'fetch'], error: null });
  render(AddMcpServer, { open: true, project, onsave: vi.fn() });

  await fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'demo' } });
  await fireEvent.input(screen.getByLabelText('Command'), { target: { value: 'npx' } });
  await fireEvent.click(screen.getByRole('button', { name: 'Test connection' }));

  expect(await screen.findByText('Connected. 2 tools found.')).toBeTruthy();
  expect(api.testMcpServer).toHaveBeenCalledWith({
    name: 'demo',
    command: 'npx',
    args: [],
    gated: true,
    project: 'p1'
  });
});

it('shows why the connection failed and keeps the dialog open', async () => {
  vi.mocked(api.testMcpServer).mockResolvedValue({ tools: [], error: 'cannot run npx: missing' });
  render(AddMcpServer, { open: true, project, onsave: vi.fn() });

  await fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'demo' } });
  await fireEvent.input(screen.getByLabelText('Command'), { target: { value: 'npx' } });
  await fireEvent.click(screen.getByRole('button', { name: 'Test connection' }));

  expect(await screen.findByText('cannot run npx: missing')).toBeTruthy();
});

const box = {
  name: 'box',
  kind: 'http',
  summary: '',
  scope: 'global',
  gated: true,
  enabled: true,
  command: null,
  args: [],
  url: 'https://box/mcp',
  headers: { Authorization: 'Bearer t' },
  can_login: false,
  logged_in: false
};

it('edits a server and keeps its stored headers', async () => {
  vi.mocked(api.updateMcpServer).mockResolvedValue(undefined);
  const onsave = vi.fn();
  render(AddMcpServer, { open: true, project, server: box, onsave });

  const field = screen.getByLabelText('Headers, one per line') as HTMLTextAreaElement;
  await vi.waitFor(() => expect(field.value).toBe('Authorization: Bearer t'));
  await fireEvent.input(field, { target: { value: 'Authorization: Bearer u' } });
  await fireEvent.click(screen.getByRole('button', { name: 'Save server' }));

  await vi.waitFor(() =>
    expect(api.updateMcpServer).toHaveBeenCalledWith('box', {
      name: 'box',
      url: 'https://box/mcp',
      headers: { Authorization: 'Bearer u' },
      gated: true,
      project: 'p1'
    })
  );
  await vi.waitFor(() => expect(onsave).toHaveBeenCalled());
});

it('shows why saving failed and keeps the dialog open', async () => {
  vi.mocked(api.addMcpServer).mockRejectedValue(new Error('demo already exists'));
  render(AddMcpServer, { open: true, project, onsave: vi.fn() });

  await fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'demo' } });
  await fireEvent.input(screen.getByLabelText('Command'), { target: { value: 'npx' } });
  await fireEvent.click(screen.getByRole('button', { name: 'Add server' }));

  expect(await screen.findByText('demo already exists')).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Add server' })).toBeTruthy();
});

it('shows why the connection test failed', async () => {
  vi.mocked(api.testMcpServer).mockRejectedValue(new Error('daemon is down'));
  render(AddMcpServer, { open: true, project, onsave: vi.fn() });

  await fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'demo' } });
  await fireEvent.click(screen.getByRole('button', { name: 'Test connection' }));

  expect(await screen.findByText('daemon is down')).toBeTruthy();
});
