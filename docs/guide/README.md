# Usage guides

One page per feature, for agents and users in other projects. A page says what the feature is, how to use it, and gives one working example. Contributor notes live in `docs/architecture.md`.

- [MCP servers and Craft apps](mcp-servers.md): add a server to `mcp.json`, gate it per Project, let a server start on its first call from a cached tool list, open a Craft app's editor.
- [Build status](build-status.md): link a Session to a ticket spec, read the Session list sub-line and the spec page, write ticket frontmatter the daemon understands.
- [Refreshing the model list](model-refresh.md): press Refresh models to pull pi.dev's newest official model catalogue into pi.
- [Project page](project-page.md): use the Project screen: Sessions list, tabs, skills and the Settings menu.
- [Rules](rules.md): write standing instructions for a Project, watch the 8 KiB cap and byte counter, and know when they reach a turn.
- [Execute-only mode](execute-only.md): declare only `execute` to the model and call every other tool as `tools.<name>(...)`, switched by `EL_EXECUTE_ONLY=1` in a Project's Env tab.
- [Reading URLs](read-urls.md): how `read` fetches a page (site handlers, user-agent rotation, Firecrawl, Parallel, Jina) and which Settings keys it uses.
- [grep runs as rg](grep-as-rg.md): `bash` rewrites a plain `grep` to `rg` when an `rg` binary exists, which patterns it translates, and what stays grep.
- [Session archive](session-archive.md): idle Sessions move into `archive.db`; search compressions, tool outputs and errors with SQL; what is kept and what is not.
- [Quota line](quota-line.md): read a subscription model's 5-hour and weekly quota in a thin line under the Session header.
