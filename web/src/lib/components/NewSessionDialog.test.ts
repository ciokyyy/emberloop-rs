import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { api } from '$lib/api';
import NewSessionDialog from './NewSessionDialog.svelte';

const props = { projects: [], models: [], oncreate: async () => {} };
vi.mock('$lib/api', () => ({ api: { listFolders: vi.fn(), makeFolder: vi.fn() } }));

const folder = (path: string) => ({
  name: path.split('/').at(-1) ?? path,
  path,
  isGit: false,
  isProject: false
});
const CLONE_LOCATION = 'emberloop.cloneLocation';

beforeEach(() => {
  localStorage.clear();
  vi.mocked(api.listFolders).mockReset().mockResolvedValue([folder('/root/projects')]);
});

describe('NewSessionDialog', () => {
  it('renders its content when open and nothing when closed', async () => {
    const closed = render(NewSessionDialog, { ...props, open: false });
    expect(screen.queryByText('Create')).toBeNull();
    closed.unmount();
    render(NewSessionDialog, { ...props, open: true });
    expect(await screen.findByText('Create')).toBeTruthy();
  });
});


it('includes reasoning effort in the new Session and updates its choices per model', async () => {
  const oncreate = vi.fn();
  render(NewSessionDialog, { ...props, open: true, projects: [{ id: 'p', name: 'P', root: '/p', tools: [] }], models: [
    { id: 'a', label: 'A', provider: 'pi', kind: 'chat', efforts: ['high'], image_input: true, context_window: 1000, source: 'pi', stale: false, updated_at: 0 },
    { id: 'b', label: 'B', provider: 'pi', kind: 'chat', efforts: ['max'], image_input: false, context_window: 1000, source: 'pi', stale: false, updated_at: 0 }
  ], oncreate });
  await fireEvent.click(screen.getByRole('button', { name: 'Show model options' }));
  await fireEvent.pointerUp(screen.getByRole('option', { name: /B ·/ }));
  await fireEvent.click(screen.getByRole('combobox', { name: 'Reasoning effort' }));
  await fireEvent.pointerUp(screen.getByRole('option', { name: 'max' }));
  await fireEvent.click(screen.getByText('Create'));
  expect(oncreate).toHaveBeenCalledWith(expect.objectContaining({ model: 'b', thoughtLevel: 'max' }));
});

it('uses the configured default instead of the first model', async () => {
  const oncreate = vi.fn();
  render(NewSessionDialog, { ...props, open: true, projects: [{ id: 'p', name: 'P', root: '/p', tools: [] }], defaultModel: 'b', models: [
    { id: 'a', label: 'A', provider: 'pi', source: 'pi', kind: 'chat', efforts: [], image_input: false, context_window: 1000, stale: false, updated_at: 0 },
    { id: 'b', label: 'B', provider: 'pi', source: 'pi', kind: 'chat', efforts: ['max'], image_input: false, context_window: 1000, stale: false, updated_at: 0 }
  ], oncreate });
  await fireEvent.click(screen.getByText('Create'));
  expect(oncreate).toHaveBeenCalledWith(expect.objectContaining({ model: 'b', thoughtLevel: 'max' }));
});

it('offers Browse… on both tabs and fills the folder field', async () => {
  render(NewSessionDialog, { ...props, open: true, newProject: true });
  expect(screen.getByRole('tab', { name: 'Open folder' })).toBeTruthy();
  await fireEvent.click(screen.getByRole('button', { name: 'Browse…' }));
  await fireEvent.click(await screen.findByText('projects'));
  await fireEvent.click(screen.getByRole('button', { name: 'Choose this folder' }));
  await waitFor(() => expect(screen.queryByLabelText('New folder name')).toBeNull());
  expect((screen.getByLabelText('Folder') as HTMLInputElement).value).toBe('/root/projects');
  await fireEvent.click(screen.getByRole('tab', { name: 'Clone from GitHub' }));
  expect(screen.getByRole('button', { name: 'Browse…' })).toBeTruthy();
});

it('submits the picked folder as the Project root', async () => {
  const oncreate = vi.fn();
  render(NewSessionDialog, { ...props, open: true, newProject: true, oncreate });
  await fireEvent.click(screen.getByRole('button', { name: 'Browse…' }));
  await fireEvent.click(await screen.findByText('projects'));
  await fireEvent.click(screen.getByRole('button', { name: 'Choose this folder' }));
  await waitFor(() => expect(screen.queryByLabelText('New folder name')).toBeNull());
  await fireEvent.click(screen.getByText('Create'));
  expect(oncreate).toHaveBeenCalledWith(expect.objectContaining({ root: '/root/projects' }));
});

it('browses into the clone location', async () => {
  vi.mocked(api.listFolders)
    .mockResolvedValueOnce([folder('/root/projects')])
    .mockResolvedValue([folder('/root/projects'), folder('/srv/apps')]);
  render(NewSessionDialog, { ...props, open: true, newProject: true });
  await fireEvent.click(screen.getByRole('tab', { name: 'Clone from GitHub' }));
  await fireEvent.click(screen.getByRole('button', { name: 'Browse…' }));
  await fireEvent.click(await screen.findByText('apps'));
  await fireEvent.click(screen.getByRole('button', { name: 'Choose this folder' }));
  await waitFor(() => expect(screen.queryByLabelText('New folder name')).toBeNull());
  expect((screen.getByLabelText(/Clone into/) as HTMLInputElement).value).toBe('/srv/apps');
});

it('falls back to ~/projects when the roots cannot be listed', async () => {
  vi.mocked(api.listFolders).mockRejectedValue(new Error('daemon offline'));
  render(NewSessionDialog, { ...props, open: true, newProject: true });
  await fireEvent.click(screen.getByRole('tab', { name: 'Clone from GitHub' }));
  await vi.waitFor(() =>
    expect((screen.getByLabelText(/Clone into/) as HTMLInputElement).value).toBe('~/projects')
  );
});

it('clones with the first allowed root and remembers the location', async () => {
  const onclone = vi.fn();
  render(NewSessionDialog, { ...props, open: true, newProject: true, onclone });
  await fireEvent.click(screen.getByRole('tab', { name: 'Clone from GitHub' }));
  await fireEvent.input(screen.getByLabelText(/Repository URL/), {
    target: { value: 'https://github.com/yannelli/emberloop-rs.git' }
  });
  expect(await screen.findByText('Clones into /root/projects/emberloop-rs')).toBeTruthy();
  await fireEvent.click(screen.getByText('Clone project'));
  expect(onclone).toHaveBeenCalledWith('https://github.com/yannelli/emberloop-rs.git', '/root/projects');
  await vi.waitFor(() => expect(localStorage.getItem(CLONE_LOCATION)).toBe('/root/projects'));
});

it('prefers the stored clone location over the allowed roots', async () => {
  localStorage.setItem(CLONE_LOCATION, '/srv/last');
  const onclone = vi.fn();
  render(NewSessionDialog, { ...props, open: true, newProject: true, onclone });
  await fireEvent.click(screen.getByRole('tab', { name: 'Clone from GitHub' }));
  expect(api.listFolders).not.toHaveBeenCalled();
  expect((screen.getByLabelText(/Clone into/) as HTMLInputElement).value).toBe('/srv/last');
  await fireEvent.input(screen.getByLabelText(/Repository URL/), {
    target: { value: 'https://github.com/a/b' }
  });
  await fireEvent.click(screen.getByText('Clone project'));
  expect(onclone).toHaveBeenCalledWith('https://github.com/a/b', '/srv/last');
});

it('shows a clone error body verbatim and keeps the dialog open', async () => {
  const onclone = vi.fn().mockRejectedValue(new Error('stopped after 120 s, nothing kept'));
  render(NewSessionDialog, { ...props, open: true, newProject: true, onclone });
  await fireEvent.click(screen.getByRole('tab', { name: 'Clone from GitHub' }));
  await fireEvent.input(screen.getByLabelText(/Repository URL/), {
    target: { value: 'https://github.com/a/b' }
  });
  await fireEvent.click(screen.getByText('Clone project'));
  expect(await screen.findByText('stopped after 120 s, nothing kept')).toBeTruthy();
  expect(screen.getByText('Clone project')).toBeTruthy();
});
