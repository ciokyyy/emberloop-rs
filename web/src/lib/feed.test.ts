import { describe, expect, it } from 'vitest';
import { applyEvent, applySnapshot, emptyFeedState, type FeedState } from './feed';
import type { SessionEvent } from './api/types';

const ev = (kind: SessionEvent['kind'], data: Record<string, unknown>, seq = 1): SessionEvent => ({
  v: 1,
  seq,
  sessionId: 's1',
  kind,
  at: 0,
  data
});

const run = (...events: SessionEvent[]): FeedState =>
  events.reduce((state, event) => applyEvent(state, event), emptyFeedState());

describe('feed reducer', () => {
  it('appends assistant chunks into one live row', () => {
    const state = run(ev('assistant_chunk', { text: 'Hel' }), ev('assistant_chunk', { text: 'lo' }, 2));
    expect(state.items).toHaveLength(1);
    expect(state.items[0]).toMatchObject({ kind: 'assistant', text: 'Hello', live: true });
  });

  it('closes the live row and records image count on a prompt', () => {
    const state = run(
      ev('assistant_chunk', { text: 'done' }),
      ev('prompt', { text: 'go on', imagesCount: 2 }, 2)
    );
    expect(state.items[0]).toMatchObject({ kind: 'assistant', live: false });
    expect(state.items[1]).toMatchObject({ kind: 'user', text: 'go on', imagesCount: 2 });
  });

  it('names an agy or pi tool without its server prefix and summarises it from its input', () => {
    const state = run(
      ev('tool_started', { id: 't2', name: 'wick_bash', input: { command: 'ls -la' } }),
      ev('tool_finished', { id: 't2', output: 'List directory' }, 2),
      ev('tool_started', { id: 't3', name: 'mcp__wick__read', input: { path: 'src/lib.rs' } }, 3),
      ev('tool_finished', { id: 't3', output: '1  fn main()' }, 4)
    );
    expect(state.items[0]).toMatchObject({ kind: 'tool', tool: 'bash', summary: 'ls -la', finished: true });
    expect(state.items[1]).toMatchObject({ kind: 'tool', tool: 'read', summary: 'src/lib.rs', finished: true });
  });
  it('merges tool_finished into the tool_started row', () => {
    const state = run(
      ev('tool_started', { id: 't1', name: 'read', summary: 'src/a.rs', meta: 'lines 1-4' }),
      ev('tool_finished', { id: 't1', name: 'read', output: '1  a', meta: 'lines 1-4 · 3 ms' }, 2)
    );
    expect(state.items).toHaveLength(1);
    expect(state.items[0]).toMatchObject({
      kind: 'tool',
      tool: 'read',
      summary: 'src/a.rs',
      body: '1  a',
      meta: 'lines 1-4 · 3 ms',
      finished: true
    });
  });

  it('creates a tool row when only the finish event arrives', () => {
    const state = run(ev('tool_finished', { name: 'bash', summary: 'cargo test', output: 'ok' }));
    expect(state.items).toHaveLength(1);
    expect(state.items[0]).toMatchObject({ kind: 'tool', tool: 'bash', summary: 'cargo test', finished: true });
  });
  it('reads a Claude tool result given as text blocks', () => {
    const state = run(
      ev('tool_started', { id: 'c1', name: 'mcp__wick__bash', input: { command: 'ls' } }),
      ev('tool_finished', { id: 'c1', output: [{ type: 'text', text: 'a.txt' }, { type: 'text', text: 'b.txt' }] }, 2)
    );
    expect(state.items[0]).toMatchObject({ kind: 'tool', tool: 'bash', body: 'a.txt\nb.txt', finished: true });
  });

  it('moves a queued steer to its delivery route', () => {
    const state = run(
      ev('steer_queued', { id: 'q1', text: 'hold on' }),
      ev('steer_delivered', { id: 'q1', route: 'injected' }, 2)
    );
    expect(state.items).toHaveLength(1);
    expect(state.items[0]).toMatchObject({ kind: 'steer', text: 'hold on', route: 'injected' });
  });

  it('keeps the image count of a queued steer after delivery', () => {
    const state = run(
      ev('steer_queued', { id: 'q2', text: 'look', imagesCount: 1 }),
      ev('steer_delivered', { id: 'q2', route: 'injected' }, 2)
    );
    expect(state.items[0]).toMatchObject({ kind: 'steer', imagesCount: 1, route: 'injected' });
  });

  it('moves a delivered steer after the turn it was queued in', () => {
    const state = run(
      ev('assistant_chunk', { text: 'first' }, 1),
      ev('steer_queued', { id: 'q3', text: 'hold on' }, 2),
      ev('tool_started', { id: 't1', name: 'wick_bash', input: { command: 'ls' } }, 3),
      ev('tool_finished', { id: 't1', output: 'ok' }, 4),
      ev('steer_delivered', { id: 'q3', route: 'injected' }, 5)
    );
    expect(state.items.map((item) => item.kind)).toEqual(['assistant', 'tool', 'steer']);
  });

  it('keeps a queued steer out of the streaming row', () => {
    const state = run(
      ev('thinking_chunk', { text: 'first ' }, 1),
      ev('steer_queued', { id: 'q4', text: 'hold on' }, 2),
      ev('thinking_chunk', { text: 'second' }, 3),
      ev('tool_started', { id: 't1', name: 'wick_bash', input: { command: 'ls' } }, 4)
    );
    expect(state.items.map((item) => item.kind)).toEqual(['thinking', 'steer', 'tool']);
    expect(state.items[0]).toMatchObject({ kind: 'thinking', text: 'first second', live: false });
  });

  it('carries the prompt-cache counts of the latest request', () => {
    const state = run(
      ev('usage', { inputTokens: 1000, cachedTokens: 600, cacheCreationTokens: 100, contextWindow: 1_000_000 })
    );
    expect(state.usage).toEqual({ used: 1000, window: 1_000_000, cachedTokens: 600, cacheCreationTokens: 100 });
  });

  it('leaves the cache counts out when the provider reports none', () => {
    expect(run(ev('usage', { inputTokens: 1000, contextWindow: 1_000_000 })).usage).toEqual({
      used: 1000,
      window: 1_000_000
    });
  });

  it('tracks status and usage', () => {
    const state = run(
      ev('status', { state: 'working' }),
      ev('usage', { inputTokens: 412_000, contextWindow: 1_000_000 }, 2)
    );
    expect(state.status).toBe('working');
    expect(state.usage).toEqual({ used: 412_000, window: 1_000_000 });
    expect(applyEvent(state, ev('status', { state: 'cancelled' }, 3)).status).toBe('idle');
  });

  it('keeps compression, notice and error rows', () => {
    const state = run(
      ev('compression', { text: 'Compressed 38 turns.' }),
      ev('notice', { id: 'n1', text: 'bg1 exited', route: 'idle' }, 2),
      ev('error', { message: 'daemon lost' }, 3)
    );
    expect(state.items.map((item) => item.kind)).toEqual(['compression', 'notice', 'error']);
    expect(state.items[2].text).toBe('daemon lost');
  });
  it('shows an old skill-review notice as a plain compression row', () => {
    const state = run(
      ev('compression', {
        action: 'skill-review',
        text: 'skill review: 1 skill change(s)',
        ops: [{ op: 'patch', name: 'x' }]
      })
    );
    expect(state.items[0]).toMatchObject({
      kind: 'compression',
      action: 'skill-review',
      text: 'skill review: 1 skill change(s)',
      body: 'skill review: 1 skill change(s)'
    });
  });

  it('shows a refused compress as a compression row carrying the refusal', () => {
    const state = run(
      ev('compression', {
        action: 'compress-refused',
        args: { start: 1, end: 3, summary: 'folded' },
        result: 'range 1..3 includes the latest user message'
      })
    );
    expect(state.items).toHaveLength(1);
    expect(state.items[0]).toMatchObject({
      kind: 'compression',
      action: 'compress-refused',
      body: 'range 1..3 includes the latest user message'
    });
  });

  it('folds a harness retry banner and its finish into one status row', () => {
    const state = run(
      ev('notice', { text: 'Retrying (attempt 1/3, waiting 2s)', route: 'retry', state: 'retrying' }),
      ev('notice', { text: 'Retry finished', route: 'retry', state: 'finished' }, 2),
      ev('notice', { text: 'Retrying (attempt 2/3, waiting 4s)', route: 'retry', state: 'retrying' }, 3)
    );
    expect(state.items).toHaveLength(1);
    expect(state.items[0]).toMatchObject({ kind: 'notice', route: 'retry', retry: 'retrying' });
    expect(state.items[0].text).toBe('Retrying (attempt 2/3, waiting 4s)');
  });

  it('starts a later retry cycle at the tail, not where the earlier row sat', () => {
    const state = run(
      ev('notice', { text: 'Retrying (attempt 1/3, waiting 2s)', route: 'retry', state: 'retrying' }),
      ev('notice', { text: 'Retry finished', route: 'retry', state: 'finished' }, 2),
      ev('assistant_chunk', { text: 'done' }, 3),
      ev('notice', { text: 'Retrying (attempt 1/3, waiting 2s)', route: 'retry', state: 'retrying' }, 4)
    );
    expect(state.items.map((item) => item.kind)).toEqual(['notice', 'assistant', 'notice']);
  });

  it('renders folds as tool rows and hides nudges', () => {
    const state = run(
      ev('compression', {
        action: 'compress',
        args: { ranges: [{ start: 1, end: 40 }] },
        result: 'Folded 39 turns.'
      }),
      ev('compression', { action: 'nudge', kind: 'first', text: 'nudge: first', tokens: 210_000 }, 2)
    );
    expect(state.items[0]).toMatchObject({ kind: 'tool', tool: 'compress', output: 'Folded 39 turns.' });
    expect(state.items).toHaveLength(1);
  });

  it('merges repeated tool_started events and reads agy output objects', () => {
    const state = run(
      ev('tool_started', { id: 'c1', name: 'mcp__wick__read', input: {} }, 1),
      ev('tool_started', { id: 'c1', name: '', input: { path: 'a.rs' } }, 2),
      ev('tool_finished', { id: 'c1', status: 'completed', output: { text: 'line' } }, 3)
    );
    expect(state.items).toHaveLength(1);
    expect(state.items[0]).toMatchObject({
      name: 'mcp__wick__read',
      input: '{"path":"a.rs"}',
      output: 'line',
      status: 'completed'
    });
  });

  it('streams thinking into its own live row and closes it when the turn goes idle', () => {
    const state = run(
      ev('thinking_chunk', { text: 'let me ' }, 1),
      ev('thinking_chunk', { text: 'think' }, 2),
      ev('assistant_chunk', { text: 'ok' }, 3),
      ev('status', { state: 'idle' }, 4)
    );
    expect(state.items.map((item) => item.kind)).toEqual(['thinking', 'assistant']);
    expect(state.items[0]).toMatchObject({ text: 'let me think', live: false });
    expect(state.items[1].live).toBe(false);
  });

  it('marks a failed tool and measures its elapsed time', () => {
    const state = run(
      { ...ev('tool_started', { id: 'b', name: 'bash', input: { command: 'false' } }, 1), at: 1000 },
      { ...ev('tool_finished', { id: 'b', status: 'failed', output: 'exit code: 1' }, 2), at: 3500 }
    );
    expect(state.items[0]).toMatchObject({ status: 'failed', elapsedMs: 2500 });
  });
});

describe('open snapshot', () => {
  it('seeds working status and usage that the tail window did not contain', () => {
    const windowed = run(ev('assistant_chunk', { text: 'x' }));
    expect(windowed.status).toBe('idle');
    const state = applySnapshot(windowed, {
      status: { state: 'working' },
      usage: { inputTokens: 270000, contextWindow: 1_000_000 }
    });
    expect(state.status).toBe('working');
    expect(state.usage).toEqual({ used: 270000, window: 1_000_000 });
    expect(state.items).toEqual(windowed.items);
  });

  it('keeps what the window said when the snapshot has nothing', () => {
    const windowed = run(ev('status', { state: 'working' }));
    expect(applySnapshot(windowed, { status: null, usage: null })).toEqual(windowed);
  });

  it('carries the prompt-cache counts of the latest request', () => {
    const state = applySnapshot(run(ev('status', { state: 'working' })), {
      usage: { inputTokens: 1000, cachedTokens: 600, cacheCreationTokens: 100, contextWindow: 1_000_000 }
    });
    expect(state.usage).toEqual({ used: 1000, window: 1_000_000, cachedTokens: 600, cacheCreationTokens: 100 });
  });

  it('does not close the live row when the snapshot says working', () => {
    const windowed = run(ev('assistant_chunk', { text: 'x' }));
    const state = applySnapshot(windowed, { status: { state: 'working' }, usage: null });
    expect(state.items[0]).toMatchObject({ live: true });
  });

  it('reads a cancelled status as idle', () => {
    expect(run(ev('status', { state: 'cancelled' })).status).toBe('idle');
  });
});

it('keeps repeated reviewer reports distinct and preserves metadata on delivery', () => {
  const report = { sessionId: 'child', role: 'spec', ticketPath: 'ticket.md', status: 'done', summary: 'Review complete', report: 'No findings.' };
  const state = run(ev('steer_queued', { id: 'one', text: 'same', kind: 'subagent', report }), ev('steer_queued', { id: 'two', text: 'same', kind: 'subagent', report }, 2), ev('steer_delivered', { id: 'one', route: 'injected' }, 3));
  expect(state.items).toHaveLength(2);
  expect(state.items.find((item) => item.id === 'one')).toMatchObject({ id: 'one', report, route: 'injected' });
  expect(state.items.find((item) => item.id === 'two')).toMatchObject({ id: 'two', report, route: 'pending' });
});

it('routes every subagent role into a report and leaves an unknown role as a plain steer', () => {
  const roles = ['spec', 'standards', 'design', 'worker', 'scout', 'goldfish'];
  const queued = roles.map((role, i) =>
    ev('steer_queued', { id: `r${i}`, text: role, kind: 'subagent', report: { sessionId: `ses_${role}`, role, ticketPath: '', status: 'done', summary: role, report: 'x' } }, i + 1)
  );
  const state = run(...queued);
  expect(state.items.map((item) => item.report?.role)).toEqual(roles);
  const delivered = state.items.reduce(
    (next, item, i) => applyEvent(next, ev('steer_delivered', { id: item.id, route: 'injected' }, 100 + i)),
    state
  );
  expect(delivered.items.map((item) => item.report?.role)).toEqual(roles);
  expect(delivered.items.every((item) => item.route === 'injected')).toBe(true);
  const unknown = ev('steer_queued', { id: 'u1', text: 'unknown', kind: 'subagent', report: { sessionId: 'x', role: 'ghost', ticketPath: '', status: 'done', summary: '', report: '' } });
  expect(run(unknown).items[0].report).toBeUndefined();
});

it('replaces optimistic user and steer items in place when server events arrive', () => {
  const seeded = {
    ...emptyFeedState(),
    items: [
      { id: 'opt-1', kind: 'user' as const, text: 'hello', imagesCount: 2, optimistic: true },
      { id: 'opt-2', kind: 'steer' as const, text: 'wait', route: 'pending' as const, optimistic: true }
    ]
  };
  const afterPrompt = applyEvent(seeded, ev('prompt', { text: 'hello', imagesCount: 2 }, 1));
  expect(afterPrompt.items).toHaveLength(2);
  expect(afterPrompt.items[0]).toMatchObject({ id: 'opt-1', kind: 'user', text: 'hello', optimistic: false });

  const afterSteer = applyEvent(afterPrompt, ev('steer_queued', { id: 'srv-2', text: 'wait' }, 2));
  expect(afterSteer.items).toHaveLength(2);
  expect(afterSteer.items[1]).toMatchObject({ id: 'srv-2', kind: 'steer', text: 'wait', route: 'pending', optimistic: false });
});

it('keeps one row when the daemon appends the saved attachment lines', () => {
  const attachment = '\nAttached file saved at .wick/files/s1/notes.pdf';
  const seeded = {
    ...emptyFeedState(),
    items: [
      { id: 'opt-1', kind: 'user' as const, text: 'look at this', imagesCount: 0, optimistic: true },
      { id: 'opt-2', kind: 'steer' as const, text: 'and this', route: 'pending' as const, optimistic: true }
    ]
  };
  const afterPrompt = applyEvent(seeded, ev('prompt', { text: `look at this${attachment}`, imagesCount: 0 }, 1));
  expect(afterPrompt.items).toHaveLength(2);
  expect(afterPrompt.items[0]).toMatchObject({ id: 'opt-1', kind: 'user', text: `look at this${attachment}`, optimistic: false });

  const afterSteer = applyEvent(afterPrompt, ev('steer_queued', { id: 'srv-2', text: `and this${attachment}` }, 2));
  expect(afterSteer.items).toHaveLength(2);
  expect(afterSteer.items[1]).toMatchObject({ id: 'srv-2', kind: 'steer', text: `and this${attachment}`, optimistic: false });
});

it('merges display metadata from tool_started and tool_finished without losing title', () => {
  const state = run(
    ev('tool_started', {
      id: 'e1',
      name: 'wick_execute',
      input: { code: 'print(1)' },
      display: { title: 'Checking logs' },
    }),
    ev('tool_finished', {
      id: 'e1',
      output: '[saved exec #1]',
      display: { children: [{ name: 'read', target: 'a.log', ms: 5, status: 'completed' }] },
    }, 2)
  );
  expect(state.items[0].display).toEqual({
    title: 'Checking logs',
    children: [{ name: 'read', target: 'a.log', ms: 5, status: 'completed' }],
  });
});

it('measures thinking elapsedMs when a tool call closes the live thinking span', () => {
  const state = run(
    { ...ev('thinking_chunk', { text: 'Inspecting files.' }, 1), at: 1000 },
    { ...ev('tool_started', { id: 'r1', name: 'wick_read', input: { path: 'a.rs' } }, 2), at: 5500 }
  );
  expect(state.items[0]).toMatchObject({ kind: 'thinking', live: false, elapsedMs: 4500 });
});

describe('steer rows that arrive without their queued event', () => {
  const header = 'Sub-agent report from worker (ses_w1) for issues/01.md [done]\nall green\n\nfull body\nsecond line';

  it('formats a delivered sub-agent report even when its queued event was not loaded', () => {
    const state = run(ev('steer_delivered', { id: 'submit_1', kind: 'steer', text: header, route: 'injected' }));
    expect(state.items[0]).toMatchObject({
      kind: 'steer',
      route: 'injected',
      report: { sessionId: 'ses_w1', role: 'worker', ticketPath: 'issues/01.md', status: 'done', summary: 'all green', report: 'full body\nsecond line' }
    });
  });

  it('reads a reviewer header and a header without a ticket', () => {
    const reviewer = run(ev('steer_delivered', { id: 'a', text: 'Sub-agent report from spec reviewer (ses_r) for issues/02.md [blocked]\nneeds work\n\nbody', route: 'injected' }));
    expect(reviewer.items[0].report).toMatchObject({ role: 'spec', ticketPath: 'issues/02.md', status: 'blocked' });
    const bare = run(ev('steer_delivered', { id: 'b', text: 'Sub-agent report from scout (ses_s) [done]\nfound\n\nbody', route: 'injected' }));
    expect(bare.items[0].report).toMatchObject({ role: 'scout', ticketPath: '', summary: 'found' });
  });

  it('keeps a plain steer plain', () => {
    const state = run(ev('steer_delivered', { id: 'p', kind: 'steer', text: 'go left', route: 'injected' }));
    expect(state.items[0].report).toBeUndefined();
  });

  it('shows a queued background notice as a notice, not as a steer', () => {
    const state = run(
      ev('steer_queued', { id: 'n1', kind: 'notice', text: 'background bg_1 exited (0)\nlog: /tmp/x.log' }),
      ev('steer_delivered', { id: 'n1', kind: 'notice', route: 'injected' }, 2)
    );
    expect(state.items).toHaveLength(1);
    expect(state.items[0]).toMatchObject({ kind: 'notice', route: 'injected', text: 'background bg_1 exited (0)\nlog: /tmp/x.log' });
  });

  it('shows a delivered background notice as a notice when its queued event was not loaded', () => {
    const state = run(ev('steer_delivered', { id: 'n2', kind: 'notice', text: 'background bg_2 exited (1)', route: 'injected' }));
    expect(state.items[0]).toMatchObject({ kind: 'notice', text: 'background bg_2 exited (1)' });
  });
});

