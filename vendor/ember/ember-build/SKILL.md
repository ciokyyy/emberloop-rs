---
name: ember-build
description: Use when implementing a ticket, fixing a bug or making any code change. Runs the per-ticket loop in one long-lived Session - capture the starting point, test first, find the root cause before any fix, prove every claim with fresh command output - then hands the diff to ember-review.
metadata:
  origin: agent
---

# Ember build

Three laws hold for every change:

1. No production code without a failing test first.
2. No fix without a root cause first.
3. No claim of "done", "fixed" or "passing" without fresh command output that shows it.

A ticket that ships an operator script or runbook also reads `references/operator-scripts-and-runbooks.md` before writing either.

A ticket that adds or changes TypeScript also reads `references/typescript.md`. A ticket that adds or changes Rust also reads `references/rust.md`. A ticket that adds or changes a `.svelte` or `.svelte.ts` file also reads `references/svelte.md`.

## Start of a build

Entering from a handoff note (`.scratch/<slug>/README.md`) or with more than one ticket:

1. Link the spec so the sidebar shows it: in `execute`, call `tools.call("build", spec="<slug>")`, also when the spec holds a single ticket, whenever its tickets have frontmatter. An error starting `400:` means the spec has no frontmatter tickets or its path escapes the Project: stop and report it to the user. Any other error gets one line in `build-log.md` (create the file if needed) and the build continues. Call it again once, when the first ticket becomes `in-progress`.
2. Read the README, `decisions.md` and `design.md`, then run `scripts/tickets .scratch/<slug>/issues` (the script in this skill's folder; `python3 -I <absolute path>`). Disk is the truth for progress.
3. Create one `todo` list: one item per ticket in order, content `NN <title>`, status from the ticket's `status:` (`todo` is `pending`, `in-progress` and `in-review` are `in_progress`, `done` is `completed`). The user watches this card; it mirrors the files and never replaces them.
4. Create `.scratch/<slug>/build-log.md` when it does not exist.

## The ticket loop

For each ticket, lowest unblocked number first:

1. Start. Record the ticket's absolute path. Capture the starting point before any edit: `git rev-parse HEAD` (no commits yet: use the empty tree `4b825dc642cb6eb9a060e54bf8d69288fbee4904`). Record pre-existing dirty files from `git status --short`; they are not part of this ticket. Set the ticket `Status: in progress`. When the ticket already claims `done` or `in progress`, prove that claim before editing: run the repository's check command and `git log --oneline` over the ticket's paths. Green code with a committed diff means the remaining work is the record, not the code.
2. Build it test first (below). Change only what the ticket needs: minimum code that solves it, no speculative abstractions, configurability or error handling for impossible scenarios, and no dead code "for the next ticket". Before you delete code you did not write for this ticket, find out why it exists (`git log -S<symbol> --oneline`, `git blame`); delete it only when that reason is gone, and say so in the report. Keep edits surgical: do not reformat, refactor or rewrite comments on untouched code; remove only imports, variables or helpers orphaned by your edit; report pre-existing dead code instead of deleting it unless the ticket asks. Patch by syntactic unit: when a range replaces an import, include every import it held; when it replaces a block interior, account for the closing line so no orphan brace survives; a single-line range on the head of a multi-line expression drops its continuation lines. Read the range back and run the type gate after each patch, because these break only at the gate; after an insert, read the line after the range too, because a body that restates the old last line leaves a duplicate. A hunk that deletes a field or builder call can also swallow an unrelated adjacent line (a bootstrap `ensure`, a default): read the hunk's neighbours, because the type gate and tests stay green without a deleted side-effect call. Format only with the repository's own formatter, run through its gate command; a one-off `npx prettier` or package-wide formatter over an edited file reformats untouched lines, buries the ticket diff, and undoing it means reverting the whole file and reapplying your hunks from the ticket, because `git checkout -- <file>` takes every uncommitted hunk with it.
3. Update the docs the ticket lists, including the nearest `AGENTS.md`. Correct the sentence that is now false instead of appending a new one beside it: a line that says a case cannot happen must name the new exception. When the ticket adds user-facing copy, use the glossary's preferred terms and grep the new strings for its `Avoid` list; a banned synonym is a review blocker. A comment you add to code follows `ember-comments`: only a decision record, ideally as an ADR; an excuse comment is a defect.
4. Verify (below): focused tests, then the repository's full check command once.
5. Review: only after step 4's test, build and lint gates are green in this run, so reviewers do not spend time on a red tree. Run `ember-review` with the ticket path and starting point. End the turn after the spawn and make no edit or build until both reports arrive; do not `sleep` or poll.
6. Set the ticket `Status: done` once both reports arrive with no open blocker and every acceptance criterion is checked, whether or not a commit exists; record "uncommitted" in the ticket and your report, because the commit is a separate decision only the user makes. A criterion another ticket owns, or a gate left red on a pre-existing finding, stays unchecked with a one-line pointer to the owning ticket or the pending user decision, and `Status: in progress` stays so the ticket still shows the open work; a tick that hides a deferral costs the next reader the whole recheck. A criterion that counts call sites or quotes line numbers can go stale after earlier tickets: recount the current tree, and annotate the new count in the ticket instead of forcing the code to match the old number. When the user authorizes it and the checks pass, commit with files staged by name; never `git add -A` on your own judgement. Before a commit-and-push request, check `git remote -v` and the branch upstream: with no remote there is no push, so report that with the commit instead of promising both. Stage only the ticket's paths, and when a shared file's hunks mix another stream's uncommitted work, name which hunks are the ticket's and ask for the scope: committing that file whole publishes the other stream, and the ticket's paths alone may not build until that stream commits. When the user answers an explicit whole-tree commit ("commit all"), that answer is the scope decision: `git add -A` runs then, and the commit body names the other streams it carries plus any build risk, because the commit is no longer the ticket alone. A phase commit after every ticket is done is also a scope decision: verify every `git status --short` entry belongs to the phase, stage those paths, and keep ignored secret files and tracked local telemetry (for example `.agents/skills/.usage.jsonl`) out of the index; confirm with `git diff --cached --name-only`.
7. Compress the ticket's turns. Keep verbatim: ticket path, starting point, commit SHA, check command and result, any open finding. Then take the next ticket.

When the build stops before the ticket is done (the user interrupts or redirects, or a blocker appears), stop editing at once and write the state into the ticket file: keep `Status: in progress`, tick only the criteria that hold, add `## Implemented so far (uncommitted)` listing each file and what changed, and `## Still to do` with the last check result and the next concrete step. The ticket is the handoff record; the user reads it instead of the diff.

## Excuses that skip a step

A scan of 16 stored builds (`emberloop-rs-session-diagnostics`, `scripts/ember_compliance.py`) found 6 that edited source before the ticket was `in-progress`, 3 that ran one reviewer instead of the pair, and 2 that left no record. Each excuse below reads reasonable when you think it. Do the step.

| Excuse | Do instead |
| --- | --- |
| "It is a small change, I will mark the ticket after." | Set `status: in-progress` and record the starting point before the first source edit. The ticket file is the only progress the user can see. |
| "The check is green, review would repeat it." | Spawn both reviewers in the same turn. The spec reviewer reads the ticket, the standards reviewer reads the diff; the check proves neither. |
| "I will write the record at the end." | Change the field on the transition, in the same turn as the work. An end-of-build record is reconstructed, not observed. |
| "The code works, I will add the test after." | Delete it and rewrite it test first. |
| "The test is wrong or flaky." | Treat it as a verdict on the code until you show otherwise. Never loosen, skip or retry it to reach green. |
| "One `allow`, `@ts-ignore` or `.skip` lands this." | Fix the cause. `ember-review` greps the diff for every lowered bar and reports each hit. |
| "I am sure it passes." | Run the command fresh and read the output ("Verify before you claim"). |
| "The spec does not say, I will ask the user." | Mechanical: decide and log it. Real decision: park the ticket ("The ticket record"). |

## The ticket record

Ticket fields live in the frontmatter: wherever this skill or `ember-review` says `Status: x`, it means `status: x` there, and `Status: in progress` means `status: in-progress`. Change a field on each transition and flip the matching `todo` item in the same turn:

- Start: `status: in-progress` and `starting_point:`.
- Review: `status: in-review`.
- Done: `status: done`, `review:` (the path of the two reports, or the ticket's `## Review` section), `check:` (command and result on one line), `commit:` (the SHA, or `uncommitted`), `docs:` (the page, confirmed to exist, or `none`). Then run `scripts/tickets --check .scratch/<slug>/issues`; a failure means the ticket is not done.

A question the spec does not answer, mid-build:

- Mechanical, meaning a wrong guess costs one reversible edit and touches no behaviour the spec states (a name, a file location, an order): decide it and append `NN: <choice>. Why: <reason>.` to `build-log.md`.
- Real decision: set `status: parked`, add a `## Parked` section to the ticket (question, options, your pick), mark its `todo` item `NN <title> (parked)` and leave it `pending`, then take the next ticket that no parked ticket blocks.
- Do not ask the human mid-build. Ask when nothing unblocked is left.

Commits follow the README's `commit:` line. `commit: per ticket` is the user's word: after both reports pass and the check is green, commit with files staged by name. `commit: none` leaves the tree uncommitted and the ticket says so.

When nothing unblocked is left, run `scripts/tickets --check --final .scratch/<slug>/issues`. The report to the human is its table, the check result, and one line per parked ticket with its question and your pick. That is the first time the human is asked.

## End of a build

When every ticket is done or parked, call `tools.call("build", spec="<slug>", end=True)` in `execute` as the last step: the spec's sub-line leaves the sidebar and its page says the build ended. The call is idempotent; a `404:` means this Session never linked that spec, so there is nothing to end.

## Closing tickets whose code already landed

A request to finish a phase or implement every ticket can arrive after the code landed and only the record went stale: unchecked criteria, `Status: in progress`, and caveat lines naming a red gate or an `uncommitted` tree. Triage before editing: list the unchecked criteria across the ticket files, run the gate they name, and match the ticket paths against `git log --oneline`. Costly work is done when the gate is green and the diff is committed; the tickets then need their evidence recorded, not their code rebuilt.

- Tick a criterion only on fresh output from this session, and rewrite the caveat beside it to the same result. A green tick left next to "blocked only by" text sends the next reader into a recheck.
- Map the design's item numbers to the ticket files before declaring a phase complete: a design says "item 20 first", and the ticket that carries it can have a different number.
- When one batch patch touches the same criterion line in many ticket files, find each anchor below the header lines, because a status or summary line can contain the same words, and two ops on one line are refused as overlapping. Strip the read view's `N→` gutter before matching line text.
- Record the phase's state once in the plan file the phase came from: a line naming the commits, the check result, and what is left. Operator and live checks belong there as remaining work, not as code.

The Session stays alive across tickets. It remembers why each decision was made; `compress` keeps it lean. Do not start a new Session per ticket.

## Test first

- Red: write one test for one behaviour, with a name that states the behaviour. Use real code; mock only what you cannot run. Assert exactly the contract the ticket or design records; a stricter rule you add (a minimum length, a format check) is an unrecorded decision and its failure message names the wrong cause.
- Test list first: before planning any test, list the acceptance criteria and search the repository for tests that already cover each one. For every test you would add, find the closest existing test and extend it where it already sets up the case. A new test names that closest test and says why it cannot be extended. Granular one-assert tests an agent adds per criterion are the main source of test bloat.
- A changed default or config value: test the behaviour it drives, read through the production mapping (for example the private settings-to-policy function, reached from the module's own test child), not `Default::default().x == N`. An equality test only restates the number; the behaviour test proves the value reaches the code that uses it, and still fails before the edit.
- Verify red: run it. It must fail for the expected reason, not from a typo, a compile error or a missing fixture. A test that passes at once proves nothing; fix the test. A red run that only reports a missing new symbol (an undefined task name, a module that does not exist, an unimplemented export) proves the wiring, not the behaviour: add that symbol alone, run again, and make the behavioural assertion fail before implementing the behaviour. When an earlier layer already removes the trigger (a filter, allowlist or upstream guard the test cannot reach), a named acceptance test cannot go red: keep it as the end-to-end pin, state which new line it leaves unproven, and pass that gap to review instead of faking a seam.
- Isolate: a new test owns its data and shares no mutable state (fixture, global, fixed port or path, env var) with other tests. Run it alone before the suite; it must pass by itself and in parallel (`references/writing-good-tests.md`, Principle 3).
- Green: write the least code that passes it.
- Verify green: run the test, then the suites the change can reach. Report every failure by name, even one you think is unrelated.
- A failing test is a verdict on the code, not the test. Fix the code. Change a test only when its old expectation was itself the bug, and say why in the report. Never loosen an assertion, skip, delete or add a retry to a test to reach green.
- Refactor with tests green, then run them again.

Code written before its test is deleted and rewritten test first. Skip the test only when the user agrees: throwaway prototypes, generated code, pure config. Hard to test means the design needs a seam; say so instead of skipping. For a bug, the first test reproduces the bug and fails.

A ticket with a `Prototype:` line: read the prototype in a temporary worktree, never in the main tree: `git worktree add <tmp> HEAD && git -C <tmp> apply <absolute patch path>`, then `git worktree remove --force <tmp>` when done. Copy its markup structure, layout and class names; derive logic and state from the ticket's criteria. Write the production code test first, never apply the patch to the working tree, and verify against the criteria and the decisions, not against the prototype alone.

Good tests (details in `references/writing-good-tests.md`): name the production change that would make the test fail; derive expected values independently (never recompute them with code under test); assert behaviour, not that a mock was called; keep test-only code out of production; know a dependency's side effects before you mock it. A privacy boundary needs one test per path that carries the field: the realtime row's hidden list and the server serializer's allowlist each get an assertion, including an unknown key so the serializer fails closed. A counter assertion starts from the fixture's seed, not zero: read the fixture's initial value, then state only the increments the production path adds, or the test fails on the fixture instead of the behaviour. A test for an absence (no marker, no stored record, no file) also drives the reader of that state to its not-found result: a bare `!contains` assertion passes whenever the code fails before the write it should have made.

## Renames and bulk rewrites

A pure identifier rename is one mechanical rewrite, not a patch per site: `grep -rl` the OLD name across code, tests, fixtures and docs, assert the exact occurrence count per file, replace, assert zero remain, then run the formatter and read the diff yourself. A ticket or design list of files is a starting point, not the whole set; construction sites in test files and fixtures are what a rename misses. When a count differs, read the file and correct the expectation before rewriting; never drop the assertion. Run the formatter after the rename, because new names reorder imports.

## Debugging

Use this for any bug, failing test or surprise, before you change code. Redact any secret as `<REDACTED>` in commands, logs and outputs you show.

1. Feedback loop first. Build a tight red signal before reading code to theorize: a failing test, curl/HTTP probe, CLI snapshot diff, headless browser script, replayed trace, fuzz loop or bisection harness. Watch it fail with the exact symptom reported.
2. Investigate and minimize. Read the whole error, stack trace and recent changes (`git log`, `git diff`). Shrink the repro until every remaining input, config and step is load-bearing. Log what enters and leaves boundaries with a unique prefix (`[DEBUG-<id>]`) so one `grep` deletes all probes later, and trace the bad value backwards (`references/root-cause-tracing.md`). For performance regressions, measure a baseline and bisect instead of logging.
3. Compare and hypothesize. Compare against similar working code and list every difference. Generate 3-5 ranked falsifiable hypotheses ("if X is the cause, changing Y does Z") before testing any; show the list when the user is present so domain knowledge can re-rank it. Test one variable at a time.
4. Fix. If a regression test would sit on too shallow a seam, flag the missing seam instead of trusting a false-confidence test. Otherwise turn the minimized repro into a failing test at the real call-site seam, make one fix at the root cause, and verify against the original un-minimized scenario. Add checks at each layer the bad value crossed when that prevents a repeat (`references/defense-in-depth.md`). When the root cause is a class of mistake rather than one slip, also apply "Corrections become checks" below. Replace sleeps and timeouts in tests with waits on the real condition (`references/condition-based-waiting.md`). Find a test that pollutes shared state with `references/find-polluter.sh`.
5. Clean up. Confirm every `[DEBUG-<id>]` probe and throwaway harness is removed, and state the confirmed root cause in the commit or report.

After three failed fixes, stop. The architecture is the likely problem; bring the evidence to the user before a fourth attempt. In a build from a handoff note the user is not there: set the ticket `status: parked`, write each attempt and the last output under `## Parked`, and take the next unblocked ticket. Red flags that mean go back to step 1: theorizing before a red loop exists, "quick fix for now", several changes at once, a fix you cannot explain.

## Corrections become checks

When the user or a reviewer corrects you, or a bug's root cause is a class of mistake (a misused API, a forbidden import direction, a copied workaround, a pattern the codebase already bans in prose), ask before you patch: can a lint rule, type, test or dependency-boundary check make this class impossible? If yes, add that check in the same ticket, make its error message name the root-cause fix, and clean the existing violations, because agents copy whatever the codebase already shows. Write prose in the nearest `AGENTS.md` only when no check can express the rule, and delete the prose rule when a check replaces it. Never raise a threshold or add an `allow` to land the check; fix the violations or split the code.

## Verify before you claim

Before any claim of status: name the command that proves it, run it fresh and in full, read the output and the exit status, then state the result with the evidence.

Capture the status before you filter the output: `cmd > /tmp/out.log 2>&1; status=$?; tail -20 /tmp/out.log`. In a pipeline such as `cmd | tail`, `$?` is the viewer's status, so a failing check reads as a pass. A check run as a background job must end with `exit $status`: a trailing `echo status=$?` leaves the job's own exit status 0, so the runner reports success for a failed check. Capture with `cmd; status=$?`, not `${PIPESTATUS[0]}`: the harness shell is `sh`, where that expansion is a syntax error after the command already ran, so a successful commit reports failure.

| Claim | Needs |
| --- | --- |
| Tests pass | Test output with 0 failures, this run |
| Build or lint clean | Exit status 0, this run |
| Bug fixed | The test of the original symptom passes |
| Feature works | The real entry point exercised the way a user does (CLI, HTTP call, or browser via `browser-exploration` for UI), with the observed output; passing unit tests alone do not show this |
| Regression test works | It failed without the fix and passes with it |
| Subagent finished | You read the diff yourself; its report is not evidence |
| Ticket done | Each acceptance criterion checked line by line |

Words such as "should", "probably" or "seems to" mean you have not verified. Run the command.

A check that fails only on its total time budget while every stage reports green is a cold-build overrun: rerun it once warm and report the overrun. Never raise, skip or soften the budget.

A single test that times out in an otherwise green `nextest` run usually hit parallel-host load, not a regression: rerun that one by name and, when it passes in isolation, report both runs as a flake instead of claiming a clean pass or a broken build.

A gate stage that regenerates committed artifacts and diffs them against `HEAD` (an OpenAPI snapshot, a generated schema) fails while those artifacts are uncommitted, however correct the content: prove the regeneration stage itself is green and idempotent, record the caveat in the ticket, and let the commit close it. Never "fix" it by regenerating again or hand-editing `HEAD`'s copy.

A gate stage that fetches a floating tool (`bunx <tool>` with no pinned version) can go red on findings that pre-date the ticket when a newer release adds checks. Prove a finding is pre-existing before attributing it: `git status --short` shows its file unmodified and `git show <startingPoint>:<file>` matches. Record the command and the finding list in the ticket; leave out-of-scope files alone, because editing them to buy a green gate mixes another owner's work into the ticket diff. When the user authorizes clearing those findings, fix each at its root (delete an unused export or drop `export` when the symbol is internal, move a test-only package to `devDependencies` and refresh the lockfile, point an alias import at a relative path), rerun the same gate, and record the finding list in the ticket.

On a Rust change, run the crate's clippy before the full check so a lint failure costs seconds, not the gate. A new lint such as `clippy::cognitive_complexity` means the branch belongs in a named helper that returns the decision: extract it and re-run instead of adding an `allow`.

When `mitts` is on PATH, run the focused Rust checks through it: `mitts check --workspace`, `mitts clippy --workspace --all-targets -- -D warnings`, `mitts test --workspace --tests --no-fail-fast`. It reads the same `Cargo.toml` and `Cargo.lock` and shares compiled dependencies across checkouts and worktrees, so a fresh `target/` (new worktree, parallel agent) takes roughly 40 to 60 percent of Cargo's time. After an edit in a warm `target/` it is no faster than Cargo, and `mitts test` reruns every test and is slower than `cargo nextest`; use nextest there. `scripts/check` stays the gate: it uses Cargo. Mitts is pre-release: a result that differs from Cargo's is a finding to report, not a reason to skip the Cargo run. Doctests were not measured; `cargo test --doc` still covers them. Measured on emberloop-rs (2026-11-28, one run each): clippy from a fresh `target/` 25 s against 68 s, tests 87 s against 138 s.

## Delegating to workers

Write the code yourself by default. Use workers when the user asks for it, or for disjoint tickets that can run at once.

- Tier `mid` unless the user allows `top`. One owner per file or ticket; two workers never edit the same file.
- The worker reads the ticket file and this skill; its brief names the ticket path, starting point, files it owns, the focused check command, and "end with a submit call".
- Keep a worker alive across tickets with `steer`; one long-lived worker running tickets in sequence beats a new spawn per ticket.
- Workers run scoped checks; you run the full check once, after their diffs land. Serialize heavy builds if the repository has a lock (for example `flock /tmp/<repo>-build.lock <command>`).
- Read every worker diff before review. A worker report that says "done" proves nothing.

## Credits

The test-first, debugging and verification rules come from obra/superpowers, MIT, copyright Jesse Vincent, https://github.com/obra/superpowers at commit 22f0b46. The `references/` files and `references/LICENSE-superpowers` are unmodified copies. The ticket loop, tight debugging loop and tautological-test rule draw from Matt Pocock's `implement`, `diagnosing-bugs` and `tdd` skills; surgical-change and simplicity rules draw from `ForrestChang/andrej-karpathy-skills` (MIT), rewritten for Emberloop.
