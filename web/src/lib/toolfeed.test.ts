import { describe, it, expect } from 'vitest';
import { bareName, family, primaryArg } from './toolfeed';

describe('bareName', () => {
  it('drops the MCP and agy prefixes, and leaves a plain name alone', () => {
    expect(bareName('mcp__wick__bash')).toBe('bash');
    expect(bareName('mcp__graph__search_graph')).toBe('search_graph');
    expect(bareName('wick_read')).toBe('read');
    expect(bareName('Bash')).toBe('Bash');
    expect(bareName('')).toBe('');
  });

});

const j = (value: unknown) => JSON.stringify(value);

describe('family', () => {
  it('lands pig names, Claude names and MCP-prefixed names on one vocabulary', () => {
    expect(family('bash')).toBe('bash');
    expect(family('Bash')).toBe('bash');
    expect(family('mcp__wick__bash')).toBe('bash');
    expect(family('Read')).toBe('read');
    expect(family('MultiEdit')).toBe('edit');
    expect(family('Glob')).toBe('read');
    expect(family('WebSearch')).toBe('websearch');
    expect(family('Task')).toBe('spawn');
  });
  it('reads the one lifecycle tool through its action', () => {
    expect(family('agents', j({ action: 'spawn' }))).toBe('spawn');
    expect(family('Agents', j({ action: 'peek', id: 'c1' }))).toBe('check');
    expect(family('agents', j({ action: 'list' }))).toBe('check');
    expect(family('agents', j({ action: 'steer' }))).toBe('steer');
    expect(family('agents', j({ action: 'cancel' }))).toBe('cancel');
    expect(family('agents')).toBe('check');
  });
  it('falls back to a family by shape and then to other', () => {
    expect(family('mcp__graph__search_graph')).toBe('find');
    expect(family('run_shell_command')).toBe('bash');
    expect(family('quota')).toBe('other');
  });
});

describe('primaryArg', () => {
  it('reads the one argument that names the call', () => {
    expect(primaryArg('bash', j({ command: 'npm test' }))).toBe('npm test');
    expect(primaryArg('Bash', j({ command: 'ls -la' }))).toBe('ls -la');
    expect(primaryArg('read', j({ path: 'src/a.js' }))).toBe('src/a.js');
    expect(primaryArg('Read', j({ file_path: '/tmp/a.js' }))).toBe('/tmp/a.js');
    expect(primaryArg('grep', j({ pattern: 'STRIP_MAX' }))).toBe('STRIP_MAX');
    expect(primaryArg('find', j({ query: 'where the height is decided' }))).toBe('where the height is decided');
    expect(primaryArg('spawn', j({ name: 'pipeline-scout' }))).toBe('pipeline-scout');
    expect(primaryArg('agents', j({ action: 'spawn', agents: [{ prompt: 'job A' }, { prompt: 'job B' }] }))).toBe('job A +1');
    expect(primaryArg('agents', j({ action: 'peek', id: 'c1' }))).toBe('c1');
    expect(primaryArg('agents', j({ action: 'list' }))).toBe('list');
    expect(primaryArg('agents', j({ action: 'cancel', id: 'c2', kill: true }))).toBe('c2');
  });
  it('falls back to the raw input when it is not JSON', () => {
    expect(primaryArg('bash', 'vitest run')).toBe('vitest run');
    expect(primaryArg('read', '')).toBe('');
  });
  it('keeps a long argument to one line', () => {
    const long = j({ command: 'echo ' + 'x'.repeat(300) });
    expect(primaryArg('bash', long).endsWith('…')).toBe(true);
  });
});


describe('el edit patch', () => {
  it('names an edit by the path in its hashline header', () => {
    expect(primaryArg('mcp__wick__edit', j({ input: '[src/main.rs#AB12]\nPUT 1.=1:\n+x' }))).toBe('src/main.rs');
    expect(primaryArg('mcp__wick__edit', j({ path: 'a.rs' }))).toBe('a.rs');
  });
});
