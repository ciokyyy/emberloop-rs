# Stage 5 — Initial Zoom Out Review

Target: `compression-pipeline-design.md` (revision 2, 163 lines at review time). Reviews ran on the document as revision 2; the author then applied the corrections in revision 3.

Reviewers, spawned in parallel with no shared context:
- `egm-zoom-out`, goldfish Session `ses_f5c882bb7879`, tier mid.
- `egm-inventive-catalyst`, goldfish Session `ses_fb802d1cd7df`, tier mid.

GoldfishContext for both: `crates/proxy/src/server.rs`, `crates/proxy/src/compressor.rs`, `crates/proxy/src/nudge.rs`, `crates/prompts/prompts/compress.prompt.md`, `nudge.first.md`, `nudge.pressure.md`.

## Consolidated findings

### Blockers

1. **The design re-implemented an existing guard.** `validate_range` (`crates/proxy/src/compressor.rs:885-899`) already refuses a range that reaches the last `preserve_recent_messages` turns (default 3, `crates/api/src/state.rs:75`) or contains `latest_user_turn`. `compressible_end` (`crates/proxy/src/server.rs:1183-1194`) already keeps both out of every advertised range. Revision 1's "nothing stopped the range" was false. Raised independently by both reviewers.
2. **The doctrine target was a dead file.** `compress.prompt.md` is registered and pinned but no runtime path renders it: `wire::prompt_text` pins only `POLICY, PONYTAIL, CAVEMAN, SUPERPOWERS, SKILL_CODEBASE_MEMORY` (`crates/proxy/src/wire.rs:41-68`); the only references to `COMPRESS_PROMPT` are `crates/prompts/src/defaults.rs:17` and `crates/prompts/src/tests.rs:32`. Live doctrine is `compress.md` (tool description), the five nudge templates, and `policy.md`.
3. **The proposed guard could not cover its own goal path.** `preflight_fold` calls `compressor.compress_batch` directly (`crates/proxy/src/server.rs:990`), so a refusal added beside `refuse_block_folds` at `:1699-1700` would leave the automatic fold uncovered. The boundary belongs in `validate_range`, the choke point both callers share.

### Majors

4. **The cheapest fix is a threshold, not new code.** `preserve_recent_messages` is already a Settings key, a Web UI slider (`web/src/lib/components/Settings.svelte:247-248`) and a documented default (`docs/architecture.md:96-97`). Raising it or changing its unit inside `validate_range` needs no new guard, and revision 1 never evaluated it.
5. **Two owners for one boundary.** D1-A hardcoded 4 turns while the setting defaults to 3, so the nudge could advertise a range the new guard refuses, and the refusal message would point at the range just refused. A model can loop on that.
6. **D3 duplicated shipped doctrine.** `policy.md:20-21`, `decompress.md:1` and `search_context.md:7` already state the restore rule; `crates/prompts/prompts/review.skills.md:13` says one lesson is one rule. The proposed `read ctx:<id>` path also reads spilled tool output, not restored history.
7. **D2 duplicated existing KEEP bullets.** `nudge.first.md:9` ("Keep content the current step is still using, content you cannot reconstruct") and `:31` ("Open questions and unresolved TODOs") already cover an answered question list, and the DROP list at `:39` discards "back-and-forth discussion", which is the shape of a question list. The rule needs to strengthen or bound those, not add a third.
8. **D2's coverage omitted the distillation nudges.** `nudge.tier2.md` and `nudge.tier3.md` carry no KEEP list and push for more folding than any other nudge.
9. **Goal 4 met by no D4 variant.** Rewording, raising `RENUDGE_GROWTH_TOKENS` or deleting re-nudges all leave a re-nudge landing mid-task. The constant is reference parity per its own comments (`nudge.rs:15-19`, `:31-32`) and its test is `nudge.rs:275-286`. Both reviewers recommended moving it out of this document.
10. **The design missed the compression.prompt "never write a recap" conflict.** That file's line 20 forbids a recap while the proposed KEEP rule would require one, leaving the model two opposite rules.

### Minors

11. Test locations: server guard tests live in `crates/proxy/src/tests.rs` (`:3364-3379`, `:2975-2991`), prompt tests in `crates/prompts/src/tests.rs`; compressor tests are inline in `compressor.rs` (`:1471-1485`).
12. `turns_tokens` is `crates/proxy/src/tokens.rs:35`, the shared estimator, not a nudge client helper.
13. A regression test asserting `end == contents.len()` proves the existing guard works, not the incident; the incident shape must be tested through `compress_batch`.
14. `/tmp/bc.md` is unreadable to reviewers; cite `docs/architecture.md:93-134` and the `nudge.rs` module docs instead.
15. The provider-timeout and `smol` tier incidents, and the hardcoded live session id, dilute the document.
16. The plan pre-committed to D1-A and specified a literal error string before the author chose.

## TRIZ contradiction ledger (inventive reviewer)

| Contradiction | Resolved by | Displaced to |
|---|---|---|
| C1 fold more history vs. keep what the next turn needs | D1 positional proxy, D2 doctrine | later turns, or the model's judgement |
| C2 refuse a bad fold vs. never starve a legal fold | refusal message only | nudge fires at the moment waiting costs most |
| C3 prompt tokens vs. adherence | not resolved | per-render cost on repeated renders |
| C4 nudge frequency vs. task interruption | D4 A/B/C | unbounded discretion, or emergency truncation |
| C5 recoverability vs. cost of recovery | not resolved | two shipped capabilities already answer it |

Ideal final result proposed: one boundary value owned by one function, consulted by the range producer (`compressible_end`, preflight) and the consumer (`validate_range`), plus a summary that carries its own restore pointer. The marker line (`marker.rs:16-24`) already carries the pointer half.

## Resolution applied in revision 3

- Dropped the third server-level guard; all candidates now land in `validate_range` and `CompressPolicy`, which the preflight path also uses.
- Dropped D3 entirely; cited the shipped rule instead.
- Rewrote D2 around `compress.md`, `policy.md`, or the KEEP bullets, and required resolving the "back-and-forth" DROP rule in the same edit.
- Moved D4 out to a recorded follow-up, adding the advertised-range-versus-guard mismatch.
- Corrected test locations, the `turns_tokens` path, the regression shape, and the reference citation.
- Removed the pre-commitment to D1-A from the implementation plan.

## Residual concern carried to later stages

Both reviewers judged the doctrine half advisory. No reviewer found a kernel check that can recognise an answered question list, so the incident remains possible whenever a model ignores the wording. That trade-off is the author's to accept or reject.
