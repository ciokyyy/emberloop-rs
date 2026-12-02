# Component conventions: brands, pickers, dialogs, embeds and build rows

Shared components keep their behaviour in one place: brand logos tint by harness, the model picker windows headings and rows in one list, file links stay links and embed below the answer, and a build line follows the tickets.

Decisions this ADR takes over (the swept comments restated these):

- Brands: providers use the monochrome glyph and harnesses keep their colour; `pi` uses the sidebar's `--pi` token; every logo sits in a fixed box so they line up, and an unknown id gets a letter.
- Logos come from `@lobehub/icons-static-svg` (MIT), inlined at build time as raw SVG strings, so no icon package ships.
- Lucide outlines are inlined as well: the tool feed needs a dozen glyphs and no icon package.
- The model picker puts headings and items in one flat list so the virtualizer windows both, and re-syncs the count while its viewport mounts only when open; when bits-ui moves the highlight onto an unrendered row, the window scrolls to it.
- A file embed: text files and pages collect below the answer, because a card inside a sentence splits it; everything stays a link as well, so a file that does not embed still opens in a new tab; the framed page runs with no scripts and no daemon-origin access.
- `renderMarkdown` rewrites `file://` links to the daemon's file route and marks each with `data-file`; `reembed` runs whenever the rendered HTML changes.
- figcraft-web keeps collaboration on Emberloop's origin and never exposes the server's publish key; it starts the unmodified upstream WASM editor; opening the project is already consent, while URL invites open a confirmation dialog; a page-host mode hands native exports back to the host.
- The FigCraft HUD drives the board's Session as the agent, so there is no switcher; the collapsed pill parks bottom-right clear of the editor's toolbar and is clamped on screen after a reopen or a resize; on a phone the opened pill becomes a full-width bottom sheet; a refused pointer capture must not kill the drag.
- A harness retry banner is a status line, not prose: the row carries its own fields so a leaf status line does not import the feed reducer model.
- The one `Select` is controlled (`value` in, `onchange` out) and its label comes from `value`, not the menu's own state, so an action item keeps its label.
- The session dialog holds the model list itself instead of opening a popup inside a popup.
- A long press or right click on a sidebar header opens the menu; a scroll or drag cancels the hold.
- Plan card: the active item stays in view past the cap, and a create or replace opens the card for a moment while the same list re-rendered does not.
- Project drawer: the built-in FigCraft row stays reachable when the list fails, each Craft app gets its own mark, FigCraft sits apart because it runs inside Emberloop, and reopening starts on the first page.
- A Skill backup diffs against the text that followed it (the newest backup against the current file).
- The skills list covers both scopes in one call: the project root first, then the global root.
- A failed spec refresh keeps the last state on screen; only a 404 clears it, and the view settles on a microtask so the first fetch answer lands before the query.
- A build line follows the tickets and a quiet Session fades it; a failed poll keeps the last lines and the next tick retries.
- The context meter and the working indicator are read-only views: the count starts when the run does and stops with it, so a stale number never sits under an idle composer; the plan card and the turn line sit full-width above the composer.
- A slider's `onchange` fires once per release, not per drag step, so each drag saves one PUT.

Modules: `web/src/lib/components/**`, `web/src/lib/brands.ts`, `web/src/lib/fileEmbeds.ts`, `web/src/lib/figcraft-web.ts`, `web/src/lib/hold.ts`, `web/src/lib/images.ts`, `web/src/lib/marquee.ts`, `web/src/lib/models.ts`, `web/src/lib/buildPoll.ts`
