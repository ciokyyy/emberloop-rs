# The Claude usage call refreshes the sign-in credential itself

Sessions run on the long-lived `oauth-token`, which carries no `user:profile` scope, so the usage
endpoint needs the sign-in credential from the Account's credentials file; nothing else refreshes
it, so this call refreshes it once it is within a minute of expiry. The rotated pair is written
through a temp file because a lost write would strand the sign-in, and the file's `token_uri` is
not trusted as a destination for credentials.

Modules: crates/daemon/src/usage.rs
