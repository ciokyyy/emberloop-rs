import { fireEvent, render } from '@testing-library/svelte';
import { expect, it } from 'vitest';
import ToolFeed from './ToolFeed.svelte';
import type { ToolRun } from '$lib/toolRuns';

const run = (
  name: string,
  input: Record<string, unknown>,
  output = '',
  extra: Partial<ToolRun> = {},
): ToolRun => ({
  name,
  input: JSON.stringify(input),
  output,
  status: 'completed',
  elapsedMs: 900,
  ...extra,
});

const iconOf = (row: HTMLElement | null) =>
  row?.querySelector<HTMLElement>('[data-file-icon]')?.dataset.fileIcon ?? null;

it('icons file rows by extension when expanded, keeps rows closed by default, and leaves Ran rows bare', async () => {
  const view = render(ToolFeed, {
    runs: [
      run('read', { path: 'src/a.ts' }, 'const a = 1;'),
      run('edit', { path: 'Cargo.toml' }, '--- a/Cargo.toml\n+++ b/Cargo.toml\n@@ -1 +1 @@\n-a\n+b'),
      run('bash', { command: 'ls' }, 'ok'),
    ],
  });

  expect(view.container.querySelector('.group-child')).toBeNull();
  await fireEvent.click(view.container.querySelector('.group-header')!);
  const read = iconOf(view.container.querySelector<HTMLElement>('.group-child'));
  const edit = iconOf(view.container.querySelector<HTMLElement>('.edit-row'));
  expect(read).toBeTruthy();
  expect(edit).toBeTruthy();
  expect(read).not.toBe(edit);
  expect(iconOf(view.container.querySelector<HTMLElement>('.ran-row'))).toBeNull();

  expect(view.container.querySelector('.ran-row .expanded-box')).toBeNull();
});

it('keeps the last row closed (including running) while failed rows open by default', () => {
  const view = render(ToolFeed, {
    runs: [
      run('bash', { command: 'false' }, 'boom\n[exit status 1]', { status: 'failed' }),
      run('execute', { code: '# Check build\nimport tools\ntools.read(path="a.rs")' }, '', {
        status: 'running',
      }),
    ],
  });

  expect(view.container.querySelector('[data-testid="failed-row"] .expanded-box')).toBeTruthy();
  expect(view.container.querySelector('[data-testid="toolfeed-execute-row"] .expanded-box')).toBeNull();
});

it('renders submit as its own row, agy intent on rows, and execute children when expanded', async () => {
  const view = render(ToolFeed, {
    runs: [
      run('wick_bash', { command: './scripts/tail.sh' }, 'started', {
        display: { title: 'Restarting wrangler tail in background' },
      }),
      run('execute', { code: 'import tools\ntools.read(path="src/lib.rs")\ntools.bash(command="cargo check")' }, 'ok', {
        children: [
          { name: 'read', input: '{"path":"src/lib.rs"}', output: '', status: 'completed', elapsedMs: 12, target: 'src/lib.rs' },
          { name: 'bash', input: '{"command":"cargo check"}', output: '', status: 'completed', elapsedMs: 240, target: 'cargo check' },
        ],
      }),
      run('submit', { status: 'done', summary: 'All tests green' }, 'submitted'),
    ],
  });

  expect(view.getByText('Restarting wrangler tail in background')).toBeTruthy();
  const submitRow = view.container.querySelector<HTMLElement>('.submit-row');
  expect(submitRow?.textContent).toContain('Submitted report');
  expect(submitRow?.textContent).not.toContain('Ran');

  const execRow = view.container.querySelector<HTMLElement>('[data-testid="toolfeed-execute-row"]');
  expect(execRow).toBeTruthy();
  expect(execRow!.querySelector('.expanded-box')).toBeNull();
  await fireEvent.click(execRow!.querySelector('button')!);
  expect(execRow!.querySelector('.child-row')?.textContent).toContain('src/lib.rs');
});

it('shows the whole execute comment on the closed row without repeating it when opened', async () => {
  const long = 'Compare the two release manifests and list every file that changed between them in detail';
  const view = render(ToolFeed, {
    runs: [run('execute', { code: `# ${long}\n# Reason: the update failed twice.\nimport tools\ntools.read(path="a.rs")` }, 'ok')]
  });
  const row = view.container.querySelector<HTMLElement>('[data-testid="toolfeed-execute-row"]')!;
  const title = row.querySelector('button span.text-fg-2')!;
  expect(title.textContent).toContain(long);
  expect(title.textContent).toContain('Reason: the update failed twice.');
  expect(title.className).not.toContain('truncate');
  expect(title.className).toContain('whitespace-pre-line');
  await fireEvent.click(row.querySelector('button')!);
  expect(row.querySelector('[data-testid="execute-note"]')).toBeNull();
});

it('shows a failed execute error as a red card with the exception line last', () => {
  const out = 'exec #4 line 2: tools.read("a")\nToolError: no such file\n[exit status 1; saved exec #4]';
  const view = render(ToolFeed, {
    runs: [run('execute', { code: '# read a\nimport tools\ntools.read("a")' }, out, { status: 'failed' })]
  });
  const card = view.container.querySelector('.error-tail')!;
  expect(card.textContent).toContain('ToolError: no such file');
  expect(card.textContent).not.toContain('saved exec');
  expect(card.lastElementChild?.className).toContain('text-failed-fg');
});

it('handles empty finished thinking, live empty thinking pulse, and first-sentence thinking toggle', async () => {
  const view = render(ToolFeed, {
    runs: [
      { name: 'thinking', input: '', output: '   ', status: 'completed', elapsedMs: 0, thinking: true, live: false },
      { name: 'thinking', input: '', output: '', status: 'running', elapsedMs: 0, thinking: true, live: true },
      {
        name: 'thinking',
        input: '',
        output: 'Check the reducer first. Then verify the component.',
        status: 'completed',
        elapsedMs: 3200,
        thinking: true,
      },
    ],
  });

  expect(view.getByTestId('thinking-pulse')).toBeTruthy();
  const blocks = view.container.querySelectorAll('.thinking-block');
  expect(blocks.length).toBe(1);
  expect(blocks[0].textContent).toContain('Check the reducer first.');
  expect(blocks[0].textContent).not.toContain('Then verify the component.');
  await fireEvent.click(blocks[0].querySelector('button')!);
  expect(blocks[0].textContent).toContain('Then verify the component.');
});

it('opens live thinking in full and folds it once the run ends', async () => {
  const live: ToolRun = {
    name: 'thinking',
    input: '',
    output: 'Check the reducer first. Then verify the component.',
    status: 'running',
    elapsedMs: 0,
    thinking: true,
    live: true
  };
  const view = render(ToolFeed, { runs: [live] });
  const block = view.container.querySelector<HTMLElement>('.thinking-block')!;
  expect(block.textContent).toContain('Then verify the component.');
  await view.rerender({ runs: [{ ...live, status: 'completed', live: false, elapsedMs: 3200 }] });
  expect(block.textContent).not.toContain('Then verify the component.');
});

it('keeps live thinking closed when the harness asks for it', () => {
  const live: ToolRun = {
    name: 'thinking',
    input: '',
    output: 'Check the reducer first. Then verify the component.',
    status: 'running',
    elapsedMs: 0,
    thinking: true,
    live: true
  };
  const view = render(ToolFeed, { runs: [live], liveThinking: false });
  const block = view.container.querySelector<HTMLElement>('.thinking-block')!;
  expect(block.textContent).not.toContain('Then verify the component.');
});
