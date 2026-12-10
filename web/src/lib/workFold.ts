import { childMutationStats, compactFeed, formatTotalTime, parseDiffStats, parseExitCode } from './compactFeed';
import { bareName, family } from './toolfeed';
import type { ToolRun } from './toolRuns';

const failedRun = (run: ToolRun) => {
  const exit = parseExitCode(run.output);
  return run.status === 'failed' || (exit !== null && exit !== 0);
};

export function liveLine(runs: ToolRun[]) {
  const last = runs.at(-1);
  if (last?.thinking && last.live) return { intent: 'Thinking', call: '', failed: false, wrap: false };
  const run = [...runs].reverse().find((r) => !r.thinking) ?? last;
  if (!run) return { intent: '', call: '', failed: false, wrap: false };
  const item = compactFeed({ runs: [run] }, { collapsed: false })[0] ?? {};
  const intent = item.note || item.title || item.label || bareName(run.name);
  const call = item.type === 'execute' ? item.target : item.target || item.command || item.path || '';
  return { intent: String(intent), call: String(call ?? ''), failed: failedRun(run), wrap: item.type === 'execute' && !!item.note };
}

function runMutationStats(run: ToolRun) {
  if (run.children) return childMutationStats(run.children);
  const kind = family(run.name, run.input);
  return kind === 'edit' || kind === 'write' ? [parseDiffStats(run.display?.diff)] : [];
}

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

export function foldLabel(runs: ToolRun[]) {
  let ms = 0, scripts = 0, calls = 0, add = 0, del = 0, failed = 0;
  for (const run of runs) {
    ms += run.elapsedMs || 0;
    if (run.thinking) continue;
    calls += run.children?.length || 1;
    if (bareName(run.name) === 'execute') scripts++;
    if (failedRun(run)) failed++;
    for (const s of runMutationStats(run)) {
      add += s.additions;
      del += s.deletions;
    }
  }
  const bits = [`Worked for ${formatTotalTime(ms)}`];
  if (scripts) bits.push(plural(scripts, 'script', 'scripts'));
  bits.push(plural(calls, 'call', 'calls'));
  if (add || del) bits.push(`+${add} \u2212${del}`);
  if (failed) bits.push(`${failed} failed`);
  return { text: bits.join(' \u00b7 '), failed: failed > 0 };
}
