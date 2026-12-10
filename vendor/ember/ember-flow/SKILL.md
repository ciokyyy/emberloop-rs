---
name: ember-flow
description: Use when starting any Session, when the user asks to build, plan, design or change something, when fixing a bug, or when work needs decisions, a design, tickets, subagents or a review. Routes work through the ember skills - grill, design, audit, slice, build, review - in one long-lived Session.
metadata:
  origin: agent
---

# Ember flow

<SUBAGENT-STOP>
If you were spawned as a subagent (worker, scout, reviewer or goldfish) to do one task, ignore this skill and do the task.
</SUBAGENT-STOP>

Ember is one pipeline. Each stage has one job and leaves a file on disk:

| Stage | Skill | Job | Leaves |
| --- | --- | --- | --- |
| 1 | `ember-grill` | Human and agent mean the same thing. Every decision is the user's and is written down. | `GLOSSARY.md`, `docs/adr/`, `.scratch/<slug>/decisions.md` |
| 2 | `ember-design` | Turn the decisions into a design that an implementer can follow without new decisions. | `.scratch/<slug>/design.md` |
| 3 | `ember-audit` | Fresh-context goldfish reviewers find the holes in the design. | `.scratch/<slug>/audit/*.md`, fixed design |
| 4 | `ember-slice` | Cut the design into vertical tickets with blocking edges. | `.scratch/<slug>/issues/NN-*.md` |
| 5 | `ember-build` | Per ticket: test first, root cause before fixes, evidence before claims. | code, tests |
| 6 | `ember-review` | Per ticket: spec and standards reviewers check the diff; a design reviewer checks screenshots of a UI ticket against the prototype. Commit follows the handoff note's `commit:` line, or the user's word. | review reports, commit |

`ember-wayfind` is an optional stage before 1 for work too big to grill in one pass; it leaves `.scratch/<slug>/wayfinder/` and ends in a confirmed `decisions.md`. `ember-improve-codebase-architecture` runs inside every grill on the touched modules, and stands alone when the user asks for an architecture review. `ember-comments` runs inside `ember-build` and `ember-review` for every comment a diff adds, and stands alone as a sweep when the user asks to clean up or ban comments.

Read a stage skill whole with `read(path="el://skills/ember-<stage>/SKILL.md")` when you enter that stage. Do not work from memory of it.

## Session start

Read `.agents/napkin.md` in the Project root if it exists, then follow the `napkin` skill (`el://skills/napkin`): apply it silently and curate it as you work. Do this before the first reply, whatever the task.

## Pick the entry point

- Bug, failing test or wrong behaviour: `ember-build`, section "Debugging". Grill first only when the fix needs a decision.
- Small change that the user stated plainly (one place, no open decision): `ember-build` directly. A direct user instruction wins over every gate here. The test is the cost of a wrong guess: when a rejected result costs one "no, do it better", one-shot it. Grill buys a shared understanding so the diff is not a large one nobody wanted; a small diff does not repay a grill round.
- Change with open decisions but small scope: `ember-grill`, then `ember-slice` from `decisions.md`. Skip design and audit, unless the grill took a deepening candidate (`ember-improve-codebase-architecture`): then run all six stages so the audit checks the candidate's claims.
- Change whose open question is how something should look or behave: `ember-grill`, with its prototype step, then `ember-slice` when the scope is small or all six stages when the change is costly to undo. Do not write a long spec for what the user will judge only by seeing it.
- Feature, refactor across modules, new interface, or anything costly to undo: all six stages.
- A grill that outgrows one pass (open decisions keep branching, the implications spread across independent areas, a decision waits on research, the prototype iterations will not fit one Session, or the plan no longer fits one Session): `ember-wayfind`. It charts a map of decision tickets under `.scratch/<slug>/wayfinder/`, resolves them one per pass, and ends in a confirmed `decisions.md`; then continue at `ember-design` or `ember-slice` as usual.
- The user asks to improve the architecture, find shallow modules, or review a part of the codebase: `ember-improve-codebase-architecture` in review mode, then all six stages for each candidate the user takes.

When unsure, recommend an entry point in one line and let the user correct it.

Re-route when the size changes. A one-shot that turns out to hold an open decision stops and goes to `ember-grill`; a grill that proves small after the first round drops design and audit; a grill that outgrows one pass goes to `ember-wayfind`. Say the re-route in one line.

## Plan, then build

A grill is never a build. The one code it writes is a throwaway prototype (`ember-grill`), restored out of the tree before the grill exits. Every path that grills (grill then slice, all six stages, wayfind, architecture review) ends at `ember-slice`: the planning Session stops after the handoff note `.scratch/<slug>/README.md` and tells the user where to open the build. One-shots and bug fixes skip this gate.

The build runs in a new Session that starts from the README, goes ticket by ticket (`ember-build`, `ember-review`), keeps progress in the ticket files (`ember-build/scripts/tickets`) and on the `todo` card, and asks the human only when the spec is done or when nothing unblocked is left.

## Find the artifact the user names

A plan, phase or spec the user names often has no file of that name: a phase lives as a section inside the design that owns it, or as a runbook step list. Search the label text, not only filenames (`grep -rn "<label>" .scratch docs` and whatever planning directories the repository uses), then answer with the file and its heading or line numbers. A numbered spec filename is ordering, not the phase number it resembles. Report "no such plan" only after the label-text search came back empty.

## The elephant and the goldfish

This Session is the elephant. It holds why each decision was made, so it stays alive from grill to slice in the planning Session, and from the first ticket to the last in the build Session. Do not hand the work to a fresh Session to "clear context". Fold finished work with `compress` instead.

Goldfish are fresh-context subagents: `ember-audit` goldfish, spec, standards and design reviewers, and scouts. They never see this conversation. That is their value: they read only what is on disk, so they find what the disk does not say.

## Billion-context rules

- Disk is the contract. Every decision, design, ticket and report lives in a file under `.scratch/<slug>/` (or `GLOSSARY.md` and `docs/adr/`). A subagent must be able to do its job from files alone.
- Compress at every boundary: after each stage and after each ticket. Keep verbatim in the summary: artifact paths, decision ids, ticket path, starting-point SHA, open findings, check commands and their last result.
- Questions put to the user live on disk before they are sent. See "Asking the user".
- Search before you re-read. Use `search_context` for a folded detail, then `decompress` only when you need the exact words.
- Reuse subagents. Steer a long-lived worker or reviewers across tickets; do not spawn a new one per ticket.
- Use tier `mid` for every worker, scout and goldfish. Use `top` only when the user allows it.
- Reports arrive as steers. Do not poll, sleep or loop on `result`.

## Rules for every stage

- Decisions belong to the user; facts belong to you. Look facts up in code and docs, or send a scout, instead of asking.
- Critique first. Lead with what is wrong, missing or risky. No flattery, no apology; state the corrected logic.
- Plain English. No promotional adjectives (seamless, robust) and no decorative adverbs (simply, obviously).
- Write artifacts to files and link them. Do not paste a draft, plan or report into chat.
- Contradiction stop: when a new request contradicts a recorded decision, edit no file. Quote both in one line each and ask which wins.
- Verification belongs to the repository: run the check command its `AGENTS.md` names, and keep the exit status.

## Asking the user

Every ember stage asks the user in this one format. A stage skill that says "ask in the question format" means this section.

- Ask once per round, in one message. Put the questions at the end of the reply, after any analysis, numbered `1`, `2`, `3`. A question buried in analysis gets missed.
- Each question is its own short block: the question in one line, one line of context (what the system does today and why that blocks the change), then lettered options `a`, `b`, `c`. Mark your pick `(recommended)` and give its reason in one line. A yes/no question still gets letters: `a yes`, `b no`.
- End the round with the answer line: `Reply like "1a 2b"; "ok" takes every recommended pick.` A free-text answer is valid too: record what the text says, not the nearest letter.
- Hold back a question whose answer depends on another open question; it goes in a later round. An unanswered question stays open and comes back in the next round.
- Write the round to disk before you send it: under `## Open questions` in `.scratch/<slug>/decisions.md` during grill, or in `.scratch/<slug>/questions.md` in later stages, with number, full question, options and your pick. A fold that drops the question text leaves "2b" unmappable. When you fold, copy each open question verbatim with its number, and record each answer beside it in that file.

## Credits

Ember merges ideas from Matt Pocock's skills (grilling, domain modeling, tickets, implement, code review), obra/superpowers (MIT) and Google's Elephant-Goldfish Model (Apache-2.0). Sources, commits and licenses: `UPSTREAM.md` in the emberloop-rs repository at `vendor/ember/UPSTREAM.md`.
