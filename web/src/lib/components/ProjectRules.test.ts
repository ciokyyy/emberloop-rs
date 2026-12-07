import { fireEvent, render, screen } from '@testing-library/svelte';
import { expect, it, vi } from 'vitest';
import { api } from '$lib/api';
import ProjectRules from './ProjectRules.svelte';

vi.mock('$lib/api', () => ({
  api: {
    getProjectRules: vi.fn(),
    putProjectRules: vi.fn(),
    getRules: vi.fn(),
    putRules: vi.fn()
  }
}));

const project = { id: 'p', name: 'Pi', root: '/p', tools: [] };

it('loads the saved rules and counts their UTF-8 bytes', async () => {
  vi.mocked(api.getProjectRules).mockResolvedValue({ text: '# Rules\n- be nice' });
  render(ProjectRules, { project });
  const area = (await screen.findByLabelText('Project rules')) as HTMLTextAreaElement;
  await vi.waitFor(() => expect(area.value).toBe('# Rules\n- be nice'));
  expect(screen.getByText('17 / 8,192 bytes')).toBeTruthy();
});

it('saves an edit and clears the dirty state', async () => {
  vi.mocked(api.getProjectRules).mockResolvedValue({ text: 'old' });
  vi.mocked(api.putProjectRules).mockResolvedValue({ text: 'é' });
  render(ProjectRules, { project });
  const area = (await screen.findByDisplayValue('old')) as HTMLTextAreaElement;
  await fireEvent.input(area, { target: { value: 'é' } });
  expect(screen.getByText('2 / 8,192 bytes')).toBeTruthy();
  await fireEvent.click(screen.getByRole('button', { name: 'Save rules' }));
  expect(api.putProjectRules).toHaveBeenCalledWith('p', 'é');
  expect((screen.getByRole('button', { name: 'Save rules' }) as HTMLButtonElement).disabled).toBe(true);
});

it('reverts an edit and refuses to save over 8 KiB', async () => {
  vi.mocked(api.getProjectRules).mockResolvedValue({ text: 'keep' });
  render(ProjectRules, { project });
  const area = (await screen.findByDisplayValue('keep')) as HTMLTextAreaElement;
  await fireEvent.input(area, { target: { value: 'a'.repeat(8193) } });
  expect((screen.getByRole('button', { name: 'Save rules' }) as HTMLButtonElement).disabled).toBe(true);
  await fireEvent.click(screen.getByRole('button', { name: 'Revert' }));
  expect(area.value).toBe('keep');
});

it('keeps the edit and shows the server error when a save is refused', async () => {
  vi.mocked(api.getProjectRules).mockResolvedValue({ text: 'old' });
  vi.mocked(api.putProjectRules).mockRejectedValue(new Error('413 Rules are limited to 8192 bytes'));
  render(ProjectRules, { project });
  const area = (await screen.findByDisplayValue('old')) as HTMLTextAreaElement;
  await fireEvent.input(area, { target: { value: 'new' } });
  await fireEvent.click(screen.getByRole('button', { name: 'Save rules' }));
  expect(await screen.findByText('413 Rules are limited to 8192 bytes')).toBeTruthy();
  expect(area.value).toBe('new');
});

it('keeps Save disabled when the rules cannot be loaded', async () => {
  vi.mocked(api.getProjectRules).mockRejectedValue(new Error('500 Cannot read Rules: stream did not contain valid UTF-8'));
  render(ProjectRules, { project });
  expect(await screen.findByText('500 Cannot read Rules: stream did not contain valid UTF-8')).toBeTruthy();
  expect((screen.getByRole('button', { name: 'Save rules' }) as HTMLButtonElement).disabled).toBe(true);
});

it('switches to the global scope and saves through the global endpoint', async () => {
  vi.mocked(api.putProjectRules).mockClear();
  vi.mocked(api.getProjectRules).mockResolvedValue({ text: 'mine' });
  vi.mocked(api.getRules).mockResolvedValue({ text: 'everyone' });
  vi.mocked(api.putRules).mockResolvedValue({ text: 'edited' });
  render(ProjectRules, { project });
  await screen.findByDisplayValue('mine');
  await fireEvent.click(screen.getByRole('button', { name: 'Global' }));
  const area = (await screen.findByLabelText('Global rules')) as HTMLTextAreaElement;
  await vi.waitFor(() => expect(area.value).toBe('everyone'));
  await fireEvent.input(area, { target: { value: 'edited' } });
  await fireEvent.click(screen.getByRole('button', { name: 'Save rules' }));
  expect(api.putRules).toHaveBeenCalledWith('edited');
  expect(api.putProjectRules).not.toHaveBeenCalled();
});

it('clears the draft when the global rules fail to load and reloads on switch back', async () => {
  vi.mocked(api.getProjectRules).mockResolvedValue({ text: 'mine' });
  vi.mocked(api.getRules).mockRejectedValue(new Error('409 This daemon has no config root'));
  render(ProjectRules, { project });
  await screen.findByDisplayValue('mine');
  await fireEvent.click(screen.getByRole('button', { name: 'Global' }));
  expect(await screen.findByText('409 This daemon has no config root')).toBeTruthy();
  const global = screen.getByLabelText('Global rules') as HTMLTextAreaElement;
  expect(global.value).toBe('');
  expect((screen.getByRole('button', { name: 'Save rules' }) as HTMLButtonElement).disabled).toBe(true);
  await fireEvent.click(screen.getByRole('button', { name: 'This project' }));
  const area = screen.getByLabelText('Project rules') as HTMLTextAreaElement;
  await vi.waitFor(() => expect(area.value).toBe('mine'));
});

it('ignores a slow response from a scope that is no longer shown', async () => {
  let release: (value: { text: string }) => void = () => {};
  vi.mocked(api.getProjectRules).mockResolvedValue({ text: 'mine' });
  vi.mocked(api.getRules).mockImplementation(
    () =>
      new Promise((resolve) => {
        release = resolve;
      })
  );
  render(ProjectRules, { project });
  await screen.findByDisplayValue('mine');
  await fireEvent.click(screen.getByRole('button', { name: 'Global' }));
  await fireEvent.click(screen.getByRole('button', { name: 'This project' }));
  const area = screen.getByLabelText('Project rules') as HTMLTextAreaElement;
  await vi.waitFor(() => expect(area.value).toBe('mine'));
  release({ text: 'late global text' });
  await new Promise((done) => setTimeout(done, 0));
  expect(area.value).toBe('mine');
});
