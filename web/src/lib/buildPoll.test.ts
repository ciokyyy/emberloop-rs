import { afterEach, expect, it, vi } from 'vitest';
import { pollBuilds } from './buildPoll';
import type { BuildSummary } from './api/types';

const summary = (sessionId: string): BuildSummary => ({
  sessionId,
  projectId: 'p',
  spec: 'demo',
  total: 4,
  done: 1,
  parked: 0,
  building: true,
  ageMs: 0
});

const visibility = (value: 'visible' | 'hidden') =>
  Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => value });

afterEach(() => {
  vi.useRealTimers();
  visibility('visible');
});

it('loads at once, repeats every five seconds and pauses while the tab is hidden', async () => {
  vi.useFakeTimers();
  visibility('visible');
  const load = vi.fn().mockResolvedValue([summary('s1')]);
  const apply = vi.fn();
  const stop = pollBuilds(load, apply);
  expect(load).toHaveBeenCalledTimes(1);

  await vi.advanceTimersByTimeAsync(5000);
  expect(load).toHaveBeenCalledTimes(2);
  expect(apply).toHaveBeenLastCalledWith(new Map([['s1', summary('s1')]]));

  visibility('hidden');
  await vi.advanceTimersByTimeAsync(10_000);
  expect(load).toHaveBeenCalledTimes(2);

  visibility('visible');
  document.dispatchEvent(new Event('visibilitychange'));
  await vi.advanceTimersByTimeAsync(0);
  expect(load).toHaveBeenCalledTimes(3);

  stop();
  await vi.advanceTimersByTimeAsync(5000);
  expect(load).toHaveBeenCalledTimes(3);
});
