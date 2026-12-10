# Session archive

Idle Sessions leave the disk as scattered files and move into one SQLite file, `<data_root>/archive.db`. The same file indexes every Session's events, so you can search them and retros can analyse how agents summarise and which tools fail.

## What moves

A Session idle for 12 hours (`archive_after_hours`) is archived at the next hourly sweep. Its `events/`, `splices.jsonl` and `spill/` are stored as zstd blobs (identical bytes are stored once), each read back and compared before the hot file is deleted. `exec/` and `seen/` are deleted, not stored: a restart after 12 hours shows the agent fresh files anyway. `meta.json`, `images/`, `digest/` and `agent-work/` stay on disk.

Opening an archived Session writes its files back. After 24 hours a Session that got no new prompt goes cold again; one that did is archived again after 12 idle hours.

## What is searchable

Every event except assistant and thinking chunks gets one row in table `evt`, written as the event happens (live Sessions too): prompts, steers, compressions (the summary text), notices, errors, status, usage and finished tool calls (input prefix, output prefix, `status`, `in_len`, `out_len`). Full text sits in the blobs: `file` maps `(session_id, name)` to a blob.

## Example

Find compressions and tool errors with any SQLite client (the `sqlite3` CLI may not be installed; Python's `sqlite3` module works):

```python
import sqlite3
db = sqlite3.connect("file:/root/.local/share/emberloop-rs/archive.db?mode=ro", uri=True)
print(db.execute("""
  SELECT e.session_id, e.seq, snippet(evt_fts, 0, '[', ']', '...', 12)
  FROM evt_fts JOIN evt e ON e.id = evt_fts.rowid
  WHERE evt_fts MATCH 'migration' AND e.kind = 'compression' ORDER BY rank LIMIT 5""").fetchall())
print(db.execute("""
  SELECT tool, COUNT(*), SUM(status = 'error') FROM evt
  WHERE kind = 'tool_finished' GROUP BY tool ORDER BY 2 DESC""").fetchall())
```

Open it read-only: the daemon writes to it (WAL mode).

## Limits

- Only the first 2 KiB of a tool output and 512 bytes of its input are indexed; the whole event is in the `events/*.jsonl` blob.
- A background job still writing into `spill/` when its Session is archived loses what it writes after the copy.
- The first sweep after an upgrade imports every old `events.zstd`; expect a few minutes for hundreds of Sessions.
