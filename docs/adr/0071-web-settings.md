# Settings, providers and cache figures read from the daemon

Settings edits stay in a draft until Save, and every figure the UI shows comes from the daemon's own rows: the cache hit rate is weighted by prompt tokens, and the pressure ring uses the daemon's bands.

Decisions this ADR takes over (the swept comments restated these):

- Settings edits stay in a draft until Save; a saved copy from the daemon replaces the draft.
- The title model list always offers the free OpenRouter model first.
- A saved secret applies to the next call with no restart; the API never returns a stored value, only whether one is set.
- Alerts are per browser: the daemon keeps one subscription per installed app.
- One flow per provider: the provider's card shows it, so no extra card appears; a flow that cannot be polled is gone and clearing it brings the Connect button back.
- The Session shell owns the model list, so a new credential changes it.
- Cache hit rate is weighted by prompt tokens (a long request counts for more), so the Session figure is not the mean of per-request percentages.
- The Session's hit rate is not carried by the feed, so the context ring fetches the usage rows itself.
- The history table shows the newest requests, while the trend and the Session figure use every loaded row; a full window means older requests are not shown, which is the server's default.
- The trend draws in a fixed viewBox and scales with its column, with the axes in the margins.
- A cold cache (the oldest request wrote and read nothing) has a 0% that says nothing about the provider.
- A hit percent reads as a dash when absent, `<1%` for a trace, else whole percents.
- The context meter's ring warns as the window fills: warm from 70%, red from 90%, matching the daemon's pressure bands, and a model change takes effect before the next usage response.
- A muted or very large window label uses the short `1M` / `200k` form.

Modules: `web/src/lib/components/Settings.svelte`, `web/src/lib/components/Providers.svelte`, `web/src/lib/components/Usage.svelte`, `web/src/lib/contextMeter.ts`, `web/src/lib/components/CacheView.svelte`, `web/src/lib/components/CacheTrend.svelte`, `web/src/lib/components/ContextDetails.svelte`, `web/src/lib/cache.ts`
