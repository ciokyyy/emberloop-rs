# Compression pipeline: keep an answered question list

* Status: shipped in `7686206` ("Compression fixes from the retro"); kept as the decision record. Revision 8 closed the decision after stage-9 review and cut the plan into two ember tickets (`## Session Runbook`). Review history is in `## Corrections Applied`; the six stage reports from that review sit beside this file.
* Scope: the preserved-tail size in `crates/proxy`, and the prompt text a model reads when it folds.

## Terms

* **Fold**: replacing a range of conversation turns with one summary turn, stored as a block.
* **Block**: the stored record of one fold, `spill/blocks/b<N>.json`, restorable with `decompress`.
* **Turn**: one element of `contents`. Indices are 0-based and a range's `end` is exclusive, so `81..115` covers turns 81 to 114. The marker line renders the same block as inclusive `Compressed turns 81–114`.
* **Preserved tail**: the newest turns that `validate_range` refuses to fold, sized by `preserve_recent_messages`.
* **Nudge**: a proxy-injected message asking the model to fold.
* **Preflight fold**: an automatic fold the proxy performs before forwarding a request that would exceed the context window.
* **Protected tools**: tools whose results never fold, named in `compress.protectedTools`.
* **Doctrine**: prompt text a model reads, as opposed to **kernel**, the proxy's Rust code.
* **D1a**, **D2a**: the selected design items in `## Design`.

## Problem

A fold removed the assistant's own numbered question list while keeping the user's answers, and the next turn could not use the answers.

Session `ses_6bfb0e87c52a` (project `proj_dfc05a1a3094`, model `claude/sonnet`):

1. The agent asked eight numbered questions and told the user they were decision points.
2. The user answered questions 1 to 8.
3. The agent called `compress` with ranges `8..80` and `81..115`.
4. Block `b9` holds that second range. The last original turn, index 114, is the eight-question message. The user's answers sat in the preserved tail at index 115 and after.
5. The summary quotes the answers verbatim, because the agent could read them outside its range, and records only its own reading of each question. The question texts are not in the summary.
6. A later turn referred to the answers by number. The agent replied: "**Your 2–8 answers.** I can't see the list of questions they answer, because my last message was lost when the session ended."

The stored block still holds the question texts, and the summary turn the fold leaves names its block and turn range. Recovery was discoverable; the question texts were missing from the summary.

Two causes, and the fix covers both cheaply. The doctrine cause is the missing rule: no live prompt text says a numbered answer needs its question. The kernel cause is arithmetic: three turns were preserved, so the question turn at index 114 sat just outside the boundary. A four-turn tail would have refused that exact fold. Folding a model turn that other turns answer by number is the failure to prevent, and the cheapest kernel change is one larger default.

## Evidence

Incident evidence lives under `/root/.local/share/emberloop-rs/`, outside the repository, so it can be inspected but not checked from a clone.

* Events: `/root/.local/share/emberloop-rs/sessions/ses_6bfb0e87c52a/events/000000.jsonl`, compress action at seq 10136, ranges `8..80` and `81..115`. The write follows a nudge at seq 10131 (`nudge: first`, `sinceLast` 15745).
* Block: `/root/.local/share/emberloop-rs/sessions/ses_6bfb0e87c52a/spill/blocks/b9.json`, `start` 81, 34 originals, summary 3607 characters, topic "User decisions 1-8, prod checks, landing text fixes b7bff3b, redeploy start". Original index 33 of 34 is the eight-question turn. The summary opens with "USER DECISIONS (turn after my 8-question list), verbatim".
* Guard state at the fold: `preserve_recent_messages` is 3, from `/root/.local/share/emberloop-rs/settings.json:74` and the compiled default at `crates/api/src/state.rs:75`. `validate_range` therefore required `end <= turn count - 3`, so the turn count was 118: at least 118 because `81..115` was accepted, and at most 118 because adding one turn would have put index 114 inside the preserved tail instead. The last three turns were the answers and what followed them. The eight-question turn was neither in the preserved tail nor the latest user message, because it is a model turn. The refusal clauses were satisfied, not bypassed.
* Boundary arithmetic, from that state: with a preserved tail of 3, `81..115` is accepted and the question turn folds. With a tail of 4, the same range is refused, because `115 > 118 - 4`. This is what test 1 pins.
* Blocks `b1` to `b8` each start at turn 1 and contain no summary turn of an earlier block, so re-summarising did not cause this loss. The loss happened inside one fold.
* Counts from that session: 46 compression events, 14 compress actions, 11 first nudges, re-nudge deltas of 15477, 15221, 15915, 17771, 16700, 17878, 17911, 16301 and 15745 tokens.
* Not established: that the agent's "lost when the session ended" sentence was about compression at all, and whether any compress call was refused earlier in the same session. `validate_range` refusals return as tool errors and write no event.

## Goals

1. A summary keeps an assistant question list that later turns answer by number: the question texts verbatim, with the answers beside them when the answers are in the range.
2. A fold of the incident's shape is refused by the tail guard at the distance the incident shows.
3. The change adds one default value, two prompt clauses, two `DROP` sentences and three tests, and nothing else.

## Non-Goals

* The restore rule, which already ships (see `## Alternatives Rejected`).
* A token-based preserved tail, re-filed with a revival trigger (see `## Alternatives Rejected`).
* Re-nudge pressure, and the mismatch between ranges the nudge advertises and ranges the guards accept. Recorded separately, D3.
* Provider timeouts and the single-rung `smol` tier. Separate incidents.

## Current Behaviour

`compress` request path, `crates/proxy/src/server.rs:1698-1702`, with the lock line elided:

```rust
let calls = parse_compress_calls(&call.args)?;
refuse_block_folds(contents, &calls)?;
refuse_cache_costly_folds(contents, &calls)?;
// let mut compressor = lock(&runtime.compressor)?;
let folded = compressor.compress_batch(contents, calls, &compress_policy(settings))?;
```

Range validation runs inside `compress_batch`, in `NativeCompressor::validate_range` (`crates/proxy/src/compressor.rs:864-917`):

* tail: `let keep = policy.preserve_recent_messages.min(turns); if call.end > turns - keep { "range {}..{} includes the last {keep} preserved turns" }` (`:885-891`).
* latest user turn: `latest_user_turn` plus `is_user_message`, which excludes tool results, transient nudges and summary turns (`:836-856`); refused when the range contains that index (`:892-899`).
* protected content, protected tools and split call pairs are refused by later clauses of the same function.

Every path reaches that function. The automatic preflight fold calls `compressor.compress_batch(contents, vec![call], &policy)` at `crates/proxy/src/server.rs:990`, with its range end from `compressible_end(contents, policy.preserve_recent_messages)` at `crates/proxy/src/server.rs:972`.

`compressible_end` (`crates/proxy/src/server.rs:1186-1194`) clamps to `min(turn count - preserve_recent_messages, latest_user_turn)`, and `compressible_view` (`:1198-1200`) derives the nudge and status ranges from it (`inject_nudge`, `:1248`; `acp_status_text`, `:1745`). `validate_range` and `compressible_end` already compute the same quantity from the same setting, so a larger default reaches every path without new code.

`preserve_recent_messages` defaults to 3: `crates/api/src/state.rs:75`, documented at `docs/architecture.md:96-97`, initial Svelte state at `web/src/routes/+layout.svelte:73`, Web-test fixture at `web/src/lib/components/Settings.test.ts:25`, generated schema default at `openapi.json:2219` and `web/src/lib/api/schema.d.ts:811`. The Settings slider (`web/src/lib/components/Settings.svelte:246-249`) labels the field and states no default.

Doctrine the model reads:

* `crates/prompts/prompts/compress.md:1` (tool description, on every request that injects the `compress` tool): "`summary` is the only record of those turns after the fold, so keep paths, commands, error strings, numbers and identifiers exact".
* `crates/prompts/prompts/nudge.first.md:17` and `crates/prompts/prompts/nudge.pressure.md:16`: the summary "becomes the only record of the replaced conversation", and a later reader should continue "WITHOUT needing the original".
* The existing quote rule, `crates/prompts/prompts/nudge.first.md:27` and `crates/prompts/prompts/nudge.pressure.md:26`: quote user intent verbatim "ONLY WITH their turn number", with one exception spelled out on the same line.
* `KEEP VERBATIM` sections (`nudge.first.md:19`, `nudge.pressure.md:18`) and their `DROP` sections (`nudge.first.md:34`, `nudge.pressure.md:33`); open questions are KEEP items at `nudge.first.md:31` and `nudge.pressure.md:30`. The `DROP` lists discard "Back-and-forth discussion and self-corrections once the final position is captured" (`nudge.first.md:39`, `nudge.pressure.md:38`).
* `nudge.emergency.md` is a header concatenated with the pressure body at compile time (`crates/prompts/src/defaults.rs:29-33`), so the pressure doctrine ships in that template too.
* `nudge.tier2.md` and `nudge.tier3.md` carry no KEEP or DROP list, only "Keep exact paths, commands, error strings, numbers and identifiers".
* `policy.md:18` (system text): "Write the summary yourself; it is the only record of the folded turns."

No live text names an assistant question list, and none says a numbered answer needs its question.

## Design

### D1a Raise the preserved tail from 3 to 4

Change the default at `crates/api/src/state.rs:75` to 4, with `docs/architecture.md:96-97`, `web/src/routes/+layout.svelte:73`, the Web-test fixture at `web/src/lib/components/Settings.test.ts:25`, and the generated schema following it. No new code: `validate_range` and `compressible_end` read the same setting, so the compress path, the preflight fold, the nudge ranges and the status text all move together.

Four, not six, because four is what the evidence supports: with a preserved tail of 4 the incident fold `81..115` is refused, and six would double the permanent raw-context cost of a change that fixes one case. A user who set another value keeps it; this changes the compiled default only.

The cost is one more raw turn in every request, including whatever tool result it holds.

### D2a Two prompt clauses

Selected placement, three edits, with the wording fixed here so the implementer chooses nothing:

1. Append one sentence to `crates/prompts/prompts/compress.md:1`, after the sentence about exact paths and numbers:

   > When later turns answer an assistant question list by number, keep each question text verbatim with its number, and put each answer beside its number.

2. Extend the existing quote rule at `crates/prompts/prompts/nudge.first.md:27` and `crates/prompts/prompts/nudge.pressure.md:26` with one clause, at the end of that bullet, after the long-message sentence:

   > The same applies to an assistant question list that a later turn answers by number: keep the question text with the number, because after the fold the summary is the only copy of the questions.

3. Append one exception to the `DROP` bullet at `crates/prompts/prompts/nudge.first.md:39` and `crates/prompts/prompts/nudge.pressure.md:38`:

   > A question list that a later turn answers by number is not back-and-forth discussion; keep it with its answers.

`crates/prompts/prompts/nudge.emergency.md` inherits the pressure copy through the concatenation at `crates/prompts/src/defaults.rs:29-33`.

The rule covers four cases:

* a question list inside the range: copy the question texts verbatim, with their numbers;
* answers inside the range: copy them beside their numbers;
* answers outside the range: may be imported as values, as today; never required;
* answers whose question list already sits in an earlier block: copy the question text or its label beside each answer, because `refuse_block_folds` (`crates/proxy/src/server.rs:1793`) forbids folding that block again.

A fold made before the user answers still keeps the questions, because the next turn needs them.

The `compress` tool description ships as the `ToolSpec` description at `crates/proxy/src/wire.rs:331-333` (`description: text(prompts::COMPRESS)`), so the `default_text(COMPRESS)` assertion guards the text that ships.

### D3 Record nudge pressure separately

Two findings belong to another document. `RENUDGE_GROWTH_TOKENS` (`crates/proxy/src/nudge.rs:31-32`) has no reference attribution, unlike its neighbours, so its 15_000 is this project's own; nine re-nudges in one session, tested at `crates/proxy/src/nudge.rs:275-286`, are its cost. Separately, the nudge advertises ranges from `compressible_end` and `foldable_runs` only, so it can offer a fold that `refuse_block_folds` (`crates/proxy/src/server.rs:1793`) or `refuse_cache_costly_folds` (`crates/proxy/src/server.rs:1810`) then refuses. Filtering advertised ranges through the refusal predicates is the smaller fix, and it is out of scope here.

## Alternatives Rejected

* **A token-based preserved tail (D1b).** It is YAGNI against the evidence: the incident was about distance from the tail, not turn size; it does not prevent recurrence, so D2a carries the rule; and tokens are the fold's payoff, not its cost, so the floor protects the single most valuable thing to fold. It would also add a policy field, a new unit, two constants, two signature changes, three call-site edits, a refusal branch and a second notion of "recent". Worse, it would make fold legality depend on the request `window`, so the same conversation would fold under one model and not another. Revival trigger: evidence of a loss where size, not distance from the tail, was the cause.
* **Token sizing while `truncate_emergency` mangles recent turns (D1b premise).** `truncate_emergency` (`crates/proxy/src/server.rs:1090-1156`) rewrites every function response over 4000 characters to about 3000 for as long as `emergency_truncated` is set, and that flag is sticky until a fold (`server.rs:223-227`). A large recent turn inside any token floor is already mangled with no block and no marker, so a token floor cannot claim to preserve recent content until those two mechanisms are reconciled.
* **Doctrine in `policy.md` or in `KEEP VERBATIM` alone (D2b, D2c).** `policy.md` is cached system text, and a `KEEP VERBATIM`-only rule misses a fold the model makes without a nudge. `compress.md` renders on every request and needs no cache invalidation.
* **Extending the rule to `nudge.tier2.md` and `nudge.tier3.md` (D2d).** Distillation folds summaries, which already hold the question list under D2a, so the clause would be dead text.
* **A third refusal in `crates/proxy/src/server.rs`.** It would be the second owner of the boundary, and the preflight fold at `:990` bypasses the whole server guard pair.
* **Restore instead of reporting loss.** The rule already ships in `policy.md:20-21`, `decompress.md:1` and `search_context.md:7`, and the marker names the block. An earlier revision also cited `read ctx:<id>`, which reads spilled tool output, not restored history.
* **A shared boundary helper, as a goal in itself.** `validate_range` and `compressible_end` already agree, so there is no divergence to fix today; it would earn its cost only beside D1b.
* **Detect questions by text.** Numbering is not a decision list, and the check would run on every fold.
* **Protect every assistant turn.** Folding would still run, but only on user turns and tool results, so the foldable mass and the benefit collapse.
* **Report the compression ratio in the nudge.** Design judgement: a ratio invites gaming the target instead of preserving material.
* **Append a recovery pointer to every summary.** The marker line already names block and turn range (`crates/proxy/src/marker.rs:16-24`), so the pointer exists; the missing piece is content, not discoverability.

## Risks & Mitigations

No security surface: this change edits one default, prompt text, and the tests and generated files around them; it touches no credential, network or storage path.

* **One more raw turn per request, permanently.** Mitigation: the default is the smallest value the evidence supports (4, not 6), and the slider lets a user lower it. Accepted as the price of the kernel half of the fix.
* **The doctrine is advisory.** The test checks the wording exists, not that a model obeys it. Accepted: no kernel check can recognise an answered question list without false positives. D1a is the backstop for folds close to the tail.
* **Raising the default changes behaviour only where no settings file exists.** `load_settings` (`crates/api/src/state.rs:186-191`) prefers `<data root>/settings.json` and falls back to `Settings::default()` only when it is missing, and every save rewrites the whole struct, so any data root that ever saved settings keeps its stored 3. That includes the incident's own data root (`/root/.local/share/emberloop-rs/settings.json:74`). Mitigation: `## Decisions` item 3 sets the stored value to 4 through `PUT /api/settings` (runbook step 25); `docs/architecture.md:97` states the new default; test 1 pins it.
* **Prompt test fragility.** Mitigation: one distinctive phrase per clause, as `crates/prompts/src/tests.rs:32` does with "pending step" — and note that this existing test guards `compress.prompt.md`, a file with no render path, so it proves nothing about the wire.
* **`compress.md` costs one sentence on every request that injects the tool.** Accepted: it is the only placement that reaches a model which folds without a nudge and needs no cached-prefix invalidation.

## Test Plan

Tests first. Every new test below fails before its ticket's production edit.

1. `crates/proxy/src/tests.rs` (the `server` test module, `use super::*`, so the private `compress_policy` at `crates/proxy/src/server.rs:947` is in reach): new test `the_default_tail_refuses_the_incident_fold`. Build 118 turns in the incident's shape: index 114 is a model turn holding eight numbered questions, indices 115 to 117 hold the user's answers (so the latest user turn sits outside `81..115`), turns alternate so no call pair splits. Fold `81..115`, with a summary of at least 300 characters, through `NativeCompressor::compress_batch` on a temp dir:
   * with `compress_policy(&api::state::Settings::default())`: refused with an error containing `includes the last 4 preserved turns`, contents unchanged;
   * with the same policy and `preserve_recent_messages: 3`: accepted. This pins the incident arithmetic of `## Evidence`.
   Red before ticket 01's edit: the default is 3, so the first case returns `Ok`. This one test reads the shipped default through the shipped mapping, so no separate `crates/api` settings test is needed.
2. `crates/prompts/src/tests.rs`: one assertion that `default_text(COMPRESS)` contains "keep each question text verbatim with its number". `COMPRESS` is the constant the `compress` `ToolSpec` description uses (`crates/proxy/src/wire.rs:331-333`), so this guards the shipping text.
3. `crates/prompts/src/tests.rs`: one assertion per template that `NUDGE_FIRST`, `NUDGE_PRESSURE` and `NUDGE_EMERGENCY` contain "keep the question text with the number" and "is not back-and-forth discussion".
4. Unchanged pins: `preserve_recent_messages_rejects_a_range_that_reaches_the_tail` (`crates/proxy/src/compressor.rs:1471-1485`, explicit value 2) and `preserve_recent_messages_keeps_the_tail_out_of_every_fold` (`crates/proxy/tests/compressor_characterization.rs:595-614`, explicit value 3) read no default, so neither changes.
5. `scripts/check` green in every stage. `cargo deny check advisories` reports `advisories ok` on this tree, because `deny.toml` ignores the chrono advisory (`RUSTSEC-2026-0543`). A red stage the diff did not touch is rerun alone and reported to the user; never add an ignore.

## Files To Change

The complete write set, repository-relative, by ticket.

Ticket 01, preserved tail of 4:

* `crates/api/src/state.rs` (default, line 75)
* `crates/proxy/src/tests.rs` (test 1)
* `docs/architecture.md` (line 97)
* `web/src/routes/+layout.svelte` (line 73)
* `web/src/lib/components/Settings.test.ts` (line 25, fixture value only)
* `openapi.json` and `web/src/lib/api/schema.d.ts` (regenerated)

Ticket 02, question-list doctrine:

* `crates/prompts/prompts/compress.md`
* `crates/prompts/prompts/nudge.first.md`
* `crates/prompts/prompts/nudge.pressure.md`
* `crates/prompts/src/tests.rs` (tests 2 and 3)
* `crates/prompts/AGENTS.md` (line 29: name the question-list clauses as new text beside the adapted billion-context wording)

Not changed by hand: `crates/proxy/src/compressor.rs`, `crates/api/tests/settings.rs`, `web/src/lib/components/Settings.svelte` (its label states no default), `nudge.emergency.md`, `nudge.tier2.md`, `nudge.tier3.md`, `web/build/` (untracked build output), and the user's `/root/.local/share/emberloop-rs/settings.json` (the daemon rewrites it through the API in runbook step 25; see `## Decisions` item 3).

## Session Runbook

One Session runs both tickets through the ember loop (`el://skills/ember-build/SKILL.md`, then `el://skills/ember-review/SKILL.md`), then ships with `.agents/skills/emberloop-rs-ship-workflow/SKILL.md`. Tickets, in `/root/projects/emberloop-rs/.scratch/question-list-fold/issues/`:

| Ticket | Title | Blocked by |
| --- | --- | --- |
| 01 | Preserved tail of 4 | none |
| 02 | Question-list doctrine | none |

Neither blocks the other; run 01 first. Each step names one action and its expected result.

Before the first edit:

1. Confirm `## Decisions` item 3 is closed (it is: the agent sets 4 through the API in step 25).
2. Read `AGENTS.md`, `crates/proxy/AGENTS.md`, `crates/api/AGENTS.md`, `crates/prompts/AGENTS.md` and `web/AGENTS.md`.
3. Run `git status --short` and record the dirty files. The tree already carries unrelated changes (`.agents/skills/**`, `design.md`) and the untracked review files at the root; they belong to no ticket and to no commit.

Ticket 01:

4. Capture the starting point with `git rev-parse HEAD`, write it into ticket 01, and set `Status: in progress`.
5. Write test 1. Run `cargo nextest run -p proxy the_default_tail_refuses_the_incident_fold`. Expect it to fail on the default-policy case, which returns `Ok`.
6. Change `crates/api/src/state.rs:75` to `4`. Rerun step 5's command. Expect it to pass.
7. Set the documented default at `docs/architecture.md:97`, the initial state at `web/src/routes/+layout.svelte:73` and the fixture at `web/src/lib/components/Settings.test.ts:25` to 4.
8. Regenerate with `cargo run -p api --bin dump_openapi && (cd web && bun run generate:api)`. Expect `"default": 4` in `openapi.json` and `@default 4` in `web/src/lib/api/schema.d.ts`. Stage both by name, because the `generated` stage of `scripts/check` compares them with the index.
9. Run `(cd web && bun run test Settings.test.ts && bun run build)`. Expect green; the build keeps `the_embedded_web_bundle_is_newer_than_its_sources` green.
10. Run `scripts/check` with `background: true` and wait once. Expect every stage green.
11. Start the spec and standards reviewers with ticket 01's absolute path and its starting point. Make no edit until both reports arrive, then act on each finding as `ember-review` says.
12. Commit only when the user says so, staging ticket 01's files by name. Name the changed default in the body: `preserve_recent_messages` 3 to 4. Set `Status: done` and compress the ticket's turns.

Ticket 02:

13. Capture the starting point with `git rev-parse HEAD`, write it into ticket 02, and set `Status: in progress`.
14. Add tests 2 and 3. Run `cargo nextest run -p prompts`. Expect the new assertions to fail on the missing phrases.
15. Make the three edits of D2a, wording exactly as quoted. Rerun step 14's command. Expect it to pass.
16. Update `crates/prompts/AGENTS.md:29`.
17. Run `scripts/check` with `background: true` and wait once. Expect every stage green.
18. Steer the same reviewer pair with ticket 02's absolute path and starting point. Make no edit until both reports arrive.
19. Commit only when the user says so, staging ticket 02's files by name. Set `Status: done` and compress the ticket's turns.

Ship, after both tickets pass review:

20. Read the installed version with `curl -s localhost:3000/api/version`. The release takes the next number; do not write it down earlier.
21. Put `EMBERLOOP_HOME=/root/.local/share/emberloop-rs` and `HOME=/root` in `$EMBERLOOP_ENV_FILE`, then run `scripts/release` without `--publish`, with `background: true`. Expect `release <version> written to target/release-dist`.
22. Run `target/release/emberloop-daemon --data-root /root/.local/share/emberloop-rs update --file "$PWD/target/release/emberloop-daemon" --session <current session id>`. Expect `Update X -> Y is queued`. The restart waits for the Session to go idle and stops the reviewer Sessions, so it runs only after review.
23. After the restart, check that `readlink /root/.local/share/emberloop-rs/current`, `/root/.local/share/emberloop-rs/current/emberloop-daemon --version` and `curl -s localhost:3000/api/version` name the same version.
24. Prove the doctrine shipped: `strings /root/.local/share/emberloop-rs/current/emberloop-daemon | grep -c` for each of the three test phrases. Expect at least 1 for each.
25. Set the stored preserved tail to 4 through the API (`## Decisions` item 3). In one `execute` script with stdlib `urllib`: GET `http://localhost:3000/api/settings`, set only `preserve_recent_messages` to 4, PUT the whole object back to the same URL with `Content-Type: application/json`. The PUT takes the full `Settings` body, so never send a partial object. Expect HTTP 200; a 400 (`Title model must be provider/model` or `Unknown model: <id>`) means a stored model is invalid, so stop and report it to the user. Confirm with `curl -s localhost:3000/api/settings | grep -o '"preserve_recent_messages":[0-9]*'`. Expect `"preserve_recent_messages":4`. Never edit `settings.json` by hand: the daemon does not reread it, and its next save overwrites the edit.
26. Optional live doctrine run on the real data root, only if the user asks: in a new Session, ask eight numbered questions, answer them, do five short tool exchanges so the question turn leaves the preserved tail, then ask the agent to fold the range that covers it. Open the block that the `compress` result names under that Session's `spill/blocks/`, and confirm its summary holds all eight question texts with the answers beside them. A pass shows one model obeyed once; it does not test the kernel default, which test 1 covers.

## Decisions

All three items are closed.

1. Preserved tail: 4. Override point, if the author prefers otherwise, is `crates/api/src/state.rs:75` plus test 1; nothing else depends on the number.
2. Doctrine placement: `compress.md` plus the quote rule and the `DROP` exception, as quoted in D2a.
3. Stored value on the real data root: closed, the user chose the API. `/root/.local/share/emberloop-rs/settings.json:74` keeps 3 after the release, so without a change the incident's daemon never uses the new default. After install, the agent sets 4 with GET then full-body `PUT /api/settings` (runbook step 25). The agent never edits that file by hand. The endpoint needs no token (GET returned 200 without one at revision 8).

## Sources

* Incident records: `/root/.local/share/emberloop-rs/sessions/ses_6bfb0e87c52a/events/000000.jsonl`, `/root/.local/share/emberloop-rs/sessions/ses_6bfb0e87c52a/spill/blocks/b1.json` to `b9.json`, `/root/.local/share/emberloop-rs/settings.json`.
* Code: `crates/proxy/src/compressor.rs`, `crates/proxy/src/server.rs`, `crates/proxy/src/nudge.rs`, `crates/proxy/src/marker.rs`, `crates/proxy/src/wire.rs`, `crates/api/src/state.rs`, `crates/prompts/src/defaults.rs`.
* Doctrine: `crates/prompts/prompts/compress.md`, `nudge.first.md`, `nudge.pressure.md`, `nudge.emergency.md`, `nudge.tier2.md`, `nudge.tier3.md`, `policy.md`, `decompress.md`, `search_context.md`, all under `crates/prompts/prompts/`.
* Reference design: the `billion-context` npm package (`bili`) 0.1.212, described in `docs/architecture.md:133-137`. Its configuration supplies `maxContextLimit`, `emergencyThresholdPercent`, `minCompressRange`, `nudgeGrowthTokens` and `preserveRecentMessages`; it has no token-based preserved tail, so D1b was this repository's own idea and is now rejected.

## Corrections Applied

Review history, newest last. Each entry names what the earlier revision got wrong; the proposals they replaced are recorded once in `## Alternatives Rejected`.

* Revision 1 placed the boundary in a new server-level refusal, rejected under `## Alternatives Rejected`.
* Revisions 1 and 2 put doctrine in `compress.prompt.md`, which no runtime path renders. Registry wiring lives in `crates/prompts/src/lib.rs:45`, `:86` and `:160`, the text in `crates/prompts/src/defaults.rs:17`, and the only non-registry references are `defaults.rs:17` itself and `crates/prompts/src/tests.rs:32`. `wire::prompt_text` pins only `POLICY`, `PONYTAIL`, `CAVEMAN`, `SUPERPOWERS` and `SKILL_CODEBASE_MEMORY` (`crates/proxy/src/wire.rs:41-68`).
* Revision 2 attached the rule to the fold-selection bullet at `nudge.first.md:9` instead of the `KEEP VERBATIM` section, which starts at `nudge.first.md:19` and `nudge.pressure.md:18`.
* Revision 3 proposed a 5000-token floor attributed to the reference. That figure is `minCompressRange`, the smallest mass that can carry a nudge (`crates/proxy/src/nudge.rs:27`), and the reference configuration has no protected-message zone.
* Revision 4 returned 8000 from `CompressPolicy::default()`, which would have forced every small-fixture test to keep its whole history; revision 5 moved it to `compress_policy`.
* Revisions 4 and 5 left the boundary with four copies and no small-window rule; revision 5 stated one helper and four call sites.
* Revision 4 named a `review.skills.md` rule against rendering one sentence in two nudge templates. That rule governs skill files, and the nudge templates already repeat a whole shared block by design (`crates/prompts/src/defaults.rs:29-33`).
* Revision 5 carried 3 D1 options and 4 D2 options into a plan with four conditional steps, so no design could be reviewed for simplicity and the recommended threshold was buried as one option among seven. Revision 6 selected the threshold at 4, deleted the two goals that existed only to justify the token floor, and re-filed the floor with a revival trigger.
* Revision 5 missed `truncate_emergency` (`crates/proxy/src/server.rs:1090-1156`), the shipped path that rewrites every function response over 4000 characters regardless of recency, with a flag sticky until a fold (`server.rs:223-227`). Revision 6 recorded it as a premise failure for the token floor.
* Revision 5 put a function body in the design section; revision 6 stated the contract in prose and left the code to the implementation.
* Revision 6 claimed a red TDD test that could not fail: test 1 sets the tail explicitly, and no `crates/api` test asserted the settings default. Revision 7 adds test 2 as the red test, keeps both explicit-value tests unchanged, and stops describing test 1 as a failing test.
* Revision 6 sent the live check at a data root whose `settings.json:74` persists 3, and its padding left the question turn inside the preserved tail. Revision 7 checks on a fresh data root and pads five exchanges.
* Revision 6 cited `wire::prompt_text` for the `compress` description, but that function never renders `COMPRESS` (`crates/proxy/src/wire.rs:41-68`); the description ships through the `ToolSpec` at `:331-333`. Revision 7 asserts the `COMPRESS` constant instead.
* Revision 6 left the slider label and the prompt wording to the implementer, and omitted the generated schema and Svelte fixture the new default touches. Revision 7 quotes the wording, names every file, and adds the regeneration step.
* Revision 7 left the user's own data root at its stored 3, so the fix would not reach the daemon of the incident. Revision 8 adds `## Decisions` item 3.
* Revision 7's live check named a fresh data root but read blocks from the real one, no step started a daemon on a fresh root, and its padding put the question turn outside the tail at both 3 and 4, so it could not observe 4. Revision 8 drops the fresh root, proves the shipped text with `strings`, and makes the live run optional and doctrine-only.
* Revision 7 expected `deny` to fail on chrono; `deny.toml` ignores `RUSTSEC-2026-0543` and `cargo deny check advisories` reports `advisories ok`. Revision 8 requires every stage green.
* Revision 7's quote-rule clause said "that question turn cannot be folded again"; after a fold the question turn is gone, and what cannot fold again is the block (`refuse_block_folds`). Revision 8 states the real reason.
* Revision 7 used two tests for the kernel half: an explicit-value pin that passed at once, and a `Settings::default()` equality whose name claimed more than it checked. Revision 8 uses one test that reads the default through `compress_policy` and fails before the edit, and drops `crates/api/tests/settings.rs` and `crates/proxy/src/compressor.rs` from the write set.
* Revision 7 missed the staged-generated-files rule, the `web/build` refresh, the queued-update restart and `crates/prompts/AGENTS.md:29`. Revision 8 adds them to the runbook and the file list.
