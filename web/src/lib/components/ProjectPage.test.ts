import { render, screen } from '@testing-library/svelte';
import { expect, it, vi } from 'vitest';
import ProjectPage from './ProjectPage.svelte';

vi.mock('$lib/api', () => ({ api: { listSkills: vi.fn(async () => []), getProjectRules: vi.fn(async () => ({ text: '' })) } }));

const project = { id: 'p', name: 'Pi', root: '/p', tools: [] };

it('renders the five Project tabs and marks the one the URL names', async () => {
  render(ProjectPage, { project, tab: 'rules' });
  expect(screen.getAllByRole('tab').map((tab) => tab.textContent?.trim())).toEqual([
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
