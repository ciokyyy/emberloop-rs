# Design

The shared grammar for the app's surfaces. Code owns the values; this file owns
the contract, so a new rail or sheet copies the tokens instead of inventing a
duration.

## Drawers

There is one drawer grammar: `web/src/app.css` defines it, and every rail or
sheet uses those class names. Nothing hard-codes a duration, easing or width at
the call site.

| Piece | Where | Value |
| --- | --- | --- |
| Width | `--drawer-width` (`web/src/app.css`) | `280px`, both rails, all viewports |
| Scrim | `.drawer-scrim` | `--drawer-scrim` = `rgb(0 0 0 / 0.5)`, `z-index: 20` |
| Panel | `.drawer-rail` / `.drawer` | `--sidebar` background, side border, `z-index: 30` |
| Motion | `--dur-standard` + `--ease-smooth` | `180ms`, `cubic-bezier(0.22, 1, 0.36, 1)` |
| Dismiss | scrim click, close button, `Escape` | both rails behave the same |

- Left rail: `Sidebar` inside `<aside class="drawer">` in
  `web/src/routes/+layout.svelte`. Static on desktop, slides in from the left
  below 768 px (Tailwind's `md`), hamburger visible on the same breakpoint.
- Right rail: `web/src/lib/components/ProjectDrawer.svelte`, `aside.drawer-rail`,
  slides in from the right at every width and stays mounted with `inert` while
  closed. It holds the Craft app rows and the design action; MCP server
  switches live on the Project page's MCP tools tab.

Rules:

- A drawer slides only on `transform`, over `.drawer-scrim` faded with
  `fadeAt`/`motionParams()` from `web/src/lib/motion.ts`. No opacity on the panel
  itself, no scale, no spring, no per-component duration.
- Never write `0.5s`, `300ms` or a bezier literal in a component. If a surface
  needs a new step, add a `--dur-*` token and read it.
- Reduced motion wins: `@media (prefers-reduced-motion: reduce)` in `app.css`
  zeroes transitions, and `motionParams()` returns a zero duration so the end
  state lands at once.

## Sheets

The phone form of the agent pill (`FigcraftAgentHud.svelte`) is a bottom sheet,
not a drawer: full width, top corners rounded, rises with the same
`--dur-standard`/`--ease-smooth` pair (`.sheet` + `sheet-up` keyframes scoped to
`max-width: 639px`). Anything that anchors to an edge uses these tokens too.

## Motion scale

| Token | Value | Use |
| --- | --- | --- |
| `--dur-instant` | `100ms` | hover/tint feedback |
| `--dur-standard` | `180ms` | drawers, sheets, colour and background transitions |
| `--dur-emphasis` | `320ms` | one-off emphasis (meters, larger moves) |
| `--ease-smooth` | `cubic-bezier(0.22, 1, 0.36, 1)` | the only easing |

## Mocks

`design.figcraft` (repo root) holds the 1:1 FigCraft mocks: the chat composer,
`Project tools · right rail` (280 px, `#171717`) and `Agent · phone drawer`.
The `Sidebar nav & Project page · proposals` page holds the sidebar redesign (one
Settings row with its popover, and the Project switcher reading `name — root`)
and the Project page at `/p/<id>/project/<tab>` with underline tabs (General,
Rules, MCP tools, Env, Skills), plus the folder picker, delete Project,
add-project and add-MCP-server dialogs. The ticket plan is
`.scratch/sidebar-project-page/`.
Every screen's sidebar is an instance of the `Sidebar` component set on the
Components page; its footer is one Settings row whose popover holds Usage,
Providers, Status and Settings.
The Skills screens (`Skills · desktop`, `Skill · desktop`) sit on the same shell:
the chrome sidebar, the session header as the top bar, and a 720 px body — the
list groups skills by scope, a row opens the detail.
The `Usage, Providers & Settings · Astryx dark` page reworks the three views the
footer's Settings popover opens on that same shell: `Usage · desktop`,
`Providers · desktop` and `Settings · desktop`, each with a 720 px body.
`Usage · desktop` leads with a toolbar (refresh caption plus a secondary Refresh
button), then one card per surface: a subscription card with a head row per
provider and a meter (label, 6 px track, reset caption) per window, and a balance
card for API-key providers. `Providers · desktop` is a list, not a grid: connected
rows carry the provider mark, its kind and `Manage` with a chevron, and available
rows carry a Connect button. `Settings · desktop` is one column of cards — a 14
SemiBold section title, then 56 px rows split by a hairline, with a value pill,
segmented control or toggle on the right — under a 52 px sticky save bar
(`All changes saved`, Discard, Save) that overlaps the clipped bottom as a scroll
cue. Two usage-only alternatives sit beside it on the same page, exploring
per-family limits instead of a top-down list: `Usage · rings · desktop` puts one
card per provider in a single row, left to right — a rounded chip with the
provider mark and its name, then 32 px percentage rings
(green under 70%, amber above, red from 90%) each labelled with its window
underneath: Claude (5h, Week, a Fable family probe), Antigravity (5h, Week,
Gemini, Argon) and ChatGPT (5h, Week). The card-per-provider shape is what lets
the row reflow on narrower screens; rings and labels shrink before the card
would wrap. `Usage · windows · desktop`
lays three provider columns side by side (Claude, ChatGPT, Antigravity, the last
four meters tall) with 4 px tracks, so the 5-hour, weekly and quota windows read
left to right rather than stacked.
The design editor (`Editor · desktop`, `Editor · phone`) puts the agent in a docked
340 px rail (`#171717`) instead of a corner pill: header, feed with the last turns,
and a composer card with a context chip. `Rail · collapsed` is the 48 px slim state;
on a phone the same rail is a bottom sheet over the canvas.
`Skill · editor` is the editing state of the skill detail: same shell and header, a
toolbar with the file name, a dirty dot and Discard/Save, then the code card
(`#171717`, mono 12, gutter, active-line `#262626`) and a line-count status row.
The `Status · Astryx dark` page (`824633720833`) holds the locked baseline pair
(`Status · System · desktop`, `Status · Tokens · desktop`) alongside refined v2
screens (`Status · System v2 · desktop`, `Status · Tokens v2 · desktop`) reached
from the sidebar `More` overflow menu: an underline `Tabs` bar (`System` |
`Tokens`) switches between host/daemon resource rings (`CPU`, `Memory`, `Disk
space`, aligned `Processes & runtime` table with `State` pills, and `Data root
storage` segmented bar) and monthly subscription-only token/call telemetry
(`< November 2026 >`, `Export CSV`, 4 KPIs with avg/p95 latency, search +
multi-facet `Filter bar` with active chips, sortable `@tanstack/svelte-table`
grouped view with summary footer, and `Top token sinks` breakdown).
The `Tool feed · Astryx dark` page (`953482739713`) holds the tool-feed redesign
(`Feed · now · desktop` for the earlier look, `Feed · new · desktop`/`phone`, and
the adopted `Feed · quiet · dots` grammar alongside `Feed · quiet · desktop`,
`Feed · quiet · verb tags`, `Tool row · states`, `Tool feed · groups & density`,
`Tool feed · thinking by model`, and `Icon families`). Adopted in code: full-width
chat feed and full-width composer, Lucide/file-extension icons kept for chrome and
read/edit file rows, `32 px` (`44 px` mobile) tool rows anchored by an `8 px` box
holding a `5 px` status dot (`fg-4` idle, `status-working` running, `status-failed`
failed), plain-language intent as title (`display.title` / comment / child summary),
mono target chips, always-visible durations, and every row (including the last)
closed by default except failed rows (`#2A2222` tint, error tail open).
Change the mock and the code in the same pass, and keep this file's table true.
