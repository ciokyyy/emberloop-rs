# What the pinned model-facing texts must keep saying

`prompts/src/tests.rs` pins the wording that the rest of the system depends on, so a rewrite of a default file cannot quietly drop it: the hashline edit text must promise that replacing a range replaces every line in it, the execute text must route Python edits through `tools.edit`, the voice file goes out unchanged (no off switch, no level filter), and every Ponytail level keeps its own row past `filter_skill`.

Modules: crates/prompts/src/tests.rs
