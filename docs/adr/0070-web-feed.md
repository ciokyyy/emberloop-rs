# The feed renders rows in normal flow and folds tool runs into one display model

The virtualizer decides which rows exist, but rows keep their normal flow between two padding spacers, because absolute placement overlapped rows whenever a measured height lagged the DOM. Only an arriving row animates; a row the window remounts has been on screen before. compactFeed.ts turns raw events into the rows the feed draws, and toolfeed.ts defines how one tool family reads on a row.

Decisions this ADR takes over (the swept comments restated these):

- Rows stay in normal flow between two spacers: absolute placement overlapped rows when a measured height lagged the DOM.
- `setOptions` writes the virtualizer store, so it is read unsubscribed; subscribing in the same effect would re-run it on its own write.
- A page that arrives above the viewport adds the grown height to `scrollTop`, so the row under the eye stays under the eye.
- Only an arrival animates; a remounted row has been on screen before, so `arrived` holds just the live tail.
- The first render and a history arriving in one update (Session switch or older page) appear at once; only items that stream in animate.
- A queued steer waits at the bottom of the feed, out of the run it is about to join, and the delivery event drops it back into its own place; it keeps the log's column so it never grows past the rows it joins.
- Fold, Restore and Context rows open in place like the tool rows around them.
- The status strip sits below the scroller, not as an overlay: a floating pill covered the text under it.
- A snapshot is not a feed row; the window holds chunks only, so the reducer alone decides idle.
- Nudges are model-facing: the feed shows only folds and restores.
- One row per tool family, shared by every harness spelling; tool names are normalised before the input JSON is read.
- A row names one primary argument per tool family; `bodyLabel` keeps the argument the head truncates; chips show only passed arguments, so defaults stay out.
- Past three chips fold on a phone.
- Edit and write bodies are judged by what they printed, not by the receipt; a write body shows the written content.
- Tell a unified diff from a written file by hunk headers and signed lines; `resultMeta` states the unit each family is judged by.
- Keep unparseable tool input as raw text rather than dropping the row.
- The todo tool row stays one line for both set and read; the daemon agents tool resolves its family from the action field.
- el's bash tool prints `exit code: N` as its first line while the Go tools print `[exit status N]`; both are recognised.
- An el edit argument is one hashline patch whose first line is `[path#TAG]`; `numberedSource` recognises the el and claude numbered output shape.
- A table sits in its own frame so it can round and scroll.
- The daemon appends saved attachment paths to the prompt, so the feed compares user words only.
- `family()` collapses MCP prefixes, server suffixes, CamelCase and the action name in that order.

Modules: `web/src/lib/components/Feed.svelte`, `web/src/lib/components/ToolFeed.svelte`, `web/src/lib/components/ToolBody.svelte`, `web/src/lib/feed.ts`, `web/src/lib/compactFeed.ts`, `web/src/lib/toolfeed.ts`, `web/src/lib/toolRuns.ts`, `web/src/lib/markdown.ts`
