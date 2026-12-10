---
name: ember-slice
description: Use when an approved design or a confirmed decisions.md must become work items. Cuts the work into vertical tracer-bullet tickets with blocking edges, agrees the cut with the user, and writes .scratch/<slug>/issues/NN-<slug>.md files that a fresh reviewer can check a diff against.
metadata:
  origin: agent
---

# Ember slice

Input: `.scratch/<slug>/design.md` (approved) or, for a small change, `.scratch/<slug>/decisions.md`. Output: one file per ticket in `.scratch/<slug>/issues/`.

## Cut vertical slices

- Each ticket is a tracer bullet: a thin path through every layer it needs (storage, logic, API, UI, docs), finished and demoable alone. Do not cut by layer ("all the schema", then "all the API").
- Prefactor first. When the change is hard to make, the first ticket makes it easy without changing behaviour; the next ticket makes the easy change.
- Wide refactor exception, expand and contract: one ticket adds the new form beside the old one; migration tickets move callers in batches, ordered by blast radius, each blocked by the expand ticket; one contract ticket deletes the old form, blocked by every migration ticket.
- One ticket must fit one review: a reviewer reads its diff in one sitting.
- Assign every file in the design's implementation plan to the slices. Docs and the nearest `AGENTS.md` change in the ticket whose behaviour they describe, not in a docs ticket at the end. A doc whose new text names a feature a later ticket adds moves to that later ticket, or it ships a false sentence. When the planning Session pre-wrote texts (skills, docs) under `.scratch/<slug>/` in a tree that mirrors their target paths, each owning ticket gets a criterion "copied as given from `<mirror path>`". When two slices necessarily touch the same shared file (such as an API types module, prompt contract test, or nearest `AGENTS.md`), chain them with a `Blocked by` edge so implementations and reviews never race on one file.
- Release, install and live-check steps are not a ticket: they leave no diff for the reviewer pair to read. Keep them in the design's runbook after the last ticket (see Hand off).
- A design that lives outside `.scratch/<slug>/` (for example at the repo root after an outside review pipeline) stays where it is; the ticket `Design:` line names its absolute path. Moving it breaks the review reports that cite it.

## Agree the cut

Show the proposed list in chat, one line per ticket: number, title, blocked by. Then ask one round in the question format (`ember-flow`, "Asking the user") on granularity (merge or split any?), order and blocking edges, anything missing, and the commit mode of the build (`commit: per ticket` or `commit: none`). Write the round to `.scratch/<slug>/questions.md` first, and write the ticket files only after the user accepts. When the user already said to accept every recommended answer through slicing, that is the acceptance: write the tickets with your picks and say so in the hand-off.

## Ticket file

Path: `.scratch/<slug>/issues/<NN>-<ticket-slug>.md`, numbered in dependency order (`01`, `02`, ...). The path is strict: `ember-build/scripts/tickets` and the daemon read progress from it.

```markdown
---
status: todo
blocked_by: []
starting_point:
review:
check:
commit:
docs: <page path | none>
---
# <NN>: <title>

- Design: ../design.md, sections "<heading>", "<heading>"; decisions D2, D5
- Prototype: .scratch/<slug>/prototype-<n>.patch (read only); decision D4 (only on a ticket that builds from the prototype; omit it elsewhere)

## What to build
<The end-to-end behaviour this ticket adds, in the glossary's words. What a user or caller can do after it that they cannot do before.>

## Acceptance criteria
- [ ] <observable, checkable result>
- [ ] <test that proves it>
- [ ] <doc or AGENTS.md change>
- [ ] <the page named in `docs:`, when an outside agent or user sees the behaviour>

## Out of scope
- <what a reviewer must not expect here; which later ticket does it>
```

Rules:

- The ticket must stand alone for a fresh reviewer: what to build, how to tell it is done, and what is not in it. Point at design sections for the how; do not copy them.
- No file paths or code in "What to build" except a short snippet that carries a decision (an agreed signature or schema).
- Use glossary terms and respect the ADRs.
- The frontmatter holds the machine fields only: flat `key: value` lines, `blocked_by` as `[]` or `[01, 02]`, `status` one of `todo`, `in-progress`, `in-review`, `done`, `parked`. Write all seven keys on every ticket; ember-build fills the empty ones. Ticket bodies never repeat them.
- `docs:` names the page for behaviour an outside agent or user sees (a tool, setting, endpoint, config key or UI feature); the repository's `AGENTS.md` says where such pages live. A ticket with no such behaviour says `docs: none`.
- Every acceptance criterion is decidable by a command: name the test, grep, script or path whose result a reviewer reproduces. "Works well" and "is clean" are not criteria. Add one boundary criterion for what must not change (the check command, an existing test, files outside the ticket); a ticket that touches code also states that the lowered-bar grep in `ember-review` finds no hit it did not name. Prefer a check that lives outside the diff (an existing contract test, a golden fixture, a regenerated schema) over an assertion the same ticket writes, because a test the builder writes can be bent to pass.
- A ticket that builds from a prototype carries a criterion that `git grep --untracked -nE '<Markers from design.md>' -- . ':!.scratch'` prints nothing.
- A ticket that changes the user interface also carries one visual criterion per screen or state: `screenshot of <screen> at <width> matches prototype/<name>.png`, checked by the design reviewer in `ember-review`. A UI ticket without it gets a design blocker.

## Hand off

Slicing ends the planning Session on every grill path. Stop here; do not start `ember-build` in this Session. The user opens the build in a new Session.

1. Run `ember-build/scripts/tickets --check .scratch/<slug>/issues` and fix what it reports.
2. Write `.scratch/<slug>/README.md`, the handoff note: the goal in one line; paths of `decisions.md`, `design.md` and the tickets in order; the check command; `commit: per ticket` or `commit: none`; the line `Start: open a new Session at this file and read ember-build.`; and the rule for the build: decide mechanical choices and log them in `build-log.md`, park a ticket that needs a real decision, ask the human only when nothing unblocked is left.
3. Print the ticket table (`tickets .scratch/<slug>/issues`) and the README path in chat, then stop.

The note stands alone: a Session that never saw this one builds from it and the files it names. Compress the slicing turns; keep the folder path and the ticket list with blocking edges.

Only when the user explicitly overrides this gate for a single-Session execution: remove the design's phase/step list and add a top-level `## Session Runbook` section: place it at H2 after `## Detailed implementation plan` when the removed list was an `###` subsection so sibling `###` headings (`### Target files`, `### Verification plan`) keep their parent. Include pre-edit steps (open decisions to ask, `AGENTS.md` files to read, pre-existing dirty files to exclude), per-ticket numbered `ember-build` steps (starting point, red test command and expected failure, edit, rerun, docs, regenerate, full check, review pair, commit on the user's word, compress), and ship steps. Each step names its command and expected result so the implementer makes no new decision.
