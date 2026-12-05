use std::path::Path;

use crate::{ToolError, ToolResult, Toolbox};

type Renderer = fn(&Toolbox) -> String;

const TOPICS: &[(&str, &str, Renderer)] = &[
    (
        "mcp",
        "MCP server configuration (`mcp.json`) and `execute` bridge usage",
        render_mcp,
    ),
    (
        "config",
        "Active paths, `settings.json`, `env`, `tool_keys`, `prompts`, and `skills` conventions",
        render_config,
    ),
];

#[derive(Debug, PartialEq, Eq)]
pub enum DocsTarget<'a> {
    Index,
    Topic(&'a str),
}

pub fn parse_target(raw: &str) -> Option<DocsTarget<'_>> {
    let rest = raw.trim().strip_prefix("el://docs")?;
    if rest.is_empty() {
        return Some(DocsTarget::Index);
    }
    let rest = rest.strip_prefix('/')?.trim_matches('/');
    if rest.is_empty() {
        return Some(DocsTarget::Index);
    }
    Some(DocsTarget::Topic(rest))
}

pub fn read(toolbox: &Toolbox, target: DocsTarget<'_>) -> ToolResult<String> {
    let unknown = match target {
        DocsTarget::Index => return Ok(render_index()),
        DocsTarget::Topic(name) => name,
    };
    match TOPICS.iter().find(|(name, _, _)| *name == unknown) {
        Some((_, _, render)) => Ok(render(toolbox)),
        None => {
            let valid = TOPICS
                .iter()
                .map(|(name, _, _)| *name)
                .collect::<Vec<_>>()
                .join(", ");
            Err(ToolError::msg(format!(
                "unknown documentation topic {unknown:?}; valid topics: {valid}"
            )))
        }
    }
}

fn render_index() -> String {
    let mut out = String::from(
        "# Emberloop Documentation Topics\n\nRead a topic with `read(path=\"el://docs/<topic>\")`:\n\n",
    );
    for (idx, (name, summary, _)) in TOPICS.iter().enumerate() {
        out.push_str(&format!("{}. `{name}` — {summary}\n", idx + 1));
    }
    out
}

fn display_path(path: Option<&Path>) -> String {
    path.map_or_else(
        || "(not configured)".to_string(),
        |p| p.display().to_string(),
    )
}

fn render_mcp(toolbox: &Toolbox) -> String {
    let mcp_file = display_path(toolbox.config.mcp_file.as_deref());
    let root = toolbox.root().display();
    format!(
        r#"# MCP Server Configuration (`mcp.json`)

- Active `mcp.json`: `{mcp_file}`
- Active Project root: `{root}`

## File format

`mcp.json` uses a Claude-compatible `mcpServers` object. An entry gives exactly one of `command` (a stdio child process) or `url` (a remote Streamable HTTP or legacy SSE endpoint). Nothing starts when the Session opens: a server's tools are listed from `<config root>/mcp-cache/<server>.json`, the list its last connect answered with, and the server itself starts on its first call. Delete that file to make the next listing connect again. A server whose `scope` is `root` (the default) or `global` runs in the daemon's shared MCP host: one process per Project root, or one for every root with `global`, stopped after 10 idle minutes; a `session` server runs in the Session's own tool process, in its own process group, and terminates when that process stops.

```json
{{
  "mcpServers": {{
    "graph": {{
      "command": "npx",
      "args": ["-y", "codebase-memory-mcp@0.12.1"],
      "env": {{
        "CBM_CACHE_DIR": "/path/to/cache"
      }},
      "include": ["search_graph", "trace_path"],
      "exclude": [],
      "enabled": true,
      "summary": "Codebase knowledge graph",
      "project": "optional-override",
      "setup": [["binary", "--init"]]
    }}
  }}
}}
```

### Supported entry fields

- `command` (string): executable to launch via stdio; give exactly one of `command` or `url`.
- `url` (string): remote endpoint instead of `command`; takes no `args` or `setup`.
- `transport` (`"http"` or `"sse"`, default `"http"`): protocol for a `url` entry.
- `headers` (object): request headers for a `url` entry, sent on every request.
- `args` (string[]): command-line arguments.
- `env` (object): additional environment variables for that server process only.
- `include` (string[]): optional tool allowlist (empty = all server tools).
- `exclude` (string[]): optional tool denylist applied after `include`.
- `enabled` (bool, default `true`): set `false` to skip connecting the server.
- `summary` (string): description returned by `tools.servers()` inside `execute`.
- `project` (string): optional project name override for the `graph` server.
- `setup` (string[][]): argv commands run once per `CBM_CACHE_DIR` before first start.
- `gated` (bool, default `false`): hide the server unless the Session's Project enables a tool with the server's name.
- `scope` (`"root"`, `"global"` or `"session"`, default `"root"`): where a shared server process runs; `global` there says where the process runs, not whether the server is gated.
- `persistent` (bool, default `false`): keep a shared server running instead of stopping it once idle.

## Using MCP tools from `execute`

MCP servers are never exposed as top-level harness tools; call them inside `execute`:

- `tools.call("<server>.<tool>", **kwargs)`
- `tools.<tool>(**kwargs)` works as a bare alias when only one server defines `<tool>`
- `tools.servers()` lists every enabled server and its summary; one whose first listing is still running shows `server <name> is starting; run this call again`, and an unresolved bare name raises `tools not listed yet:` with that message
"#
    )
}

fn render_config(toolbox: &Toolbox) -> String {
    let mcp_file = display_path(toolbox.config.mcp_file.as_deref());
    let env_file = display_path(toolbox.config.env_file.as_deref());
    let tool_keys_file = display_path(toolbox.config.tool_keys_file.as_deref());
    let prompts_dir = display_path(toolbox.prompts_dir());
    let global_skills = display_path(toolbox.global_skills());
    let project_skills = toolbox.root().join(".agents").join("skills");

    format!(
        r#"# Active Emberloop Configuration

## Active paths (non-secret)

- `mcp.json`: `{mcp_file}`
- Runtime `env`: `{env_file}` (also exported in shells as `$EMBERLOOP_ENV_FILE`)
- `tool_keys` file: `{tool_keys_file}` (path only; contents are never read or exposed here)
- `prompts` directory: `{prompts_dir}`
- Global `skills` root: `{global_skills}`
- Project `skills` root: `{}`

## Conventions

### `settings.json`

Stored at `<data root>/settings.json` beside the `sessions/` directory and `projects.json`; a save rewrites the whole file. Keys (snake_case) include `default_model`, `title_generation`, `title_model`, `spec_reviewer` and `standards_reviewer` (fallback ladders), `subagent_tiers` and `goldfish_tiers` (`smol`, `mid`, `top`, one fallback ladder each; an empty `goldfish_tiers` ladder inherits the matching `subagent_tiers` one), `proxy_compression`, the compression thresholds `max_context_limit`, `min_pressure_benefit_tokens`, `emergency_threshold_percent`, `preserve_recent_messages`, `protected_tools`, `inject_tool`, `inject_nudge`, `tier2_trigger` and `tier3_trigger`, `ctx_spill_enabled`, and the `todo_*` toggles.

### Runtime `env`

Shell script sourced before every `bash` and `execute` command, including `background: true`. Use it for `PATH` additions and non-secret tool environment variables so updates apply on the next call without restarting the daemon. Do not store API keys here.

### `tool_keys`

The `tool_keys` file (`tool-keys.json` by default) is a JSON object mapping key names such as `BRAVE_API_KEY`, `EXA_API_KEY` or `JINA_API_KEY` to secrets. `Toolbox::tool_key` reads it on demand for `websearch` and URL fetches. These docs expose only the file path and never read its contents or environment secret values.

### `prompts`

Prompt overrides live in `<prompts dir>/<id>.md`. A Session pins the prompt text it renders when it starts, so editing an override affects Sessions started afterwards, never a running one.

### `skills`

Skills are folders containing `SKILL.md` with YAML frontmatter (`name`, `description`, optional `metadata.origin`). A project skill under `<project>/.agents/skills` wins over a global skill of the same name.

#### Grouping skills into modules

Skills stay flat, one folder per skill, in each skills root. Grouping lives in a separate `skill-modules.json` in that root (global and `<project>/.agents/skills`):

```json
{{"media": {{"about": "audio, video, image tasks", "skills": ["name-a", "name-b"]}}}}
```

- A module named in both roots merges: `about` from the project file, members are the union. A skill belongs to at most one module, first one wins.
- A mapped name with no skill is skipped with a warning. A missing file means no modules; a malformed one means no modules plus a warning. Unmapped skills stay in the always-on catalog, so keep the three to five most used skills unmapped.
- When you install or create a skill, assign it to an existing module or create one by editing `skill-modules.json` at its disk path; `write` of a new `el://skills/<root>/<name>/SKILL.md` leaves the skill ungrouped.
- A module `about` must be a sharp "use when" trigger: it is what tells the model when to load the module. List the module's skills with `skill_search "<module>"`.
- The catalog is frozen per Session, so mapping changes apply to new Sessions only. Mapping is by name, so updating or reinstalling a skill never needs re-mapping.
"#,
        project_skills.display()
    )
}
