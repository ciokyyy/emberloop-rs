# Daemon lifecycle, API security/caching, and supervision

Daemon and API runtime decisions beyond earlier ADRs:

- **Daemon binary & updates (`lib.rs`, `binaries.rs`, `update.rs`):** `daemon_exe()` resolves the executable path safely even after an in-place upgrade marks the running binary `(deleted)` on Linux; local/release updates swap atomically, drain idle Sessions before restart, write a single update-notice event in `store_resent_notice`, and lock concurrent external-binary version checks.
- **Idle & batch lifecycle (`runner.rs`, `idle.rs`, `codex.rs`):** The idle reaper closes harnesses idle past threshold only when no turn, steer, or background job is active, using an injectable clock for tests; expired `spawn(batch=...)` barriers synthesize `timed_out` reports and wake idle parents; `codex` auth polling skips sleeps in tests.
- **API routes & caching (`attachments.rs`, `build.rs`, `files.rs`, `models.rs`, `persist.rs`, `push.rs`, `routes.rs`, `status.rs`):** Prompt attachments stay git-ignored under `.emberloop/files/<session>` using `create_new` collision avoidance; `files.rs` canonicalizes paths under Project/Session roots with `MAX_FILE` caps; `status.rs` caches storage metrics for 30s; `push.rs` withholds Web Push while a page heartbeat is within 30s (`GRACE`); `build.rs` bounds ticket frontmatter parsing and serializes `build.json` writes under lock.
- **Auth & digest (`claude_login.rs`, `digest.rs`):** OAuth token capture parses PTY output stripped of terminal escapes and redacts secrets from `digest` reports.

Modules: `crates/daemon/src/`, `crates/api/src/`
