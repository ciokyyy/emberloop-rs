
const FAMILIES = {
  bash: ['bash', 'sh', 'shell', 'terminal', 'execute_bash', 'killshell', 'kill_shell'],
  read: ['read', 'cat', 'view', 'ls', 'notebookread', 'notebook_read', 'glob', 'list_dir'],
  edit: ['edit', 'multiedit', 'multi_edit', 'apply_patch', 'applypatch', 'patch', 'str_replace', 'strreplaceeditor'],
  write: ['write', 'create', 'notebookedit', 'notebook_edit', 'create_file'],
  grep: ['grep', 'rg', 'search'],
  find: ['find', 'search_graph', 'trace_path', 'get_file_outline', 'get_architecture', 'get_code_snippet', 'outline'],
  git: ['git'],
  check: ['check', 'result', 'acp_status'],
  background: ['background'],
  websearch: ['websearch', 'web_search', 'websearch_deepseek'],
  fetch: ['fetch', 'webfetch', 'web_fetch'],
  spawn: ['spawn', 'task', 'agent'],
  steer: ['steer', 'tell'],
  stop: ['stop'],
  cancel: ['cancel'],
  retry: ['retry_call'],
  submit: ['submit', 'finish'],
  execute: ['execute'],
  compress: ['compress', 'fold'],
  decompress: ['decompress', 'restore', 'unfold'],
};

const BY_NAME = new Map();
for (const [family, names] of Object.entries(FAMILIES)) {
  for (const name of names) BY_NAME.set(name, family);
}

const AGENT_FAMILIES: Record<string, any> = {
  spawn: 'spawn',
  list: 'check',
  peek: 'check',
  steer: 'steer',
  cancel: 'cancel',
};

const SUBSTRING_FAMILIES: [string[], string][] = [
  [['bash', 'shell', 'exec'], 'bash'],
  [['grep', 'search_doc'], 'grep'],
  [['search'], 'find'],
  [['edit', 'patch'], 'edit'],
  [['write', 'create'], 'write'],
  [['read', 'fetch_file'], 'read'],
  [['git'], 'git'],
];

function fallbackFamily(bare: any) {
  for (const [patterns, fam] of SUBSTRING_FAMILIES) {
    if (patterns.some((p: any) => bare.includes(p))) return fam;
  }
  return 'other';
}

export function bareName(name: any = '') {
  const raw = String(name ?? '').trim();
  return raw.replace(/^mcp__[a-z0-9_-]+__/i, '').replace(/^wick_+/i, '') || raw;
}


export function family(name: any = '', input: any = '') {
  const bare = bareName(name).toLowerCase();
  if (bare === 'agents') {
    const { json } = toolInput(input);
    const action = String(json?.action ?? '').trim().toLowerCase();
    return AGENT_FAMILIES[action] ?? 'check';
  }
  return BY_NAME.get(bare) ?? fallbackFamily(bare);
}

function toolInput(input: any = '') {
  const text = String(input ?? '').trim();
  if (!text) return { json: null, raw: '' };
  try {
    const value = JSON.parse(text);
    if (!value || typeof value !== 'object') return { json: null, raw: text };
    const inner =
      value.arguments && typeof value.arguments === 'object' && !Array.isArray(value.arguments)
        ? { ...value.arguments, ...value }
        : value.Arguments && typeof value.Arguments === 'object' && !Array.isArray(value.Arguments)
          ? { ...value.Arguments, ...value }
          : value;
    return { json: inner, raw: text };
  } catch {
    return { json: null, raw: text };
  }
}

const pick = (obj: any, keys: any) => {
  for (const key of keys) {
    const value = obj?.[key];
    if (value !== undefined && value !== null && value !== '') return value;
  }
  return '';
};

const firstLine = (text: any, max: any = 80) => {
  const line = String(text ?? '').trim().split('\n')[0] ?? '';
  return line.length > max ? `${line.slice(0, max - 1)}…` : line;
};

function primarySpawn(json: any) {
  const agents = Array.isArray(json.agents) ? json.agents : [];
  if (agents.length) {
    const first =
      pick(agents[0], ['name', 'description', 'label']) ||
      firstLine(pick(agents[0], ['prompt']), 60);
    return agents.length > 1 ? `${first} +${agents.length - 1}` : first;
  }
  return pick(json, ['name', 'description', 'label']) || firstLine(pick(json, ['prompt']), 60);
}


function patchPath(json: any): string {
  for (const key of ['input', 'patch', 'text']) {
    const header = /^\s*\[([^\]#]+)(?:#[0-9A-Fa-f]+)?\]/.exec(String(json?.[key] ?? ''));
    if (header) return header[1].trim();
  }
  return '';
}

const PRIMARY_HANDLERS: Record<string, any> = {
  bash: (json: any) => firstLine(pick(json, ['command', 'cmd', 'script']), 240),
  read: (json: any) => pick(json, ['path', 'file_path', 'filePath', 'pattern', 'glob']),
  edit: (json: any) => pick(json, ['path', 'file_path', 'filePath']) || patchPath(json),
  write: (json: any) => pick(json, ['path', 'file_path', 'filePath']),
  grep: (json: any) => pick(json, ['pattern', 'regex', 'query']),
  find: (json: any) => firstLine(pick(json, ['query', 'pattern']), 70),
  git: (json: any) => {
    const args = pick(json, ['args', 'arguments', 'command']);
    return args ? `git ${String(args).trim()}` : 'git';
  },
  websearch: (json: any) => firstLine(pick(json, ['query', 'q']), 70),
  fetch: (json: any) => firstLine(pick(json, ['url', 'href']), 70),
  spawn: primarySpawn,
  background: (json: any) =>
    pick(json, ['command']) ||
    pick(json, ['id', 'session_id', 'sessionId', 'pane', 'target']) ||
    pick(json, ['action']),
  steer: (json: any) => pick(json, ['id', 'session_id', 'sessionId', 'pane', 'target']) || pick(json, ['action']),
  stop: (json: any) => pick(json, ['id', 'session_id', 'sessionId']),
  cancel: (json: any) => pick(json, ['id', 'session_id', 'sessionId', 'pane', 'target']) || pick(json, ['action']),
  check: (json: any) => pick(json, ['id', 'session_id', 'sessionId', 'pane', 'target']) || pick(json, ['action']),
  retry: (json: any) => (json.id !== undefined ? `#${json.id}` : ''),
  submit: (json: any) => firstLine(pick(json, ['summary', 'status', 'report']), 70),
  execute: (json: any) => firstLine(pick(json, ['desc', 'description', 'intent']) || pick(json, ['code']), 70),
  compress: (json: any, raw: any) => pick(json, ['summary', 'range', 'blockId']) || json.toolAction || firstLine(raw),
  decompress: (json: any, raw: any) => {
    const id = pick(json, ['blockId', 'block_id']);
    return id ? `block ${id}` : json.toolAction || firstLine(raw);
  },
};

export function parseMcpName(name: any = '') {
  const m = /^(?:mcp__([a-z0-9_-]+)__|mcp_([a-z0-9_-]+?)_)(.+)$/i.exec(String(name));
  return m ? { server: m[1] || m[2], tool: m[3] } : null;
}

export function primaryArg(name: any = '', input: any = '') {
  const fam = family(name, input);
  const { json, raw } = toolInput(input);
  if (!json) return firstLine(raw);
  const mcp = parseMcpName(name);
  if (json.toolAction && mcp && mcp.server !== 'el') return json.toolAction;
  const handler = PRIMARY_HANDLERS[fam];
  if (handler) return handler(json, raw);
  if (json.toolAction) return json.toolAction;
  return firstLine(
    pick(json, ['path', 'command', 'query', 'pattern', 'name', 'url', 'text']) || raw,
    70,
  );
}

export function executeCode(input: any = '') {
  const { json } = toolInput(input);
  if (!json) return '';
  const code = json.code ?? json.arguments?.code;
  return typeof code === 'string' ? code : '';
}

