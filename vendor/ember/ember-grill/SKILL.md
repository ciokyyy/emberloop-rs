---
name: ember-grill
description: Use when a request has open decisions, fuzzy terms or unstated scope, before any design or code. Grills the user in numbered rounds until human and agent share one understanding, and records every decision in GLOSSARY.md, ADRs and .scratch/<slug>/decisions.md.
metadata:
  origin: agent
---

# Ember grill

Goal: you and the user mean the same thing by every term and every decision. The grill ends with written decisions, not with a feeling of agreement.

## The design tree

Treat the request as a tree of decisions. A decision is on the frontier when every decision it depends on is settled.

Work in rounds:

1. Ask the whole frontier in one round, in the question format (`ember-flow`, "Asking the user"): numbered questions, lettered options, your pick marked `(recommended)` with its reason, answered like "1a 2b". Write the round under "Open questions" in `decisions.md` before you send it.
2. Hold back a question whose answer depends on another open question. It goes in a later round.
   When the user asks a follow-up about a decision that is still open, answer it in two or three lines, then restate the open question with its options. Do not start a long analysis of each way the follow-up could be read.
3. After the user answers, record the answers (see "Outputs"), recompute the frontier, and start the next round. When an answer picks one letter but its explanation matches a different option, record the option the explanation describes and say so in the decision line. When a question gets no answer, restate it in the next round. When one answer breaks the premise of another (removing a tool that a kept feature depends on), reopen that question in the next round with the conflicting fact in one line and new options; do not record both as settled. When the user answers with a new idea instead of an option, record the idea as the decision in plain words, then ask its open details (ranking, naming, scope) as the next round's questions.

Facts are your job; decisions are the user's. Find facts in the code, docs and git history yourself, or spawn a `scout` (tier `mid`) for a slow lookup. Do not hold the round for a fact; ask the questions that do not depend on it.

Stress-test each answer. State the strongest counter-argument and the case where the chosen option fails. Agree only when the option survives that.

## Prototype when talk cannot answer

Match the fidelity of the answer to the question. Terms, rules, edge cases and data shapes are settled in words: grill them. A question about how something should look, or how it behaves over time (layout, interaction, the hard cases of a state machine), is one the user answers only on seeing it; more rounds of words waste their turns. Prototype it.

1. Put "prototype it?" in the round as an open question with your pick. It is not a decision yet: the id comes with the verdict. A "no" returns to words. Never prototype what the user can answer in a sentence.
2. After a yes, build it as the `prototype` skill says: `UI.md` for a look or interaction question (variants differ in structure, not colour; at most 5), `LOGIC.md` for a behaviour question (its single HTML file, answered in a normal round). The yes is the agreement `ember-build` asks for before skipping test-first. A prototype is the only code a grill writes: throwaway, not build progress, never part of the deliverable.
3. Capture it after every variant round: `git add -N -- <paths> && git diff HEAD -- <paths> > .scratch/<slug>/prototype-<n>.patch` (`.scratch` is gitignored, so the patch never reaches a commit). The patch holds whole-file diffs: when a path already has uncommitted changes, someone else's hunks ride along and the restore in step 6 would drop them, so ask the user first or put the prototype in a new file. Name `<paths>` under `## Prototypes`.
4. Ask for the reaction in the question format. Give the run command or URL and which key, as the switcher shows it, is which variant. Options are the variants, with no `(recommended)` (nothing to recommend before the user looks), plus one free-text mix option, answered like `1m search from A, layout from C`. Build the mix as the next variant. Stop when the user keeps a variant unchanged, or after 3 mix rounds: record the closest variant and the disagreement still open.
5. Compress after each answered round, never with a round open. Keep the decisions, the patch path and the next variant keys; never clear, the prototype is what the decisions cite.
6. At the verdict, rewrite the open question as `D<n>` in the user's words (superseded mixes are not decisions) and fill `## Prototypes`. Before the grill exits, restore the tree: `git apply -R .scratch/<slug>/prototype-<n>.patch && git reset -q -- <paths>`; files outside `<paths>` keep their changes. Exit is blocked while a prototype question is open. Only when the user asks to share it: `git worktree add -b prototype/<slug> <tmp> HEAD`, apply the patch there, commit, `git worktree remove <tmp>`; never switch the main tree.

The prototype is evidence for decisions, not the spec. A decision the user states beats what the prototype happens to show.

## Grill against the docs

Read these before round 1, if they exist: `GLOSSARY.md` (or `GLOSSARY-MAP.md` and the per-context `GLOSSARY.md` it points to), `docs/adr/`, and the nearest `AGENTS.md`.

- Challenge each term against the glossary. When the user uses a word in a different sense, or uses a word that `_Avoid_` lists, say so and ask which meaning holds.
- Sharpen fuzzy words. "Fast", "simple", "the session" each get a concrete meaning or a number.
- Use concrete scenarios. For each rule, give one edge case ("a user with two open Sessions closes one: what happens to X?") and ask what must happen.
- Cross-check with the code, installers, and glossary. When the user's description and the code disagree, show the file and line and ask which is right. Before telling the user an external tool or binary is local-only or has no upstream version, check repo install scripts and manifests (`scripts/`, `install-*`) alongside application source so pinned releases are not missed.
- Hold your own questions to the project's `GLOSSARY.md` vocabulary: never reuse a glossary-defined term (such as `Reviewer`) for a different mechanism.
- Update `GLOSSARY.md` as each term resolves, in the same round. Create the file lazily, on the first resolved term.
- Offer an ADR only when a decision meets all three: hard to reverse, surprising without the context, a real trade-off. Typical cases: architectural shape, integration pattern, lock-in technology, scope boundary, a deliberate deviation from convention, an invisible constraint, a non-obvious rejected alternative.

## Deepen what the grill touches

While you read the code for facts, run `ember-improve-codebase-architecture` in touched mode: the modules this request will change plus their direct callers, nothing wider. It records the surviving candidates under `## Deepening candidates` in `decisions.md`, draws the report as a FigCraft page (never HTML), and asks the user which to take in a normal round. A taken candidate is a decision with an id and becomes the prefactor ticket. Read that skill whole when you reach this step; do not work from memory of it.

## Outputs

Write `.scratch/<slug>/decisions.md` and keep it current after every round:

```markdown
# <Feature>: decisions

## Problem
<2-4 sentences: who has the problem, what fails today.>

## Decisions
- D1: <decision in one line>. Why: <reason>. Rejected: <option, reason>.
- D2: ...

## Non-goals
- <what this work will not do>

## Open questions
- <only what is still unanswered; full question text, options and your pick>

## Deepening candidates
- <module>: <friction>. Deletion test: <concentrates or only moves>. Strength: <Strong | Worth exploring | Speculative>. Report: <FigCraft page name, or none>. Asked in round <n>.

## Prototypes
- <question>. Patch: `.scratch/<slug>/prototype-<n>.patch` (branch `prototype/<slug>` if asked). Files: <paths>. Markers: <switcher component, query parameter, other strings a grep finds>. Verdict: <variant kept and why, or the logic verdict>. Decisions: <D-ids>.

## Docs touched
- GLOSSARY.md: <terms added or changed>
- docs/adr/NNNN-<slug>.md: <title>
```

Number decisions once and never renumber them; later stages cite `D3`. When the user changes a decision, edit it in place and add `(changed: <reason>)`.

## Exit

Hand off to `ember-wayfind` instead when the frontier will not empty in this Session: it keeps branching, spans independent areas, a decision waits on research, or the prototype iterations will not fit one Session. Say so in one line and stop grilling in one pass.

The grill is done when the frontier is empty. Then play the understanding back: one short paragraph in your own words, plus the decision list by id. Ask the user to confirm or correct it. Do not start design or code before the user confirms.

Then compress the grill turns. Keep the path of `decisions.md` and the decision ids in the summary. Next stage: `ember-design`, or `ember-slice` for a small change. The grill never builds, except the throwaway prototype above, which is removed from the tree before exit: planning ends at `ember-slice` and its handoff note (`ember-flow`, "Plan, then build").

## Formats

Glossary (`GLOSSARY.md`), only terms specific to this project, no implementation details:

```markdown
# <Context name>
<1-2 sentences: what this context is.>

## Language
**Term**: <1-2 sentences: what it IS.>
_Avoid_: <synonyms that must not be used>
```

Be opinionated: pick one word per concept and list the rest under `_Avoid_`. Group related terms under `###` subheadings when the list grows. A repository with several contexts has a `GLOSSARY-MAP.md` at the root that links one `GLOSSARY.md` and one `docs/adr/` per context.

ADR (`docs/adr/NNNN-<slug>.md`, number = highest existing + 1, start at `0001`):

```markdown
# <Decision title>
<1-3 sentences: the context, the decision, and why.>
```

When a decision overrides part of an accepted ADR, add a dated `## Amendment` section to that ADR and fix its now-false Consequences line in place; a new ADR alone leaves two contradicting sources. When the user redefines a glossary term, update the entry and list the code names that now mean something else (columns, constants) under the decision's consequences.

Add these only when they carry information: `Status:` (proposed, accepted, deprecated, superseded by ADR-NNNN), `## Considered options`, `## Consequences`.
