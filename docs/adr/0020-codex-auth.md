# The daemon owns the Codex credential and writes pi's `auth.json`

ChatGPT device-code login (OpenAI Codex OAuth) is implemented in the daemon rather than in a
harness, because the daemon owns the credential: it writes the same `auth.json` shape pi reads, so
a Session needs no separate provider implementation. The endpoints are injectable only as a test
seam; the real flow always uses the OpenAI endpoints.

Modules: crates/daemon/src/codex.rs
