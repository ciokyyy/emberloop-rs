use crate::archive_db::ArchiveDb;
use crate::blocks::BlockWindow;
use emberloop_core::events::{EventKind, SessionEvent};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::Mutex;

const DEFAULT_SEGMENT_BYTES: u64 = 4 * 1024 * 1024;
const RING_CAPACITY: usize = 200;
const INDEX_FILE: &str = "index.json";

#[derive(Debug, thiserror::Error)]
pub enum EventLogError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Serialization error: {0}")]
    Serde(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Segment {
    name: String,
    first_seq: u64,
    bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TurnIndex {
    turn: u64,
    seq: u64,
    segment: String,
    offset: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Sidecar {
    segments: Vec<Segment>,
    turns: Vec<TurnIndex>,
}

struct LogState {
    next_seq: u64,
    turn: u64,
    segments: Vec<Segment>,
    turns: Vec<TurnIndex>,
}

#[derive(Clone)]
pub struct EventLog {
    dir: PathBuf,
    segment_bytes: u64,
    state: Arc<Mutex<LogState>>,
    ring: Arc<Mutex<VecDeque<SessionEvent>>>,
    index: Option<Arc<ArchiveDb>>,
}

impl EventLog {
    pub async fn open(dir: impl Into<PathBuf>) -> Result<Self, EventLogError> {
        Self::open_with_segment_bytes(dir, DEFAULT_SEGMENT_BYTES).await
    }

    pub async fn open_with_segment_bytes(
        dir: impl Into<PathBuf>,
        segment_bytes: u64,
    ) -> Result<Self, EventLogError> {
        let dir = dir.into();
        tokio::fs::create_dir_all(&dir).await?;
        let mut sidecar = load_sidecar(&dir).await.unwrap_or_default();
        if sidecar.segments.is_empty() {
            sidecar.segments = scan_segments(&dir).await?;
        }
        sidecar
            .segments
            .retain(|segment| dir.join(&segment.name).exists());
        let (max_seq, last_bytes) = last_segment_state(&dir, &sidecar.segments).await?;
        if let Some(last) = sidecar.segments.last_mut() {
            last.bytes = last_bytes;
        }
        let turn = sidecar.turns.last().map(|turn| turn.turn).unwrap_or(0);
        Ok(Self {
            dir,
            segment_bytes,
            state: Arc::new(Mutex::new(LogState {
                next_seq: max_seq + 1,
                turn,
                segments: sidecar.segments,
                turns: sidecar.turns,
            })),
            ring: Arc::new(Mutex::new(VecDeque::with_capacity(RING_CAPACITY))),
            index: None,
        })
    }

    /// Mirrors every later append into the archive database, so search and retros see live Sessions.
    pub fn with_index(mut self, index: Arc<ArchiveDb>) -> Self {
        self.index = Some(index);
        self
    }

    async fn capture(&self, event: &SessionEvent) {
        let Some(index) = self.index.clone() else {
            return;
        };
        if matches!(
            event.kind,
            EventKind::AssistantChunk | EventKind::ThinkingChunk
        ) {
            return;
        }
        let event = event.clone();
        // shortcut: a failed index write is dropped; the archive sweep re-indexes the whole log.
        let _ = tokio::task::spawn_blocking(move || index.record_event(&event)).await;
    }

    pub async fn append(&self, mut event: SessionEvent) -> Result<SessionEvent, EventLogError> {
        let mut state = self.state.lock().await;
        event.seq = state.next_seq;
        state.next_seq += 1;

        let mut line = serde_json::to_vec(&event)?;
        line.push(b'\n');
        let rotated = state.segments.is_empty()
            || (state
                .segments
                .last()
                .map(|segment| segment.bytes)
                .unwrap_or(0)
                > 0
                && state
                    .segments
                    .last()
                    .map(|segment| segment.bytes + line.len() as u64 > self.segment_bytes)
                    .unwrap_or(false));
        if rotated {
            let name = format!("{:06}.jsonl", state.segments.len());
            state.segments.push(Segment {
                name,
                first_seq: event.seq,
                bytes: 0,
            });
        }
        let Some(segment_name) = state.segments.last().map(|segment| segment.name.clone()) else {
            return Err(EventLogError::Io(std::io::Error::other(
                "event log has no segment",
            )));
        };
        let path = self.dir.join(&segment_name);
        let offset = state
            .segments
            .last()
            .map(|segment| segment.bytes)
            .unwrap_or(0);
        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .await?;
        file.write_all(&line).await?;
        file.flush().await?;
        if let Some(segment) = state.segments.last_mut() {
            segment.bytes += line.len() as u64;
        }

        let is_prompt = matches!(event.kind, emberloop_core::events::EventKind::Prompt);
        if is_prompt {
            state.turn += 1;
            let turn = state.turn;
            state.turns.push(TurnIndex {
                turn,
                seq: event.seq,
                segment: segment_name,
                offset,
            });
        }
        if rotated || is_prompt {
            write_sidecar(&self.dir, &state.segments, &state.turns).await?;
        }
        drop(state);

        let mut ring = self.ring.lock().await;
        if ring.len() == RING_CAPACITY {
            ring.pop_front();
        }
        ring.push_back(event.clone());
        drop(ring);
        self.capture(&event).await;
        Ok(event)
    }

    pub async fn replay(&self, after: Option<u64>) -> Result<Vec<SessionEvent>, EventLogError> {
        let segments = {
            let state = self.state.lock().await;
            state.segments.clone()
        };
        let mut events = Vec::new();
        for segment in segments {
            let file = tokio::fs::File::open(self.dir.join(&segment.name)).await?;
            let mut lines = BufReader::new(file).lines();
            while let Some(line) = lines.next_line().await? {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(event) = serde_json::from_str::<SessionEvent>(trimmed) else {
                    continue;
                };
                if after.map(|seq| event.seq > seq).unwrap_or(true) {
                    events.push(event);
                }
            }
        }
        Ok(events)
    }

    /// The newest `blocks` blocks of the feed (see `blocks.rs`), oldest event first. Reads only as
    /// many newest segments as the window needs.
    pub async fn tail(&self, blocks: usize) -> Result<Vec<SessionEvent>, EventLogError> {
        self.page(u64::MAX, blocks).await
    }

    /// page returns the newest `blocks` blocks older than `before`, oldest event first: the page
    /// behind the tail window, read from the newest segment backwards so its cost scales with the
    /// page, not with the Session's age.
    pub async fn page(
        &self,
        before: u64,
        blocks: usize,
    ) -> Result<Vec<SessionEvent>, EventLogError> {
        if blocks == 0 {
            return Ok(Vec::new());
        }
        let mut names = {
            let state = self.state.lock().await;
            state
                .segments
                .iter()
                .map(|segment| segment.name.clone())
                .collect::<Vec<_>>()
        };
        let mut window = BlockWindow::new(blocks);
        let mut events = VecDeque::new();
        while let Some(name) = names.pop() {
            let text = tokio::fs::read_to_string(self.dir.join(name)).await?;
            let mut segment_events = text
                .lines()
                .filter(|line| !line.trim().is_empty())
                .filter_map(|line| serde_json::from_str::<SessionEvent>(line).ok())
                .collect::<VecDeque<_>>();
            while let Some(event) = segment_events.pop_back() {
                if event.seq >= before {
                    continue;
                }
                if !window.admit(&event) {
                    return Ok(events.into_iter().collect());
                }
                events.push_front(event);
            }
        }
        Ok(events.into_iter().collect())
    }

    /// The newest event of `kind`, however old: the in-memory ring first, then the segments from
    /// the newest back. A tail window can sit far past the last status or usage event of a long
    /// Session, so the open snapshot asks for them by kind.
    pub async fn latest(&self, kind: &EventKind) -> Result<Option<SessionEvent>, EventLogError> {
        {
            let ring = self.ring.lock().await;
            if let Some(event) = ring.iter().rev().find(|event| &event.kind == kind) {
                return Ok(Some(event.clone()));
            }
        }
        let mut names = {
            let state = self.state.lock().await;
            state
                .segments
                .iter()
                .map(|segment| segment.name.clone())
                .collect::<Vec<_>>()
        };
        while let Some(name) = names.pop() {
            let text = tokio::fs::read_to_string(self.dir.join(name)).await?;
            let found = text
                .lines()
                .rev()
                .filter(|line| !line.trim().is_empty())
                .filter_map(|line| serde_json::from_str::<SessionEvent>(line).ok())
                .find(|event| &event.kind == kind);
            if found.is_some() {
                return Ok(found);
            }
        }
        Ok(None)
    }

    /// The newest `limit` events of `kind`, oldest first. Reads the ring, then segments from the
    /// newest back, and stops as soon as `limit` matches are found, so the cost follows the
    /// result, not the Session's length.
    pub async fn kind_tail(
        &self,
        kind: &EventKind,
        limit: usize,
    ) -> Result<Vec<SessionEvent>, EventLogError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut found: VecDeque<SessionEvent> = VecDeque::new();
        {
            let ring = self.ring.lock().await;
            for event in ring.iter().rev().filter(|event| &event.kind == kind) {
                found.push_front(event.clone());
                if found.len() == limit {
                    return Ok(found.into_iter().collect());
                }
            }
        }
        let ring_floor = found.front().map(|event| event.seq);
        let mut names = {
            let state = self.state.lock().await;
            state
                .segments
                .iter()
                .map(|segment| segment.name.clone())
                .collect::<Vec<_>>()
        };
        while let Some(name) = names.pop() {
            let text = tokio::fs::read_to_string(self.dir.join(name)).await?;
            for event in text
                .lines()
                .rev()
                .filter(|line| !line.trim().is_empty())
                .filter_map(|line| serde_json::from_str::<SessionEvent>(line).ok())
                .filter(|event| &event.kind == kind)
            {
                if ring_floor.is_some_and(|floor| event.seq >= floor) {
                    continue;
                }
                found.push_front(event);
                if found.len() == limit {
                    return Ok(found.into_iter().collect());
                }
            }
        }
        Ok(found.into_iter().collect())
    }

    pub async fn recent(&self, limit: usize) -> Vec<SessionEvent> {
        let ring = self.ring.lock().await;
        let start = ring.len().saturating_sub(limit);
        ring.iter().skip(start).cloned().collect()
    }

    pub async fn last_seq(&self) -> u64 {
        self.state.lock().await.next_seq.saturating_sub(1)
    }

    pub async fn turn_index(&self) -> Vec<(u64, String, u64)> {
        self.state
            .lock()
            .await
            .turns
            .iter()
            .map(|turn| (turn.turn, turn.segment.clone(), turn.offset))
            .collect()
    }
}

async fn load_sidecar(dir: &Path) -> Result<Sidecar, EventLogError> {
    let Ok(text) = tokio::fs::read_to_string(dir.join(INDEX_FILE)).await else {
        return Ok(Sidecar::default());
    };
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

async fn write_sidecar(
    dir: &Path,
    segments: &[Segment],
    turns: &[TurnIndex],
) -> Result<(), EventLogError> {
    let sidecar = Sidecar {
        segments: segments.to_vec(),
        turns: turns.to_vec(),
    };
    let path = dir.join(INDEX_FILE);
    let tmp = dir.join(format!("{INDEX_FILE}.tmp.{}", std::process::id()));
    tokio::fs::write(&tmp, serde_json::to_vec(&sidecar)?).await?;
    tokio::fs::rename(tmp, path).await?;
    Ok(())
}

async fn scan_segments(dir: &Path) -> Result<Vec<Segment>, EventLogError> {
    let mut files = Vec::new();
    let mut entries = tokio::fs::read_dir(dir).await?;
    while let Some(entry) = entries.next_entry().await? {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.ends_with(".jsonl") {
            files.push(name);
        }
    }
    files.sort();
    let mut segments = Vec::new();
    for name in files {
        let first_seq = first_seq(&dir.join(&name)).await?;
        let bytes = tokio::fs::metadata(dir.join(&name)).await?.len();
        segments.push(Segment {
            name,
            first_seq,
            bytes,
        });
    }
    Ok(segments)
}

async fn first_seq(path: &Path) -> Result<u64, EventLogError> {
    let Ok(file) = tokio::fs::File::open(path).await else {
        return Ok(0);
    };
    let mut lines = BufReader::new(file).lines();
    while let Some(line) = lines.next_line().await? {
        if let Ok(event) = serde_json::from_str::<SessionEvent>(line.trim()) {
            return Ok(event.seq);
        }
    }
    Ok(0)
}

async fn last_segment_state(dir: &Path, segments: &[Segment]) -> Result<(u64, u64), EventLogError> {
    let Some(segment) = segments.last() else {
        return Ok((0, 0));
    };
    let path = dir.join(&segment.name);
    let bytes = tokio::fs::metadata(&path)
        .await
        .map(|meta| meta.len())
        .unwrap_or(0);
    let file = tokio::fs::File::open(&path).await?;
    let mut lines = BufReader::new(file).lines();
    let mut max_seq = 0;
    while let Some(line) = lines.next_line().await? {
        if let Ok(event) = serde_json::from_str::<SessionEvent>(line.trim()) {
            max_seq = max_seq.max(event.seq);
        }
    }
    Ok((max_seq, bytes))
}

pub fn session_event_lines(root: &crate::DataRoot, session_id: &str) -> Vec<String> {
    let events_dir = root.session_events_dir(session_id);
    if events_dir.is_dir() {
        let mut files: Vec<_> = std::fs::read_dir(&events_dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("jsonl"))
            .collect();
        files.sort();
        let mut lines = Vec::new();
        for path in files {
            if let Ok(text) = std::fs::read_to_string(path) {
                lines.extend(text.lines().map(str::to_string));
            }
        }
        if !lines.is_empty() {
            return lines;
        }
    }
    let db_file = root.archive_db_file();
    if let Some(db) = db_file
        .exists()
        .then(|| ArchiveDb::open(&db_file).ok())
        .flatten()
    {
        let names = db.file_names(session_id).unwrap_or_default();
        let mut lines = Vec::new();
        for name in names
            .iter()
            .filter(|name| name.starts_with("events/") && name.ends_with(".jsonl"))
        {
            if let Ok(Some(bytes)) = db.get_file(session_id, name) {
                lines.extend(String::from_utf8_lossy(&bytes).lines().map(str::to_string));
            }
        }
        if !lines.is_empty() {
            return lines;
        }
    }

    let archive = root.session_archive_file(session_id);
    if let Ok(entries) = crate::archive::read_archived_events(&archive) {
        let mut lines = Vec::new();
        for (name, bytes) in entries {
            if name.ends_with(".jsonl") {
                let text = String::from_utf8_lossy(&bytes);
                lines.extend(text.lines().map(str::to_string));
            }
        }
        return lines;
    }
    Vec::new()
}
