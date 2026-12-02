# SSE handlers subscribe before replay and a first load ends with a snapshot
Both handlers subscribe to the event bus before they replay or seed, so an event landing in between is never lost, and live events at or below the replayed high-water mark are dropped as duplicates. A first load asks for a tail window instead of the whole log (`after=0` counts as no cursor); that window can sit far past the newest status and usage events, so it ends with a `snapshot` frame whose copy wins over any older one inside the window.

Modules: crates/api/src/sse.rs
