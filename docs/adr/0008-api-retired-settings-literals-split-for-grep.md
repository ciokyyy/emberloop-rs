# Tests split a retired literal so the removal grep stays clean
A test that asserts a retired settings key or route is gone builds the string with `concat!`, so a repo-wide grep for the old name finds no live hit. Join the literal back when the old name no longer needs to stay greppable.

Modules: crates/api/src/routes.rs, crates/api/tests/settings.rs
