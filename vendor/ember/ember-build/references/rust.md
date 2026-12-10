# Rust

**Load this reference when:** a ticket adds or changes `.rs` files or a `Cargo.toml`.

`rust-skills/INDEX.md` lists 268 Rust rules, one line each, grouped by category; each rule is a file in `rust-skills/rules/`. It is a third-party copy (see `rust-skills/INDEX.md` for source and commit).

## How to use it

1. Read the table at the top of `rust-skills/INDEX.md`. Take the categories for your task (for example `async-`, `own-`, `serde-`, `unsafe-`, `test-`).
2. Read only those categories' one-line summaries. Open the rule file for each rule that bears on the code in front of you. Do not load the whole folder.
3. Apply the rule, or skip it and say why in one line. When reviewing, name the rule id with each finding.

## Where this repository wins over the rules

- The crate's `AGENTS.md` and the surrounding code beat a rule. Match the existing style; do not refactor code the ticket does not touch.
- The workspace already denies `unwrap_used`, `expect_used`, `await_holding_lock`, `large_futures`, `cognitive_complexity` and `disallowed_methods` in `Cargo.toml`, and `scripts/check` runs clippy with `-D warnings`. Skip the rules that restate those; the check enforces them.
- The minimum-change rule outranks `api-` and `type-` rules that add a newtype, builder or trait nobody asked for.
- Run `scripts/check` for the result. A rule never replaces a failing test or a clippy run.
