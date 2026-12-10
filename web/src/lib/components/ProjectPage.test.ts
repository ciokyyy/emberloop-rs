import { render, screen } from '@testing-library/svelte';
import { createRawSnippet } from 'svelte';
import { expect, it, vi } from 'vitest';
import ProjectPage from './ProjectPage.svelte';

vi.mock('$lib/api', () => ({ api: { listSkills: vi.fn(async () => []), getProjectRules: vi.fn(async () => ({ text: '' })) } }));

const project = { id: 'p', name: 'Pi', root: '/p', tools: [] };

it('renders the Project tabs, Sessions first, and marks the one the URL names', async () => {
  render(ProjectPage, { project, tab: 'rules' });
  expect(screen.getAllByRole('tab').map((tab) => tab.textContent?.trim())).toEqual([
    'Sessions',
    'General',
    'Rules',
    'MCP tools',
    'Env',
    'Skills'
  ]);
  expect(screen.getByRole('tab', { name: 'Rules' }).getAttribute('aria-selected')).toBe('true');
  expect(screen.getByRole('tab', { name: 'General' }).getAttribute('href')).toBe('/p/p/project/general');
  expect(await screen.findByLabelText('Project rules')).toBeTruthy();
});

it('shows the Skills view on the Skills tab', async () => {
  render(ProjectPage, { project, tab: 'skills' });
  expect(await screen.findByText('This project (0)')).toBeTruthy();
});

it('puts the Session list on the Sessions tab', () => {
  const children = createRawSnippet(() => ({ render: () => '<p>the session list</p>' }));
  render(ProjectPage, { project, tab: 'sessions', children });
  expect(screen.getByText('the session list')).toBeTruthy();
  expect(screen.getByRole('tab', { name: 'Sessions' }).getAttribute('aria-selected')).toBe('true');
});

it('hides the Sessions tab on wide screens, where the sidebar lists the Sessions', () => {
  render(ProjectPage, { project, tab: 'general' });
  expect(screen.getByRole('tab', { name: 'Sessions' }).classList.contains('lg:hidden')).toBe(true);
  expect(screen.getByRole('tab', { name: 'General' }).classList.contains('lg:hidden')).toBe(false);
});
