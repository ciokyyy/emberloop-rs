# Craft apps install from upstream releases and are verified by their MCP tool

Each Craft app installs its upstream editor, MCP CLI and collaboration server natively (no container) from the release bundle, and `verify-craft` checks that the MCP CLI lists a tool and the web bundle loads, without asserting that the two share a document.

Decisions this ADR takes over (the swept comments restated these):

- `install-craft-web` puts each app's release web bundle under `/usr/local/share/craft`; a glue file in `app/` imports `./snippets` while the zip ships `snippets` at the root, so the installer moves it.
- `install-ember` installs the vendored ember pack into the global skills root (`~/.agents/skills/ember-*`), and `vendor/ember` is the source of truth: the installed copy is replaced so deleted files do not linger.
- `install-figcraft` installs matching upstream editor, MCP CLI and collaboration server, natively, with no container.
- `verify-craft` checks each app (its MCP CLI lists a tool, its web bundle loads, not that the two share a document); it reads `scripts/verify-craft.tsv`, prints a markdown table and exits non-zero on a failure or an unknown name.
- The bundle check does not assert the content type: stock `http.server` serves `application/octet-stream`, and the check only looks for the `\0asm` magic.

Modules: `scripts/install-craft-web`, `scripts/install-ember`, `scripts/install-figcraft`, `scripts/verify-craft`
