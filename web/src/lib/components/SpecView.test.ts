import { render, screen, within } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { api } from '$lib/api';
import type { BuildDetail } from '$lib/api/types';
import SpecView from './SpecView.svelte';

const detail = (patch: Partial<BuildDetail> = {}): BuildDetail => ({
  sessionId: 's1',
  projectId: 'p',
  spec: 'demo',
  total: 2,
  done: 1,
  parked: 0,
  building: true,
  ageMs: 60_000,
  state: 'live',
  tickets: [
    { number: '01', status: 'in-progress', blockedBy: [], title: 'First ticket', parked: '' },
    { number: '02', status: 'todo', blockedBy: ['01'], title: 'Second ticket', parked: '' }
  ],
  logTail: 'line a\nline b',
  ...patch
});

afterEach(() => vi.restoreAllMocks());

describe('spec page', () => {
  it('shows the ticket table, the parked questions and the log tail as plain text', async () => {
    vi.spyOn(api, 'sessionBuild').mockResolvedValue(
      detail({
        parked: 1,
        tickets: [
          { number: '01', status: 'in-progress', blockedBy: [], title: 'First ticket', parked: '' },
          { number: '02', status: 'parked', blockedBy: ['01'], title: 'Second ticket', parked: 'Which name does it take?' }
        ]
      })
    );
    render(SpecView, { sessionId: 's1' });

    const table = await screen.findByRole('table');
    expect(within(table).getByRole('columnheader', { name: 'Number' })).toBeTruthy();
    expect(within(table).getByRole('cell', { name: 'First ticket' })).toBeTruthy();
    expect(within(table).getByRole('cell', { name: 'in-progress' })).toBeTruthy();
    const second = within(table).getByRole('cell', { name: 'Second ticket' }).closest('tr');
    expect(second?.textContent).toContain('01');
    expect(screen.getByText('Which name does it take?')).toBeTruthy();
    expect(screen.getByTestId('log-tail').textContent).toBe('line a\nline b');
    expect(screen.queryByTestId('log-tail')?.innerHTML ?? '').not.toContain('<');
  });

  it.each([
    ['ended', 'Build ended'],
    ['complete', 'All tickets done or parked'],
    ['quiet', 'No activity for 32 min'],
    ['superseded', 'Another Session builds this spec'],
    ['unreadable', 'Spec files unreadable']
  ] as const)('shows one banner for the %s state', async (state, text) => {
    const patch: Partial<BuildDetail> = { state, ageMs: 32 * 60_000 };
    if (state === 'superseded') patch.supersededBy = 's2';
    if (state === 'unreadable') patch.tickets = [];
    vi.spyOn(api, 'sessionBuild').mockResolvedValue(detail(patch));
    render(SpecView, { sessionId: 's1' });
    await Promise.resolve();
    expect(await screen.findByText(text)).toBeTruthy();
  });

  it('says No build linked when the Session never linked one', async () => {
    vi.spyOn(api, 'sessionBuild').mockRejectedValue(new Error('404 no build linked for s1'));
    render(SpecView, { sessionId: 's1' });

    expect(await screen.findByText('No build linked')).toBeTruthy();
  });

  it('keeps the last state and names the failure on any other error', async () => {
    const spy = vi.spyOn(api, 'sessionBuild').mockResolvedValue(detail());
    const view = render(SpecView, { sessionId: 's1' });
    expect(await screen.findByText('First ticket')).toBeTruthy();

    spy.mockRejectedValue(new Error('500 boom'));
    await view.rerender({ sessionId: 's2' });

    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('500 boom');
    expect(screen.getByText('First ticket')).toBeTruthy();
  });

  it('shows only the error line when the first load fails', async () => {
    vi.spyOn(api, 'sessionBuild').mockRejectedValue(new Error('500 boom'));
    render(SpecView, { sessionId: 's1' });

    expect((await screen.findByRole('alert')).textContent).toContain('500 boom');
    expect(screen.queryByText('Loading…')).toBeNull();
    expect(screen.queryByText('No build linked')).toBeNull();
  });

  it('drops No build linked when a later load fails for another reason', async () => {
    const spy = vi.spyOn(api, 'sessionBuild').mockRejectedValue(new Error('404 no build linked for s1'));
    const view = render(SpecView, { sessionId: 's1' });
    expect(await screen.findByText('No build linked')).toBeTruthy();

    spy.mockRejectedValue(new Error('500 boom'));
    await view.rerender({ sessionId: 's2' });

    expect((await screen.findByRole('alert')).textContent).toContain('500 boom');
    expect(screen.queryByText('No build linked')).toBeNull();
  });

  it('treats a bare 404 as no build linked', async () => {
    vi.spyOn(api, 'sessionBuild').mockRejectedValue(new Error('404'));
    render(SpecView, { sessionId: 's1' });

    expect(await screen.findByText('No build linked')).toBeTruthy();
  });
});
