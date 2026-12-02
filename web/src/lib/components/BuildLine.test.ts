import { render, screen } from '@testing-library/svelte';
import { expect, it } from 'vitest';
import BuildLine from './BuildLine.svelte';
import type { BuildSummary } from '$lib/api/types';

const build = (patch: Partial<BuildSummary> = {}): BuildSummary => ({
  sessionId: 's1',
  projectId: 'p',
  spec: 'demo',
  total: 7,
  done: 3,
  parked: 0,
  building: true,
  ageMs: 60_000,
  ...patch
});

it('shows progress, the building label and the spec link', () => {
  render(BuildLine, { build: build(), working: true, href: '/p/p/s/s1/spec' });
  const link = screen.getByRole('link', { name: 'Spec demo: 3 of 7 done' });
  expect(link.getAttribute('href')).toBe('/p/p/s/s1/spec');
  expect(link.textContent).toContain('3/7');
  expect(link.textContent).toContain('building');
  expect(screen.getByTestId('build-bar').style.width).toBe('43%');
});

it('labels an idle build idle and shows no age before five minutes', () => {
  render(BuildLine, { build: build({ building: false, ageMs: 4 * 60_000 }), working: false, href: '/p/p/s/s1/spec' });
  const link = screen.getByRole('link', { name: 'Spec demo: 3 of 7 done' });
  expect(link.textContent).toContain('idle');
  expect(link.textContent).not.toContain('4m');
  expect(link.dataset.dimmed).toBe('false');
});

it('leaves the label idle when no ticket is in flight, even while the Session works', () => {
  render(BuildLine, { build: build({ building: false, ageMs: 10 * 60_000 }), working: true, href: '/p/p/s/s1/spec' });
  const link = screen.getByRole('link', { name: 'Spec demo: 3 of 7 done' });
  expect(link.textContent).toContain('idle');
  expect(link.textContent).not.toContain('building');
  expect(link.dataset.dimmed).toBe('false');
  expect(screen.getByTestId('build-bar').className).toContain('bg-fg-4');
});

it('dims a building build whose Session and subagents are idle', () => {
  render(BuildLine, { build: build({ ageMs: 10 * 60_000 }), working: false, href: '/p/p/s/s1/spec' });
  const link = screen.getByRole('link', { name: 'Spec demo: 3 of 7 done' });
  expect(link.dataset.dimmed).toBe('true');
  expect(link.textContent).toContain('building');
  expect(screen.getByTestId('build-bar').className).toContain('bg-fg-4');
});

it('keeps a building build blue while the Session works', () => {
  render(BuildLine, { build: build({ ageMs: 10 * 60_000 }), working: true, href: '/p/p/s/s1/spec' });
  const link = screen.getByRole('link', { name: 'Spec demo: 3 of 7 done' });
  expect(link.dataset.dimmed).toBe('false');
  expect(link.textContent).toContain('building');
  expect(screen.getByTestId('build-bar').className).toContain('bg-status-working');
});

it('shows parked tickets in amber whatever the label', () => {
  render(BuildLine, { build: build({ building: false, parked: 2 }), working: false, href: '/p/p/s/s1/spec' });
  const link = screen.getByRole('link', { name: 'Spec demo: 3 of 7 done' });
  const parked = screen.getByText('· 2 parked');
  expect(link.textContent).toContain('idle');
  expect(parked.className).toContain('text-status-needs');
});

