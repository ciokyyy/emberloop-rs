# The pi model catalogue comes from an offline throwaway session

`PiHarness::models` reads pi's own metadata instead of approximating capabilities, from a throwaway `session/new` pointed at an unreachable proxy (`http://127.0.0.1:9`) with `--offline`, so probing the catalogue makes no inference traffic. A model of a provider that needs a saved key needs that key present, Codex OAuth excepted.

Modules: crates/harness-pi/src/lib.rs
