# Files served from a Project are sandboxed
An answer may name any file inside the Project, and HTML or SVG from a Project is untrusted. Every served file carries `X-Content-Type-Options: nosniff` and `Content-Security-Policy: sandbox`, so such a page cannot run script with the daemon's origin.

Modules: crates/api/src/files.rs
