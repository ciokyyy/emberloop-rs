# A killed stdio server restarts once on the next call

A killed stdio child never restarts by itself, so a transport-closed error drops the cached connection and retries once. The retry re-checks the connection map under the write lock, because another task may have reconnected in the meantime.

Modules: crates/tools/src/mcpclient.rs
