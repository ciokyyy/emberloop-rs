# A stale writer never undoes a Session title

`SessionStore::save` merges metadata from callers that only know part of it: the runner, the harness and an archive restore all write the file. When the incoming title is empty or still the `New Session` default, the stored title wins, so stale metadata cannot erase a generated or manual title.

Modules: crates/store/src/sessions.rs
