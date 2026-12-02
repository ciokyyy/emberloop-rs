# The sidebar groups Sessions into families and bands

One Project's Sessions are drawn as families (a parent and its subagents sort, move and collapse as one) and each family lands in the first band that claims it. Folding, the marquee title, inline rename and drag-to-delete are remembered in the page, not the daemon.

Decisions this ADR takes over (the swept comments restated these):

- One Project's Sessions as families: a parent and its subagents sort, move and collapse as one; a collapsed family shows its parent row alone.
- Every family lands in the first band that claims it: working at the top, then touched in the last 10 minutes, then the rest of the current Project.
- "Working" includes a subagent under the row, the same family rule the bands use.
- The switcher's second line is the Project's root, so two Projects of the same name stay apart; the `.icon` has no permanent URL bar, so a share block carries title, path and link.
- A Session's harness is its model's source; a model the catalogue lost falls back to its name.
- A folded title slides to its tail and back while its row is hovered or selected; `app.css` owns the animation and `marquee.ts` measures how far to slide.
- Double-tap edits a title in place: Enter and blur both commit, and the first to run clears `editing` so the second is a no-op.
- Families folded by the user are remembered across reloads; a page without storage still folds for this load, and a reload remembers the parent id rather than the whole Session list.
- Hold 450 ms to lift a row, drag it onto the trash zone and release to ask for delete; the keyboard path reaches the same confirm dialog.
- The sidebar's build line and its row share the wrapper that carries the row transitions.

Modules: `web/src/lib/components/Sidebar.svelte`, `web/src/lib/components/Sidebar.test.ts`
