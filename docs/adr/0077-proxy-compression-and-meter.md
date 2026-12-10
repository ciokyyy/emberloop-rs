# Proxy compression, nudge economics, and wire invariants

Requests pass through four model wires (`anthropic`, `google`, `openai-chat`, `openai-responses`), carrying provider-native bytes in `_raw` beside core turn fields so replays preserve signatures, thinking blocks, and provider quirks untouched.

- **Carry & replay:** `carry::sanitize` strips `_raw` and opaque parts when changing harnesses or models, drops empty turns, and merges consecutive same-role turns; `apply_skipping` excludes splice/steer turns when matching stored folds across wires.
- **Refolds & splices:** Stored folds store original turns without transient nudges or splices, match widest-first across rounds up to `MAX_SPLICE_GAP`, and never match a summary turn already present in the request or straddle a tool-call/result pair.
- **Fold economics:** `server.rs` checks that a fold frees more tokens than restarting the prompt cache after the folded span costs, and resets the compressor/blocks directory to `blocks-reset-N` when a client history rewinds or diverges.
- **Meter & nudges:** `meter.rs` sums `input + cache_read + cache_creation` on Anthropic (skipping `message_delta` events without `input_tokens`) and reads total prompt tokens on OpenAI/Google; `nudge.rs` measures growth from the lowest token count since the last nudge so shrinking context earns a fresh threshold.
- **Goldfish isolation:** Goldfish requests pin persona system instructions and restrict declared tools via `emberloop_core::toolset`.
- **Gemini turn shaping (`wire.rs` `google_turns`):** both rules are measured on `v1internal`. A summary right after a user turn gets a model "OK" between them, because adjacent user turns merge, rewrite turn 0 and miss even the system-and-tools cache (0% instead of ~33%). A nudge rides as a trailing part of the user turn before it, after any tool result: as its own user turn it dropped the hit rate from 94% to 19%, and a part before the result would sit ahead of the cached prefix once stripped.

Modules: `crates/proxy/src/carry.rs`, `crates/proxy/src/compressor.rs`, `crates/proxy/src/meter.rs`, `crates/proxy/src/nudge.rs`, `crates/proxy/src/server.rs`, `crates/proxy/src/wire.rs`, `crates/prompts/src/lib.rs`
