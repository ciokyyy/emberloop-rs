---
name: ember-comments
description: Use when you are about to add a code comment, when ember-review checks a diff that adds comments, or when the user asks to clean up, audit or ban comments in a file, directory or codebase. Sorts each comment into tautology, excuse, stale or decision record, and says what happens to each.
metadata:
  origin: agent
---

# Ember comments

An agent reads a comment as licence. A comment that excuses a hack tells the next agent the hack is fine, and the hack spreads. So a comment is evidence to judge, not documentation to keep.

## Four buckets

Sort every comment into exactly one:

| Bucket | The comment | Action |
| --- | --- | --- |
| Tautology | Repeats what the code, name or type already shows. | Delete. |
| Excuse | Explains why a hacky, partial or temporary implementation is acceptable (`for now`, `hack`, `TODO`, `shortcut`, `workaround`, `should never happen`). | Delete, and file an issue to fix the code under it (`.scratch/<slug>/issues/` or the user's tracker). Never delete it without the issue: that only hides the hack. |
| Stale | Points at code, names or behaviour that no longer exist or no longer match. | Delete. |
| Decision record | States a non-obvious decision the code cannot show: the reason, an outside constraint, a gotcha. | Move it to an ADR (`docs/adr/`, see `ember-grill`), then delete it. A one-line pointer such as `// See docs/adr/0007-*.md` may stay when a reader would otherwise undo the decision. |

When a comment fits two buckets, take the first row that fits. When you cannot tell whether it is stale, read the code it describes and `git log -S` first; a comment you cannot classify goes to the user as a question.

Out of scope: licence headers, generated-file markers, directives a tool reads (`#[allow]` reasons the linter requires, `// @ts-expect-error`, `// biome-ignore`, `eslint-disable`; each still reaches `ember-review`'s lowered-bar grep), and doc comments that carry doctests or that a `missing_docs` lint requires.

## When you write code

Before you add a comment, try the fix that removes the need: a better name, an extracted function, a type. A comment you still add must be a decision record. Write the decision into the ADR first, or when the decision is small, state it in the ticket's `## What changed`. An excuse is a defect: make the implementation right or file the issue; do not leave prose beside the hack.

## Sweep mode

Use when the user asks to clean up or audit comments, never as a side effect of another ticket (`ember-build`: no rewriting comments on untouched code).

1. Scope: one directory or crate per pass. Find the comments with the repository's own grep (`//`, `///`, `/*`, `#` as the language needs); skip the out-of-scope list above.
2. Classify each comment into a bucket. Write `.scratch/<slug>/comments.md`: a count per bucket, then one row per excuse (path:line, the comment, the issue to file) and per decision record (path:line, the ADR it becomes). Tautology and stale rows are counts plus the list of paths.
3. Estimate the lines the deletion removes.
4. Delete in the same pass: the user's sweep request is the go-ahead. Delete the tautology and stale comments, write the ADRs and issues, and delete the excuse and record comments they replace. Ask only about comments you cannot classify (`ember-flow` "Asking the user"). Run the repository's check.
5. Ratchet: add a lint rule or a check that fails on a new comment in the swept scope, with the existing survivors in an allow-list that only shrinks. Use the repository's linter; do not invent a script when one rule does it. When the linter cannot express it, say so and propose a grep check in `scripts/` instead.

## Credits

After Matt Pocock's 2026-11-20 "comments considered harmful" prompt, https://x.com/mattpocockuk/status/2123798388227403983 (four buckets, per-bucket action, ratchet lint rule, repeatable skill, line estimate). Rewritten; this skill is the repeatable `/delete-comment`, and the out-of-scope list is emberloop-rs's addition. See `vendor/ember/UPSTREAM.md`.
