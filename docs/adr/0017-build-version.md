# The build bakes in the version it is installed as

`build.rs` bakes `EMBERLOOP_BUILD_VERSION` into the binary when the builder sets one, and the crate
version otherwise, so a local build can carry the version it will later be installed as without a
manifest or a version bump.

Modules: crates/daemon/build.rs, crates/daemon/src/update.rs
