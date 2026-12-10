import { describe, expect, it } from 'vitest';
import { loadToTurnStart } from './history';
import type { SessionEvent } from './api/types';

const ev = (seq: number, kind: SessionEvent['kind']): SessionEvent => ({ v: 1, seq, sessionId: 's', kind, at: 0, data: {} });
const all = Array.from({ length: 30 }, (_, i) => ev(i + 1, i + 1 === 12 || i + 1 === 1 ? 'prompt' : 'tool_started'));
const page = async (before: number, limit: number) => all.filter((e) => e.seq < before).slice(-limit);

describe('loadToTurnStart', () => {
  it('keeps fetching older pages until the oldest event is a prompt', async () => {
    const log = await loadToTurnStart(all.slice(20), page, 8);
    expect(log[0].kind).toBe('prompt');
    expect(log[0].seq).toBe(12);
    expect(log.map((e) => e.seq)).toEqual(all.slice(11).map((e) => e.seq));
  });

  it('stops when the history runs out', async () => {
    const log = await loadToTurnStart(all.slice(5, 9), async () => [], 8);
    expect(log).toHaveLength(4);
  });

  it('stops at the page cap', async () => {
    let calls = 0;
    await loadToTurnStart(all.slice(25), async (b, l) => { calls++; return page(b, l); }, 1, 3);
    expect(calls).toBe(3);
  });

  it('fetches nothing when the log already starts with a prompt and nothing is older to close', async () => {
    const log = await loadToTurnStart([ev(1, 'prompt'), ev(2, 'tool_started')], page, 8);
    expect(log[0].seq).toBe(1);
  });
});
