# scripts/check caps parallelism and caches stages by input

The repo's check fans out over every core but must leave memory for the daemon and its Sessions, so build jobs and test workers are capped beyond a 4 GiB reserve at 1.5 GiB per job. Stages cache by input: an unchanged client tree or an unchanged web tree reuses its green run, and a missing build always runs because the daemon embeds it.

Decisions this ADR takes over (the swept comments restated these):

- The stages fan out over every core; on a small VPS that is how the check exhausts RAM, so build jobs and test workers are capped at what memory holds beyond a 4 GiB reserve, 1.5 GiB per job.
- A stage runs in the background, logs to `target/<name>.log` and records its milliseconds; the caller waits with `wait_stage`.
- Independent stages run together because cargo locks its own target directory, so clippy and nextest never overlap.
- An unchanged client keeps its mtime so the web stage stays skippable and the bundle stays newer than every web source.
- The web stage is the slowest (install, type-check, tests, build) and its whole input is one directory tree, so an unchanged tree reuses the green run before it; the stamp is written only after the stage passes, and a missing build always runs it.
- `web_sources` names every path `web_bundle.rs` calls a source, and the bundle must stay newer than all of them: that test compares modification times and a checkout rewrites them.
- A cache miss is charged to the first byte that moved, and the differ's selftest keeps the path arithmetic honest: a wrong path sends the reader to the wrong turn.
- The installable app's icons are rendered, never exported by hand: a committed PNG that no longer matches `docs/logo.png` is a brand image the user edited and never saw in the app.
- Focused loop check (`check-changed`): a changed crate, its dependents, and the full check when something shared (manifest, lockfile, scripts, config) changed; reverse dependencies are anything that names a selected package in its deps.

Modules: `scripts/check`, `scripts/check-changed`, `scripts/changed-packages`
