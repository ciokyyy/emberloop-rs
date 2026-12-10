# Design

The shared grammar for the app's surfaces. Code owns the values; this file owns
the contract, so a new rail or sheet copies the tokens instead of inventing a
duration.

## Sidebar

Wide screens (Tailwind `lg`, 1024 px and up) show one left rail, `Sidebar.svelte`:
280 px, `--sidebar` background, a right border. It holds the Project switcher,
`+ New session`, the Session list (`SessionList` in its `compact` form, the open
Session marked) and a footer with `Project settings` and the `Settings` menu
(Usage, Providers, Status, Settings) opening upward. It is not shown on the Project
screen or the design canvas, which have their own header and width.

Phones have no rail: the Sessions tab of the Project screen (`ProjectBar` over
`ProjectPage`) is the way in, and the Session header's back link returns to it.
There is no right rail: the Craft app rows and the design action live on the
Project page's MCP tools tab (`CraftApps.svelte`).

Rules:

- Nothing hard-codes a duration or easing at the call site; read the tokens below.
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
`Project tools` (280 px, `#171717`, now the Craft apps list on the MCP tools tab) and `Agent · phone drawer`.
The `Sidebar nav & Project page · proposals` page holds the Project page at
`/p/<id>/project/<tab>` with underline tabs (Sessions, General, Rules, MCP tools,
Env, Skills), plus the folder picker, delete Project, add-project and add-MCP-server
dialogs. The ticket plan is `.scratch/sidebar-project-page/`.
`Project screen · Sessions (no sidebar)` replaces the sidebar: a 56 px header
(Project switcher, mono root path, `+ New session`, `Settings ⌄` menu with Usage,
Providers, Status and Settings), a tab row and a 720 px column. Session rows are
52 px (3 px harness bar, title 14, `ago · model` 12 `--fg-4`, right: Working,
Failed or Goldfish). Motion: tab body `rise` at `--dur-standard`, one underline
that glides between tabs, rows enter staggered, hover at `--dur-instant`.
General holds a `Project` card (`#262626`, radius 12, padding 24) and a `Danger
zone` card with a `#5A2A2A` border and a red-outline `Delete project…` button.
The Skills screens (`Skills · desktop`, `Skill · desktop`) use the same 720 px
body — the list groups skills by scope, a row opens the detail.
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
from the Settings menu: an underline `Tabs` bar (`System` |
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
The `Spec status · sidebar options` page (`1717986918401`) holds the options for
showing build progress of a spec (`.scratch/<slug>/issues`) in the Session list:
`A · building` and `A · idle (Specs group)` (spec row inside the Active band,
else a Specs group), `B · pinned strip`, `C · sub-line under build Session`,
and `Spec row · states`. Option C is built: `BuildLine.svelte` draws the sub-line
under the build Session's row and links to that Session's spec page; A and B are not,
see `.scratch/ticket-status-ui/decisions.md` D2.
The `Tool feed v3 · flow · Astryx dark` page (`1937030250497`) is a proposal, not built:
`Flow · desktop`/`Flow · phone` draw the whole turn (user bubble, prose, work block,
composer) with a 1 px rail that carries the status dots, a hairline fold row,
and framed output cards; `Tool output · cards` holds the read, bash, edit, grep, fetch
and agent cards, `Flow · turn states` the row, group and turn-end states. The
`Feed · quiet · dots` baseline on the `Tool feed` page stays locked beside it.
The `Execute feed · Astryx dark` page (`2117418876929`) is a proposal, not built: the
feed for execute-only mode. `Execute row · states` (`2117418876931`) sets today's titles
(`Ran 5 (.cache/ms-playwri......)`) against the intent title from the script's `# comment`
line with tool chips, a running row with the latest inner call, and a failed row open on
the trimmed traceback; `Execute row · open and fold` (`2117418877054`) holds the open row
(calls, Output card, closed `Code ›` line), the `Ran N scripts` group and the turn-end
fold; `Execute feed · desktop` and `· phone` (`2117418877179`, `2117418877464`) show a turn
on the real shell.
`Execute feed · minimal` (`2117418877616`) is the quieter proposal, modelled on Claude
desktop: while a turn runs the feed shows one live line (intent, latest call, elapsed)
replaced in place; a failed call turns it red; when the turn ends everything folds into
one `Worked for …` hairline, with the answer and diff outside the fold. The row list above
is what the hairline opens to.
Change the mock and the code in the same pass, and keep this file's table true.
