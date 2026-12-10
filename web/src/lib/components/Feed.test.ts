import { fireEvent, render, waitFor } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { FeedItem, FeedState } from '$lib/feed';
import Feed from './Feed.svelte';

const root = document.documentElement.style;
const state = (items: FeedItem[]) => ({ items, status: 'idle' }) as unknown as FeedState;
const msg = (id: string): FeedItem => ({ id, kind: 'assistant', text: id }) as FeedItem;
let animate: ReturnType<typeof vi.fn>;

beforeEach(() => {
  root.setProperty('--dur-emphasis', '320ms');
  root.setProperty('--dur-standard', '180ms');
  root.setProperty('--ease-smooth', 'cubic-bezier(0.22, 1, 0.36, 1)');
  animate = vi.fn(() => ({ cancel() {}, finished: Promise.resolve(), onfinish: null, currentTime: 0 }));
  Element.prototype.animate = animate as never;
});

afterEach(() => {
  for (const name of ['--dur-standard', '--dur-emphasis', '--ease-smooth']) root.removeProperty(name);
});

describe('Feed motion', () => {
  it('animates an item that streams in, not the first render', async () => {
    const view = render(Feed, { feed: state([msg('a'), msg('b'), msg('c'), msg('d')]) });
    expect(animate).not.toHaveBeenCalled();
    await view.rerender({ feed: state([msg('a'), msg('b'), msg('c'), msg('d'), msg('e')]) });
    expect(animate).toHaveBeenCalledTimes(1);
  });

  it('does not animate a bulk load into an empty feed', async () => {
    const view = render(Feed, { feed: state([]) });
    await view.rerender({ feed: state([msg('a'), msg('b'), msg('c'), msg('d')]) });
    expect(animate).not.toHaveBeenCalled();
  });
});

describe('session switch', () => {
  it('drops every row when the feed resets to empty', async () => {
    const many = Array.from({ length: 12 }, (_, index) => msg(`m${index}`));
    const view = render(Feed, { feed: state(many) });
    expect(view.container.querySelectorAll('[data-index]').length).toBeGreaterThan(0);

    await view.rerender({ feed: state([]) });

    expect(view.container.querySelectorAll('[data-index]').length).toBe(0);
    expect(view.getByText(/No messages yet/)).toBeTruthy();
  });
});

describe('queued steer', () => {
  const at = (view: { container: HTMLElement }, text: string) => view.container.textContent!.indexOf(text);
  const items = () =>
    [
      { id: 'a', kind: 'assistant', text: 'first' },
      { id: 's', kind: 'steer', text: 'queued words', route: 'pending' },
      { id: 'b', kind: 'assistant', text: 'last' }
    ] as FeedItem[];
  const delivered = [
    { id: 'a', kind: 'assistant', text: 'first' },
    { id: 'b', kind: 'assistant', text: 'last' },
    { id: 's', kind: 'steer', text: 'queued words', route: 'injected' }
  ] as FeedItem[];

  it('keeps a queued steer at the bottom until it is delivered', async () => {
    const view = render(Feed, { feed: state(items()) });
    expect(at(view, 'queued words')).toBeGreaterThan(at(view, 'last'));
    await view.rerender({ feed: state(delivered) });
    expect(at(view, 'queued words')).toBeGreaterThan(at(view, 'last'));
  });
});

describe('paging', () => {
  it('offers an older page only while there is one, and asks for it', async () => {
    const onloadmore = vi.fn(async () => {});
    const view = render(Feed, { feed: state([msg('a')]), hasMore: false, onloadmore });
    expect(view.queryByTestId('load-earlier')).toBeNull();

    await view.rerender({ feed: state([msg('a')]), hasMore: true, onloadmore });
    await view.getByTestId('load-earlier').click();
    expect(onloadmore).toHaveBeenCalledTimes(1);
  });
});

it('shows each incoming sub-agent report with a reviewer link and its delivery state', () => {
  const report = { sessionId: 'child', role: 'spec', ticketPath: 'ticket.md', status: 'done', summary: 'Missing acceptance check', report: '**Finding:** missing check.' };
  const view = render(Feed, { feed: state([{ id: 'submit1', kind: 'steer', route: 'pending', report }]) });
  expect(view.getByText('Sub-agent report')).toBeTruthy();
  expect(view.getByRole('link', { name: 'Spec reviewer' }).getAttribute('href')).toContain('child');
  expect(view.getByText('ticket.md')).toBeTruthy();
  expect(view.getByText('Missing acceptance check')).toBeTruthy();
  expect(view.getByText('Queued')).toBeTruthy();
  expect(view.container.querySelector('details strong')?.textContent).toBe('Finding:');
  expect(view.queryByText('Steer ·')).toBeNull();
});

it('renders Scout sub-agent reports in the feed', () => {
  const report = { sessionId: 'ses_scout', role: 'scout', ticketPath: '', status: 'done', summary: 'Found 3 callers', report: 'Details' };
  const view = render(Feed, { feed: state([{ id: 'submit2', kind: 'steer', route: 'idle', report }]) });
  expect(view.getByRole('link', { name: 'Scout' }).getAttribute('href')).toContain('ses_scout');
  expect(view.getByText('Found 3 callers')).toBeTruthy();
});

it('renders a harness retry notice as a muted status row, not a bubble', () => {
  const item: FeedItem = { id: 'retry', kind: 'notice', route: 'retry', retry: 'retrying', text: 'Retrying (attempt 1/3, waiting 2s)' };
  const view = render(Feed, { feed: state([item]) });
  const row = view.getByTestId('retry-row');
  expect(row.getAttribute('data-state')).toBe('retrying');
  expect(row.parentElement?.className ?? '').not.toContain('rounded-xl');
});

it('labels an old skill-review notice as a plain Context row', () => {
  const item: FeedItem = {
    id: 'c1',
    kind: 'compression',
    action: 'skill-review',
    text: 'skill review: 1 skill change(s)',
    body: 'skill review: 1 skill change(s)'
  };
  const view = render(Feed, { feed: state([item]) });
  expect(view.getByText('Context')).toBeTruthy();
  expect(view.queryByText('Skill review')).toBeNull();
});

describe('background notices', () => {
  const note = (route: FeedItem['route'] = 'injected'): FeedItem => ({
    id: 'bg1',
    kind: 'notice',
    text: 'background bg_1a2b exited (0)\nlog: /root/.local/share/emberloop-rs/sessions/ses_1/spill/bg_1a2b.log',
    route
  });

  it('formats a finished background job as a quiet row with its log path, not a card', () => {
    const view = render(Feed, { feed: state([note()]) });
    const row = view.getByTestId('background-notice');
    expect(row.className).not.toContain('rounded-xl');
    expect(view.getByText('background bg_1a2b exited (0)')).toBeTruthy();
    expect(view.getByTestId('background-notice-log').textContent).toContain('bg_1a2b.log');
    expect(view.queryByText('injected')).toBeNull();
  });

  it('still says when the notice is waiting for the model', () => {
    const view = render(Feed, { feed: state([note('pending')]) });
    expect(view.getByText('queued')).toBeTruthy();
  });
});

describe('spawn notices', () => {
  const spawn = (id: string, title: string): FeedItem => ({
    id,
    kind: 'notice',
    text: `${title} Session opened.`,
    route: 'injected'
  });

  it('renders a single spawn notice as a compact one-line row without a card border', () => {
    const view = render(Feed, { feed: state([spawn('n1', 'V1 T1_reel')]) });
    const row = view.getByTestId('spawn-notice');
    expect(row.textContent).toContain('V1 T1_reel Session opened.');
    expect(row.className).not.toContain('rounded-xl');
    expect(row.className).not.toContain('border-border');
    expect(view.queryByText('injected')).toBeNull();
    expect(view.queryByTestId('spawn-group')).toBeNull();
  });

  it('collapses consecutive spawn notices into one expandable row and toggles in place', async () => {
    const view = render(Feed, {
      feed: state([
        msg('before'),
        spawn('n1', 'V1 T1_reel'),
        spawn('n2', 'V2 T2_reel'),
        spawn('n3', 'V3 T3_reel'),
        msg('after')
      ])
    });
    const toggle = view.getByRole('button', { name: /3 sub-agents opened/i });
    expect(toggle.getAttribute('aria-expanded')).toBe('false');
    expect(view.queryByText('V1 T1_reel Session opened.')).toBeNull();

    await fireEvent.click(toggle);
    expect(toggle.getAttribute('aria-expanded')).toBe('true');
    const items = view.getByTestId('spawn-group').querySelectorAll('ul > li');
    expect(items).toHaveLength(3);
    expect(view.getByText('V1 T1_reel Session opened.')).toBeTruthy();
    expect(view.getByText('V2 T2_reel Session opened.')).toBeTruthy();
    expect(view.getByText('V3 T3_reel Session opened.')).toBeTruthy();

    await fireEvent.click(toggle);
    expect(toggle.getAttribute('aria-expanded')).toBe('false');
    expect(view.queryByText('V1 T1_reel Session opened.')).toBeNull();
  });

  it('keeps non-consecutive spawn notices separate', () => {
    const view = render(Feed, {
      feed: state([spawn('n1', 'Scout A'), msg('mid'), spawn('n2', 'Scout B')])
    });
    expect(view.container.querySelectorAll('[data-testid="spawn-notice"]')).toHaveLength(2);
    expect(view.queryByTestId('spawn-group')).toBeNull();
  });
});

describe('consecutive sub-agent reports', () => {
  const reportItem = (id: string, role = 'scout'): FeedItem => ({
    id,
    kind: 'steer',
    route: 'injected',
    report: { sessionId: `ses_${id}`, role, ticketPath: '', status: 'done', summary: `Summary ${id}`, report: 'Body' }
  });

  it('marks consecutive report cards as grouped for tighter spacing and leaves solo reports ungrouped', () => {
    const view = render(Feed, {
      feed: state([reportItem('solo'), msg('gap'), reportItem('g1'), reportItem('g2')])
    });
    const cards = view.container.querySelectorAll('section[aria-label="Sub-agent report"]');
    expect(cards).toHaveLength(3);
    expect(cards[0].getAttribute('data-grouped')).toBeNull();
    expect(cards[1].getAttribute('data-grouped')).toBe('true');
    expect(cards[2].getAttribute('data-grouped')).toBe('true');
  });
});

describe('jump to latest', () => {
  it('floats the pill over the bottom of the scroller instead of taking a strip of its own', async () => {
    root.removeProperty('--dur-standard');
    const view = render(Feed, { feed: state([msg('a'), msg('b')]) });
    const scroller = view.getByTestId('feed-scroller');
    expect(view.queryByRole('button', { name: /Jump to latest/i })).toBeNull();
    expect(scroller.className).toContain('pb-4');

    Object.defineProperty(scroller, 'scrollHeight', { value: 1000, configurable: true });
    Object.defineProperty(scroller, 'clientHeight', { value: 400, configurable: true });
    Object.defineProperty(scroller, 'scrollTop', { value: 100, writable: true, configurable: true });
    await fireEvent.scroll(scroller);

    const jump = view.getByRole('button', { name: /Jump to latest/i });
    expect(jump.className).toContain('bg-surface-1');
    expect(jump.className).toContain('border');
    expect(jump.parentElement?.className).toContain('absolute');

    await fireEvent.click(jump);
    expect(scroller.className).toContain('pb-4');
    await waitFor(() => expect(view.queryByRole('button', { name: /Jump to latest/i })).toBeNull());
  });
});

describe('tool work fold', () => {
  const script = (id: string, code: string, extra: Partial<FeedItem> = {}) =>
    ({ id, kind: 'tool', tool: 'execute', input: JSON.stringify({ code }), output: 'ok', finished: true, status: 'completed', elapsedMs: 2000, ...extra }) as FeedItem;

  it('shows one live line while a call runs, not the call rows', () => {
    const view = render(Feed, {
      feed: state([script('a', '# Reading the test'), script('b', '# Fixing the hint', { finished: false, status: 'running', elapsedMs: 0 })])
    });
    const line = view.getByTestId('live-line');
    expect(line.textContent).toContain('Fixing the hint');
    expect(view.queryByTestId('tool-feed')).toBeNull();
  });

  it('shows every execute comment line on the live line', () => {
    const view = render(Feed, {
      feed: state([script('a', '# Reading the test\n# Then fixing the hint', { finished: false, status: 'running', elapsedMs: 0 })])
    });
    const line = view.getByTestId('live-line');
    expect(line.textContent).toContain('Reading the test');
    expect(line.textContent).toContain('Then fixing the hint');
  });

  it('folds a finished block into one hairline that opens the rows', async () => {
    const view = render(Feed, { feed: state([script('a', '# Reading the test'), script('b', '# Fixing the hint'), msg('done')]) });
    expect(view.queryByTestId('live-line')).toBeNull();
    const fold = view.getByTestId('work-fold');
    expect(fold.textContent).toContain('Worked for 4s · 2 scripts · 2 calls');
    expect(view.queryByTestId('tool-feed')).toBeNull();
    await fireEvent.click(fold);
    expect(view.getByTestId('tool-feed')).toBeTruthy();
    expect(view.getByText('done')).toBeTruthy();
  });

  it('keeps the live line between two calls while the session works', () => {
    const feed = { items: [script('a', '# Reading the test')], status: 'working' } as unknown as FeedState;
    const view = render(Feed, { feed });
    expect(view.getByTestId('live-line').textContent).toContain('Reading the test');
    expect(view.queryByTestId('work-fold')).toBeNull();
  });
});
