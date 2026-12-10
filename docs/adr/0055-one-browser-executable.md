# One browser executable is resolved once and exported into every shell

A Session's `HOME` is a fresh pi-home, so `agent-browser` finds no browser in its cache and every command fails with "Chrome not found". `browser` resolves one executable (the newest Playwright headless shell, else Playwright or agent-browser Chromium, else system Chrome; obscura only when `AGENT_BROWSER_ENGINE=obscura`, because under obscura clicks do not update the page and screenshots have no layout; on the status page the headless shell peaked at 449 MB against 779 MB for full Chromium and 274 MB for obscura) and exports it in the shell prelude. Two consequences the code cannot show: obscura, when opted in, blocks a private-network dev server unless `OBSCURA_ALLOW_PRIVATE_NETWORK` is set, and the sibling homes under `<data root>/pi-homes/<session>` are searched so a browser another Session downloaded is reused.

Modules: crates/tools/src/browser.rs
