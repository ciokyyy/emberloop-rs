# Claude signs in with the CLI's own profile login, not a setup token

The Providers sign-in runs `claude auth login` in the Account's `CLAUDE_CONFIG_DIR` and hands the
pasted code back; the CLI writes `.credentials.json` itself and refreshes it. `claude setup-token`
produced a long-lived token without `user:profile`, so the usage endpoint refused it, and Sessions
received it as `CLAUDE_CODE_OAUTH_TOKEN`, an environment override rather than a login. The
credential file is now the Account's login: it is synced into each Session's config dir by newest
`expiresAt` before every spawn, and a non-empty `accessToken` is what "signed in" means.

Trade-off: the refresh token rotates, and per-Session copies can still race, so the sync narrows the
window but cannot close it; a Session that loses the race can need a reconnect. One shared config
dir for the credential is the fix if that becomes common. Supersedes 0018 and the credential
sentence of 0032; 0026's statement that Sessions run on `oauth-token` no longer holds.

Modules: crates/daemon/src/claude_login.rs, crates/harness-claude/src/lib.rs, crates/daemon/src/usage.rs
