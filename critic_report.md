# Stage 7 — Critic Review

Target: `compression-pipeline-design.md` revision 4, FeatureRange = lines 1–176 (the file was 201 lines; line 177 began `## Detailed Implementation Plan`, reviewed in stage 9). The author applied these findings and renumbered the result as revision 5 (228 lines).

Reviewers, spawned in parallel, no shared context:
- `egm-design`, goldfish Session `ses_8e9af6180dad`, tier top.
- `egm-structural`, goldfish Session `ses_eb27f2b9090f`, tier mid.
- `egm-style`, goldfish Session `ses_41177c7a87cf`, tier mid.

Standard for all three: `/root/.agents/skills/egm/resources/document_standards/feature-spec-standard.md`.

## Design critic

### Blocker

1. **D1-B's `CompressPolicy::default()` 8000-token floor breaks existing tests and leaves the wiring unspecified.** `CompressPolicy` derives `Default` (`crates/proxy/src/compressor.rs:144-150`), about thirty tests build that zero default on 4–10 turn fixtures, and revision 4 both returned 8000 from the default and told Test 1 to set 0. It never said whether `preserved_tail_tokens` is a `Settings` field or a constant supplied by `compress_policy`. It also changed `compressible_end` and the preflight caller while omitting `compressible_view` (`crates/proxy/src/server.rs:1198`), `inject_nudge` (`:1248`) and `acp_status_text` (`:1745`).

### Majors

2. **Unselected options contradict stated Goals.** Goals 2 and 3 were unconditional commitments to a token floor and one shared helper, while D1-A and D1-C contradict Goal 2 and D1-C leaves Goal 3 unimplemented. The standard asks for one coherent architecture with the rest moved to `Alternatives Rejected`, and D2 omitted the proposed rule's text.
3. **D1-B does not protect the question list once more than 8000 tokens of work follow**, and it carries small-window and cache-guard risks. `compressible_end` clamps at `latest_user_turn`, so one large tool result after the answers collapses the floor back to the count. On a 16k–32k window an 8000-token tail consumes 25–50 percent, and `preflight_fold` can find no run with `len() > 1` (`crates/proxy/src/server.rs:975`) and forward an over-window request. `refuse_cache_costly_folds` (`:1810-1828`) measures `after` including the tail, so a wider tail rejects more advertised folds.
4. **D2 leaves the `DROP` conflict in place under A and B**, argues against option C with a rule that governs skill files rather than prompt templates, and misses the case where answers are folded after their question list already sits in an earlier block. `refuse_block_folds` forbids folding that block again, so the second block can store orphaned numbered answers.

### Nit

5. `turns_tokens` returns `u64` and the snippet used a slice per iteration; `preserved_tail` could be recomputed per range in a batch rather than once; the refusal message does not say when the token floor caused it; "nudge fires more often" was stated without the `MIN_COMPRESS_RANGE` mechanism.

## Structural critic

Hierarchy clean: one H1, no skipped levels, uniform bullets and numbering, both code fences closed. No blockers.

### Majors

1. **`## Risks` carried no mitigations.** Four of five bullets stated a failure with no mitigation, and the standard requires mitigations or an explicit acceptance. Security implications were absent and never stated as inapplicable.
2. **No section described the post-change state.** D1 offered A/B/C and D2 offered A–D, both ending in deferral, so a fresh reader never learned what would be built. The section that closes the decisions sat outside the reviewed range.
3. **`## Corrections Applied` sat inside the argument flow**, between Evidence and Goals, referring to things the reader had not reached: "the rule", "the floor", and `D4` before its definition.
4. **Test 1 was labelled option-independent and used a D1-B-only field**, so it could not compile under A or C.
5. **Two rejections were recorded three times each** with citation sets that had already diverged, in `Corrections Applied`, `Non-Goals`, D3 and `Alternatives Rejected`.

### Nits

6. `Status:` and `Scope:` were adjacent lines with no blank line, so Markdown renders them as one paragraph.
7. No links or anchors, and four citation forms mixed (`crates/...` paths, `:line` suffixes, bare filenames, an ellipsis path).
8. Status words in H3 headings (`Dropped:`, `Recorded separately:`), and D3/D4 were not design subsections at all.
9. The Terms glossary was not the definition of record: the turn/index convention lived in Evidence.
10. Options were compared as prose bullets with ad-hoc labels, which blocks side-by-side trade-off checking.

## Style critic

No blockers. Citation accuracy verified: every prompt-file line reference and every Rust reference checked was correct, including the parallel `nudge.first.md`/`nudge.pressure.md` pairs. Findings were calibration and terminology.

### Majors

1. **D1-B's stated failure mode contradicted its own snippet.** With `max(count, floor)` a single oversized newest turn leaves the boundary at the count, so "the boundary moves to that single turn" and "that turn plus the count" were both wrong.
2. **Two Goals were unconditional commitments a live option fails**, with no conditional.
3. **"Doctrine" and "kernel" were undefined load-bearing terms**, the document's central axis of separation, while the same object was also called "the prompt text a model reads", "live text", "the sentence" and "the rule".
4. **"The only references to `COMPRESS_PROMPT` are `defaults.rs:17` and `tests.rs:32`" was false as written.** `crates/prompts/src/lib.rs:45`, `:86` and `:160` also match, and two constants share the name. The conclusion survived; the evidence sentence did not.
5. **The restore rejection appeared three times**, once as a whole subsection.

### Nits

6. Risks duplicated Design costs and carried no acceptance marker.
7. Unmeasured claims stated as fact: "Folding stops", the ratio-gaming sentence, and the likelihood ranking of distillation nudges.
8. Attributed design intent with no source: "Three turns were preserved rather than one precisely so a just-produced turn survives".
9. The Status line claimed the body attributes review outcomes that it did not.
10. Goal 1 was a garden-path sentence whose relative clause could attach two ways.
11. Clipped sentences losing referents: "The content was not there", "Recovery was findable", "argues about that size".
12. Term drift: "protected content … named tool results" against "protected tools" in code.
13. The quoted compress path silently dropped the `lock` line.
14. Inconsistent heading grammar across D1–D4.
15. Two unbounded action items and "forever" as rhetoric.
16. Incident evidence lies outside the Project root and the document never said so.

## Resolution applied in revision 5

- `preserved_tail_tokens` stays zero in `Default`; `compress_policy` fills it from `settings` and `window`, with `if window >= 32_000 { 8_000 } else { 0 }`; the wiring names `compressible_end`, `compressible_view`, `inject_nudge`, `acp_status_text` and the preflight caller.
- Goals carry their option coverage explicitly, and A and C are stated as leaving Goals 2 and 3 unmet by construction.
- D1 and D2 became tables with `Option`, `Change`/`Where it renders`, `Cost` and `Fails when`, and D2 now states the rule's four cases, including answers whose question list already sits in an earlier block.
- D1-B is described as a recency buffer, not durable protection, and D2 is named load-bearing in that case.
- `review.skills.md` is no longer cited against option C; the templates' existing duplication and the `nudge.emergency.md` concatenation are stated instead.
- The refusal message is specified to name the token floor when the floor set the boundary; `preserved_tail` is computed once per `compress_batch`; the snippet uses `turn_tokens` and `u64`.
- `## Risks` became `## Risks & Mitigations`, each risk carries a mitigation or an explicit acceptance, and one sentence states that the change has no security surface.
- `## Design` opens with a note that no architecture is selected until the author decides.
- `## Corrections Applied` moved to the end, deduplicated, and points at `Alternatives Rejected` for the rejected proposal.
- Test Plan gates the D1-B-only field to the D1-B items and keeps the incident-shape assertion valid under every option.
- Turn numbering moved into `## Terms`; `Status:` and `Scope:` became bullets; D3 became a pointer and D4 an imperative heading; the `lock` line is shown as an elided comment; the incident evidence is marked as outside the repository.

## Residual concern carried to later stages

D1-B remains a buffer rather than durable protection, so a summary can still lose a question list when more than 8000 tokens of work follow it. Only D2 covers that case, which makes the doctrine file choice the decision that carries the incident, not the kernel option.
