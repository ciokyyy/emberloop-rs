# A Session cut off by an update resumes with a bare `continue`

A Session that was mid-turn when an update swapped the binary gets a bare `continue` instead of an
update notice, so its history gains only one short turn after the cached prompt prefix and the
cached prefix stays usable across the restart.

Modules: crates/daemon/src/lib.rs
