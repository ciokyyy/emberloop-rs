import { readBreakdown } from './contextBreakdown';
import type { ContextBreakdown, SubagentReport, SessionEvent, SessionStatus, SteerRoute } from './api/types';

type ToolStatus = 'running' | 'completed' | 'failed';

export interface FeedItem {
  id: string;
  kind: 'user' | 'assistant' | 'thinking' | 'tool' | 'compression' | 'steer' | 'notice' | 'error';
  action?: string;
  text?: string;
  live?: boolean;
  imagesCount?: number;
  tool?: string;
  name?: string;
  input?: string;
  output?: string;
  status?: ToolStatus;
  display?: Record<string, unknown>;
  startedAt?: number;
  elapsedMs?: number;
  summary?: string;
  meta?: string;
  body?: string;
  finished?: boolean;
  route?: SteerRoute;
  retry?: 'retrying' | 'finished';
  report?: SubagentReport;
  optimistic?: boolean;
}

export interface FeedState {
  items: FeedItem[];
  status: SessionStatus;
  usage: {
    used: number;
    window: number;
    cachedTokens?: number;
    cacheCreationTokens?: number;
    breakdown?: ContextBreakdown | null;
  } | null;
}

export function emptyFeedState(): FeedState {
  return { items: [], status: 'idle', usage: null };
}

let counter = 0;
const nextId = (prefix: string) => `${prefix}-${++counter}`;

const text = (value: unknown): string => (typeof value === 'string' ? value : '');
const number = (value: unknown): number => (typeof value === 'number' && Number.isFinite(value) ? value : 0);
const route = (value: unknown): SteerRoute | undefined =>
  value === 'pending' || value === 'injected' || value === 'idle' || value === 'cap'
    ? value
    : undefined;
const isLive = (item?: FeedItem) => !!item && (item.kind === 'assistant' || item.kind === 'thinking') && !!item.live;
const lastUnpinned = (items: FeedItem[]) => items.findLastIndex((item) => item.route !== 'pending');

function closeLive(items: FeedItem[], at?: number): FeedItem[] {
  const index = lastUnpinned(items);
  const last = items[index];
  if (!last || !isLive(last)) return items;
  const elapsedMs = last.startedAt && at ? Math.max(0, at - last.startedAt) : last.elapsedMs;
  const next = [...items];
  next[index] = { ...last, live: false, ...(elapsedMs !== undefined ? { elapsedMs } : {}) };
  return next;
}

export function statusOf(value: unknown): SessionStatus {
  if (value === 'working') return 'working';
  if (value === 'failed') return 'failed';
  if (value === 'paused') return 'paused';
  return 'idle';
}

function toolName(data: Record<string, unknown>): string {
  return text(data.name ?? data.tool).replace(/^(?:mcp__)?wick_+/, '');
}

function toolInputText(value: unknown): string {
  if (typeof value === 'string') return value;
  if (value && typeof value === 'object' && Object.keys(value).length > 0) return JSON.stringify(value);
  return '';
}

function outputText(value: unknown): string {
  if (typeof value === 'string') return value;
  if (!value || typeof value !== 'object') return '';
  const record = value as Record<string, unknown>;
  if (typeof record.text === 'string') return record.text;
  const content = Array.isArray(value) ? value : record.content;
  if (Array.isArray(content)) {
    return content
      .map((part) => (part && typeof part === 'object' ? text((part as Record<string, unknown>).text) : ''))
      .filter(Boolean)
      .join('\n');
  }
  return '';
}

function toolSummary(data: Record<string, unknown>): string {
  const input = (data.input ?? {}) as Record<string, unknown>;
  return text(data.summary ?? data.path ?? input.command ?? input.path ?? input.pattern);
}

function toolId(data: Record<string, unknown>): string {
  return text(data.id ?? data.callId ?? data.toolCallId);
}

function displayOf(value: unknown): Record<string, unknown> | undefined {
  return value && typeof value === 'object' ? (value as Record<string, unknown>) : undefined;
}

const SUBAGENT_REPORT_ROLES = new Set(['spec', 'standards', 'design', 'worker', 'scout', 'goldfish']);

function subagentReport(value: unknown): SubagentReport | undefined {
  const data = displayOf(value);
  if (!data || !text(data.sessionId) || !SUBAGENT_REPORT_ROLES.has(text(data.role))) return;
  return { sessionId: text(data.sessionId), role: text(data.role), ticketPath: text(data.ticketPath),
    status: text(data.status), summary: text(data.summary), report: text(data.report) };
}

const REPORT_HEADER = /^Sub-agent report from (\w+)(?: reviewer)? \(([^)]+)\)(?: for (.+?))? \[([^\]]+)\]\n([^\n]*)(?:\n\n([\s\S]*))?$/;

function reportFromText(value: string): SubagentReport | undefined {
  const m = REPORT_HEADER.exec(value);
  if (!m || !SUBAGENT_REPORT_ROLES.has(m[1])) return;
  return { sessionId: m[2], role: m[1], ticketPath: m[3] ?? '', status: m[4], summary: m[5], report: m[6] ?? '' };
}

function statusFromFinish(data: Record<string, unknown>): ToolStatus {
  const status = text(data.status).toLowerCase();
  return status === 'failed' || status === 'error' ? 'failed' : 'completed';
}

function startTool(items: FeedItem[], event: SessionEvent): FeedItem[] {
  const data = event.data;
  const id = toolId(data);
  const input = toolInputText(data.input);
  const name = text(data.name ?? data.tool);
  const index = id ? items.findLastIndex((item) => item.kind === 'tool' && item.id === id) : -1;
  if (index !== -1) {
    const next = [...items];
    const row = next[index];
    next[index] = {
      ...row,
      name: name || row.name,
      tool: toolName(data) || row.tool,
      input: input || row.input,
      summary: toolSummary(data) || row.summary,
      display: displayOf(data.display) ? { ...(row.display ?? {}), ...displayOf(data.display) } : row.display
    };
    return next;
  }
  return [
    ...closeLive(items, event.at),
    {
      id: id || nextId('tool'),
      kind: 'tool',
      tool: toolName(data),
      name,
      input,
      summary: toolSummary(data),
      meta: text(data.meta),
      body: text(data.body),
      display: displayOf(data.display),
      status: 'running',
      startedAt: event.at,
      finished: false
    }
  ];
}

function finishTool(items: FeedItem[], event: SessionEvent): FeedItem[] {
  const id = toolId(event.data);
  const named = toolName(event.data);
  const index = items.findLastIndex(
    (item) => item.kind === 'tool' && !item.finished && (id ? item.id === id : item.tool === named)
  );
  const tool = named || (index === -1 ? '' : (items[index].tool ?? ''));
  const raw = outputText(event.data.output ?? event.data.body ?? event.data.diff);
  const meta = text(event.data.meta);
  const status = statusFromFinish(event.data);
  const display = displayOf(event.data.display);
  const input = toolInputText(event.data.input);
  if (index === -1) {
    return [
      ...items,
      {
        id: id || nextId('tool'),
        kind: 'tool',
        tool,
        name: text(event.data.name ?? event.data.tool),
        input,
        summary: toolSummary(event.data) || tool,
        meta,
        body: raw,
        output: raw,
        display,
        status,
        finished: true
      }
    ];
  }
  const next = [...items];
  const row = next[index];
  next[index] = {
    ...row,
    name: text(event.data.name) || row.name,
    tool: tool || row.tool,
    input: input || row.input,
    summary: row.summary || toolSummary(event.data),
    meta: meta || row.meta,
    body: raw || row.body,
    output: raw || row.output,
    display: display ? { ...(row.display ?? {}), ...display } : row.display,
    status,
    elapsedMs: row.startedAt && event.at ? Math.max(0, event.at - row.startedAt) : row.elapsedMs,
    finished: true
  };
  return next;
}

function deliver(items: FeedItem[], event: SessionEvent, kind: 'steer' | 'notice'): FeedItem[] {
  const id = toolId(event.data);
  const index = items.findLastIndex(
    (item) => item.kind === kind && item.route === 'pending' && (!id || item.id === id)
  );
  const routeValue = route(event.data.route) ?? 'injected';
  if (index === -1) {
    return [
      ...items,
      {
        id: id || nextId(kind),
        kind,
        text: text(event.data.text),
        report: kind === 'steer' ? reportFromText(text(event.data.text)) : undefined,
        route: routeValue
      }
    ];
  }
  const next = [...items];
  const row = { ...next[index], route: routeValue };
  if (kind === 'steer') {
    // A steer reaches the model only after the turn ends, so keep it out of the turn it was queued in.
    next.splice(index, 1);
    return [...next, row];
  }
  next[index] = row;
  return next;
}

/** A harness retry banner is one row: each notice replaces the attempt it followed in place, and a
 *  cycle the feed has moved past starts a row of its own at the tail. */
function retryRow(state: FeedState, data: Record<string, unknown>): FeedState {
  const item: FeedItem = {
    id: `retry-${state.items.length}`,
    kind: 'notice',
    text: text(data.text),
    route: 'retry',
    retry: data.state === 'finished' ? 'finished' : 'retrying'
  };
  const last = state.items.at(-1);
  if (last?.route === 'retry') return { ...state, items: [...state.items.slice(0, -1), { ...item, id: last.id }] };
  return { ...state, items: [...state.items, item] };
}

function appendChunk(state: FeedState, kind: 'assistant' | 'thinking', chunk: string, at?: number): FeedState {
  const index = lastUnpinned(state.items);
  const last = state.items[index];
  if (last?.kind === kind && last.live) {
    const items = [...state.items];
    items[index] = { ...last, text: (last.text ?? '') + chunk };
    return { ...state, items };
  }
  return {
    ...state,
    items: [
      ...closeLive(state.items, at),
      { id: nextId(kind), kind, text: chunk, live: true, ...(at ? { startedAt: at } : {}) }
    ]
  };
}

function cacheCounts(data: Record<string, unknown>): { cachedTokens?: number; cacheCreationTokens?: number } {
  return {
    ...(data.cachedTokens === undefined ? {} : { cachedTokens: number(data.cachedTokens) }),
    ...(data.cacheCreationTokens === undefined ? {} : { cacheCreationTokens: number(data.cacheCreationTokens) })
  };
}

/** The server's view at open: a tail window's status or usage event can sit far behind, so without
 *  this a working Session opens as idle with a stale ring. It touches no feed row. */
interface Snapshot {
  status?: Record<string, unknown> | null;
  usage?: Record<string, unknown> | null;
}

export function applySnapshot(state: FeedState, snapshot: Snapshot): FeedState {
  let next = state;
  if (snapshot.status) next = { ...next, status: statusOf(snapshot.status.state ?? snapshot.status.status) };
  if (snapshot.usage) {
    next = {
      ...next,
      usage: {
        used: number(snapshot.usage.inputTokens ?? snapshot.usage.used ?? snapshot.usage.tokens),
        window: number(snapshot.usage.contextWindow ?? snapshot.usage.window) || next.usage?.window || 0,
        ...cacheCounts(snapshot.usage),
        ...(snapshot.usage.breakdown ? { breakdown: readBreakdown(snapshot.usage.breakdown) } : {})
      }
    };
  }
  return next;
}

function samePromptText(server: string, local: string | undefined): boolean {
  return server === local || (!!local && server.startsWith(`${local}\n`));
}

export function applyEvent(state: FeedState, event: SessionEvent): FeedState {
  const data = event.data ?? {};
  switch (event.kind) {
    case 'status': {
      const status = statusOf(data.state ?? data.status);
      return { ...state, status, items: status === 'working' ? state.items : closeLive(state.items, event.at) };
    }

    case 'prompt': {
      const promptText = text(data.text);
      const imagesCount = number(data.imagesCount) || number(data.images);
      const optIndex = state.items.findIndex(
        (item) => item.optimistic && item.kind === 'user' && samePromptText(promptText, item.text)
      );
      if (optIndex !== -1) {
        const next = [...state.items];
        next[optIndex] = { ...next[optIndex], text: promptText, imagesCount, optimistic: false };
        return { ...state, items: next };
      }
      return {
        ...state,
        items: [
          ...closeLive(state.items, event.at),
          {
            id: nextId('user'),
            kind: 'user',
            text: promptText,
            imagesCount
          }
        ]
      };
    }
    case 'assistant_chunk':
      return appendChunk(state, 'assistant', text(data.text), event.at);

    case 'thinking_chunk':
      return appendChunk(state, 'thinking', text(data.text), event.at);

    case 'tool_started':
      return { ...state, items: startTool(state.items, event) };

    case 'tool_finished':
      return { ...state, items: closeLive(finishTool(state.items, event), event.at) };

    case 'steer_queued': {
      const steerText = text(data.text);
      const imagesCount = number(data.imagesCount) || undefined;
      if (data.kind === 'notice') {
        const row: FeedItem = { id: toolId(data) || nextId('notice'), kind: 'notice', text: steerText, route: 'pending' };
        return { ...state, items: [...state.items, row] };
      }
      const optIndex = state.items.findIndex(
        (item) => item.optimistic && item.kind === 'steer' && samePromptText(steerText, item.text)
      );
      if (optIndex !== -1) {
        const next = [...state.items];
        next[optIndex] = {
          ...next[optIndex],
          id: toolId(data) || next[optIndex].id,
          text: steerText,
          imagesCount,
          report: subagentReport(data.report) ?? reportFromText(steerText),
          route: 'pending',
          optimistic: false
        };
        return { ...state, items: next };
      }
      return {
        ...state,
        items: [
          ...state.items,
          {
            id: toolId(data) || nextId('steer'),
            kind: 'steer',
            text: steerText,
            imagesCount,
            report: subagentReport(data.report) ?? reportFromText(steerText),
            route: 'pending'
          }
        ]
      };
    }

    case 'steer_delivered':
      return { ...state, items: deliver(state.items, event, data.kind === 'notice' ? 'notice' : 'steer') };

    case 'notice':
      if (data.route === 'retry') return retryRow(state, data);
      if (data.route === 'pending') {
        return {
          ...state,
          items: [
            ...state.items,
            { id: toolId(data) || nextId('notice'), kind: 'notice', text: text(data.text), route: 'pending' }
          ]
        };
      }
      return { ...state, items: deliver(state.items, event, 'notice') };

    case 'compression': {
      const action = text(data.action);
      if (action === 'nudge') return state;
      const args = displayOf(data.args);
      const ranges = Array.isArray(args?.ranges) ? (args.ranges as Record<string, unknown>[]) : [];
      const first = ranges[0];
      const target =
        action === 'compress'
          ? ranges.length > 1
            ? `${ranges.length} ranges`
            : first
              ? `turns ${number(first.start)}–${number(first.end) - 1}`
              : text(data.text)
          : action === 'decompress'
            ? text(args?.blockId)
            : text(data.text);
      const body = text(data.result) || (args ? JSON.stringify(args, null, 2) : text(data.text));
      if (action === 'compress' || action === 'decompress') {
        const input = JSON.stringify(action === 'compress' ? { range: target } : { blockId: target });
        return {
          ...state,
          items: [
            ...state.items,
            { id: nextId('compression'), kind: 'tool', tool: action, input, output: body, status: 'completed', finished: true }
          ]
        };
      }
      return { ...state, items: [...state.items, { id: nextId('compression'), kind: 'compression', action, text: target, body }] };
    }

    case 'usage':
      return {
        ...state,
        usage: {
          used: number(data.inputTokens ?? data.used ?? data.tokens),
          window: number(data.contextWindow ?? data.window) || state.usage?.window || 0,
          ...cacheCounts(data),
          ...(data.breakdown ? { breakdown: readBreakdown(data.breakdown) } : {})
        }
      };

    case 'error':
      return {
        ...state,
        items: [
          ...state.items,
          { id: nextId('error'), kind: 'error', text: text(data.message ?? data.text) }
        ]
      };

    default:
      return state;
  }
}
