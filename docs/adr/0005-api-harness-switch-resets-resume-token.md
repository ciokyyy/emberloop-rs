# A harness switch starts a fresh conversation
A new Session has no harness to configure, so its first prompt uses the saved model. A change that crosses harness sources clears `resume_token`: another harness cannot load the old conversation, so the new one starts fresh and the proxy carries the history.

Modules: crates/api/src/session_setup.rs
