# Refreshing the model list

pi ships a fixed model list that only changes with a pi release. pi.dev publishes the official, newer model catalogue for each provider (the one released pi clients pull within hours), so the daemon fetches it and gives the models to pi.

## Use it

Open **Providers** and press **Refresh models**. The daemon also refreshes by itself at boot and every 10 minutes.

The same from a script:

```sh
curl -X POST http://127.0.0.1:3000/api/models/refresh
```

The reply is the merged model list. New Sessions can pick the new models at once. A running Session keeps the models it loaded.

## What it covers

- Every provider with a saved key under Providers, plus ChatGPT (`openai-codex`). Each one is fetched from `https://pi.dev/api/models/providers/<id>?types=chat`; no key is needed for the fetch.
- Chat models only. The list lands in `<data root>/models/pi-dev.json` and is merged into each Session's pi `models.json`; pi derives the thinking levels from it.
- `type`, `provider` and `baseUrl` are dropped from each entry, so every request still goes through the daemon proxy like the built-in models.
- pi.dev serves the catalogue by client version, and it rejects pi-rust's own 0.12 version string. The daemon sends the TypeScript pi's `pi/1.7.0` instead. Raise `USER_AGENT` in `crates/daemon/src/pidev.rs` when pi.dev stops serving the models you expect.
- When pi.dev is unreachable for a provider, that provider's last saved list stays in use.
- `opencode-go` also reads opencode's own model list (`https://opencode.ai/zen/go/v1/models`), so a model opencode has just released shows up before pi.dev lists it. Entries pi.dev already has win.
