#![allow(clippy::unwrap_used, clippy::expect_used)]
use futures::StreamExt as _;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use api::driver::SessionDriver;
use api::routes::PromptImageDto;
use async_trait::async_trait;
use emberloop_core::events::{EventBus, EventKind};
use emberloop_core::steer::{SteerKind, SteerQueues};
use emberloop_daemon::idle::{ManualClock, DEFAULT_IDLE_TIMEOUT};
use emberloop_daemon::runner::SessionRunner;
use emberloop_daemon::{LaunchParams, SessionLaunch};
use futures::stream;
use harness::{
    EventStream, Harness, HarnessError, HarnessEvent, HarnessSession, HarnessWiring, PromptImage,
};
use prompts::PromptStore;
use proxy::{ProxyConfig, ProxyState};
use store::{DataRoot, EventLog, Project, ProjectsStore, SessionMeta, SessionsStore};
use tempfile::tempdir;

#[derive(Default)]
struct FakeHarness {
    wirings: Arc<Mutex<Vec<HarnessWiring>>>,
    resumes: bool,
    sent: Arc<Mutex<Vec<String>>>,
    woken: Arc<Mutex<Vec<String>>>,
    cancelled: Arc<Mutex<usize>>,
    events: Arc<Mutex<Vec<HarnessEvent>>>,
    /// Sessions the runner has released; a session is dropped once nothing holds it.
    dropped: Arc<Mutex<usize>>,
    /// Keeps the event stream open after its scripted events, as a live harness does.
    keep_open: bool,
    /// Sessions the runner closed through `HarnessSession::close`.
    closed: Arc<Mutex<usize>>,
    configure_results: Arc<Mutex<std::collections::VecDeque<Result<(), String>>>>,
}
#[async_trait]
impl Harness for FakeHarness {
    async fn spawn(
        &self,
        _session_id: &str,
        wiring: HarnessWiring,
    ) -> Result<Box<dyn HarnessSession>, HarnessError> {
        self.wirings.lock().unwrap().push(wiring);
        let events = self.events.lock().unwrap().clone();
        Ok(Box::new(FakeSession {
            resumed: self.resumes,
            sent: Arc::clone(&self.sent),
            woken: Arc::clone(&self.woken),
            cancelled: Arc::clone(&self.cancelled),
            events,
            dropped: Arc::clone(&self.dropped),
            keep_open: self.keep_open,
            closed: Arc::clone(&self.closed),
            configure_results: Arc::clone(&self.configure_results),
        }))
    }
}

struct FakeSession {
    resumed: bool,
    sent: Arc<Mutex<Vec<String>>>,
    woken: Arc<Mutex<Vec<String>>>,
    cancelled: Arc<Mutex<usize>>,
    events: Vec<HarnessEvent>,
    dropped: Arc<Mutex<usize>>,
    keep_open: bool,
    closed: Arc<Mutex<usize>>,
    configure_results: Arc<Mutex<std::collections::VecDeque<Result<(), String>>>>,
}
impl Drop for FakeSession {
    fn drop(&mut self) {
        *self.dropped.lock().unwrap() += 1;
    }
}

/// The prompt the fake Session refuses to start on.
const FAILS: &str = "boom";

#[async_trait]
impl HarnessSession for FakeSession {
    async fn send(&self, prompt: &str, _images: Vec<PromptImage>) -> Result<(), HarnessError> {
        if prompt == FAILS {
            return Err(HarnessError::Process("claude did not init".into()));
        }
        self.sent.lock().unwrap().push(prompt.to_string());
        Ok(())
    }

    fn events(&self) -> EventStream {
        let scripted = stream::iter(self.events.clone());
        if self.keep_open {
            Box::pin(scripted.chain(stream::pending()))
        } else {
            Box::pin(scripted)
        }
    }

    async fn close(&self) -> Result<(), HarnessError> {
        *self.closed.lock().unwrap() += 1;
        Ok(())
    }

    async fn cancel(&self) -> Result<(), HarnessError> {
        *self.cancelled.lock().unwrap() += 1;
        Ok(())
    }

    fn resume_token(&self) -> Option<String> {
        (!self.sent.lock().unwrap().is_empty()).then(|| "tok-1".into())
    }

    fn resumed(&self) -> bool {
        self.resumed
    }

    async fn resume(&self, _token: &str) -> Result<(), HarnessError> {
        Ok(())
    }

    async fn wake(&self, text: &str, _images: Vec<PromptImage>) -> Result<(), HarnessError> {
        self.woken.lock().unwrap().push(text.to_string());
        Ok(())
    }

    async fn forget(&self, _resume_token: &str) -> Result<(), HarnessError> {
        Ok(())
    }

    async fn configure_model(
        &self,
        _model: &str,
        _effort: Option<&str>,
    ) -> Result<(), HarnessError> {
        if let Some(res) = self.configure_results.lock().unwrap().pop_front() {
            return res.map_err(HarnessError::Process);
        }
        Ok(())
    }
}

struct HarnessFixture {
    clock: Arc<ManualClock>,
    sessions: SessionsStore,
    projects: ProjectsStore,
    settings: Arc<tokio::sync::RwLock<api::state::Settings>>,
    proxy_token: String,
    runner: Arc<SessionRunner>,
    fake: Arc<FakeHarness>,
    events: Arc<EventBus>,
    steers: SteerQueues,
    data_root: DataRoot,
    _dir: tempfile::TempDir,
}

async fn runner_with(events_stream: Vec<HarnessEvent>) -> HarnessFixture {
    runner_resuming(events_stream, false).await
}

async fn runner_resuming(events_stream: Vec<HarnessEvent>, resumes: bool) -> HarnessFixture {
    runner_with_models(events_stream, resumes, Vec::new()).await
}

async fn runner_with_models(
    events_stream: Vec<HarnessEvent>,
    resumes: bool,
    sources: Vec<Arc<dyn api::models::Source>>,
) -> HarnessFixture {
    runner_with_stream(events_stream, resumes, sources, false).await
}

async fn runner_with_stream(
    events_stream: Vec<HarnessEvent>,
    resumes: bool,
    sources: Vec<Arc<dyn api::models::Source>>,
    keep_open_stream: bool,
) -> HarnessFixture {
    let dir = tempdir().unwrap();
    let data_root = DataRoot::new(dir.path().join("data"));
    data_root.ensure_layout().await.unwrap();
    let sessions = SessionsStore::load(data_root.clone()).await.unwrap();
    let projects = ProjectsStore::load(data_root.projects_file())
        .await
        .unwrap();
    projects
        .insert(Project {
            id: "proj_1".into(),
            name: "demo".into(),
            root: dir.path().to_path_buf(),
            tools: Vec::new(),
            env: Default::default(),
        })
        .await
        .unwrap();
    sessions
        .insert(SessionMeta {
            id: "ses_1".into(),
            project_id: "proj_1".into(),
            title: "Runner".into(),
            created_at: 1,
            updated_at: 1,
            ..SessionMeta::default()
        })
        .await
        .unwrap();

    let events = Arc::new(EventBus::default());
    let steers = SteerQueues::default();
    let prompts = Arc::new(PromptStore::new(dir.path().join("prompts")));
    let models = Arc::new(api::models::ModelCatalogue::new(
        data_root.model_catalogue_file(),
        sources,
    ));
    models.refresh().await.unwrap();
    let settings = Arc::new(tokio::sync::RwLock::new(api::state::Settings::default()));
    let proxy = ProxyState::new(
        ProxyConfig::new(b"test-secret"),
        sessions.clone(),
        projects.clone(),
        data_root.clone(),
        prompts.clone(),
        models,
        Arc::clone(&events),
        steers.clone(),
        Arc::clone(&settings),
    );
    let proxy_token = proxy.token_for("ses_1");
    let fake = Arc::new(FakeHarness {
        resumes,
        events: Arc::new(Mutex::new(events_stream)),
        keep_open: keep_open_stream,
        ..FakeHarness::default()
    });
    let clock = Arc::new(ManualClock::new());
    let logs = Arc::new(tokio::sync::RwLock::new(HashMap::new()));
    let runner = Arc::new(
        SessionRunner::new(
            fake.clone(),
            sessions.clone(),
            projects.clone(),
            data_root.clone(),
            Arc::clone(&events),
            steers.clone(),
            proxy,
            "http://127.0.0.1:1".to_string(),
            logs,
            None,
            Arc::clone(&settings),
        )
        .with_global_skills(dir.path().join("global-skills"))
        .with_prompts(prompts)
        .with_clock(clock.clone())
        .with_idle_timeout(DEFAULT_IDLE_TIMEOUT)
        .with_cancel_grace(std::time::Duration::from_millis(100)),
    );
    HarnessFixture {
        clock,
        sessions,
        projects,
        settings,
        proxy_token,
        runner,
        fake,
        events,
        steers,
        data_root,
        _dir: dir,
    }
}

async fn prompt_once(fixture: &HarnessFixture) {
    fixture
        .runner
        .prompt("ses_1", "hi", Vec::<PromptImageDto>::new())
        .await
        .unwrap();
}

#[tokio::test]
async fn the_runner_and_a_standalone_launch_agree_on_every_wiring_field() {
    let fixture = runner_with(Vec::new()).await;
    // The runner reads the meta before spawning, so read it before the prompt too.
    let meta = fixture.sessions.get("ses_1").await.unwrap();
    prompt_once(&fixture).await;
    let recorded = fixture.fake.wirings.lock().unwrap()[0].clone();
    let project = fixture.projects.get("proj_1").await.unwrap();
    let global_skills = fixture._dir.path().join("global-skills");
    let standalone = SessionLaunch::build(LaunchParams {
        data_root: &fixture.data_root,
        project: &project,
        meta: &meta,
        // This fixture runs without a model catalogue, so the runner defaults to on.
        image_input: true,
        ctx_spill_enabled: fixture.settings.read().await.ctx_spill_enabled,
        config_root: None,
        global_skills: Some(&global_skills),
        base_url: "http://127.0.0.1:1",
        proxy_token: &fixture.proxy_token,
    })
    .wiring();
    // Destructured without `..` so a new HarnessWiring field fails to compile here.
    let HarnessWiring {
        proxy_url,
        mcp_url,
        mcp_command,
        env,
        resume_token,
        workdir,
        model,
        thought_level,
    } = standalone;
    assert_eq!(proxy_url, recorded.proxy_url);
    assert_eq!(mcp_url, recorded.mcp_url);
    assert_eq!(mcp_command, recorded.mcp_command);
    assert_eq!(env, recorded.env);
    assert_eq!(model, recorded.model);
    assert_eq!(thought_level, recorded.thought_level);
    assert_eq!(resume_token, recorded.resume_token);
    assert_eq!(workdir, recorded.workdir);
}

fn write_skill(global: &std::path::Path, name: &str) {
    let dir = global.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let text = format!("---\nname: {name}\ndescription: a skill named {name}\n---\n# {name}\n");
    std::fs::write(dir.join("SKILL.md"), text).unwrap();
}

#[tokio::test]
async fn the_skill_catalog_is_frozen_per_session_and_the_next_session_sees_new_skills() {
    let fixture = runner_with(Vec::new()).await;
    let global = fixture._dir.path().join("global-skills");
    write_skill(&global, "first");
    prompt_once(&fixture).await;
    write_skill(&global, "second");
    prompt_once(&fixture).await;
    let first = fixture
        .data_root
        .session_dir("ses_1")
        .join("skill-catalog.md");
    let frozen = std::fs::read_to_string(first).unwrap();
    assert!(frozen.contains("- first: a skill named first"), "{frozen}");
    assert!(!frozen.contains("second"), "{frozen}");

    fixture
        .sessions
        .insert(SessionMeta {
            id: "ses_2".into(),
            project_id: "proj_1".into(),
            title: "Next".into(),
            created_at: 2,
            updated_at: 2,
            ..SessionMeta::default()
        })
        .await
        .unwrap();
    fixture
        .runner
        .prompt("ses_2", "hi", Vec::<PromptImageDto>::new())
        .await
        .unwrap();
    let next = fixture
        .data_root
        .session_dir("ses_2")
        .join("skill-catalog.md");
    let next = std::fs::read_to_string(next).unwrap();
    assert!(next.contains("- second: a skill named second"), "{next}");
}

#[tokio::test]
async fn the_harness_token_is_stored_with_the_session() {
    let fixture = runner_with(Vec::new()).await;

    prompt_once(&fixture).await;

    let meta = fixture.sessions.get("ses_1").await.unwrap();
    assert_eq!(meta.resume_token.as_deref(), Some("tok-1"));
}

#[tokio::test]
async fn a_stored_token_and_a_stable_workdir_go_back_to_the_harness() {
    let fixture = runner_with(Vec::new()).await;
    let mut meta = fixture.sessions.get("ses_1").await.unwrap();
    meta.resume_token = Some("tok-old".into());
    fixture.sessions.save(&meta).await.unwrap();

    prompt_once(&fixture).await;

    let wiring = fixture.fake.wirings.lock().unwrap()[0].clone();
    assert_eq!(wiring.resume_token.as_deref(), Some("tok-old"));
    assert_eq!(
        wiring.workdir,
        Some(fixture.data_root.session_dir("ses_1").join("agent-work"))
    );
}

#[tokio::test]
async fn reviewer_wiring_carries_its_session_endpoint_and_tool_policy() {
    let fixture = runner_with(Vec::new()).await;
    let mut meta = fixture.sessions.get("ses_1").await.unwrap();
    meta.reviewer = Some(store::sessions::ReviewerAssignment {
        parent_id: "parent".into(),
        role: "spec".into(),
        ticket_path: "ticket.md".into(),
        starting_point: "abc123".into(),
        tier: None,
        persona: None,
    });
    fixture.sessions.save(&meta).await.unwrap();
    prompt_once(&fixture).await;
    let wiring = fixture.fake.wirings.lock().unwrap()[0].clone();
    assert!(wiring.env.contains(&(
        "EMBERLOOP_SESSION_URL".into(),
        "http://127.0.0.1:1/api/sessions/ses_1".into()
    )));
    assert!(wiring
        .env
        .contains(&("EMBERLOOP_REVIEWER".into(), "1".into())));
    assert!(wiring
        .env
        .contains(&("EMBERLOOP_SUBAGENT_ROLE".into(), "spec".into())));

    for (idx, (id, role)) in [("ses_w1", "worker"), ("ses_s1", "scout")]
        .iter()
        .enumerate()
    {
        fixture
            .sessions
            .insert(SessionMeta {
                id: (*id).into(),
                project_id: "proj_1".into(),
                title: (*role).into(),
                created_at: (idx + 2) as u64,
                updated_at: (idx + 2) as u64,
                reviewer: Some(store::sessions::ReviewerAssignment {
                    parent_id: "parent".into(),
                    role: (*role).into(),
                    ticket_path: String::new(),
                    starting_point: String::new(),
                    tier: None,
                    persona: None,
                }),
                ..SessionMeta::default()
            })
            .await
            .unwrap();
        fixture
            .runner
            .prompt(id, "hi", Vec::<PromptImageDto>::new())
            .await
            .unwrap();
        let wiring = fixture.fake.wirings.lock().unwrap()[idx + 1].clone();
        assert!(wiring
            .env
            .contains(&("EMBERLOOP_REVIEWER".into(), "0".into())));
        assert!(wiring
            .env
            .contains(&("EMBERLOOP_SUBAGENT_ROLE".into(), (*role).into())));
    }
}

fn write_splices(data_root: &DataRoot) -> std::path::PathBuf {
    let path = data_root.session_splices_file("ses_1");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        "{\"id\":\"old\",\"tool_result_id\":\"old\",\"marker\":\"m\",\"turns\":[]}\n",
    )
    .unwrap();
    path
}

#[tokio::test]
async fn a_fresh_conversation_drops_the_stored_proxy_history() {
    let fixture = runner_resuming(Vec::new(), false).await;
    let splices = write_splices(&fixture.data_root);

    prompt_once(&fixture).await;

    assert!(std::fs::read_to_string(&splices)
        .unwrap_or_default()
        .is_empty());
}

#[tokio::test]
async fn a_resumed_conversation_keeps_the_stored_proxy_history() {
    let fixture = runner_resuming(Vec::new(), true).await;
    let splices = write_splices(&fixture.data_root);

    prompt_once(&fixture).await;

    assert!(!std::fs::read_to_string(&splices).unwrap().is_empty());
}

#[tokio::test]
async fn a_model_from_another_harness_starts_a_new_harness_conversation() {
    let fixture = runner_with(vec![HarnessEvent::TurnFinished {
        stop_reason: Some("end".into()),
        usage: None,
    }])
    .await;
    prompt_once(&fixture).await;
    let queue = fixture.steers.queue("ses_1");
    until(|| !queue.is_turn_active()).await;

    fixture
        .runner
        .configure_model("ses_1", "claude/haiku", None)
        .await
        .unwrap();
    // The API stores the new model and drops the old harness's token.
    let mut meta = fixture.sessions.get("ses_1").await.unwrap();
    meta.model = "claude/haiku".into();
    meta.resume_token = None;
    fixture.sessions.save(&meta).await.unwrap();
    prompt_once(&fixture).await;

    let wirings = fixture.fake.wirings.lock().unwrap().clone();
    assert_eq!(wirings.len(), 2);
    assert_eq!(wirings[1].model.as_deref(), Some("claude/haiku"));
    assert_eq!(wirings[1].resume_token, None);
}

#[tokio::test]
async fn a_harness_whose_event_stream_ended_is_respawned_on_the_next_prompt() {
    let fixture = runner_with(Vec::new()).await;
    prompt_once(&fixture).await;
    let dropped = Arc::clone(&fixture.fake.dropped);
    // The stream of an empty fake ends at once, so the pump exits and releases the session.
    until(|| *dropped.lock().unwrap() == 1).await;
    prompt_once(&fixture).await;
    assert_eq!(fixture.fake.wirings.lock().unwrap().len(), 2);
}

async fn until(mut check: impl FnMut() -> bool) {
    for _ in 0..20_000 {
        if check() {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("condition never became true");
}

#[tokio::test]
async fn a_prompt_reaches_the_harness_and_its_events_land_in_the_log() {
    let fixture = runner_with(vec![
        HarnessEvent::AssistantChunk("hello".into()),
        HarnessEvent::TurnFinished {
            stop_reason: Some("end".into()),
            usage: None,
        },
    ])
    .await;

    fixture
        .runner
        .prompt("ses_1", "do it", Vec::<PromptImageDto>::new())
        .await
        .unwrap();
    assert_eq!(fixture.fake.sent.lock().unwrap().as_slice(), ["do it"]);

    let dir = fixture.data_root.session_events_dir("ses_1");
    let mut chunks = 0;
    for _ in 0..20_000 {
        let log = EventLog::open(&dir).await.unwrap();
        let events = log.replay(None).await.unwrap();
        chunks = events
            .iter()
            .filter(|event| event.kind == EventKind::AssistantChunk)
            .count();
        if chunks == 1 {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(chunks, 1);
}

#[tokio::test]
async fn a_turn_end_wakes_pending_steers_and_notices_as_one_prompt() {
    let fixture = runner_with(vec![HarnessEvent::TurnFinished {
        stop_reason: Some("end".into()),
        usage: None,
    }])
    .await;
    let queue = fixture.steers.queue("ses_1");
    queue
        .enqueue(SteerKind::Steer, "steer: head to the parser")
        .await;
    queue
        .enqueue(SteerKind::Notice, "notice: background 7 exited")
        .await;
    // Subscribe before the turn finishes: a delivered event published before this call is gone.
    let mut delivered = fixture.events.subscribe();
    fixture
        .runner
        .prompt("ses_1", "start", Vec::<PromptImageDto>::new())
        .await
        .unwrap();

    until(|| !fixture.fake.woken.lock().unwrap().is_empty()).await;
    let woken = fixture.fake.woken.lock().unwrap().clone();
    assert_eq!(woken.len(), 1);
    assert!(woken[0].contains("steer: head to the parser"));
    assert!(woken[0].contains("notice: background 7 exited"));

    let mut event = delivered.recv().await.unwrap();
    while event.kind != EventKind::SteerDelivered {
        event = delivered.recv().await.unwrap();
    }
    assert_eq!(event.data["route"], "sent at idle");
    assert!(queue
        .entries()
        .await
        .iter()
        .all(|entry| entry.route.is_some()));
}

#[tokio::test]
async fn a_turn_end_with_an_open_todo_reminds_the_model_once() {
    let fixture = runner_with(vec![HarnessEvent::TurnFinished {
        stop_reason: Some("end".into()),
        usage: None,
    }])
    .await;
    let dir = fixture.data_root.session_dir("ses_1");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("todos.json"),
        r#"{"next":3,"items":[
            {"id":"t1","content":"read the spec","status":"completed"},
            {"id":"t2","content":"write the parser","status":"pending"}
        ]}"#,
    )
    .unwrap();
    fixture
        .runner
        .prompt("ses_1", "start", Vec::<PromptImageDto>::new())
        .await
        .unwrap();

    until(|| !fixture.fake.woken.lock().unwrap().is_empty()).await;
    let woken = fixture.fake.woken.lock().unwrap().clone();
    assert_eq!(woken.len(), 1);
    assert!(woken[0].contains("Reminder 1 of 3"));
    assert!(woken[0].contains("t2 pending"));
    assert!(!woken[0].contains("read the spec"));
}

#[tokio::test]
async fn a_finished_todo_call_republishes_the_plan_before_the_turn_ends() {
    let fixture = runner_with(vec![
        HarnessEvent::ToolStarted {
            id: "call-1".into(),
            name: "mcp__el__todo".into(),
            input: serde_json::json!({ "action": "set" }),
            title: None,
        },
        HarnessEvent::ToolFinished {
            id: "call-1".into(),
            output: serde_json::json!(
                "1 pending · 0 in progress · 0 completed · 0 cancelled\nt1 [ ] one\n"
            ),
            status: None,
        },
    ])
    .await;
    let dir = fixture.data_root.session_dir("ses_1");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("todos.json"),
        r#"{"next":2,"items":[{"id":"t1","content":"one","status":"pending"}]}"#,
    )
    .unwrap();
    let mut events = fixture.events.subscribe();
    fixture
        .runner
        .prompt("ses_1", "start", Vec::<PromptImageDto>::new())
        .await
        .unwrap();

    // No TurnFinished here: the only todos event can be the one after the call.
    loop {
        let event = events.recv().await.unwrap();
        if event.kind == EventKind::Todos {
            assert_eq!(event.data["items"][0]["id"], "t1");
            break;
        }
    }
}

#[tokio::test]
async fn cancel_and_connect_reach_the_harness() {
    let fixture = runner_with(Vec::new()).await;
    fixture.runner.connect("ses_1").await.unwrap();
    fixture.runner.cancel("ses_1").await.unwrap();
    assert_eq!(*fixture.fake.cancelled.lock().unwrap(), 1);
    assert!(fixture.fake.sent.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_cancel_the_harness_ignores_still_ends_the_turn_and_drops_the_harness() {
    let fixture = runner_with_stream(Vec::new(), false, Vec::new(), true).await;
    prompt_once(&fixture).await;
    let queue = fixture.steers.queue("ses_1");
    assert!(queue.is_turn_active());

    fixture.runner.cancel("ses_1").await.unwrap();

    assert_eq!(*fixture.fake.cancelled.lock().unwrap(), 1);
    assert!(
        !queue.is_turn_active(),
        "a stuck turn must not block a model change"
    );
    assert_eq!(*fixture.fake.closed.lock().unwrap(), 1);
}

#[tokio::test]
async fn a_cancel_the_harness_answers_leaves_it_running() {
    let fixture = runner_with(vec![HarnessEvent::TurnFinished {
        stop_reason: Some("cancelled".into()),
        usage: None,
    }])
    .await;
    prompt_once(&fixture).await;
    let queue = fixture.steers.queue("ses_1");
    until(|| !queue.is_turn_active()).await;

    fixture.runner.cancel("ses_1").await.unwrap();

    assert_eq!(*fixture.fake.closed.lock().unwrap(), 0);
}

#[tokio::test]
async fn a_notice_file_becomes_a_steer_at_the_next_turn_end() {
    let fixture = runner_with(vec![HarnessEvent::TurnFinished {
        stop_reason: Some("end".into()),
        usage: None,
    }])
    .await;
    std::fs::write(
        fixture.data_root.session_dir("ses_1").join("notices.jsonl"),
        "{\"text\":\"background bg_1 exited (code 0)\"}\n",
    )
    .unwrap();

    fixture
        .runner
        .prompt("ses_1", "start", Vec::<PromptImageDto>::new())
        .await
        .unwrap();
    until(|| !fixture.fake.woken.lock().unwrap().is_empty()).await;
    let woken = fixture.fake.woken.lock().unwrap().clone();
    assert!(woken[0].contains("background bg_1 exited (code 0)"));
    assert!(!fixture
        .data_root
        .session_dir("ses_1")
        .join("notices.jsonl")
        .metadata()
        .map(|meta| meta.len() > 0)
        .unwrap_or(false));
}

#[tokio::test]
async fn a_token_reported_after_the_first_send_is_saved() {
    let fixture = runner_with(Vec::new()).await;
    fixture
        .runner
        .prompt("ses_1", "hi", Vec::new())
        .await
        .unwrap();
    assert_eq!(
        fixture
            .sessions
            .get("ses_1")
            .await
            .unwrap()
            .resume_token
            .as_deref(),
        Some("tok-1")
    );
}

#[tokio::test]
async fn a_prompt_the_harness_never_takes_ends_its_turn_on_screen() {
    let fixture = runner_with(Vec::new()).await;
    let error = fixture
        .runner
        .prompt("ses_1", FAILS, Vec::<PromptImageDto>::new())
        .await
        .expect_err("the harness refused the turn");
    assert_eq!(error, "Process error: claude did not init");

    let dir = fixture.data_root.session_events_dir("ses_1");
    let events = EventLog::open(&dir)
        .await
        .unwrap()
        .replay(None)
        .await
        .unwrap();
    let kinds: Vec<EventKind> = events.iter().map(|event| event.kind.clone()).collect();
    assert_eq!(kinds, [EventKind::Error, EventKind::Status]);
    assert_eq!(
        events[0].data["message"],
        "Process error: claude did not init"
    );
    assert_eq!(events[1].data["state"], "idle");
}

async fn stored_kinds(fixture: &HarnessFixture) -> Vec<EventKind> {
    let dir = fixture.data_root.session_events_dir("ses_1");
    let events = EventLog::open(&dir).await.unwrap().replay(None).await;
    events
        .unwrap_or_default()
        .iter()
        .map(|event| event.kind.clone())
        .collect()
}

#[tokio::test]
async fn the_runner_numbers_its_events_after_the_proxys_backlog() {
    let fixture = runner_with(vec![HarnessEvent::AssistantChunk("answer".into())]).await;
    // The proxy's thinking is published unnumbered and the persister has not reached it yet.
    fixture.events.persister_started();
    fixture
        .events
        .publish(emberloop_core::events::SessionEvent::new(
            "ses_1",
            0,
            EventKind::ThinkingChunk,
            serde_json::json!({ "text": "thought" }),
        ));
    prompt_once(&fixture).await;
    // Yielding, not sleeping: the gate holds for 250 ms, far longer than these turns take.
    for _ in 0..200 {
        tokio::task::yield_now().await;
    }
    assert!(
        !stored_kinds(&fixture)
            .await
            .contains(&EventKind::AssistantChunk),
        "the answer must not overtake the thinking that came before it"
    );
    fixture.events.event_stored();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !stored_kinds(&fixture)
            .await
            .contains(&EventKind::AssistantChunk)
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the answer is stored once the backlog is");
}

#[tokio::test]
async fn a_session_whose_send_fails_is_respawned_on_its_next_prompt() {
    let fixture = runner_with(Vec::new()).await;
    let refused = fixture
        .runner
        .prompt("ses_1", "boom", Vec::<PromptImageDto>::new())
        .await;
    assert!(refused.is_err());
    prompt_once(&fixture).await;
    assert_eq!(fixture.fake.wirings.lock().unwrap().len(), 2);
    assert_eq!(fixture.fake.sent.lock().unwrap().as_slice(), ["hi"]);
}

#[tokio::test]
async fn an_idle_session_is_closed_after_the_threshold_and_resumes_on_its_next_message() {
    let fixture = runner_with_stream(
        vec![HarnessEvent::TurnFinished {
            stop_reason: None,
            usage: None,
        }],
        false,
        Vec::new(),
        true,
    )
    .await;
    prompt_once(&fixture).await;
    let queue = fixture.steers.queue("ses_1");
    until(|| !queue.is_turn_active()).await;

    fixture
        .clock
        .advance(DEFAULT_IDLE_TIMEOUT - std::time::Duration::from_secs(1));
    assert!(fixture.runner.reap_idle().await.is_empty());
    fixture.clock.advance(std::time::Duration::from_secs(1));
    assert_eq!(fixture.runner.reap_idle().await, vec!["ses_1".to_string()]);
    assert_eq!(*fixture.fake.closed.lock().unwrap(), 1);
    let dropped = Arc::clone(&fixture.fake.dropped);
    until(|| *dropped.lock().unwrap() == 1).await;

    prompt_once(&fixture).await;
    let wirings = fixture.fake.wirings.lock().unwrap().clone();
    assert_eq!(wirings.len(), 2);
    assert_eq!(wirings[1].resume_token.as_deref(), Some("tok-1"));
}

#[tokio::test]
async fn a_session_with_a_running_turn_is_never_closed() {
    let fixture = runner_with_stream(Vec::new(), false, Vec::new(), true).await;
    prompt_once(&fixture).await;
    fixture.clock.advance(DEFAULT_IDLE_TIMEOUT * 6);
    assert!(fixture.runner.reap_idle().await.is_empty());
    assert_eq!(*fixture.fake.closed.lock().unwrap(), 0);
}

#[tokio::test]
async fn a_session_with_a_pending_steer_is_never_closed() {
    let fixture = runner_with_stream(
        vec![HarnessEvent::TurnFinished {
            stop_reason: None,
            usage: None,
        }],
        false,
        Vec::new(),
        true,
    )
    .await;
    prompt_once(&fixture).await;
    let queue = fixture.steers.queue("ses_1");
    until(|| !queue.is_turn_active()).await;
    queue.enqueue(SteerKind::Notice, "later").await;
    fixture.clock.advance(DEFAULT_IDLE_TIMEOUT * 6);
    assert!(fixture.runner.reap_idle().await.is_empty());
    assert_eq!(*fixture.fake.closed.lock().unwrap(), 0);
}

#[tokio::test]
async fn exited_background_job_wakes_idle_session_once() {
    let fixture = runner_with_stream(
        vec![HarnessEvent::TurnFinished {
            stop_reason: Some("end".into()),
            usage: None,
        }],
        false,
        Vec::new(),
        true,
    )
    .await;
    prompt_once(&fixture).await;
    let queue = fixture.steers.queue("ses_1");
    until(|| !queue.is_turn_active()).await;

    let spill = fixture.data_root.session_spill_dir("ses_1");
    std::fs::create_dir_all(&spill).unwrap();
    let mut child = std::process::Command::new("sleep")
        .arg("10")
        .spawn()
        .unwrap();
    let pid = child.id();
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let start_time = stat[stat.rfind(')').unwrap() + 1..]
        .split_whitespace()
        .nth(19)
        .unwrap()
        .to_string();
    let boot_id = std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .unwrap()
        .trim()
        .to_string();
    let meta = serde_json::json!({
        "pid": pid,
        "start_time": start_time,
        "boot_id": boot_id,
        "notice_emitted": false,
    });
    std::fs::write(spill.join("bg_live.json"), meta.to_string()).unwrap();
    std::fs::write(spill.join("bg_live.log"), "bg output\n").unwrap();

    // Still running: tracked in watched_bg, no premature wake.
    fixture.runner.poll_background().await;
    assert!(fixture.fake.woken.lock().unwrap().is_empty());

    // Kill child without reaping so it transitions to zombie immediately, then poll wakes idle.
    child.kill().unwrap();
    for _ in 0..10_000 {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
        let state = stat[stat.rfind(')').unwrap() + 1..]
            .split_whitespace()
            .next();
        if state == Some("Z") {
            break;
        }
        tokio::task::yield_now().await;
    }
    fixture.runner.poll_background().await;
    until(|| !fixture.fake.woken.lock().unwrap().is_empty()).await;
    let woken = fixture.fake.woken.lock().unwrap().clone();
    assert_eq!(woken.len(), 1);
    assert!(woken[0].contains("bg_live exited (code unknown)"));

    // Subsequent polls never re-wake for the same job.
    fixture.runner.poll_background().await;
    assert_eq!(fixture.fake.woken.lock().unwrap().len(), 1);
    let _ = child.wait();
}

#[tokio::test]
async fn captured_mcp_output_replaces_harness_status_in_tool_finished() {
    let fixture = runner_with(vec![
        HarnessEvent::ToolStarted {
            id: "call-1".into(),
            name: "el_read".into(),
            input: serde_json::json!({
                "arguments": { "path": "foo.rs" },
                "path": "foo.rs"
            }),
            title: None,
        },
        HarnessEvent::ToolFinished {
            id: "call-1".into(),
            output: "Read foo.rs".into(),
            status: Some("completed".into()),
        },
    ])
    .await;

    let out_dir = fixture
        .data_root
        .session_spill_dir("ses_1")
        .join("mcp_outputs");
    std::fs::create_dir_all(&out_dir).unwrap();
    std::fs::write(
        out_dir.join("0001.json"),
        r#"{"name":"read","args":{"path":"foo.rs"},"output":"actual file contents\n"}"#,
    )
    .unwrap();

    prompt_once(&fixture).await;
    let dir = fixture.data_root.session_events_dir("ses_1");
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if EventLog::open(&dir)
                .await
                .unwrap()
                .replay(None)
                .await
                .unwrap()
                .iter()
                .any(|e| e.kind == EventKind::ToolFinished)
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("ToolFinished stored");
    let events = EventLog::open(&dir)
        .await
        .unwrap()
        .replay(None)
        .await
        .unwrap();
    let finished = events
        .iter()
        .find(|e| e.kind == EventKind::ToolFinished)
        .expect("ToolFinished event");
    assert_eq!(finished.data["output"], "actual file contents\n");
    assert_eq!(std::fs::read_dir(&out_dir).unwrap().count(), 0);
}

#[tokio::test]
async fn a_configure_model_double_failure_evicts_the_handle_and_returns_error() {
    let fixture = runner_with_stream(
        vec![HarnessEvent::TurnFinished {
            stop_reason: Some("end".into()),
            usage: None,
        }],
        false,
        Vec::new(),
        true,
    )
    .await;
    prompt_once(&fixture).await;
    let queue = fixture.steers.queue("ses_1");
    until(|| !queue.is_turn_active()).await;
    assert_eq!(*fixture.fake.dropped.lock().unwrap(), 0);

    fixture
        .fake
        .configure_results
        .lock()
        .unwrap()
        .extend([Err("acp pipe closed".into()), Err("rollback failed".into())]);
    let err = fixture
        .runner
        .configure_model("ses_1", "claude-opus-5-5", None)
        .await
        .unwrap_err();
    assert!(err.contains("acp pipe closed"), "unexpected error: {err}");
    assert_eq!(*fixture.fake.closed.lock().unwrap(), 1);
    until(|| *fixture.fake.dropped.lock().unwrap() == 1).await;

    // With the dead handle evicted, the next configure succeeds and the next prompt respawns.
    fixture
        .runner
        .configure_model("ses_1", "claude-opus-5-5", None)
        .await
        .unwrap();
    prompt_once(&fixture).await;
    assert_eq!(fixture.fake.wirings.lock().unwrap().len(), 2);
}

fn report(child: &str, summary: &str) -> emberloop_core::steer::SubagentReport {
    emberloop_core::steer::SubagentReport {
        session_id: child.into(),
        role: "worker".into(),
        ticket_path: String::new(),
        status: "done".into(),
        summary: summary.into(),
        report: format!("{summary} report"),
    }
}

async fn queued_events(fixture: &HarnessFixture) -> Vec<emberloop_core::events::SessionEvent> {
    EventLog::open(&fixture.data_root.session_events_dir("ses_1"))
        .await
        .unwrap()
        .replay(None)
        .await
        .unwrap()
        .into_iter()
        .filter(|event| event.kind == EventKind::SteerQueued)
        .collect()
}

async fn seed_held_batch(
    fixture: &HarnessFixture,
    batch: &str,
) -> Arc<emberloop_core::steer::SteerQueue> {
    let queue = fixture.steers.queue("ses_1");
    queue.set_turn_active(true).await;
    for child in ["child1", "child2"] {
        queue
            .register_batch_member(
                batch,
                child,
                emberloop_core::steer::DEFAULT_BATCH_DEADLINE_MS,
            )
            .await
            .unwrap();
        queue.enqueue_report(report(child, child)).await.unwrap();
        queue.complete_batch_member(child).await;
    }
    queue
}

#[tokio::test]
async fn a_turn_end_releases_held_batch_reports_behind_one_wake() {
    let fixture = runner_with(vec![HarnessEvent::TurnFinished {
        stop_reason: Some("end".into()),
        usage: None,
    }])
    .await;
    let queue = seed_held_batch(&fixture, "fleet").await;
    prompt_once(&fixture).await;

    until(|| !fixture.fake.woken.lock().unwrap().is_empty()).await;
    let woken = fixture.fake.woken.lock().unwrap().clone();
    assert_eq!(woken.len(), 1, "one wake for the whole batch");
    assert!(
        woken[0].contains("Batch \"fleet\" completed (2/2):"),
        "{}",
        woken[0]
    );
    assert!(woken[0].contains("child1 report"));
    assert!(woken[0].contains("child2 report"));
    assert_eq!(queued_events(&fixture).await.len(), 2);
    assert!(!queue.has_open_batch().await);
}

#[tokio::test]
async fn an_open_batch_defers_turn_end_todo_reminders() {
    let fixture = runner_with(vec![HarnessEvent::TurnFinished {
        stop_reason: Some("end".into()),
        usage: None,
    }])
    .await;
    let dir = fixture.data_root.session_dir("ses_1");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("todos.json"),
        r#"{"next":3,"items":[{"id":"t1","content":"write the parser","status":"pending"}]}"#,
    )
    .unwrap();
    let queue = fixture.steers.queue("ses_1");
    queue.set_turn_active(true).await;
    queue
        .register_batch_member(
            "fleet",
            "child1",
            emberloop_core::steer::DEFAULT_BATCH_DEADLINE_MS,
        )
        .await
        .unwrap();
    queue
        .enqueue_report(report("child1", "still running"))
        .await
        .unwrap();
    prompt_once(&fixture).await;

    until(|| !queue.is_turn_active()).await;
    tokio::task::yield_now().await;
    assert!(fixture.fake.woken.lock().unwrap().is_empty());
    assert!(queue.has_open_batch().await);
}

#[tokio::test]
async fn a_pump_exit_unwind_releases_held_batch_reports() {
    let fixture = runner_with(Vec::new()).await;
    let queue = seed_held_batch(&fixture, "fleet").await;
    prompt_once(&fixture).await;

    let mut events = Vec::new();
    for _ in 0..20_000 {
        events = queued_events(&fixture).await;
        if events.len() == 2 {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(events.len(), 2);
    assert!(!queue.has_open_batch().await);
    until(|| !fixture.fake.woken.lock().unwrap().is_empty()).await;
    let woken = fixture.fake.woken.lock().unwrap().clone();
    assert_eq!(woken.len(), 1, "one wake for the released batch");
    assert!(woken[0].contains("Batch \"fleet\" completed (2/2):"));
    assert_eq!(
        queue.pending_len().await,
        0,
        "the wake delivered everything"
    );
}

#[tokio::test]
async fn reaping_an_expired_batch_times_out_pending_members_behind_one_wake() {
    let fixture = runner_with(Vec::new()).await;
    let queue = fixture.steers.queue("ses_1");
    queue.set_turn_active(true).await;
    for child in ["child1", "child2"] {
        queue
            .register_batch_member("fleet", child, 0)
            .await
            .unwrap();
    }
    queue
        .enqueue_report(report("child1", "first"))
        .await
        .unwrap();
    queue.complete_batch_member("child1").await;
    queue.set_turn_active(false).await;
    assert!(queue.has_open_batch().await);

    fixture.runner.reap_expired_batches(u64::MAX).await;

    until(|| !fixture.fake.woken.lock().unwrap().is_empty()).await;
    let woken = fixture.fake.woken.lock().unwrap().clone();
    assert_eq!(woken.len(), 1, "one wake for the expired batch");
    assert!(woken[0].contains("timed out"), "{}", woken[0]);
    assert!(woken[0].contains("Batch \"fleet\" completed (2/2):"));
    assert!(woken[0].contains("first report"));
    assert!(woken[0].contains("timed_out"));
    assert_eq!(queued_events(&fixture).await.len(), 2);
    assert!(!queue.has_open_batch().await);
    assert_eq!(queue.pending_len().await, 0);
}

#[tokio::test]
async fn reaping_an_expired_batch_while_a_turn_is_active_does_not_wake() {
    let fixture = runner_with(Vec::new()).await;
    let queue = fixture.steers.queue("ses_1");
    queue.set_turn_active(true).await;
    for child in ["child1", "child2"] {
        queue
            .register_batch_member("fleet", child, 0)
            .await
            .unwrap();
    }
    queue
        .enqueue_report(report("child1", "first"))
        .await
        .unwrap();
    queue.complete_batch_member("child1").await;

    fixture.runner.reap_expired_batches(u64::MAX).await;

    tokio::task::yield_now().await;
    assert!(fixture.fake.woken.lock().unwrap().is_empty());
    assert!(!queue.has_open_batch().await);
    assert_eq!(queue.pending_len().await, 4);
}
