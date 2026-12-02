# `api/` paths never fall back to the SPA shell

The web bundle serves every unknown path with the SPA shell so a deep link such as
`/p/<project>/s/<session>` survives a refresh. `api/` is excluded: an unknown API path is a 404,
never the shell, so a mistyped or removed endpoint fails loudly instead of returning HTML.

Modules: crates/daemon/src/lib.rs
