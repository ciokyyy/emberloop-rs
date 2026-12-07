# Project page

The Project page holds one Project's settings at `/p/<project>/project/<tab>`.
The URL owns the tab, so a refresh, Back and a pasted link land on the same one.

## Open it

Pick a Project in the sidebar, then press the sliders button in the header, next
to Project tools. The page opens on General.

The sidebar footer is one Settings row. It opens a popover with Usage, Providers,
Status and Settings.

## Tabs

The last URL segment is the tab: `general`, `rules`, `mcp`, `env` or `skills`.

- Skills lists the Project's skills and the global ones; a row opens the skill's page.
- General, Rules, MCP tools and Env are empty placeholders for now.

The Project switcher lists each Project as `name — root`, so two Projects with
the same name are told apart.

## Example

Open a Project's skills:

1. Go to any Session of the Project.
2. Press the sliders button in the header and choose Skills.

The URL becomes `/p/<id>/project/skills`. The older `/p/<id>/skills` URL redirects
there too, so an old link still works.
