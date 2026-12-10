import { describe, expect, it } from 'vitest';
import { foldLabel, liveLine } from './workFold';
import type { ToolRun } from './toolRuns';

const script = (code: string, extra: Partial<ToolRun> = {}): ToolRun => ({
  name: 'execute',
  input: JSON.stringify({ code }),
  output: '',
  status: 'completed',
  elapsedMs: 1000,
  ...extra
});

describe('liveLine', () => {
  it('shows the script intent comment as the line', () => {
    const run = script('# Fixing the retry hint\nimport tools\ntools.read("a")', { status: 'running', elapsedMs: 0 });
    expect(liveLine([run]).intent).toBe('Fixing the retry hint');
    expect(liveLine([run]).wrap).toBe(true);
  });

  it('keeps every header comment line in the live intent', () => {
    const run = script('# Fixing the retry hint\n# The counter resets first.\nimport tools', { status: 'running', elapsedMs: 0 });
    expect(liveLine([run]).intent).toBe('Fixing the retry hint\nThe counter resets first.');
    expect(liveLine([run]).wrap).toBe(true);
  });

  it('shows the latest non-thinking run and marks a failed one', () => {
    const done = script('# Reading the test', { elapsedMs: 3000 });
    const bad = script('# Running the tests', { status: 'failed' });
    const line = liveLine([done, bad]);
    expect(line.intent).toBe('Running the tests');
    expect(line.failed).toBe(true);
  });

  it('says Thinking while the last run is a live thinking span', () => {
    const think: ToolRun = { name: 'thinking', input: '', output: 'hm', status: 'running', elapsedMs: 0, thinking: true, live: true };
    expect(liveLine([script('# Reading'), think]).intent).toBe('Thinking');
  });
});

describe('foldLabel', () => {
  it('counts time, scripts and calls', () => {
    const a = script('# a', { elapsedMs: 52_000, children: [1, 2, 3].map(() => ({ name: 'read', input: '', output: '', status: 'completed' as const, elapsedMs: 0 })) });
    const b = script('# b', { elapsedMs: 20_000 });
    expect(foldLabel([a, b]).text).toBe('Worked for 1m 12s · 2 scripts · 4 calls');
  });

  it('adds diff counts and failures', () => {
    const edit: ToolRun = {
      name: 'edit', input: JSON.stringify({ input: '[a.rs#AB12]' }), output: '', status: 'completed', elapsedMs: 400,
      display: { diff: '--- a/a.rs\n+++ b/a.rs\n-old\n+new\n+more' }
    };
    const bad = script('# x', { status: 'failed', elapsedMs: 1000 });
    const label = foldLabel([edit, bad]);
    expect(label.text).toBe('Worked for 1s · 1 script · 2 calls · +2 −1 · 1 failed');
    expect(label.failed).toBe(true);
  });
});
