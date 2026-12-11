# Stage 8 — Intermediate Zoom Out

Target: `compression-pipeline-design.md` revision 5 (228 lines).
Reviewer: `egm-zoom-out`, goldfish Session `ses_c352531eaf37`, tier mid.
Prior record supplied as context: `zoom_out_report.md` (stage 5).
Context files: `crates/proxy/src/compressor.rs`, `crates/proxy/src/server.rs`, `crates/prompts/prompts/compress.md`, `crates/prompts/prompts/policy.md`, `crates/prompts/prompts/nudge.first.md`.

Verdict: revision 5 resolved the prior record substantively. One finding is partial, and the reviewer re-verified every citation it could reach, all of them accurate.

## Prior record: resolution

Fixed, not nominally: the guard sits in `validate_range`; `compress.prompt.md` is gone from the doctrine map; D3 is deleted; the plan no longer pre-commits; test 1 exercises the incident through `compress_batch`. The document also corrected a reviewer error: `RENUDGE_GROWTH_TOKENS` (`nudge.rs:32`) really does lack the reference attribution its neighbours carry (`nudge.rs:28-29`), so D4's re-filing is right.

Partial: stage 5's finding 4, that the cheapest fix is a threshold rather than new code. The threshold survived only as option A, with its parameter inflated, while the new-code option carried two of the three Goals.

## Blocker

**F1. Revision 5 does not commit to a design.** Scope: Goals 46-52, Design 97-99, Plan 191-203, Open Decisions 205-209. A reader got 3 D1 options by 4 D2 options, four of nine plan steps beginning "If D1-B" or "If D1-A", and a Goals list that states in advance that goals 2 and 3 fail under two of three candidates. Goal 1 holds under every option while Risks 175 conceded D2 is wording only. A design whose success criteria depend on an unmade choice cannot be reviewed for simplicity. Fix: pick the minimum, move the losers into `## Alternatives Rejected`, and re-file the rest the way D4 already was.

## Major

**F2. D1-B is YAGNI, and its metric is anti-correlated with folding's purpose.** The evidence proves a count of 4, not anything about turn size. The document conceded B does not prevent recurrence, so B was a second-order hedge on a rule already accepted as unenforceable. Tokens are the fold's payoff, not its cost: a recent large tool result is the most valuable thing to fold, and the floor protects it. B cost a policy field, a unit, two unexplained constants, a helper, two signature changes, three call-site edits, a refusal branch and a second notion of "recent"; and it made fold legality depend on the request `window`, so the same conversation folds under one model and not another. Alternative: adopt A with a stated revival trigger for B.

**F3. D1-A's parameter, 6, contradicted the document's own evidence, 4.** The evidence and test 1 both showed the incident fold refused at `keep = 4`. The table proposed 3 to 6 with no rationale, and plan step 3 never stated the value, so implementing from the plan would not reproduce the table. Six doubles the permanent raw-context cost of the cheapest fix for zero evidence.

**F4. Goal 3 solved a problem that exists only once B creates it.** `validate_range` (`compressor.rs:885`) and `compressible_end` (`server.rs:1190-1193`) already compute the same quantity from the same setting. The helper would earn its cost only because B introduces a second input. Goal 3 justified B and B justified Goal 3. With B dropped, Goal 3 collapses to a two-line simplification with no behaviour change.

**F5. The floor's premise was contradicted by a shipped path the document never mentioned.** `truncate_emergency` (`server.rs:1090-1135`) rewrites every function response over 4000 characters to about 3000, with no recency filter, while `emergency_truncated` is set, and that flag is sticky until a fold (`server.rs:223-227`). A large recent turn inside any token floor is already mangled, with no block, summary or marker. Two mechanisms already define what recent content survives, and the design would have added a third.

**F6. Altitude drop: a function body inside the design section.** The Rust block with a `while` loop, index arithmetic and the `max`/`min` tail, plus plan wording about passing a value down rather than recomputing per range, is what the standard excludes from a design. The contract is three sentences: trailing turns until the token budget is met, a single oversized turn still counts, zero budget and empty history behave as today.

**F7. D2 missed the cheapest placement, and "one rule in one file" was void.** `nudge.first.md:27` and `nudge.pressure.md:26` already ship a rule of exactly this shape: a verbatim quote allowed only with its turn number, one exception spelled out. One clause there sits where a folding model already reads the pattern and inherits the existing reasoning. Separately, line 149 admitted A and B both require the two nudge-template `DROP` edits, so the one-file framing did not hold for any option.

## Nits

**F8.** The refusal was required to name why the tail grew, but the helper returned `usize`; it needed a struct or enum, or `validate_range` would re-derive the reason.
**F9.** The field was described as filled from `settings` and `window`, but the expression read only `window`; the floor was the one bound there that was neither a setting nor a slider.
**F10.** `CompressPolicy` field docs map each field to a reference key (`compressor.rs:146-149`); `preserved_tail_tokens` had no counterpart, so its doc had to say "this project's own", the convention at `nudge.rs:15-19`.
**F11.** Two cost claims were off: line 129 blamed `compressible_view` for up to four recomputes while the preflight loop (`server.rs:968-978`) calls `compressible_end` directly; and D2-A's "about 25 tokens" was the document's only quantified doctrine cost, while the rule had to settle four cases, closer to 60-100 tokens.
**F12.** Two option sets were both lettered A/B/C(/D), and "Under A or B" meant D2 on one line and D1 on another. Prefix them before an author reads a plan step in isolation.
**F13.** 8000 and 32_000 were unexplained magic numbers, the same class of error revision 3 had been corrected for.

## Recommended minimal path

Take the threshold, not the floor: D1-A at 4, justified from the evidence already in the document, with Goals 2 and 3 deleted and B re-filed beside D4. Put the rule in `compress.md`, always rendered and not duplicated, plus the one-clause edit to the existing quote rule, and accept that the `DROP` sentence changes in both nudge templates. That leaves one number, one clause, two `DROP` sentences, one test and a live check, which is what the incident supports. If the author genuinely wants the token floor, it needs its own document answering F2(c), F4 and F5, because as written it was the largest thing in this document and fixed the least.

## Resolution applied in revision 6 (198 lines)

- The design is selected: D1a raises the preserved tail to 4, D2a puts the rule in `compress.md` plus the existing quote rule at `nudge.first.md:27` / `nudge.pressure.md:26`, with the two `DROP` sentences changed in the same edit.
- Goals 2 and 3 are deleted and replaced by a cost goal: one constant, one clause and one test per doctrine file.
- D1b is rejected with its revival trigger, and its premise failure under `truncate_emergency` is recorded separately (`crates/proxy/src/server.rs:1090-1135`, sticky flag at `:223-227`).
- The function body is gone from Design; the contract is prose, and the code is left to the implementation.
- The two option sets are re-lettered `D1a`/`D1b` and `D2a` to `D2d`, and only the selected options remain in Design.
- Test 1 keeps the accepted-at-3 and refused-at-4 pair, now as proof of the selected default.
- The `Open Decision` section asks the author to confirm or override two selected values, rather than to choose among seven combinations.
- The misleading quantified doctrine cost is deleted; the `compressible_view` claim and the magic-number claims went with the token floor.
