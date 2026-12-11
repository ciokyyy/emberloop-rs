# Rules

Rules are text a Project sends to the model with every turn, after the system
prompt. Use them for standing instructions: house style, commands to run before
calling work done, files never to touch.

## Edit them

Open a Project's page, choose the Rules tab, and edit the text. The scope switch
picks where the text goes: **This project** or **Global**. Line numbers and a
byte counter sit beside the editor; Revert restores the saved text and Save rules
writes it. Edits apply on the next turn, not to a turn already running.

Project Rules live in `RULES.md` at the Project root, so a hand edit of that file
shows up on the Rules tab after a reload. Global Rules live in `RULES.md` at the
daemon's config root and apply to every Project. Both are read fresh every turn,
so a Session does not need a restart.

## Limits

Each file is capped at 8 KiB (8,192 bytes). A longer file is still read, cut at
a character boundary and marked with `[Rules truncated at 8 KiB]`; Save rules is
refused above the cap (`413`), so shortening the text is the only way to save.

Every Session of the Project gets the Rules, including read-only Goldfish
reviewers. Global Rules load first and Project Rules last, so the Project has the
final word.

When **Base URL** is set in Settings, every request's system text also starts the Global Rules with one line the daemon writes, `Emberloop is served at <Base URL>. Use it for every callback, redirect or link the user must open.` It is not in `RULES.md` and does not count toward the 8 KiB cap. Without a Base URL the line is absent.

To keep an agent from probing the host for Tailscale or open ports, add a Global Rule. This one suits a daemon that sits behind Tailscale:

```markdown
- Emberloop runs on this host and is reached over Tailscale at the address in the system text. Never run `tailscale`, `cloudflared` or open ports; use that address for callbacks and links.
```

## Example

`RULES.md`:

```markdown
# Rules

- Reply in the user's language.
- Run `cargo clippy` before saying a task is done.
- Never edit files under `web/build/`.
```

The next turn of any Session in the Project sends those three lines after the
system prompt.
