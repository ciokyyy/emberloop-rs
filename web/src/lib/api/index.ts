import { base, call, requestJson, sessionFileBase } from './client';
import type {
  BuildDetail,
  McpServerRequest,
  PromptFile,
  PromptImage,
  ProjectTool,
  SessionEvent,
  Settings
} from './types';

export { sessionFileBase };

export const api = {
  listProjects: () => call('get', '/api/projects', {}),
  createProject: (name: string, root: string) =>
    call('post', '/api/projects', { json: { name, root } }),
  cloneProject: (repo: string, location: string) =>
    call('post', '/api/projects/clone', { json: { repo, location } }),
  updateProject: (id: string, patch: { name?: string; root?: string; tools?: ProjectTool[] }) =>
    call('patch', '/api/projects/{id}', { path: { id }, json: patch }),
  deleteProject: (id: string) => call('delete', '/api/projects/{id}', { path: { id } }),
  getProjectDesign: (projectId: string) =>
    call('get', '/api/projects/{id}/design', { path: { id: projectId } }),
  getProjectRules: (projectId: string) =>
    call('get', '/api/projects/{id}/rules', { path: { id: projectId } }),
  putProjectRules: (projectId: string, text: string) =>
    call('put', '/api/projects/{id}/rules', { path: { id: projectId }, json: { text } }),
  getRules: () => call('get', '/api/rules', {}),
  putRules: (text: string) => call('put', '/api/rules', { json: { text } }),
  getProjectEnv: (projectId: string) =>
    call('get', '/api/projects/{id}/env', { path: { id: projectId } }),
  putProjectEnv: (projectId: string, set: Record<string, string>, remove: string[] = []) =>
    call('put', '/api/projects/{id}/env', { path: { id: projectId }, json: { set, remove } }),
  listFolders: (path?: string, hidden?: boolean) =>
    call('get', '/api/fs', { query: { path, hidden: hidden ? 1 : undefined } }),
  makeFolder: (parent: string, name: string) =>
    call('post', '/api/fs/mkdir', { json: { parent, name } }),
  listMcpServers: (projectId: string) =>
    call('get', '/api/mcp/servers', { query: { project: projectId } }),
  addMcpServer: (server: McpServerRequest) => call('post', '/api/mcp/servers', { json: server }),
  updateMcpServer: (name: string, server: McpServerRequest) =>
    call('patch', '/api/mcp/servers/{name}', { path: { name }, json: server }),
  removeMcpServer: (name: string) => call('delete', '/api/mcp/servers/{name}', { path: { name } }),
  testMcpServer: (server: McpServerRequest) =>
    call('post', '/api/mcp/servers/test', { json: server }),
  mcpLogin: (name: string) => call('post', '/api/mcp/servers/{name}/login', { path: { name } }),
  mcpLogout: (name: string) => call('delete', '/api/mcp/servers/{name}/login', { path: { name } }),

  listSessions: (projectId?: string) => call('get', '/api/sessions', { query: { projectId } }),
  createSession: (
    projectId: string,
    title: string | undefined,
    model?: string,
    thoughtLevel?: string
  ) => call('post', '/api/sessions', { json: { projectId, title, model, thoughtLevel } }),
  updateSession: (id: string, patch: { title?: string; model?: string; thoughtLevel?: string }) =>
    call('patch', '/api/sessions/{id}', { path: { id }, json: patch }),
  deleteSession: (id: string) => call('delete', '/api/sessions/{id}', { path: { id } }),
  builds: () => call('get', '/api/builds', {}),
  sessionBuild: (id: string) =>
    call('get', '/api/sessions/{id}/build', { path: { id } }) as Promise<BuildDetail>,
  prompt: (id: string, text: string, images: PromptImage[], files: PromptFile[] = []) =>
    call('post', '/api/sessions/{id}/prompt', { path: { id }, json: { text, images, files } }),
  steer: (id: string, text: string, images: PromptImage[], files: PromptFile[] = []) =>
    call('post', '/api/sessions/{id}/steer', { path: { id }, json: { text, images, files } }),
  cancel: (id: string) => call('post', '/api/sessions/{id}/cancel', { path: { id } }),

  listModels: () => call('get', '/api/models', {}),
  refreshModels: () => call('post', '/api/models/refresh', {}),

  listToolKeys: () => call('get', '/api/tool-keys', {}),
  transcribe: (audio: Blob) =>
    call('post', '/api/transcribe', {
      headers: { 'content-type': audio.type || 'audio/webm' },
      body: audio
    }),
  setToolKey: (name: string, value: string) =>
    call('put', '/api/tool-keys/{name}', { path: { name }, json: { value } }),

  getSettings: () => call('get', '/api/settings', {}),
  listCraft: () => call('get', '/api/craft', {}),
  updateSettings: (settings: Settings) => call('put', '/api/settings', { json: settings }),

  providerUsage: (provider: string, refresh = false) =>
    call('get', '/api/providers/{provider}/usage', { path: { provider }, query: { refresh } }),
  listSkills: (projectId?: string | null, q?: string, limit?: number) =>
    call('get', '/api/skills', { query: { project: projectId ?? undefined, q, limit } }),
  skillDetail: (name: string) => call('get', '/api/skills/{name}', { path: { name } }),
  skillHistory: (name: string) => call('get', '/api/skills/{name}/history', { path: { name } }),
  sessionUsage: (id: string, limit?: number) =>
    call('get', '/api/sessions/{id}/usage', { path: { id }, query: { limit } }),
  listProviders: () => call('get', '/api/providers', {}),
  startAgyLogin: (label: string) =>
    call('post', '/api/providers/agy/login', { json: { label } }),
  getAgyLogin: (id: string) => call('get', '/api/providers/agy/login/{id}', { path: { id } }),
  cancelAgyLogin: (id: string) => call('delete', '/api/providers/agy/login/{id}', { path: { id } }),
  completeAgyLogin: (id: string, address: string) =>
    call('post', '/api/providers/agy/login/{id}/complete', { path: { id }, json: { address } }),
  signOutAccount: (id: string) =>
    call('delete', '/api/providers/agy/accounts/{id}', { path: { id } }),
  setProviderKey: (id: string, key: string) =>
    call('put', '/api/providers/{id}/key', { path: { id }, json: { key } }),
  startCodexLogin: (label = '') =>
    call('post', '/api/providers/openai-codex/login', { json: { label } }),
  getCodexLogin: (id: string) =>
    call('get', '/api/providers/openai-codex/login/{id}', { path: { id } }),
  startClaudeLogin: (label = '') =>
    call('post', '/api/providers/claude/login', { json: { label } }),
  getClaudeLogin: (id: string) =>
    call('get', '/api/providers/claude/login/{id}', { path: { id } }),
  cancelClaudeLogin: (id: string) =>
    call('delete', '/api/providers/claude/login/{id}', { path: { id } }),
  completeClaudeLogin: (id: string, code: string) =>
    call('post', '/api/providers/claude/login/{id}/complete', { path: { id }, json: { code } }),
  cancelCodexLogin: (id: string) =>
    call('delete', '/api/providers/openai-codex/login/{id}', { path: { id } }),
  listPrompts: () => call('get', '/api/prompts', {}),
  getPrompt: (id: string) => call('get', '/api/prompts/{id}', { path: { id } }),
  updatePrompt: (id: string, text: string) =>
    call('put', '/api/prompts/{id}', { path: { id }, json: { text } }),
  deletePrompt: (id: string) => call('delete', '/api/prompts/{id}', { path: { id } }),
  history: (id: string, before: number, limit = 8) =>
    requestJson<SessionEvent[]>(
      `/api/sessions/${encodeURIComponent(id)}/history?before=${before}&limit=${limit}`
    ),
  systemStatus: (refresh = false) =>
    call('get', '/api/status/system', { query: refresh ? { refresh } : undefined }),
  binariesStatus: (refresh = false) =>
    call('get', '/api/status/binaries', { query: refresh ? { refresh } : undefined }),
  tokenStatus: (month?: string) => call('get', '/api/status/tokens', { query: { month } }),

  pushKey: () => call('get', '/api/push/key', {}),
  pushSubscribe: (subscription: { endpoint: string; p256dh: string; auth: string }) =>
    call('post', '/api/push/subscribe', { json: subscription }),
  pushUnsubscribe: (endpoint: { endpoint: string }) =>
    call('post', '/api/push/unsubscribe', { json: endpoint }),
  pushTest: () => call('post', '/api/push/test', {}),
  pushVisible: (sessionId: string) => call('post', '/api/push/visible', { json: { sessionId } })
};

export function eventsUrl(sessionId: string, after = 0, limit = 0): string {
  const window = limit > 0 ? `&limit=${limit}` : '';
  return `${base}/api/sessions/${encodeURIComponent(sessionId)}/events?after=${after}${window}`;
}

export function statusEventsUrl(): string {
  return `${base}/api/status/sessions/events`;
}
