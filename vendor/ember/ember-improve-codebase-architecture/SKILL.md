---
name: ember-improve-codebase-architecture
description: Use when a grill touches modules that may be shallow or tangled, or when the user asks for an architecture review of the codebase or one area. Finds deepening opportunities, draws the report as a FigCraft page (never HTML), and records the candidates the user takes as decisions.
metadata:
  origin: agent
---

# Ember improve codebase architecture

Adapted from Matt Pocock's `improve-codebase-architecture` (`vendor/ember/UPSTREAM.md`). A **deepening opportunity** is a refactor that turns a shallow module into a deep one. The aim is testability and navigability for the next change.

Use the `codebase-design` vocabulary exactly (**module**, **interface**, **depth**, **seam**, **adapter**, **leverage**, **locality**): read that skill first. Never say "component", "service", "API" or "boundary" for these. Use `GLOSSARY.md` words for the domain ("the Order intake module", not "the FooBarHandler"). ADRs in `docs/adr/` are decisions you do not re-litigate.

## Two modes

- **Touched** (called from `ember-grill`): scope is the modules this request will change plus their direct callers. No repo-wide scan. A refactor pays back most where the code is already open.
- **Review** (the user asks for an architecture review): scope is the area the user names. With no area, run `git log --oneline` back a good stretch and start where the same paths keep changing; with scattered changes and no hot spot, widen the net. Spawn a `scout` (tier `mid`) with a fresh context to walk that scope, then judge its findings yourself.

Review mode slug: a short name for the review, used for `.scratch/<slug>/`.

## 1. Explore

Read `GLOSSARY.md` and the ADRs for the area first. Do not follow a rigid checklist; note where you feel friction:

- Understanding one concept needs hops across many small modules.
- A **shallow** module: its interface is nearly as complex as its implementation.
- Pure functions extracted only for testability while the real bugs sit in how they are called (no **locality**).
- Tightly coupled modules that leak across their seam.
- Parts that are untested or hard to test through their interface.

Apply the deletion test to each suspect: delete it in your head. It stays a candidate only if complexity would concentrate, not just move. A candidate that contradicts an ADR is listed only when the friction is real enough to reopen the ADR, and it says so. Do not list every refactor an ADR forbids. In touched mode, drop `Speculative` candidates that this change does not need.

## 2. Record

Write each survivor under `## Deepening candidates` in `.scratch/<slug>/decisions.md` (format in `ember-grill`, "Outputs"): module, friction in one line, deletion-test result, strength (`Strong`, `Worth exploring`, `Speculative`), the report page name, the round that asks it. Review mode creates `decisions.md` with that section. Back every claim with evidence a fresh reader can check: the file and symbol for the friction, and for what the deletion test would concentrate. A finding is a claim about the code, and goldfish verify it later (see Exit).

## 3. Report: a FigCraft page, never HTML

Ember overrides the HTML report of the upstream skill. When a human answers and the project has FigCraft (`design.figcraft`, `figcraft` tools), draw it before the round that asks: read the global `figcraft` skill, inventory the document first, then add one page `Architecture · <slug>` (`page.add`). A project with its own FigCraft skill (such as `figcraft-design`) adds its rules; follow them.

One card per candidate:
- Files: the modules involved.
- Problem: why the current shape causes friction.
- Solution: plain English for what changes, not an interface.
- Benefits: in locality and leverage, and how the tests improve.
- Before and after diagram, drawn side by side.
- Strength badge.

End with a **Top recommendation** card: which candidate first and why. Save, export the page as a PNG for the user, write the page name on the candidate's `decisions.md` line, and name the page in the round's question. With no human in the loop, or no FigCraft, the `decisions.md` lines are the report: write no HTML and no other substitute.

## 4. Ask, then grill the pick

Ask the user which candidates to take, in a normal `ember-grill` round (question format, numbered, your pick marked). Do not propose interfaces yet.

- Taken: record it as a decision with an id. It becomes the prefactor ticket (`ember-design`, `ember-slice`). For a candidate that needs more than a yes, run `ember-grill` rounds on it: constraints, dependencies, what sits behind the seam, which tests survive.
- Left: record it as a non-goal.
- Rejected for a lasting reason: offer an ADR so a later review does not re-suggest it. Skip ephemeral reasons ("not worth it now") and self-evident ones.
- A name for a deepened module that `GLOSSARY.md` lacks: add the term in the same round.

`ember-design` designs the interface, with design-it-twice from `codebase-design` when more than one interface is defensible.

## Exit

A taken candidate runs the whole flow, never a shortcut: `ember-design`, `ember-audit`, `ember-slice`, `ember-build`, `ember-review`. This holds in both modes and even when the request alone would skip design and audit. You found the candidate and the user accepted it on your word; the audit's fresh-context goldfish (`codebase_details` reads the code) check each claim against the files, so a shallow module that is not shallow, or a deletion test that only moves complexity, dies before a ticket exists. The design cites each taken candidate by decision id with its evidence, and the audit's consolidated findings may drop or reshape it.

Touched mode returns to the grill, which then continues to the full flow when a candidate was taken. Review mode ends like a grill: play back the taken candidates by decision id, get the user's confirmation, compress keeping the `decisions.md` path and the ids, then continue at `ember-design`. In both modes planning ends at `ember-slice` and its handoff note; the user opens the build in a new Session.
