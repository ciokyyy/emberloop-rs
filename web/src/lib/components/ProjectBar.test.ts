import { fireEvent, render, screen } from '@testing-library/svelte';
import { expect, it, vi } from 'vitest';
import ProjectBar from './ProjectBar.svelte';

const base = {
  onnew: vi.fn(),
  onnewproject: vi.fn(),
  onselectproject: vi.fn(),
  onsettings: vi.fn(),
  onstatus: vi.fn(),
  onproviders: vi.fn(),
  onusage: vi.fn()
};

it('names the Project in the header select instead of a brand heading', () => {
  render(ProjectBar, {
    ...base,
    projects: [
      { id: 'p', name: 'Pi', root: '/p', tools: [] },
      { id: 'q', name: 'Other', root: '/q', tools: [] }
    ],
    projectId: 'p',
  });
  expect(screen.queryByText('Emberloop')).toBeNull();
  expect(screen.getByRole('combobox').textContent).toContain('Pi');
});

it('opens the Settings popover with Usage, Providers, Status and Settings', async () => {
  const onusage = vi.fn();
  const onproviders = vi.fn();
  const onstatus = vi.fn();
  const onsettings = vi.fn();
  render(ProjectBar, {
    ...base,
    onusage,
    onproviders,
    onstatus,
    onsettings,
    projects: [{ id: 'p', name: 'P', root: '/p', tools: [] }],
    projectId: 'p',

  });
  expect(screen.queryByRole('button', { name: 'Usage' })).toBeNull();
  const open = () => fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
  await open();
  expect(screen.getAllByRole('menuitem').map((item) => item.textContent?.trim())).toEqual([
    'Usage',
    'Providers',
    'Status',
    'Settings'
  ]);
  await fireEvent.keyDown(window, { key: 'Escape' });
  expect(screen.queryByRole('menu')).toBeNull();
  for (const [name, call] of [
    ['Usage', onusage],
    ['Providers', onproviders],
    ['Status', onstatus],
    ['Settings', onsettings]
  ] as const) {
    if (!screen.queryByRole('menu')) await open();
    await fireEvent.click(screen.getByRole('menuitem', { name }));
    expect(call).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('menu')).toBeNull();
  }
});

it('tells Projects with the same name apart by root in the switcher', async () => {
  render(ProjectBar, {
    ...base,
    projects: [
      { id: 'a', name: 'edge-sync', root: '/one/edge-sync', tools: [] },
      { id: 'b', name: 'edge-sync', root: '/two/edge-sync', tools: [] }
    ],
    projectId: 'a',

  });
  await fireEvent.click(screen.getByRole('combobox'));
  expect(screen.getByRole('option', { name: /edge-sync\s*\/one\/edge-sync/ })).toBeTruthy();
  expect(screen.getByRole('option', { name: /edge-sync\s*\/two\/edge-sync/ })).toBeTruthy();
  const options = screen.getAllByRole('option');
  expect(options.at(-1)?.textContent).toContain('Add project');
});


it('starts a Session from the primary button', async () => {
  const onnew = vi.fn();
  render(ProjectBar, { ...base, onnew, projects: [{ id: 'p', name: 'P', root: '/p', tools: [] }], projectId: 'p' });
  await fireEvent.click(screen.getByRole('button', { name: 'New session' }));
  expect(onnew).toHaveBeenCalledTimes(1);
});
