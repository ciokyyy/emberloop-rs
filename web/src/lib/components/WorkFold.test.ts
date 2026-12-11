import { render } from '@testing-library/svelte';
import { expect, it } from 'vitest';
import type { ToolRun } from '$lib/toolRuns';
import WorkFold from './WorkFold.svelte';

const run = (name: string, input: object, extra: Partial<ToolRun> = {}): ToolRun => ({
  name, input: JSON.stringify(input), output: '', status: 'running', elapsedMs: 0, ...extra
});

it('wraps a long live line instead of cutting it, whatever the tool', () => {
  const command = 'cargo test --workspace -- --nocapture '.repeat(8);
  const view = render(WorkFold, { runs: [run('bash', { command })], live: true, open: false, ontoggle: () => {} });
  const line = view.getByTestId('live-line');
  expect(line.textContent).toContain('cargo test');
  expect(line.querySelector('.truncate')).toBeNull();
});

it('keeps the header on screen while the opened rows scroll past', () => {
  const runs = [run('execute', { code: '# Reading' }, { status: 'completed' })];
  const closed = render(WorkFold, { runs, live: false, open: false, ontoggle: () => {} });
  expect(closed.getByTestId('work-fold').className).not.toContain('sticky');
  closed.unmount();
  const open = render(WorkFold, { runs, live: false, open: true, ontoggle: () => {} });
  expect(open.getByTestId('work-fold').className).toContain('sticky');
});
