# The app shell owns routing, Session state and the notification wiring

+layout.svelte is the only place that knows about routes, Sessions, streams and drafts; each route page picks what the shell shows and nothing else. The URL grammar stays in route.ts so Back always returns to the screen the user came from. Notifications split between the open page (an alert the page plays) and the closed app (a push from the daemon).

Decisions this ADR takes over (the swept comments restated these):

- The app shell lives in `+layout.svelte`; route pages only pick what it shows (repeated identically in every route file).
- URL grammar: `/p/<project>/s/<session>` and its `/cache` page, `/p/<project>/<view>` for Settings and Providers, one hand-built URL for the paged history.
- `newSessionProjects` lists one Project when the URL scopes one and every Project otherwise.
- The stream follows the URL: a new Session id tears the old stream down and starts a new one; a reconnect timer that outlives its Session must not close the current Session's stream.
- The daemon seeds the stream with every Session's current status, then sends each change; `EventSource` reconnects on its own.
- A replay carries the Session's whole tail window; only an event that lands after the page opened is news, or opening a finished Session would replay its turn-finished line.
- A replay arrives as hundreds of frames in one network task: fold them into one update per animation frame.
- First open asks for the tail window only; a reconnect resumes from its own seq; the snapshot arrives once after the tail.
- A malformed frame is ignored; the reconnect replay recovers the log.
- `loadEarlier` walks one page back from the oldest event in hand and rebuilds the feed from the window; an older page changes rows, never the Session's current status or usage.
- A subagent Session the list has not seen triggers a refresh, at most one list refresh per five seconds however many arrive together.
- A focused page plays its own alert and tells the daemon it is here, so the daemon only pushes for a Session no open page shows.
- New Session opens a draft: no Session exists until the first prompt, the draft takes the configured defaults once per Project, the first prompt creates the Session and then sends, and the draft's stored text is spent.
- Without a Project there is nowhere to hang a draft.
- Switching Project lands on its most recent Session, or on its Settings when there is none, since a Session URL needs an id; switching away from a Skill page returns to the Project-scoped list.
- Notifications: the alert while the app is open (a sound from the page) and the push while it is closed (from the daemon); without a service worker the app still runs and only loses the closed alert.
- A bare `/` or a link to a Session that is gone lands on the most recent one.

Modules: `web/src/routes/+layout.svelte`, `web/src/routes/**/+page.svelte`, `web/src/lib/route.ts`, `web/src/lib/notify.ts`
