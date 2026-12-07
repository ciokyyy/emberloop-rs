import { fireEvent, render, screen } from '@testing-library/svelte';
import { expect, it, vi } from 'vitest';
import { api } from '$lib/api';
import FolderPicker from './FolderPicker.svelte';
import ProjectGeneral from './ProjectGeneral.svelte';

vi.mock('$lib/api', () => ({
  api: { listFolders: vi.fn(), makeFolder: vi.fn(), updateProject: vi.fn() }
}));

const folder = (path: string, extra = {}) => ({
  name: path.split('/').at(-1) ?? path,
  path,
  isGit: false,
  isProject: false,
  ...extra
});

it('browses into a folder and chooses it', async () => {
  vi.mocked(api.listFolders).mockImplementation(async (path) =>
    path === '/root/projects/one' ? [] : [folder('/root/projects/one')]
  );
  const onchoose = vi.fn();
  render(FolderPicker, { open: true, start: '/root/projects', onchoose });
  await fireEvent.click(await screen.findByText('one'));
  expect(await screen.findByText('/root/projects/one')).toBeTruthy();
  await fireEvent.click(screen.getByRole('button', { name: 'Choose this folder' }));
  expect(onchoose).toHaveBeenCalledWith('/root/projects/one');
});

it('shows the git and added badges and the hidden toggle', async () => {
  vi.mocked(api.listFolders).mockResolvedValue([
    folder('/root/projects/repo', { isGit: true, isProject: true })
  ]);
  render(FolderPicker, { open: true, start: '/root/projects' });
  await screen.findByText('repo');
  await fireEvent.click(screen.getByRole('switch', { name: 'Show hidden' }));
  expect(screen.getByText('added')).toBeTruthy();
  expect(vi.mocked(api.listFolders).mock.calls).toEqual([
    ['/root/projects', false],
    ['/root/projects', true]
  ]);
});

it('creates a folder inside the current one', async () => {
  vi.mocked(api.listFolders).mockResolvedValue([]);
  vi.mocked(api.makeFolder).mockResolvedValue(folder('/root/projects/new'));
  render(FolderPicker, { open: true, start: '/root/projects' });
  await fireEvent.input(screen.getByLabelText('New folder name'), { target: { value: 'new' } });
  await fireEvent.click(screen.getByRole('button', { name: 'Create' }));
  expect(api.makeFolder).toHaveBeenCalledWith('/root/projects', 'new');
});

it('fills the General root field from Browse…', async () => {
  vi.mocked(api.listFolders).mockResolvedValue([folder('/root/projects/one')]);
  render(ProjectGeneral, {
    project: { id: 'p', name: 'Pi', root: '/root/projects', tools: [] },
    onupdate: vi.fn()
  });
  await fireEvent.click(screen.getByRole('button', { name: 'Browse…' }));
  await fireEvent.click(await screen.findByText('one'));
  await fireEvent.click(screen.getByRole('button', { name: 'Choose this folder' }));
  expect((screen.getByLabelText('Root folder') as HTMLInputElement).value).toBe(
    '/root/projects/one'
  );
});

it('falls back to the allowed roots above the top folder', async () => {
  vi.mocked(api.listFolders).mockImplementation(async (path) => {
    if (path === undefined) return [folder('/root/projects')];
    if (path === '/root/projects') return [folder('/root/projects/one')];
    if (path === '/root/projects/one') return [];
    throw new Error('403 Outside the allowed roots');
  });
  render(FolderPicker, { open: true, start: '/root/projects/one', onchoose: vi.fn() });
  await fireEvent.click(await screen.findByText('..'));
  await fireEvent.click(await screen.findByText('..'));
  expect(await screen.findByText('Allowed roots')).toBeTruthy();
});

it('shows the daemon error when even the roots cannot be listed', async () => {
  vi.mocked(api.listFolders).mockRejectedValue(new Error('daemon offline'));
  render(FolderPicker, { open: true, start: '/x' });
  expect(await screen.findByText('daemon offline')).toBeTruthy();
});

it('shows the error when a folder cannot be created', async () => {
  vi.mocked(api.listFolders).mockResolvedValue([]);
  vi.mocked(api.makeFolder).mockRejectedValue(new Error('409 Folder exists'));
  render(FolderPicker, { open: true, start: '/root/projects' });
  await fireEvent.input(screen.getByLabelText('New folder name'), { target: { value: 'new' } });
  await fireEvent.click(screen.getByRole('button', { name: 'Create' }));
  expect(await screen.findByText('409 Folder exists')).toBeTruthy();
});
