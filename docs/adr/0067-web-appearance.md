# Web appearance: one dark palette, one motion scale, one drawer grammar

app.css carries every colour token, duration and drawer measurement the web UI uses, and components read them instead of hard-coding their own; the palette comes from the approved mock and the Go app's app.css. Motion is one easing with three durations, read by motion.ts, so a component never picks its own timing. Answer bodies, file links and tables follow one layout rule set so a long key, a wide table or an embedded file never widens the conversation column.

Decisions this ADR takes over (the swept comments restated these):

- Dark-only tokens: the palette derives from the approved mock and the Go app's `app.css`; there is no light theme to keep in sync.
- shadcn-svelte component tokens point at that same dark palette.
- Tailwind transitions and animations ride the motion scale rather than their own durations.
- Motion scale: one easing, three durations; `motion.ts` reads the CSS tokens, and `motion.js` from emberloop-go was ported, not re-invented.
- Lightningcss minifies `180ms` to `.18s`, so `motion.ts` reads the unit instead of assuming it.
- `flip` is Svelte's reorder animation and `animate:flip` compiles to a call of the exported binding.
- `skip` exists for a block that must not animate (a bulk-loaded history); `flipReady` covers a test DOM without `getAnimations`.
- Reduced motion ends transitions and one-shot animations at once; only the looping pulse is dropped, and Svelte transitions read the preference through `motion.ts`.
- Drawer: both rails share one width, one scrim and one motion grammar; the drawer flips at Tailwind's `md` (768px) so the hamburger and the rail agree.
- The design view has no static rail, so its sessions drawer floats at every width.
- Scrollbar: a 6px overlay thumb on a transparent track, which is the mock's 3px bar at a touch-target size.
- Answer body: a long key or URL wraps instead of widening the answer; code and tables scroll instead.
- Tailwind's preflight strips list markers, so the answer text restores them.
- Files a text answer points at stack below it, so they never split a sentence.
- A wide table keeps its content width and scrolls sideways inside its frame instead of squeezing its columns thin.
- Tool output colouring is a tiny regex tokenizer with no dependency; ANSI colours and diff tints ride the row, and a text file picks per-line rules by extension.
- Go HTML-escapes `& < >` inside JSON strings; the tokenizer decodes one layer of that escaping before display.
- Invalid or partial escapes stay literal: a real `\d` regex and a trailing backslash are not decoded.
- `outputLineRole` judges a whole output line so the row itself can carry the role (a passing test line reads green).

Modules: `web/src/app.css`, `web/src/lib/motion.ts`, `web/src/lib/highlight.ts`
