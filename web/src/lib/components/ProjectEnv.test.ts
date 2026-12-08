import { fireEvent, render, screen } from '@testing-library/svelte';
import { expect, it, vi } from 'vitest';
import { api } from '$lib/api';
import ProjectEnv from './ProjectEnv.svelte';

vi.mock('$lib/api', () => ({
  api: {
    getProjectEnv: vi.fn(),
    putProjectEnv: vi.fn()
  }
}));

const project = { id: 'p', name: 'Pi', root: '/p', tools: [] };

it('lists the variable names and nothing else', async () => {
  vi.mocked(api.getProjectEnv).mockResolvedValue({ names: ['GITHUB_TOKEN', 'RUST_LOG'] });
  render(ProjectEnv, { project });
  expect(await screen.findByText('GITHUB_TOKEN')).toBeTruthy();
  expect(screen.getByText('RUST_LOG')).toBeTruthy();
  expect(screen.getAllByText('••••••••••').length).toBe(2);
});

it('adds a variable and lists what the daemon saved', async () => {
  vi.mocked(api.getProjectEnv).mockResolvedValue({ names: [] });
  vi.mocked(api.putProjectEnv).mockResolvedValue({ names: ['NEW_TOKEN'] });
  render(ProjectEnv, { project });
  expect(await screen.findByText('No variables yet.')).toBeTruthy();
  await fireEvent.click(screen.getByRole('button', { name: 'Add variable' }));
  await fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'NEW_TOKEN' } });
  await fireEvent.input(screen.getByLabelText('Value'), { target: { value: 'v' } });
  await fireEvent.click(screen.getByRole('button', { name: 'Save variable' }));
  expect(api.putProjectEnv).toHaveBeenCalledWith('p', { NEW_TOKEN: 'v' });
  expect(await screen.findByText('NEW_TOKEN')).toBeTruthy();
});

it('replaces a value without showing it again', async () => {
  vi.mocked(api.getProjectEnv).mockResolvedValue({ names: ['TOKEN'] });
  vi.mocked(api.putProjectEnv).mockResolvedValue({ names: ['TOKEN'] });
  render(ProjectEnv, { project });
  await fireEvent.click(await screen.findByRole('button', { name: 'Edit TOKEN' }));
  const name = screen.getByLabelText('Name') as HTMLInputElement;
  expect(name.value).toBe('TOKEN');
  expect(name.disabled).toBe(true);
  await fireEvent.input(screen.getByLabelText('Value'), { target: { value: 'second' } });
  await fireEvent.click(screen.getByRole('button', { name: 'Save variable' }));
  expect(api.putProjectEnv).toHaveBeenCalledWith('p', { TOKEN: 'second' });
  await fireEvent.click(screen.getByRole('button', { name: 'Edit TOKEN' }));
  expect((screen.getByLabelText('Value') as HTMLInputElement).value).toBe('');
});

it('removes a variable', async () => {
  vi.mocked(api.getProjectEnv).mockResolvedValue({ names: ['TOKEN'] });
  vi.mocked(api.putProjectEnv).mockResolvedValue({ names: [] });
  render(ProjectEnv, { project });
  await fireEvent.click(await screen.findByRole('button', { name: 'Remove TOKEN' }));
  expect(api.putProjectEnv).toHaveBeenCalledWith('p', {}, ['TOKEN']);
  expect(await screen.findByText('No variables yet.')).toBeTruthy();
});

it('shows a failed load and a failed save', async () => {
  vi.mocked(api.getProjectEnv).mockRejectedValue(new Error('500 Cannot read projects.json'));
  render(ProjectEnv, { project });
  expect(await screen.findByText('500 Cannot read projects.json')).toBeTruthy();
});

it('keeps the dialog open when saving fails', async () => {
  vi.mocked(api.getProjectEnv).mockResolvedValue({ names: [] });
  vi.mocked(api.putProjectEnv).mockRejectedValue(new Error('400 TOKEN is not a valid variable name'));
  render(ProjectEnv, { project });
  await fireEvent.click(await screen.findByRole('button', { name: 'Add variable' }));
  await fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'TOKEN' } });
  await fireEvent.input(screen.getByLabelText('Value'), { target: { value: 'v' } });
  await fireEvent.click(screen.getByRole('button', { name: 'Save variable' }));
  expect(await screen.findByText('400 TOKEN is not a valid variable name')).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Save variable' })).toBeTruthy();
});

it('shows why removing failed and keeps the variable', async () => {
  vi.mocked(api.getProjectEnv).mockResolvedValue({ names: ['TOKEN'] });
  vi.mocked(api.putProjectEnv).mockRejectedValue(new Error('500 Cannot save environment'));
  render(ProjectEnv, { project });
  await fireEvent.click(await screen.findByRole('button', { name: 'Remove TOKEN' }));
  expect(await screen.findByText('500 Cannot save environment')).toBeTruthy();
  expect(screen.getByText('TOKEN')).toBeTruthy();
});
