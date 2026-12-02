# Supervision tests mark the parent busy to hold a report in the queue
An exhaustion report reaches the parent through `wake_parent` and `deliver_idle`, which would deliver it as an extra driver prompt. The test marks the parent busy so the report stays queued and the prompt count stays predictable.

Modules: crates/api/tests/supervision.rs
