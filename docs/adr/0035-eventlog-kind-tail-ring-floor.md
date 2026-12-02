# kind_tail stops scanning at the ring floor

`EventLog::kind_tail` reads the in-memory ring first, then the segments newest-first, and stops as soon as `limit` matches are found. The ring holds the newest contiguous run of events, so any match at or after its oldest entry is already in `found`; the segment scan may start above that floor instead of re-reading the whole Session.

Modules: crates/store/src/event_log.rs
