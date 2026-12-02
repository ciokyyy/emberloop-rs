# Replayed ACP history is not news, and a level is best-effort

An agent replays a loaded conversation as notifications; the feed already has that history, so the driver drops those events rather than republishing them. A model change is what the caller asked for and must be applied, but a thinking level the agent does not offer is best-effort, like the one applied when the session opens.

Modules: crates/harness-acp/src/lib.rs
