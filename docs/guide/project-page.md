# Project page

The Project screen is the home of one Project, at `/p/<project>/project/<tab>`.
Phones have no sidebar: the header switches Projects and starts a New session, and
the Sessions tab lists the Project's Sessions. From 1024 px up, every other screen
also has a left sidebar with the same switcher, New session, the Session list, a
Project settings button that opens this screen, and the Settings menu.

## Open it

Pick a Project in the header's switcher. The screen opens on Sessions: rows show
the title, how long ago it ran and its model, with Working, Failed or Goldfish on
the right. Inside a Session, the back arrow in its header returns here.

The header's Settings menu opens Usage, Providers, Status and Settings.

## Add a Project

The Add project dialog has two tabs. Open folder takes the path of an existing
folder; Browse… opens the same folder picker as General. Clone from GitHub
clones a repository into Clone into (Browse… there too): the location defaults
to the one you used last, else the first allowed root. A clone stops after
120 s; a failed or stopped clone removes the folder it created and says so, so
a retry does not fail with `already exists`.

## Tabs

The last URL segment is the tab: `sessions`, `general`, `rules`, `mcp`, `env` or `skills`.

- General edits the Project's name and root folder. The name shows in the switcher and the Session list and does not rename the folder. A root must be an existing folder (`~` expands to your home folder first); a missing one is refused with `400 Folder not found` under the field. Browse… opens a folder picker served by the daemon: it lists folders under `allowed_roots` in `settings.json` (default `~/projects` and `/srv`), creates a folder, and shows dot folders on request. Sessions keep their history, and the Project's rules and design file are read from the new root. Its Danger zone deletes the Project: the Sessions stay stored on disk but are no longer listed, files in the folder are never touched, and a Project with a running Session is refused with `409 Stop its running Sessions first`.
- Sessions lists the Project's Sessions in bands (Active, Recent, the rest); double-click a title to rename, hold the trash to delete.
- Skills lists the Project's skills and the global ones; a row opens the skill's page.
- Rules holds the Project's standing instructions, sent with every turn (see [Rules](rules.md)).
- MCP tools lists the servers in `mcp.json` with a switch per Project (see [MCP servers](mcp-servers.md)).
- Env holds this Project's environment variables: `GET`/`PUT /api/projects/{id}/env` reads and writes names, and the values are write-only. They reach the Project's Sessions (bash, background and execute) and its Project-scope MCP servers, after the global env file, so a Project value wins. A global-scope MCP server runs one process for every Project, so it never sees them.

The Project switcher lists each Project as `name — root`, so two Projects with
the same name are told apart.

## Example

Open a Project's skills:

1. Go to any Session of the Project.
2. Press the sliders button in the header and choose Skills.

The URL becomes `/p/<id>/project/skills`. The older `/p/<id>/skills` URL redirects
there too, so an old link still works.
