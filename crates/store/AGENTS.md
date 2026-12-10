# AGENTS.md — crates/store

## Reviewer subagents

`sessions::ReviewerAssignment` is optional Session metadata: parent, role, current ticket path (`#[serde(default)]`) and captured starting point (`#[serde(default)]`). It persists subagent identity across reports, ticket changes and restarts; older Session files remain readable without it.


## Purpose

Filesystem persistence and storage layer:
- `DataRoot`: manages layout `<data_root>/projects.json`, `<data_root>/archive.db`, `<data_root>/models/catalogue.json`, and `<data_root>/sessions/<id>/{meta.json (carries `resumeToken`), events/NNNNNN.jsonl, events/index.json, splices.jsonl, images/, spill/, exec/}`
- `ProjectsStore`: atomic JSON store for Projects (`{id, name, root, tools: [{name, url, enabled}]}`). `insert` and `update` validate tools (at most 32, lowercase names, unique, empty or http(s) url) and answer `ProjectStoreError::Invalid`; `update` treats `None` as keep and `Some(vec![])` as clear. `Project::enabled_tools` is the one derivation of a Project's gate: the enabled tool names in file order, which `SessionLaunch` feeds to both the harness wiring and the Toolbox.
- `SessionsStore`: atomic metadata store for Sessions (`{id, project_id, title, model, promptHashes, lastUsedAt, archivedAt, restoredAt, state, ...}`)
- `EventLog`: segmented append-only log with a sidecar segment/turn index, bounded live ring and tail reads. `session_event_lines(root, session_id)` returns every event line of one Session from the live `events/*.jsonl` files in name order, or from `archive.db` (then a legacy `events.zstd`) when the live files hold nothing; `crates/api` status and the digest read through it, so both see an archived Session the same way
- `EventCoalescer` and `CoalescedWriter`: assistant-text buffer and one-event writes
- `ArchivalSweeper`: active -> archived -> restored lifecycle over `ArchiveDb`, the one SQLite file `<data_root>/archive.db` (`DataRoot::archive_db_file`) with `search` and `tool_stats` for retros
- `tool_keys`: the JSON file Settings writes tool keys into (`{ "BRAVE_API_KEY": "…" }`); `NAMES`/`variable` map the three Settings names to their stored names, `set` stores or removes one key, files are written atomically with 0600 because they hold keys.

## Event log

Segments rotate at 4 MiB. `events/index.json` records each segment and each Prompt
turn's segment plus byte offset; append rewrites it only on rotation or a turn
start. `open` reads the sidecar and the last segment, never older events. `tail`
reads newest segments until the window of N blocks is filled (`blocks.rs`: a chunk run, a whole tool call, or a prompt/notice/error is one block; a window never cuts a tool from its start). `latest(kind)` returns the newest event of one kind (ring first, then segments newest-first), for the open snapshot. `kind_tail(kind, n)` returns the newest n events of one kind, oldest first, stopping once n are found (the usage route). The in-memory ring keeps the
last 200 events; replay of anything older reads files. `SessionsStore::load` and
`list` read only `meta.json`.

## Archival

`ArchivalConfig` defaults to a 1-hour sweep, 12 idle hours before archiving and a
24-hour restore grace. `sweep_at` copies `events/*`, `splices.jsonl` and `spill/**`
into `archive.db` (`archive_db.rs`: zstd level 7 blobs deduplicated by sha256, a
`file` manifest per Session, one `evt` row per event except chunks, FTS5 `evt_fts`),
reads each file back, and only then removes the hot files, `events/`, `exec/` and
`seen/`. A restore writes the files back, keeps the database copy and records
`restoredAt` and `restoredSeq`. The next sweep after the grace either drops the
file copies of a resumed Session (event rows stay) or removes the hot copy of a viewed
one. An archived Session's leftover hot `spill/` or `splices.jsonl` moves in at the next
sweep. A pre-database `events.zstd` is imported once and deleted. `EventLog::with_index`
mirrors every append into the database, best effort. Blocking SQLite and file work runs
on `spawn_blocking`.

## Generated titles

`SessionsStore::set_generated_title` holds the metadata lock through atomic persistence and commits only when the current title is empty or `New Session`. Missing or manually renamed Sessions return `None`. `save` serializes writes and preserves an existing title when stale metadata still has a default title; explicit title resets use `update_title`.
