# Fallback ladder classification and retry rules
Hard rules are classified before transient rules, so a 429 quota or billing error escalates at once instead of burning the same-rung retries. A refused turn is the ladder's to answer, because a nudge would re-prompt the same refusing model, and a `CONFLICT` from `configure_model` is retried once on fresh spawn state when no turn is active, since configure may have just evicted a dead harness handle.

Modules: crates/api/src/supervision/recovery.rs, crates/api/src/supervision/submit.rs
