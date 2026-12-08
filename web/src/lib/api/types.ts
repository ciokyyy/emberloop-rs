import type { components } from './schema';

/** Every daemon DTO the web holds comes from the generated spec (D2/D3); only the shapes the spec cannot carry stay here. */
type S = components['schemas'];

export type SkillSummary = S['SkillSummary'];
export type SkillDetail = S['SkillDetail'];
export type SkillHistory = S['SkillHistory'];
export type ProjectTool = S['ProjectToolDto'];
export type CraftApp = S['CraftAppDto'];
export type Project = S['ProjectDto'];
export type Folder = S['FolderDto'];
export type McpServer = S['McpServerDto'];
export type McpServerRequest = S['McpServerRequest'];
export type McpTest = S['McpTestDto'];
export type Rules = S['RulesDto'];
export type ProjectEnv = S['EnvDto'];
export type ProjectEnvRequest = S['EnvRequest'];
export type Session = S['SessionDto'];
export type BuildSummary = S['BuildSummary'];
export type Model = S['ModelEntry'];
export type ModelRung = S['ModelRung'];
export type FallbackLadder = S['FallbackLadder'];
export type Settings = S['Settings'];
export type PromptInfo = S['PromptDto'];
export type PromptImage = S['PromptImageDto'];
export type PromptFile = S['PromptFileDto'];
export type ProviderView = S['ProviderView'];
export type LoginView = S['LoginView'];
export type UsageRecord = S['UsageRecord'];
export type UsageView = S['UsageView'];
export type ToolKey = S['ToolKeyDto'];
export type SystemStatus = S['SystemStatusDto'];
export type TokenStatus = S['TokenStatusDto'];
export type TokenTelemetryRow = S['TokenTelemetryRowDto'];
export type ExternalBinaryState = S['ExternalBinaryState'];
export type BinariesStatus = S['BinariesStatusDto'];

/** `BuildDetail.state` is a Rust `String`; the union keeps `SpecView.svelte`'s banner record exhaustive. */
type BuildState = 'live' | 'ended' | 'superseded' | 'unreadable' | 'complete' | 'quiet';
export type BuildDetail = Omit<S['BuildDetail'], 'state'> & { state: BuildState };

/** Feed metadata of a `steer_queued` event; never sent to the daemon. */
export interface SubagentReport {
  sessionId: string;
  role: string;
  ticketPath: string;
  status: string;
  summary: string;
  report: string;
}

/** Estimated text tokens in the final outgoing request; image bytes are never tokenized as text. */
export interface ContextBreakdown {
  system: number;
  toolDefinitions: number;
  toolCalls: number;
  toolResults: number;
  compression: number;
  conversation: number;
  images: number;
  imageCount: number;
  estimatedTokens: number;
}

export type SessionStatus = 'idle' | 'working' | 'failed' | 'paused';
export type SteerRoute = 'pending' | 'injected' | 'idle' | 'cap' | 'retry';

type EventKind =
  | 'session_title'
  | 'status'
  | 'prompt'
  | 'assistant_chunk'
  | 'thinking_chunk'
  | 'tool_started'
  | 'tool_finished'
  | 'steer_queued'
  | 'steer_delivered'
  | 'notice'
  | 'todos'
  | 'compression'
  | 'usage'
  | 'error'
  | 'timing';

/** One SSE frame, and one `GET /api/sessions/{id}/history` element; D8 keeps it out of the spec. */
export interface SessionEvent {
  v: number;
  seq: number;
  sessionId: string;
  kind: EventKind;
  at: number;
  data: Record<string, unknown>;
}
