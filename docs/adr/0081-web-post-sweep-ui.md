# Web UI conventions beyond ADRs 0067-0074

Consolidates post-`07c6c74` UI rules previously documented inline in `web/src/`:

- **SSE & feed (`feed.ts`, `types.ts`, `workFold.ts`):** `SessionEvent` and `GET /api/sessions/{id}/history` stay hand-typed in `types.ts` (excluded from OpenAPI generation); `feed.ts` normalizes tool names across MCP prefixes and extracts output across plain strings, `{ text, content[] }`, and content-block arrays; retry notices replace prior attempts in place; snapshots populate status and usage without adding feed rows; `workFold.ts` groups contiguous assistant work cleanly.
- **Context & usage (`contextBreakdown.ts`, `contextMeter.ts`, `cache.ts`):** Context meter percent caps at 100%, shifts tone at 70%/90%, applies model window changes immediately before the next usage response arrives, and displays weighted cache hit rates (`-` when empty, `<1%` for traces).
- **Shell, composer & controls (`SessionList.svelte`, `Sidebar.svelte`, `McpTools.svelte`, `Composer.svelte`, `buildPoll.ts`, `notify.ts`):** Sidebar hides on narrow viewports where Projects list Sessions; build polling suspends when hidden; audio alerts unlock `AudioContext` from trusted gestures; `McpTools` bumps key on failed saves to revert toggle state; `Composer` saves non-image attachments directly via daemon.

Modules: `web/src/lib/`, `web/src/lib/components/`, `web/vite.config.ts`
