# Releases are stored whole and switched atomically

A release directory is either whole or absent: `store_release` writes into a scratch directory and
renames it into place, and `current` is switched by building a sibling symlink and renaming it
over, so readers see the old target or the new one and never a gap. `prune` keeps the newest `keep`
plus the current release and the one before it, which is the `--rollback` target. A GitHub release
download that plain HTTP cannot reach (a blocking network answers 504) is retried through `gh`,
which uses the API.

Modules: crates/daemon/src/update.rs
