import type { SessionEvent } from './api/types';

/** Prepend older pages until the loaded log starts at a turn (`prompt`), so a press never leaves a cut block. */
export async function loadToTurnStart(
  log: SessionEvent[],
  fetchPage: (before: number, limit: number) => Promise<SessionEvent[]>,
  limit: number,
  maxPages = 25
): Promise<SessionEvent[]> {
  let older: SessionEvent[] = [];
  for (let pages = 0; pages < maxPages; pages++) {
    const page = await fetchPage((older[0] ?? log[0])?.seq ?? 0, limit);
    if (page.length === 0) break;
    older = [...page, ...older];
    if (older.some((event) => event.kind === 'prompt')) break;
  }
  const start = older.findIndex((event) => event.kind === 'prompt');
  return [...(start > 0 ? older.slice(start) : older), ...log];
}
