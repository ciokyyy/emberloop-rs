# One browser executable is resolved once and exported into every shell

A Session's `HOME` is a fresh pi-home, so `agent-browser` finds no browser in its cache and every command fails with "Chrome not found". `browser` resolves one executable (obscura when it is on `PATH`, else the newest Playwright or agent-browser Chromium) and exports it in the shell prelude. Two consequences the code cannot show: obscura blocks a private-network dev server unless `OBSCURA_ALLOW_PRIVATE_NETWORK` is set, and the sibling homes under `<data root>/pi-homes/<session>` are searched so a browser another Session downloaded is reused.

Modules: crates/tools/src/browser.rs
