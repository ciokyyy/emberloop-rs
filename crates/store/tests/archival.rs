#![allow(clippy::unwrap_used, clippy::expect_used)]
use emberloop_core::events::{EventKind, SessionEvent};
use store::archive::{ArchivalConfig, ArchivalSweeper};
use store::archive_db::ArchiveDb;
use store::{DataRoot, EventLog, SessionMeta, SessionState, SessionsStore};
use tempfile::tempdir;

const HOUR: u64 = 60 * 60 * 1000;
const DAY: u64 = 24 * HOUR;

fn meta(id: &str, last_used_at: u64) -> SessionMeta {
    SessionMeta {
        id: id.into(),
        project_id: "proj_1".into(),
        title: "Old Session".into(),
        created_at: last_used_at,
        updated_at: last_used_at,
        last_used_at: Some(last_used_at),
        ..SessionMeta::default()
    }
}

async fn append(data_root: &DataRoot, id: &str, text: &str) {
    let log = EventLog::open(data_root.session_events_dir(id))
        .await
        .unwrap();
    log.append(SessionEvent::new(
        id,
        0,
        EventKind::Prompt,
        serde_json::json!({"text": text}),
    ))
    .await
    .unwrap();
}

async fn setup(last_used_at: u64) -> (tempfile::TempDir, DataRoot, SessionsStore, ArchivalSweeper) {
    let dir = tempdir().unwrap();
    let data_root = DataRoot::new(dir.path());
    let sessions = SessionsStore::load(data_root.clone()).await.unwrap();
    sessions.insert(meta("ses_1", last_used_at)).await.unwrap();
    append(&data_root, "ses_1", "old prompt").await;
    let sweeper = ArchivalSweeper::new(
        data_root.clone(),
        sessions.clone(),
        ArchivalConfig::default(),
    );
    (dir, data_root, sessions, sweeper)
}

#[tokio::test]
async fn active_session_archives_restores_and_resumes() {
    let now = 10 * DAY;
    let (_dir, data_root, sessions, sweeper) = setup(now - 13 * HOUR).await;
    let events_dir = data_root.session_events_dir("ses_1");
    let session_dir = data_root.session_dir("ses_1");
    for (name, body) in [
        ("exec/1.py", "print(1)\n"),
        ("seen/state.json", "{}"),
        ("spill/bg_1.log", "background output\n"),
        ("spill/nested/orig.json", "{\"turn\":1}"),
        ("splices.jsonl", "{\"id\":\"call_1\"}\n"),
    ] {
        let path = session_dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
    let db = ArchiveDb::open(&data_root.archive_db_file()).unwrap();

    sweeper.sweep_at(now).await.unwrap();
    assert_eq!(
        sessions.get("ses_1").await.unwrap().state,
        SessionState::Archived
    );
    assert!(db.has_files("ses_1").unwrap());
    for gone in [
        "events",
        "exec",
        "seen",
        "spill/bg_1.log",
        "spill/nested",
        "splices.jsonl",
    ] {
        assert!(!session_dir.join(gone).exists(), "{gone} is still hot");
    }
    let hits = db.search("prompt", 5).unwrap();
    assert_eq!(hits.len(), 1, "{hits:?}");

    sweeper.restore_at("ses_1", now).await.unwrap();
    let restored = sessions.get("ses_1").await.unwrap();
    assert_eq!(restored.state, SessionState::Restored);
    assert_eq!(restored.restored_at, Some(now));
    assert_eq!(restored.last_used_at, Some(now));
    assert!(db.has_files("ses_1").unwrap());
    assert_eq!(
        std::fs::read_to_string(session_dir.join("spill/nested/orig.json")).unwrap(),
        "{\"turn\":1}"
    );
    assert!(session_dir.join("splices.jsonl").exists());
    let log = EventLog::open(&events_dir).await.unwrap();
    assert_eq!(log.replay(None).await.unwrap().len(), 1);

    append(&data_root, "ses_1", "new prompt").await;
    sweeper.sweep_at(now + 25 * HOUR).await.unwrap();
    let resumed = sessions.get("ses_1").await.unwrap();
    assert_eq!(resumed.state, SessionState::Active);
    assert!(events_dir.exists());
    assert!(!db.has_files("ses_1").unwrap());
    assert_eq!(
        db.search("prompt", 5).unwrap().len(),
        1,
        "event rows outlive the files"
    );
}

#[tokio::test]
async fn a_session_idle_under_the_limit_stays_hot() {
    let now = 10 * DAY;
    let (_dir, data_root, sessions, sweeper) = setup(now - 11 * HOUR).await;

    let report = sweeper.sweep_at(now).await.unwrap();
    assert!(report.archived.is_empty());
    assert!(data_root.session_events_dir("ses_1").exists());
    assert_eq!(
        sessions.get("ses_1").await.unwrap().state,
        SessionState::Active
    );
}

#[tokio::test]
async fn a_restored_session_that_is_only_viewed_loses_its_hot_copy() {
    let now = 10 * DAY;
    let (_dir, data_root, sessions, sweeper) = setup(now - 4 * DAY).await;
    let events_dir = data_root.session_events_dir("ses_1");
    let db = ArchiveDb::open(&data_root.archive_db_file()).unwrap();

    sweeper.sweep_at(now).await.unwrap();
    sweeper.restore_at("ses_1", now).await.unwrap();
    sweeper.sweep_at(now + 25 * HOUR).await.unwrap();

    let meta = sessions.get("ses_1").await.unwrap();
    assert_eq!(meta.state, SessionState::Archived);
    assert!(!events_dir.exists());
    assert!(db.has_files("ses_1").unwrap());
}

#[tokio::test]
async fn a_second_sweep_over_an_archived_session_changes_nothing() {
    let now = 10 * DAY;
    let (_dir, data_root, sessions, sweeper) = setup(now - 4 * DAY).await;
    let db = ArchiveDb::open(&data_root.archive_db_file()).unwrap();

    sweeper.sweep_at(now).await.unwrap();
    let before = db.get_file("ses_1", "events/000000.jsonl").unwrap();
    let report = sweeper.sweep_at(now).await.unwrap();
    assert!(report.archived.is_empty());
    assert_eq!(db.get_file("ses_1", "events/000000.jsonl").unwrap(), before);
    assert_eq!(
        sessions.get("ses_1").await.unwrap().state,
        SessionState::Archived
    );
}

#[tokio::test]
async fn files_left_hot_beside_an_archived_session_move_into_the_database() {
    let now = 10 * DAY;
    let (_dir, data_root, _sessions, sweeper) = setup(now - 4 * DAY).await;
    let db = ArchiveDb::open(&data_root.archive_db_file()).unwrap();
    sweeper.sweep_at(now).await.unwrap();
    let late = data_root.session_spill_dir("ses_1").join("late.json");
    std::fs::write(&late, "{\"late\":true}").unwrap();

    let report = sweeper.sweep_at(now).await.unwrap();

    assert_eq!(report.removed_hot, vec!["ses_1".to_string()]);
    assert!(!late.exists());
    assert_eq!(
        db.get_file("ses_1", "spill/late.json").unwrap(),
        Some(b"{\"late\":true}".to_vec())
    );
}

#[tokio::test]
async fn a_legacy_events_zstd_moves_into_the_database() {
    let now = 10 * DAY;
    let (_dir, data_root, sessions, sweeper) = setup(now - 4 * DAY).await;
    let line = b"{\"v\":1,\"seq\":7,\"sessionId\":\"ses_1\",\"kind\":\"notice\",\"at\":1,\"data\":{\"text\":\"legacy walrus\"}}\n";
    let mut payload = b"ELOG1".to_vec();
    payload.extend_from_slice(&1u32.to_le_bytes());
    payload.extend_from_slice(&12u32.to_le_bytes());
    payload.extend_from_slice(b"000000.jsonl");
    payload.extend_from_slice(&(line.len() as u64).to_le_bytes());
    payload.extend_from_slice(line);
    std::fs::remove_dir_all(data_root.session_events_dir("ses_1")).unwrap();
    std::fs::write(
        data_root.session_archive_file("ses_1"),
        zstd::stream::encode_all(&payload[..], 3).unwrap(),
    )
    .unwrap();

    sweeper.sweep_at(now).await.unwrap();

    let db = ArchiveDb::open(&data_root.archive_db_file()).unwrap();
    assert_eq!(
        db.get_file("ses_1", "events/000000.jsonl").unwrap(),
        Some(line.to_vec())
    );
    assert!(!data_root.session_archive_file("ses_1").exists());
    assert_eq!(
        sessions.get("ses_1").await.unwrap().state,
        SessionState::Archived
    );
}

#[tokio::test]
async fn the_scheduler_sweeps_at_boot() {
    let (_dir, _data_root, sessions, sweeper) = setup(1).await;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

    let handle = sweeper.spawn_scheduler(move |report| {
        let _ = tx.send(report);
    });

    let report = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv())
        .await
        .expect("no sweep at boot")
        .unwrap()
        .unwrap();
    handle.abort();
    assert_eq!(report.archived, vec!["ses_1".to_string()]);
    assert_eq!(
        sessions.get("ses_1").await.unwrap().state,
        SessionState::Archived
    );
}
