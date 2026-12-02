import { afterEach, describe, expect, it, vi } from 'vitest';
import { call } from './client';

afterEach(() => vi.unstubAllGlobals());

const noContent = () => new Response(null, { status: 204 });
const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    status: 200,
    headers: { 'content-type': 'application/json' }
  });

describe('call', () => {
  it('fills a path slot encoded and uppercases the method', async () => {
    const fetchMock = vi.fn().mockResolvedValue(json({ id: 'a b', name: 'x', root: '/x', tools: [] }));
    vi.stubGlobal('fetch', fetchMock);
    await call('patch', '/api/projects/{id}', { path: { id: 'a b' }, json: { name: 'x' } });
    expect(fetchMock.mock.calls[0][0]).toBe('/api/projects/a%20b');
    expect(fetchMock.mock.calls[0][1].method).toBe('PATCH');
  });

  it('keeps a zero query value, drops an empty or undefined one, and emits no bare question mark', async () => {
    const fetchMock = vi.fn().mockResolvedValue(noContent());
    vi.stubGlobal('fetch', fetchMock);
    await call('get', '/api/sessions/{id}/usage', { path: { id: 's1' }, query: { limit: 0 } });
    await call('get', '/api/skills', { query: { project: '', q: undefined, limit: 20 } });
    await call('get', '/api/projects', {});
    const urls = fetchMock.mock.calls.map(([url]) => url);
    expect(urls).toEqual(['/api/sessions/s1/usage?limit=0', '/api/skills?limit=20', '/api/projects']);
  });

  it('stringifies a json body and passes a raw body with its content type through', async () => {
    const fetchMock = vi.fn().mockResolvedValue(noContent());
    vi.stubGlobal('fetch', fetchMock);
    await call('post', '/api/sessions/{id}/prompt', {
      path: { id: 's1' },
      json: { text: 'hi', images: [], files: [] }
    });
    const audio = new Blob(['audio'], { type: 'audio/webm' });
    await call('post', '/api/transcribe', {
      headers: { 'content-type': audio.type },
      body: audio
    });
    const [[, sent], [, raw]] = fetchMock.mock.calls;
    expect(sent.body).toBe('{"text":"hi","images":[],"files":[]}');
    expect(raw.body).toBe(audio);
    expect(raw.headers).toEqual({ 'content-type': 'audio/webm' });
  });

  it('resolves a JSON body, and undefined for a 204', async () => {
    vi.stubGlobal(
      'fetch',
      vi
        .fn()
        .mockResolvedValueOnce(json([{ id: 'p1', name: 'p', root: '/p', tools: [] }]))
        .mockResolvedValueOnce(noContent())
    );
    await expect(call('get', '/api/projects', {})).resolves.toEqual([
      { id: 'p1', name: 'p', root: '/p', tools: [] }
    ]);
    await expect(call('post', '/api/push/test', {})).resolves.toBeUndefined();
  });

  it('reports an error without dumping a whole HTML page', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue(new Response('<!doctype html><h1>Not found</h1>', { status: 404 }))
    );
    await expect(call('get', '/api/projects', {})).rejects.toThrow('404 Not found');
  });

  it('rejects an unknown path and a missing path parameter at compile time', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(noContent()));
    // @ts-expect-error - /api/nope is not a daemon route in `paths`
    await call('get', '/api/nope', {});
    // @ts-expect-error - /api/projects/{id} requires its `id` path parameter
    await call('get', '/api/projects/{id}', {});
  });
});
