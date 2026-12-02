# Opening an archived Session wipes a stray hot file
An earlier bug left a hot events file beside `events.zstd` in an archived Session's directory. The restore path must tolerate and wipe it, so the test writes one on purpose before it opens the Session.

Modules: crates/api/tests/sse.rs
