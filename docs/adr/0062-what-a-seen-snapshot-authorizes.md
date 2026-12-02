# A seen snapshot authorizes only the lines it numbered

A numbered `read` records the whole range it showed, so `retry_call` can fix a patch tag without forcing a fresh `read`. A plain (`plain: true`) read carries no tag header and records nothing, so it can never authorize an anchored `edit`.

Modules: crates/tools/src/edit.rs, crates/tools/src/read.rs
