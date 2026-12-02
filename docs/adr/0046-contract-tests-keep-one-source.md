# The contract tests read one source and spell needles through `concat!`

`call_inner` is the path every `execute` script takes, so the deny tests go through it rather than the dispatch entry. The goldfish allowlist is a role mask in the catalogue, not a list beside the gate, and a test that greps `src/lib.rs` for it builds its needle with `concat!` so the test's own text is not a hit.

Modules: crates/tools/tests/contract.rs
