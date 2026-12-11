# Consolidated EGM Review — compression pipeline design

Target: `/root/projects/emberloop-rs/compression-pipeline-design.md`, now revision 7 (239 lines).
Flow: uninterrupted full EGM, stages 5 to 9, all reviewers goldfish and independent; stage reports in this directory.

| Stage | Personas | Sessions | Report |
| --- | --- | --- | --- |
| 5 initial zoom out | egm-zoom-out (mid), egm-inventive-catalyst (mid) | ses_f5c882bb7879, ses_fb802d1cd7df | `zoom_out_report.md` |
| 6 comprehension | egm-comprehension (mid) | ses_b12cd99e22b2 | `comprehension_report.md` |
| 7 feature-spec critics | egm-design (top), egm-structural (mid), egm-style (mid) | ses_8e9af6180dad, ses_eb27f2b9090f, ses_41177c7a87cf | `critic_report.md` |
| 8 intermediate zoom out | egm-zoom-out (mid) | ses_c352531eaf37 | `intermediate_zoom_out_report.md` |
| 9 implementation readiness | egm-implementation-readiness (top), egm-codebase-details (mid), egm-style (mid) | ses_d7e4e1811d0e, ses_af05843578a7, ses_cadb3bf2c761 | `implementation_readiness_report.md` |

## Verdict

The first three stages killed the original design: it added a second owner of the tail boundary, put doctrine in a file no runtime renders, duplicated a shipped restore rule, and left the kernel option that carried two of three goals unexamined. Stage 8 then blocked the opposite failure, a 12-way decision menu with conditional goals, and forced a single selected design. Stage 9 confirmed the text could not be executed as written and found the red test missing entirely.

Revision 7 is the first version that is both a decision and a procedure: one default (4), one doctrine placement (`compress.md` plus the quote rule), three quoted sentences, ten single-action steps, a complete file list, a red test that can actually fail, and a live check that can actually observe 4.

## Findings by priority

### 🔴 Blockers — all resolved in revision 7

| # | Finding | Stage | Resolution |
| --- | --- | --- | --- |
| 1 | A new server-level guard would have become the second owner of the tail boundary and missed the preflight fold (`server.rs:990`) | 5, 7 | Guard stays in `validate_range`; one default moves every path |
| 2 | Doctrine targeted `compress.prompt.md`, which no runtime renders | 5, 7 | Doctrine moved to `crates/prompts/prompts/compress.md`, asserted through `COMPRESS` |
| 3 | `CompressPolicy::default()` carrying a token floor would have broken about thirty fixtures and left the wiring unspecified | 7 | Token floor rejected; default stays 3 to 4 with no new field |
| 4 | A `wire::prompt_text` assertion cannot see the `compress` description | 9 | Test asserts `default_text(COMPRESS)`, the constant at `wire.rs:333` |
| 5 | No test read `Settings::default()`, so no step could go red and the new default would ship untested | 9 | New `crates/api/tests/settings.rs` test, expected `left: 3, right: 4` before its edit |
| 6 | The plan named a Settings slider default that does not exist, and omitted `openapi.json`, `schema.d.ts`, `+layout.svelte` and `Settings.test.ts` | 9 | `## Files To Change` plus a schema-regeneration step; slider listed as not changed |
| 7 | Prompt wording and assertions were left to the implementer | 9 | Three sentences quoted verbatim in D2a, no backticked identifiers |
| 8 | The live check branch was unreachable and the data root persists 3 | 9 | Fresh data root, five padding exchanges, block identified by its `start` |

### 🟡 Majors — all resolved

| # | Finding | Stage | Resolution |
| --- | --- | --- | --- |
| 1 | Raising the count was buried as one option while new code carried two goals | 5, 8 | Count selected; token floor re-filed with a revival trigger |
| 2 | D1-A's parameter 6 contradicted the document's own evidence of 4 | 8 | Default is 4, justified from the incident arithmetic |
| 3 | Goals 2 and 3 existed only to justify the rejected token floor | 8 | Goals replaced by a cost goal |
| 4 | A token floor was incoherent while `truncate_emergency` mangles recent turns (`server.rs:1090-1156`, sticky flag `:223-227`) | 8, 9 | Recorded as a premise failure for the rejected option |
| 5 | The design contained a function body | 8 | Contract stated in prose |
| 6 | D2's cheapest placement was the existing quote rule, and "one file" was untrue for every option | 8 | `compress.md` plus the quote rule plus both `DROP` sentences, stated as such |
| 7 | `KEEP VERBATIM` was named as the wrong anchor for the rule | 6 | Anchors corrected to `:19`/`:18`, `DROP` to `:34`/`:33` |
| 8 | The "back-and-forth" `DROP` sentence would discard a question list | 5, 7 | `DROP` exception added to both templates; `nudge.emergency.md` inherits it |
| 9 | Answers folded after their question list sat in an earlier block were unaddressed | 7 | Fourth case in D2a, with the `refuse_block_folds` reason |
| 10 | Risks carried no mitigations and no security statement | 7 | `## Risks & Mitigations`, each risk with a mitigation or an acceptance |
| 11 | The open decisions contradicted the plan | 9 | `## Decisions` closes both and names the one override point |
| 12 | No repository-relative file list, so no write allowlist | 9 | `## Files To Change`, with the untouched files named too |
| 13 | Steps were compound, one had no verb, and none stated a green tree | 9 | Ten single-action steps, each with a file, command and expected result |
| 14 | The `chrono` deny exception lived only in the Test Plan | 9 | Step 7 states the expected failure and asks to confirm the other stages |
| 15 | Release and install were bare commands with no verification | 9 | `--version` and `/api/version` checks added |

### 🟢 Minors — all resolved

Status and scope bullets; glossary moved into `## Terms`; turn numbering defined once; option tables; `D3` reduced to a pointer; `## Corrections Applied` moved to the end and deduplicated; rejections recorded once; citations normalised to repository-relative paths; exact turn count of 118 derived rather than assumed; `truncate_emergency` and reference-design citations corrected; "every request" qualified by the injection conditions; term drift from "the constant" to the setting name.

## Traceability

| Goal | Design | Tests | Plan steps |
| --- | --- | --- | --- |
| 1. A summary keeps an answered question list | D2a, three quoted sentences | 3, 4 (and 1 as the incident's arithmetic) | 4, 5 |
| 2. The incident's fold is refused at the tail distance shown | D1a, default 4 | 1, 2 | 1, 2 |
| 3. One default, two clauses, two `DROP` sentences, five tests | D1a, D2a, `## Files To Change` | 1–4 | 1–7 |

| Risk | Mitigation | Where |
| --- | --- | --- |
| One more raw turn per request | Smallest evidence-backed value; slider can lower it | D1a, Risks |
| Doctrine is advisory | Kernel backstop near the tail; accepted | Risks |
| Existing data roots keep 3 | Documented default, test 2, fresh-data-root live check | Risks, step 10 |
| Prompt test fragility | One distinctive phrase per clause | Risks, tests 3–4 |
| Advisory cost of `compress.md` | Accepted; no cache invalidation | Risks |

## Residual risk the author must know

D1a refuses the fold only while the question turn is inside the newest four turns. Once five or more turns follow it, nothing in the kernel stops the fold; the doctrine is the only guard, and the test checks wording, not obedience. That is the accepted trade of the selected design, and the reason the doctrine sentences are quoted verbatim in the plan rather than paraphrased.
