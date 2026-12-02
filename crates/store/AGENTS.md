# AGENTS.md — crates/store

## Reviewer subagents

`sessions::ReviewerAssignment` is optional Session metadata: parent, role, current ticket path (`#[serde(default)]`) and captured starting point (`#[serde(default)]`). It persists subagent identity across reports, ticket changes and restarts; older Session files remain readable without it.


## Purpose

Filesystem persistence and storage layer:
- `DataRoot`: manages layout `<data_root>/projects.json`, `<data_root>/blobs/<sha256>`, `<data_root>/models/catalogue.json`, and `<data_root>/sessions/<id>/{meta.json (carries `resumeToken`), events/NNNNNN.jsonl, events/index.json, events.zstd, splices.jsonl, images/, spill/, exec/}`
- `ProjectsStore`: atomic JSON store for Projects (`{id, name, root, tools: [{name, url, enabled}]}`). `insert` and `update` validate tools (at most 32, lowercase names, unique, empty or http(s) url) and answer `ProjectStoreError::Invalid`; `update` treats `None` as keep and `Some(vec![])` as clear. `Project::enabled_tools` is the one derivation of a Project's gate: the enabled tool names in file order, which `SessionLaunch` feeds to both the harness wiring and the Toolbox.
- `SessionsStore`: atomic metadata store for Sessions (`{id, project_id, title, model, promptHashes, lastUsedAt, archivedAt, restoredAt, state, ...}`)
- `EventLog`: segmented append-only log with a sidecar segment/turn index, bounded live ring and tail reads. `session_event_lines(root, session_id)` returns every event line of one Session from the live `events/*.jsonl` files in name order, or from `events.zstd` when the live files hold nothing; `crates/api` status and the digest read through it, so both see an archived Session the same way
- `BlobStore`: content-addressed blobs, one file per sha256
- `EventCoalescer` and `CoalescedWriter`: assistant-text buffer and one-event writes
- `ArchivalSweeper`: active -> archived -> restored lifecycle
- `tool_keys`: the JSON file Settings writes tool keys into (`{ "BRAVE_API_KEY": "…" }`); `NAMES`/`variable` map the three Settings names to their stored names, `set` stores or removes one key, files are written atomically with 0600 because they hold keys.

## Event log

Segments rotate at 4 MiB. `events/index.json` records each segment and each Prompt
turn's segment plus byte offset; append rewrites it only on rotation or a turn
start. `open` reads the sidecar and the last segment, never older events. `tail`
reads newest segments until the window of N blocks is filled (`blocks.rs`: a chunk run, a whole tool call, or a prompt/notice/error is one block; a window never cuts a tool from its start). `latest(kind)` returns the newest event of one kind (ring first, then segments newest-first), for the open snapshot. `kind_tail(kind, n)` returns the newest n events of one kind, oldest first, stopping once n are found (the usage route). The in-memory ring keeps the
last 200 events; replay of anything older reads files. `SessionsStore::load` and
`list` read only `meta.json`.

## Archival

`ArchivalConfig` defaults to a 24-hour sweep, 3 idle days before archiving and a
24-hour restore grace. `sweep_at` compresses `.jsonl` segments and `index.json`
into `events.zstd` (zstd level 19, long-distance matching), verifies the decompressed
bytes, renames the temp archive and only then removes the hot directory and `exec/`. A
restore decompresses into `events/`, keeps the archive and records `restoredAt`
and `restoredSeq`. The next sweep after the grace either deletes the stale
archive for a resumed Session or removes the hot copy and `exec/` for a viewed one.

## Generated titles

`SessionsStore::set_generated_title` holds the metadata lock through atomic persistence and commits only when the current title is empty or `New Session`. Missing or manually renamed Sessions return `None`. `save` serializes writes and preserves an existing title when stale metadata still has a default title; explicit title resets use `update_title`.
