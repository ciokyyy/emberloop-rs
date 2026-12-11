# Stage 9 — Implementation Readiness

Target: `compression-pipeline-design.md` revision 6, DetailedRange lines 162–198 (`## Detailed Implementation Plan`, `## Open Decision For The Author`, `## Sources`, `## Corrections Applied`).
Standard: `/root/.agents/skills/egm/resources/document_standards/implementation-readiness-standard.md`.

Reviewers, spawned in parallel:
- `egm-implementation-readiness`, goldfish Session `ses_d7e4e1811d0e`, tier top.
- `egm-codebase-details`, goldfish Session `ses_af05843578a7`, tier mid.
- `egm-style`, goldfish Session `ses_cadb3bf2c761`, tier mid.

Verdict: not implementation-ready. The defects were framing and completeness, not invented anchors: the implementation-readiness reviewer re-checked every citation it could reach, and the codebase-details reviewer confirmed all five propagation paths and every nudge, architecture and script line reference, then corrected the remedies.

## Blockers

1. **The two named pinned tests do not read the compiled default.** `preserve_recent_messages_rejects_a_range_that_reaches_the_tail` (`crates/proxy/src/compressor.rs:1471-1485`) builds its own policy with `preserve_recent_messages: 2`; `preserve_recent_messages_keeps_the_tail_out_of_every_fold` (`crates/proxy/tests/compressor_characterization.rs:595-614`) hardcodes 3. Neither reads `Settings::default()`, which is the only place the 3 lives, and no `crates/api` test asserted it. So the design's "pinned by" claim was false, step 2's rerun would stay green with or without the edit, and test 1 could not go red either, because it sets the tail explicitly.
2. **Step 2 named a slider edit that does not exist and omitted files the check will fail on.** `web/src/lib/components/Settings.svelte:246-249` states no default, so the instruction was a no-op or an invented label. Changing the default also changes `openapi.json:2219`, `web/src/lib/api/schema.d.ts:811`, `web/src/routes/+layout.svelte:73` and the fixture at `web/src/lib/components/Settings.test.ts:25`; `scripts/check` regenerates the first two and fails on a diff.
3. **The doctrine wording was left to the implementer.** Five edit sites, no text, and tests that would assert the implementer's own invention.
4. **The live check had an unreachable branch.** After the install the binary has the new default, so the "while the tail default is 3" branch cannot occur; the remaining advice gave no range and no settings path. The data root also persists `settings.json:74` at 3, so the installed daemon would keep 3 regardless of the new default.

## Majors

5. No repository-relative file list, so a write allowlist was not derivable; `compress.md` is ambiguous between the rendering file and the dead `compress.prompt.md` that an earlier revision wrongly edited.
6. Test 3's `wire::prompt_text` target cannot see `COMPRESS`: that function renders only the pinned prompts (`crates/proxy/src/wire.rs:41-68`), while the tool description ships through the `ToolSpec` at `:331-333`. `crates/prompts/src/tests.rs:32` guards `compress.prompt.md`, so nothing guarded the shipping text.
7. Step 4 dropped the pass criterion ("green apart from the `chrono` deny failure") that only the Test Plan carried.
8. Steps 5 and 6 were bare commands with no expected output, no verification, and an unstated precondition that `scripts/release` derives the next version from the installed daemon.
9. Compound steps: only one step held a single action, and none said whether the tree stays green.
10. The open decisions section contradicted the plan, which already implemented the selected values.
11. The doctrine placement was still framed as one rule in one file, though A and B both required the two `DROP` edits.
12. `truncate_emergency` spans `server.rs:1090-1156`, not `1090-1135`; the reference-design citation starts at 133–137, not 93–134.
13. "At least 118" could not be carried into a test bound: with 119 turns, a tail of 4 accepts `81..115`, so the evidence needed the exactness argument.

## Nits

14. Cross-reference numbering collided: plan steps 1–6 versus Test Plan tests 1–5, referenced as "tests 1 and 2", "its 4 case" and "the tests of step 1".
15. "Rerun the same command" inherited a check by back-reference.
16. Term drift: "the constant" / "the default" / "the tail default" for one setting, capitalised "Session", `b*.json` against the Terms' `b<N>.json`, "the agent" against "the model".
17. `compress.md` ships only when `proxy_compression && inject_tool` (`server.rs:863-864`) and is stripped for goldfish sessions (`wire.rs:222-234`), so "every request" needed that qualifier.
18. New prompt wording must avoid backticked bare lowercase spans, or `backticked_identifiers_in_model_text_name_a_real_tool_or_argument` (`crates/prompts/src/tests.rs:101-127`) fails.
19. The Risk mitigation leaned on the non-existent slider default; the real scope is data roots with a saved `settings.json`, since `load_settings` (`crates/api/src/state.rs:186-191`) prefers that file.

## Resolution applied in revision 7 (239 lines)

- Test 1 stays an invariant pin with explicit values 3 and 4; the red test is a new `crates/api/tests/settings.rs` test asserting `Settings::default().preserve_recent_messages == 4`, and the plan expects `left: 3, right: 4` before its own edit.
- The two existing tests keep their explicit 2 and 3 and are listed as unchanged, with the citation narrowed to `595-614`.
- D2a quotes the exact wording for `compress.md`, both quote rules and both `DROP` sentences, with no backticked identifiers.
- Test 3 asserts `default_text(COMPRESS)`, the constant the `ToolSpec` description uses; the `wire::prompt_text` branch is gone.
- `## Files To Change` lists the complete write set, including `openapi.json`, `web/src/lib/api/schema.d.ts`, `web/src/routes/+layout.svelte` and `web/src/lib/components/Settings.test.ts`, and names `Settings.svelte` as not changed.
- The plan has ten single-action steps, each with its file and its command; step 6 regenerates the schema, step 7 states the expected deny exception, and steps 8 and 9 verify `--version` and `/api/version`.
- The live check runs on a fresh data root and pads five tool exchanges so the question turn leaves the preserved tail, with the block identified by comparing `start` against earlier blocks.
- `## Decisions` closes the two open questions and names the single override point.
- Evidence derives the exact turn count of 118; `truncate_emergency` and the reference-design citations are corrected; "every request" is qualified.
