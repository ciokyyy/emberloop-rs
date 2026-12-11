# MCP servers and Craft apps

Extra MCP servers reach a Session through the `execute` tool, never as separate tools. A server named `photocraft` answers `tools.call("photocraft.<tool>", ...)` inside `execute`. A server can be global, or gated so that only the Projects that switch it on see it. The Craft apps (`photocraft`, `deckcraft` and the rest of `scripts/verify-craft.tsv`) and FigCraft use the gate.

## The mcp.json entry

Edit `<config-root>/mcp.json` (default `~/.config/emberloop-rs/mcp.json`; `--config-root` moves it). Each entry gives exactly one of `command` (a local stdio process) or `url` (a remote server):

```json
{
  "mcpServers": {
    "docs": { "url": "https://mcp.example.com/mcp", "headers": { "Authorization": "Bearer <token>" } },
    "legacy": { "url": "https://old.example.com/sse", "transport": "sse" },
    "photocraft": { "command": "photocraft-cli", "gated": true }
  }
}
```

- `url` speaks Streamable HTTP; `"transport": "sse"` selects the legacy HTTP+SSE protocol. `headers` are sent on every request. A `url` entry takes no `args`.
- Optional on any entry: `include` and `exclude` (tool names), `enabled`, `summary`, `project`, `scope`, `persistent`.
- `"scope"`: `root` (the default) shares one server process per Project root, `global` shares it across roots, and `session` keeps it to this Session's own tool process. `"persistent": true` keeps a shared server running instead of stopping it once idle. `scope: global` is unrelated to `gated`: it says where the process runs, not whether the Session sees the server. A `session`-scope server stops with the Session's tool process.
- `"gated": true` hides the server unless the Session's Project lists an enabled tool with the same name. An entry without `gated` is global.
- A server starts on its first call, not when the Session opens. Its tool list comes from `<config-root>/mcp-cache/<server>.json`, written by the last connect; a restart keeps that list, and `rm` of the file refreshes it. A server whose first listing is still running after 1.5 s shows in `tools.servers()` as `server <name> is starting; run this call again`, and a bare tool name raises that message; `tools.call("<server>.<tool>", ...)` starts it at once. Call it from `execute`:

```python
print(tools.call("docs.search", query="rate limits"))
```

## Where a server runs

A `root` or `global` server runs inside the daemon's MCP host, so two Sessions on one Project share one process; the daemon stops it after ten idle minutes unless `persistent` is set, and a `session` server belongs to its Session's tool process. The tool process reaches the host over `POST /api/sessions/<id>/mcp/list` and `/mcp/call`, which trust only the Session id in the path, the same trust model as the rest of the API. Any local process that knows a Session id can call the servers that Session's Project enables, and a daemon bound to a non-loopback host exposes those servers to the network, so keep the default loopback bind unless you mean it.

## Switch a gated server on for a Project

Open the Project's MCP tools tab (`/p/<id>/project/mcp`) and flip the server's `Switch`. `GET /api/mcp/servers?project=<id>` is the same list the tab shows: every enabled `mcp.json` entry as `{name, kind, summary, scope, gated, enabled, command, args, url, headers, can_login, logged_in}`, where `scope` is `project` for a gated server and `global` otherwise, and `enabled` is that Project's setting (a global server is always enabled). The same thing over HTTP, with the daemon at its default port:

```sh
curl -X PATCH http://127.0.0.1:3000/api/projects/<id> \
  -H 'content-type: application/json' \
  -d '{"tools":[{"name":"photocraft","url":"","enabled":true}]}'
```

`tools` replaces the whole list; omit it to keep the list, send `[]` to clear it. A name must match an `mcp.json` entry to do anything. At most 32 tools, unique names, `url` empty or `http(s)://`. A bad list answers 400 with a message starting `project tools:`.

## Add, edit or remove a server

The MCP tools tab has an **Add MCP server** button; every row also has edit and remove icons. The dialog takes a stdio server (`Command` and `Arguments`) or an HTTP one (`URL` and `Headers`, one `Key: value` per line), and **Available to** decides the scope: *This project only* writes `"gated": true` and adds the name to the Project's `tools`, *All projects* writes `"gated": false`. **Test connection** starts the entry without saving it and prints the tool count or the error.

- `POST /api/mcp/servers` with `{name, command, args}` or `{name, url, headers}`, plus `gated` and `project`: 201; 400 for a bad name or an entry with both transports or neither; 409 when the name exists.
- `PATCH /api/mcp/servers/{name}` changes the entry in place; unknown keys already in the stored entry survive.
- `DELETE /api/mcp/servers/{name}` answers 204, or 404 for an unknown name.
- `POST /api/mcp/servers/test` with the same body answers `{tools: [...], error: null}` or `{tools: [], error: "..."}`.

Every change rewrites `mcp.json` atomically (a temp file, then a rename), so a crash never leaves half a file, and drops the running server and its `mcp-cache/<server>.json`. The daemon's figcraft entry is written the same way.

## Log in to an OAuth server

A `url` entry whose server asks for OAuth can log in from the MCP tools tab, so no token is pasted and it refreshes without you. The daemon runs the OAuth 2.1 authorization-code flow with PKCE and dynamic client registration, so no client id is needed.

1. In Settings, set **Base URL** to the address your browser reaches the daemon at, such as `https://agent.example.com`. The redirect is `<Base URL>/api/mcp/oauth/callback`. Use `https`: providers usually refuse an `http` redirect address. Emberloop never publishes that address itself; run `tailscale serve` or your own proxy for it. With no Base URL, Log in answers 409 `Set Base URL in Settings before logging in to an MCP server.`
2. Add the server with a `url` and no `Authorization` header, then press **Log in** on its row. A tab opens on the provider's consent page. After you approve, the browser lands on the callback page and the row shows **Log out**.
3. Call the server as usual. An expired token is refreshed on the next connection. **Log out** deletes the tokens.

Notes:

- Tokens sit in `<config-root>/mcp-auth/<server>.json`, mode 0600, never in `mcp.json` and never in an API answer. A backup of the config root carries them. Changing an entry's `url` or removing the entry deletes its tokens.
- If the provider revokes the login, the next call raises `mcp server "<name>": login required; open the MCP tools tab and press Log in` and the row shows **Log in** again. A provider that issues no refresh token needs a new login at each expiry.
- Only a Streamable HTTP `url` entry can log in. An entry with an `Authorization` header shows no button (the header wins; remove it to log in), and `"transport": "sse"` entries cannot. `GET /api/mcp/servers` reports this as `can_login` and `logged_in`. **Test connection** does not use stored tokens, so it shows the server's raw 401.
- Use the default `root` scope for these servers. A `session`-scope server runs in its own process and could refresh the same file at the same moment as the daemon; a provider that rotates refresh tokens may then ask for a new login.
- A login lives in daemon memory for ten minutes: at most 16 at once, one per server. Restarting the daemon voids them.
- The MCP server's host must not resolve to a private address (rmcp's SSRF guard refuses it); a literal address such as `http://100.64.0.7/mcp` is allowed.
- `/api` has no authentication (see the README warning). Anyone who reaches your Base URL can start a login, approve it with their own account and bind their tokens to a server name, so keep Base URL tailnet-only.
- Routes: `POST /api/mcp/servers/{name}/login` answers `{url}` (400 for an entry that cannot log in, 404 unknown, 409 no Base URL, 502 when the provider refuses discovery or registration); `DELETE` of the same path answers 204 and is idempotent; `GET /api/mcp/oauth/callback` is the redirect the browser follows and answers an HTML page.

## Craft apps

The daemon adds a gated entry to `mcp.json` for every Craft app and for `figcraft` when none exists. The app's CLI must be on the daemon's `PATH`. `figcraft` is always `session`-scoped, whatever its entry says, because its live document pump assumes one connection. `scripts/verify-craft [app...]` checks that an app's CLI lists a tool and its web bundle loads.

`GET /api/craft` lists the apps for the Craft apps card on the Project page's MCP tools tab: `[{name, label, summary, url, web, installed}]`.

- `url` is the app's page on getartcraft.com.
- `web` is the app's own editor at `/craft/<app>/` on the daemon, or empty when its bundle is not installed.
- `installed` says whether the app's CLI is on `PATH`.

The app's row links to `web` when set, and to `url` otherwise. To install the editors, run `scripts/install-craft-web [app...]`. It unpacks each app's release web bundle under `/usr/local/share/craft`; `EMBERLOOP_CRAFT_WEB` changes that directory for the script and the daemon.
