# agy announces itself as `zed`

The agy server lists Claude and GPT-OSS only to allowlisted clients, so the harness sends `client_name: "zed"` in `initialize`. A change to a more honest client name silently loses those models.

Modules: crates/harness-agy/src/lib.rs
