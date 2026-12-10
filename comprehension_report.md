# Stage 6 — Comprehension Review

Target: `compression-pipeline-design.md` revision 3 (181 lines at review time); the author applied the findings and renumbered the result as revision 4 (201 lines).

Reviewer: `egm-comprehension`, goldfish Session `ses_b12cd99e22b2`, tier mid, full document, no standard.

## Paraphrase

**What this proposes**

A design change for one incident: an agent wrote eight numbered questions, the user answered them by number, the agent folded the turn holding its own questions into block `b9` while the answers stayed in context, and a later turn had to say "I can't see the list of questions they answer." The document argues this was not a guard bug — `validate_range` was satisfied, since the questions were a model turn, neither the latest user message nor in the 3-turn preserved tail — but a doctrine gap (no live prompt text says a numbered answer needs its question) plus a tail-sizing question. It proposes **D1**: decide the protected tail's size (A raise `preserve_recent_messages` 3→6; B add a ~5000-token floor computed in `validate_range` via `turns_tokens`; C leave it at 3), and **D2**: add one rule to exactly one live prompt file (`compress.md`, `policy.md`, or the two nudge KEEP bullets, plus tier2/tier3 only under the third choice) requiring a numbered question list to be carried verbatim with its answers, and exempting it from the "back-and-forth discussion" DROP rule. **D3** drops revision 1's restore rule (already shipped); **D4** parks nudge pressure and advertised-vs-legal ranges in a separate ticket. Then tests, a per-option implementation plan, and three open decisions.

**How the existing system works, per this document**

`compress` replaces each accepted range with one summary turn whose marker names the block and inclusive span (`📦 [acp] Compressed turns 81–114 into block b9`); originals stay in the spill dir for `decompress`/`search_context`. Every fold passes `NativeCompressor::validate_range`, which rejects malformed ranges and empty summaries, system prompt or `<system-reminder>` content, the last `preserve_recent_messages` turns, the latest user message, protected tool results, and split call/result pairs; the tool path adds `refuse_block_folds` and `refuse_cache_costly_folds`, while the automatic preflight fold calls `compress_batch` directly and sees only `validate_range`. The nudge derives advertised ranges from `compressible_end`, clamped to the tail and the latest user turn. Doctrine the model reads: `compress.md` (tool description, every request), the nudge templates, `policy.md`; none mentions an assistant question list.

Citation check by the reviewer: largely exact (tail clause `compressor.rs:885-891`, `latest_user_turn` `:836-856`, `compress_policy` `server.rs:947-951`, `compressible_end` `:1183-1194`, preflight at `:990`, `turns_tokens` `tokens.rs:35`, `wire.rs:41-68`, `state.rs:75`, `marker::summary`, `policy.md:18-21`, both nudge KEEP/DROP lines, both pinned tests). Findings concerned what was unsaid or inconsistent, not missing evidence.

## Findings

1. **Blocker — D1 option B could not be paraphrased into a working mechanism.** "The boundary lands inside it and folding waits" did not follow from the stated algorithm, and two readings existed: the count still refuses, so protection is `max(3 turns, token floor)` and nothing "waits"; or the count becomes display-only, so one large turn shrinks protection to a single turn. An implementer had to pick between two different invariants from a sentence supporting neither.
2. **Major — "the reference kernel" was undefined, used in two senses, and carried the only quantitative parameter.** D1-B meant a third-party implementation, D1-C and an Alternative bullet meant this repo's code. The 5000 figure could not be checked from any cited source, `docs/architecture.md:93-134` lists no protected five-message zone, the units switched from messages to tokens unremarked, and 5000 already means `MIN_COMPRESS_RANGE`.
3. **Major — the source cited for "reference parity" did not say that.** `nudge.rs:15-19` enumerates the reference values and 15 000 is not among them; `:31-32` has no reference attribution, unlike its neighbours. The deferral argument rested on that attribution.
4. **Major — nothing in prose connected the incident to Goal 2 or D1.** The stated cause was the model's chosen range reaching its question turn; tail size is a second, weaker lever and the document never said so. `preserve_recent_messages: 4` would have refused that exact fold, but only the test encoded it.
5. **Major — "the protected tail" was never defined** and collided with "protected content" and "protected tools", which are absolute never-fold classes.
6. **Major — the turn-numbering convention was never stated and three appeared:** 0-based half-open `contents` indices, the marker's inclusive rendering, and the nudge's 1-based rendering. Test 1's fixture was off-by-one-sensitive.
7. **Major — the D2 rule was coupled to answers that may be out of range or not yet given.** Goal 1 required answers beside questions, but in the incident the answers were outside the folded range, and a fold made before the user answers cannot satisfy that half at all.
8. **Major — "KEEP lists" at `:9` named the wrong list.** `:9` is a fold-selection bullet in Compression Philosophy; `KEEP VERBATIM` starts at `:19`, and the DROP boundary the document insists on lives only there.
9. **Major — Test Plan item 4 contradicted D2 options C and D**, which render the rule in two or four files, while the test asserted exactly one.
10. **Major — Test 1 pinned acceptance of the incident and was labelled option-independent.** It passed `preserve_recent_messages: 3` explicitly, so it exercised nothing about D1-A, and a 5000-token floor would refuse it under D1-B. It also never argued why asserting the incident's acceptance is the right invariant rather than a pair of refusals.
11. **Major — the D1-B mitigation contradicted Goal 3 and was left as an either/or**, with step 4 deferring the decision to the implementer.

**Nits**

- Corrections Applied preceded the Problem and cited revisions and D-numbers before any was defined.
- Live-check step 8 said "force a fold" without saying how or where to read the result.
- Plan step numbering skipped: A ended at 4, C at 3, then "Final steps" resumed at 6.
- Citation drift: `validate_range` cited as `compressor.rs:874-905`, actual span 864–917; path style mixed `server.rs:1793` with `crates/proxy/src/server.rs:1693`.
- "Fold", "block", "nudge", "distillation" and "preflight" lacked one-line glosses.
- Residue the reader could not action: the `submit`-limit non-goal and the unlinked `chrono` deny failure.
- The prompt-test risk pointed at `tests.rs:32`, which guards `compress.prompt.md` — the file Corrections declares has no render path.

## Resolution applied in revision 4

- D1-B now specifies the exact `preserved_tail` helper, the `max` interaction with the count, its own 8000 constant with a stated rationale, and a failure mode that follows from the algorithm.
- The boundary moved into one helper shared by `validate_range` and `compressible_end`, so the preflight path inherits it and Goal 3 has one owner.
- The reference is named (`billion-context` npm package `bili` 0.1.212, `docs/architecture.md`), the unsupported protected-zone claim is dropped, and the 5000 collision is called out.
- `RENUDGE_GROWTH_TOKENS` provenance corrected: this project's own, no reference attribution.
- Prose now states that a four-turn tail would have refused the incident fold, and Goal 2 is restated in tokens-as-well-as-turns.
- `Preserved tail` is defined in a Terms section; `protected content` is separated from it.
- A numbering paragraph states 0-based half-open indices and the marker's inclusive rendering.
- D2 now settles in-range questions, in-range answers, out-of-range answers, and a fold made before the answers exist.
- KEEP anchors corrected to `nudge.first.md:19` and `nudge.pressure.md:18`, DROP anchors to `:34` and `:33`.
- Test 1 sets the floor to 0 and asserts the refusal pair; Test 4 is conditional on the D2 option.
- Plan steps renumbered; live check names the mechanism and the artefact to inspect.
- Terms section added; `submit` residue removed; `validate_range` span corrected to 864–917.

## Residual concern carried to later stages

The doctrine half remains advisory, and D2's coverage depends on the file chosen: under A or B, a model that reads only a nudge still sees the `DROP` rule that discards "back-and-forth discussion". The document states that gap instead of hiding it.
