# EventLog tests shape their fixture around the ring and the segments

The tail-window tests pick a 2048-byte segment size on purpose: rotation then spreads the usage events over several files. They append 300 or 500 events on purpose too: the count only means something as "more than the in-memory ring holds after the last interest event", which is what forces the reader into the segments.

Modules: crates/store/tests/kind_tail.rs, crates/store/tests/latest.rs
