import type { paths } from './schema';

type ApiPath = keyof paths;
type MethodName = 'get' | 'post' | 'put' | 'patch' | 'delete';

type ApiMethod<P extends ApiPath> = {
  [M in MethodName]: [paths[P][M]] extends [never] ? never : M;
}[MethodName];

type Resolved<P extends ApiPath, M extends ApiMethod<P>> = paths[P][M & keyof paths[P]];
type ParamsOf<P extends ApiPath, M extends ApiMethod<P>> =
  Resolved<P, M> extends { parameters: infer Q } ? Q : never;

type PathParams<P extends ApiPath, M extends ApiMethod<P>> =
  ParamsOf<P, M> extends { path?: infer X } ? NonNullable<X> : never;
type QueryParams<P extends ApiPath, M extends ApiMethod<P>> =
  ParamsOf<P, M> extends { query?: infer X } ? NonNullable<X> : never;
type JsonBody<P extends ApiPath, M extends ApiMethod<P>> =
  Resolved<P, M> extends { requestBody?: infer B }
    ? B extends { content: { 'application/json': infer J } } ? J : never
    : never;

type ResponsesOf<P extends ApiPath, M extends ApiMethod<P>> =
  Resolved<P, M> extends { responses: infer R } ? R : never;
type OkResponse<P extends ApiPath, M extends ApiMethod<P>> =
  ResponsesOf<P, M> extends { 200: infer A } ? A
  : ResponsesOf<P, M> extends { 201: infer A } ? A
  : ResponsesOf<P, M> extends { 204: infer A } ? A
  : undefined;
type JsonOf<R> = R extends { content: { 'application/json': infer B } } ? B : undefined;

type ResponseBody<P extends ApiPath, M extends ApiMethod<P>> = JsonOf<OkResponse<P, M>>;

type PathProp<P extends ApiPath, M extends ApiMethod<P>> =
  [PathParams<P, M>] extends [never] ? { path?: never } : { path: PathParams<P, M> };

type CallOptions<P extends ApiPath, M extends ApiMethod<P>> = PathProp<P, M> & {
  query?: QueryParams<P, M>;
  json?: JsonBody<P, M>;
  body?: BodyInit;
  headers?: Record<string, string>;
};

export const base = String(import.meta.env.VITE_API_BASE ?? '').replace(/\/$/, '');

/** The daemon route that serves a file of the Session's Project, for `renderMarkdown`. */
export const sessionFileBase = (sessionId: string) =>
  `${base}/api/sessions/${encodeURIComponent(sessionId)}/file`;

async function requestJson<T>(path: string, init: RequestInit = {}): Promise<T> {
  const response = await fetch(base + path, {
    ...init,
    headers: { 'content-type': 'application/json', ...init.headers }
  });
  if (!response.ok) {
    const raw = await response.text();
    const detail = raw.replace(/<[^>]*>/g, ' ').replace(/\s+/g, ' ').trim().slice(0, 200);
    throw new Error(`${response.status} ${detail}`.trim());
  }
  if (!(response.headers.get('content-type') ?? '').includes('application/json')) {
    return undefined as T;
  }
  return (await response.json()) as T;
}
export { requestJson };

export async function call<P extends ApiPath, M extends ApiMethod<P>>(
  method: M,
  template: P,
  options: CallOptions<P, M>
): Promise<ResponseBody<P, M>> {
  const { path, query, json, body, headers } = options as {
    path?: Record<string, string | number>;
    query?: Record<string, string | number | boolean | null | undefined>;
    json?: unknown;
    body?: BodyInit;
    headers?: Record<string, string>;
  };
  const url = template.replace(/\{(\w+)\}/g, (_, key: string) => encodeURIComponent(String(path?.[key])));
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(query ?? {})) {
    if (value !== undefined && value !== null && value !== '') search.set(key, String(value));
  }
  const qs = search.toString();
  const init: RequestInit = { method: method.toUpperCase(), headers };
  if (json !== undefined) init.body = JSON.stringify(json);
  else if (body !== undefined) init.body = body;
  return requestJson<ResponseBody<P, M>>(qs ? `${url}?${qs}` : url, init);
}
