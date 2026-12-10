#![allow(clippy::unwrap_used, clippy::expect_used)]
use emberloop_core::events::{EventKind, SessionEvent};
use serde_json::json;
use store::archive_db::ArchiveDb;
use tempfile::tempdir;

fn event(seq: u64, kind: EventKind, data: serde_json::Value) -> SessionEvent {
    let mut event = SessionEvent::new("ses_1", seq, kind, data);
    event.seq = seq;
    event
}

#[test]
fn files_round_trip_and_identical_bytes_are_stored_once() {
    let dir = tempdir().unwrap();
    let db = ArchiveDb::open(&dir.path().join("archive.db")).unwrap();
    let bytes = b"spill line\n".repeat(1000);

    db.put_file("ses_1", "spill/a.log", &bytes).unwrap();
    db.put_file("ses_2", "spill/b.log", &bytes).unwrap();

    assert_eq!(
        db.get_file("ses_1", "spill/a.log").unwrap(),
        Some(bytes.clone())
    );
    assert_eq!(db.get_file("ses_1", "spill/zzz").unwrap(), None);
    assert_eq!(db.blob_count().unwrap(), 1);
    assert_eq!(
        db.file_names("ses_2").unwrap(),
        vec!["spill/b.log".to_string()]
    );

    db.forget_session("ses_1").unwrap();
    assert!(!db.has_files("ses_1").unwrap());
    assert_eq!(
        db.blob_count().unwrap(),
        1,
        "ses_2 still points at the blob"
    );
    db.forget_session("ses_2").unwrap();
    assert_eq!(db.blob_count().unwrap(), 0);
}

#[test]
fn events_are_indexed_searchable_and_idempotent() {
    let dir = tempdir().unwrap();
    let db = ArchiveDb::open(&dir.path().join("archive.db")).unwrap();
    let compression = event(
        1,
        EventKind::Compression,
        json!({"action": "compress", "text": "folded the zebra migration work"}),
    );
    let finished = event(
        2,
        EventKind::ToolFinished,
        json!({"name": "bash", "status": "error", "input": {"command": "ls platypus"}, "output": "no such file: quokka"}),
    );
    let chunk = event(3, EventKind::ThinkingChunk, json!({"text": "zebra zebra"}));
    let started = event(
        4,
        EventKind::ToolStarted,
        json!({"name": "bash", "input": {"command": "ls platypus"}}),
    );
    for ev in [&compression, &finished, &chunk, &started, &compression] {
        db.record_event(ev).unwrap();
    }
    let started_hits = db.search("platypus", 10).unwrap();
    assert_eq!(
        started_hits.len(),
        1,
        "only the finished call is indexed: {started_hits:?}"
    );

    let hits = db.search("zebra", 10).unwrap();
    assert_eq!(
        hits.len(),
        1,
        "chunks are not indexed and a repeat is ignored: {hits:?}"
    );
    assert_eq!((hits[0].session_id.as_str(), hits[0].seq), ("ses_1", 1));
    assert_eq!(hits[0].kind, "compression");

    let hits = db.search("quokka", 10).unwrap();
    assert_eq!(hits[0].kind, "tool_finished");
    assert_eq!(db.tool_stats().unwrap(), vec![("bash".to_string(), 1, 1)]);

    db.forget_session("ses_1").unwrap();
    assert!(db.search("zebra", 10).unwrap().is_empty());
}

#[tokio::test]
async fn an_indexed_event_log_records_each_append_but_not_chunks() {
    let dir = tempdir().unwrap();
    let db = std::sync::Arc::new(ArchiveDb::open(&dir.path().join("archive.db")).unwrap());
    let log = store::EventLog::open(dir.path().join("events"))
        .await
        .unwrap()
        .with_index(db.clone());

    for (kind, data) in [
        (
            EventKind::Compression,
            json!({"text": "folded the kiwi work"}),
        ),
        (EventKind::ThinkingChunk, json!({"text": "kiwi kiwi"})),
    ] {
        log.append(SessionEvent::new("ses_1", 0, kind, data))
            .await
            .unwrap();
    }

    let hits = db.search("kiwi", 10).unwrap();
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].kind, "compression");
}
