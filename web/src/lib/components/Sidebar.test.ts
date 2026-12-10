import { fireEvent, render, screen } from '@testing-library/svelte';
import { expect, it, vi } from 'vitest';
import Sidebar from './Sidebar.svelte';

const projects = [{ id: 'p1', name: 'emberloop-rs', root: '/root/projects/emberloop-rs', tools: [] }];
const sessions = [
  { id: 's1', projectId: 'p1', title: 'Fix the feed', model: 'claude/sonnet', updatedAt: Date.now() - 120_000 }
];

function props(extra = {}) {
  return {
    projects,
    projectId: 'p1',
    models: [],
    sessions,
    statuses: { s1: 'idle' },
    onselect: vi.fn(),
    onrename: vi.fn(),
    ondelete: vi.fn(),
    onselectproject: vi.fn(),
    onnew: vi.fn(),
    onnewproject: vi.fn(),
    onprojectsettings: vi.fn(),
    onsettings: vi.fn(),
    onstatus: vi.fn(),
    onproviders: vi.fn(),
    onusage: vi.fn(),
    ...extra
  } as never;
}

it('lists the Sessions and starts a new one', async () => {
  const onnew = vi.fn();
  const onselect = vi.fn();
  render(Sidebar, props({ onnew, onselect }));
  await fireEvent.click(screen.getByRole('button', { name: 'New session' }));
  expect(onnew).toHaveBeenCalledTimes(1);
  await fireEvent.click(screen.getByText('Fix the feed'));
  expect(onselect).toHaveBeenCalledWith('s1');
});

it('has one Settings menu beside the switcher that reaches Project settings and the global pages', async () => {
  const onprojectsettings = vi.fn();
  const onusage = vi.fn();
  render(Sidebar, props({ onprojectsettings, onusage }));
  expect(screen.getAllByRole('button', { name: 'Settings' })).toHaveLength(1);
  await fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
  await fireEvent.click(screen.getByRole('menuitem', { name: 'Project settings' }));
  expect(onprojectsettings).toHaveBeenCalledTimes(1);
  await fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
  await fireEvent.click(screen.getByRole('menuitem', { name: 'Usage' }));
  expect(onusage).toHaveBeenCalledTimes(1);
});
