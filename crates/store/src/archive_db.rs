use emberloop_core::events::SessionEvent;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

const ZSTD_LEVEL: i32 = 7;
const BIG_TEXT: usize = 64 * 1024;
const OUTPUT_TEXT: usize = 2 * 1024;
const INPUT_TEXT: usize = 512;
const DATA_TEXT: usize = 4 * 1024;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS blob(hash TEXT PRIMARY KEY, raw INTEGER NOT NULL, data BLOB NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS file(
    session_id TEXT NOT NULL, name TEXT NOT NULL, hash TEXT NOT NULL,
    PRIMARY KEY(session_id, name)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS file_hash ON file(hash);
CREATE TABLE IF NOT EXISTS evt(
    id INTEGER PRIMARY KEY, session_id TEXT NOT NULL, seq INTEGER NOT NULL, at INTEGER NOT NULL,
    kind TEXT NOT NULL, tool TEXT, status TEXT, in_len INTEGER, out_len INTEGER,
    text TEXT, data TEXT, UNIQUE(session_id, seq));
CREATE VIRTUAL TABLE IF NOT EXISTS evt_fts USING fts5(text, content='evt', content_rowid='id');
CREATE TRIGGER IF NOT EXISTS evt_ai AFTER INSERT ON evt WHEN new.text IS NOT NULL BEGIN
    INSERT INTO evt_fts(rowid, text) VALUES (new.id, new.text);
END;
CREATE TRIGGER IF NOT EXISTS evt_ad AFTER DELETE ON evt WHEN old.text IS NOT NULL BEGIN
    INSERT INTO evt_fts(evt_fts, rowid, text) VALUES ('delete', old.id, old.text);
END;";

#[derive(Debug, thiserror::Error)]
pub enum ArchiveDbError {
    #[error("archive database: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("archive blob: {0}")]
    Io(#[from] std::io::Error),
    #[error("archive database lock poisoned")]
    Poisoned,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub session_id: String,
    pub seq: u64,
    pub kind: String,
    pub snippet: String,
}

pub struct ArchiveDb {
    conn: Mutex<Connection>,
}

impl ArchiveDb {
    pub fn open(path: &Path) -> Result<Self, ArchiveDbError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn conn(&self) -> Result<MutexGuard<'_, Connection>, ArchiveDbError> {
        self.conn.lock().map_err(|_| ArchiveDbError::Poisoned)
    }

    pub fn put_file(&self, session: &str, name: &str, bytes: &[u8]) -> Result<(), ArchiveDbError> {
        let hash = hex::encode(Sha256::digest(bytes));
        let known = self
            .conn()?
            .query_row("SELECT 1 FROM blob WHERE hash = ?1", [&hash], |_| Ok(()))
            .optional()?
            .is_some();
        let packed = if known {
            None
        } else {
            Some(zstd::bulk::compress(bytes, ZSTD_LEVEL)?)
        };
        let conn = self.conn()?;
        if let Some(packed) = packed {
            conn.execute(
                "INSERT OR IGNORE INTO blob VALUES (?1, ?2, ?3)",
                params![hash, bytes.len() as i64, packed],
            )?;
        }
        conn.execute(
            "INSERT INTO file VALUES (?1, ?2, ?3)
             ON CONFLICT(session_id, name) DO UPDATE SET hash = excluded.hash",
            params![session, name, hash],
        )?;
        Ok(())
    }

    pub fn get_file(&self, session: &str, name: &str) -> Result<Option<Vec<u8>>, ArchiveDbError> {
        let row: Option<(i64, Vec<u8>)> = self
            .conn()?
            .query_row(
                "SELECT blob.raw, blob.data FROM file JOIN blob USING(hash)
                 WHERE file.session_id = ?1 AND file.name = ?2",
                params![session, name],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        match row {
            Some((raw, data)) => Ok(Some(zstd::bulk::decompress(&data, raw as usize)?)),
            None => Ok(None),
        }
    }

    pub fn file_names(&self, session: &str) -> Result<Vec<String>, ArchiveDbError> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare("SELECT name FROM file WHERE session_id = ?1 ORDER BY name")?;
        let names = stmt
            .query_map([session], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(names)
    }

    pub fn has_files(&self, session: &str) -> Result<bool, ArchiveDbError> {
        Ok(self
            .conn()?
            .query_row(
                "SELECT 1 FROM file WHERE session_id = ?1 LIMIT 1",
                [session],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    pub fn blob_count(&self) -> Result<u64, ArchiveDbError> {
        let count: i64 = self
            .conn()?
            .query_row("SELECT COUNT(*) FROM blob", [], |row| row.get(0))?;
        Ok(count as u64)
    }

    pub fn forget_files(&self, session: &str) -> Result<(), ArchiveDbError> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM file WHERE session_id = ?1", [session])?;
        conn.execute(
            "DELETE FROM blob WHERE hash NOT IN (SELECT hash FROM file)",
            [],
        )?;
        Ok(())
    }

    pub fn forget_session(&self, session: &str) -> Result<(), ArchiveDbError> {
        self.forget_files(session)?;
        self.conn()?
            .execute("DELETE FROM evt WHERE session_id = ?1", [session])?;
        Ok(())
    }

    pub fn record_event(&self, event: &SessionEvent) -> Result<(), ArchiveDbError> {
        let value = serde_json::to_value(event).map_err(|error| {
            ArchiveDbError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, error))
        })?;
        insert_event(&*self.conn()?, &value)
    }

    pub fn record_lines(&self, text: &str) -> Result<(), ArchiveDbError> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        for line in text.lines() {
            if let Ok(event) = serde_json::from_str::<Value>(line) {
                insert_event(&tx, &event)?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Hit>, ArchiveDbError> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT evt.session_id, evt.seq, evt.kind, snippet(evt_fts, 0, '[', ']', '...', 16)
             FROM evt_fts JOIN evt ON evt.id = evt_fts.rowid
             WHERE evt_fts MATCH ?1 ORDER BY rank LIMIT ?2",
        )?;
        let hits = stmt
            .query_map(params![query, limit as i64], |row| {
                Ok(Hit {
                    session_id: row.get(0)?,
                    seq: row.get::<_, i64>(1)? as u64,
                    kind: row.get(2)?,
                    snippet: row.get(3)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(hits)
    }

    pub fn tool_stats(&self) -> Result<Vec<(String, u64, u64)>, ArchiveDbError> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT tool, COUNT(*), SUM(status = 'error') FROM evt
             WHERE kind = 'tool_finished' AND tool IS NOT NULL
             GROUP BY tool ORDER BY COUNT(*) DESC, tool",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get::<_, i64>(1)? as u64,
                    row.get::<_, i64>(2)? as u64,
                ))
            })?
            .collect::<Result<_, _>>()?;
        Ok(rows)
    }
}

struct EventRow {
    tool: Option<String>,
    status: Option<String>,
    in_len: Option<i64>,
    out_len: Option<i64>,
    text: Option<String>,
    data: Option<String>,
}

impl EventRow {
    fn from(kind: &str, data: &Value) -> Option<Self> {
        let (text, plain) = match kind {
            "assistant_chunk" | "thinking_chunk" => return None,
            "tool_finished" => {
                let input = cap(&data["input"].to_string(), INPUT_TEXT);
                let output = cap(&as_text(&data["output"]), OUTPUT_TEXT);
                (Some(format!("{input}\n{output}")), None)
            }
            "tool_started" => return None,
            "prompt" | "steer_queued" | "steer_delivered" | "notice" | "compression" | "error" => {
                let text = data["text"].as_str().or_else(|| data["message"].as_str());
                let text = text.map_or_else(|| data.to_string(), str::to_string);
                (Some(cap(&text, BIG_TEXT)), None)
            }
            _ => (None, Some(cap(&data.to_string(), DATA_TEXT))),
        };
        Some(Self {
            tool: data["name"].as_str().map(str::to_string),
            status: data["status"]
                .as_str()
                .or_else(|| data["state"].as_str())
                .map(str::to_string),
            in_len: (!data["input"].is_null()).then(|| data["input"].to_string().len() as i64),
            out_len: (!data["output"].is_null()).then(|| as_text(&data["output"]).len() as i64),
            text,
            data: plain,
        })
    }
}

fn insert_event(conn: &Connection, event: &Value) -> Result<(), ArchiveDbError> {
    let kind = match &event["kind"] {
        Value::String(name) => name.clone(),
        Value::Object(map) => map.keys().next().cloned().unwrap_or_default(),
        _ => return Ok(()),
    };
    let (Some(session), Some(seq)) = (event["sessionId"].as_str(), event["seq"].as_i64()) else {
        return Ok(());
    };
    let Some(row) = EventRow::from(&kind, &event["data"]) else {
        return Ok(());
    };
    conn.execute(
        "INSERT INTO evt(session_id, seq, at, kind, tool, status, in_len, out_len, text, data)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) ON CONFLICT DO NOTHING",
        params![
            session,
            seq,
            event["at"].as_i64().unwrap_or(0),
            kind,
            row.tool,
            row.status,
            row.in_len,
            row.out_len,
            row.text,
            row.data
        ],
    )?;
    Ok(())
}

fn as_text(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_string)
}

fn cap(text: &str, limit: usize) -> String {
    let mut end = text.len().min(limit);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}
