# Build status

A Session can announce the spec it builds. The Session list then shows that spec's ticket progress under the Session row, and a click opens the spec page. The daemon reads the tickets from `<project root>/.scratch/<spec>/issues/`; nothing is stored twice.

## Link and end a build

From a build Session's `execute` tool, with the spec slug:

```python
print(tools.call("build", spec="demo"))
```

The reply is the ticket table the daemon parsed. Call it once more when the first ticket becomes `in-progress`, so the Session list starts at `0/N` before the first ticket moves, and end the build when every ticket is done or parked:

```python
print(tools.call("build", spec="demo", end=True))
```

`end` writes `endedAtMs` and answers `ended demo`. A `400:` reply names the problem: a bad slug, no ticket with frontmatter (a typo or a legacy list), a ticket whose frontmatter does not parse, or a path that leaves the Project. The skill stops and reports it. Any other error is a daemon problem: record one line in `build-log.md` and keep building. Subagents cannot call the tool.

## What the Session list shows

The row polls `GET /api/builds` every 5 seconds while the page is visible. Under the Session it shows a 3 px progress bar, `n/total` done, `building` (blue) or `idle` (grey), the parked count in amber when there is one, and the age in minutes once it passes five; the slug is only in the link's accessible name (`Spec <slug>: n of total done`). A build nobody works on (the Session or any of its subagents) dims after five quiet minutes.

A link leaves this list when:

- it ended, or every ticket is `done` or `parked`;
- another Session linked the same spec later;
- its ticket files no longer parse (the page says `Spec files unreadable`);
- no file changed for 30 minutes and no Session works on it, or for 6 hours whatever the status.

The spec page (`/p/<project>/s/<session>/spec`) shows the same row's state as one banner, the ticket table, the parked questions and the last 20 lines of `build-log.md`. `404` means this Session never linked a spec.

## Ticket files

Only files named `NN-something.md` count. Each needs a frontmatter block with `status` and, if it waits on another ticket, `blocked_by`; the title comes from the `# NN: Title` heading and a `## Parked` section holds the open question.

```markdown
---
status: in-progress
blocked_by: []
starting_point: 4b825dc642cb6eb9a060e54bf8d69288fbee4904
review:
check:
commit: none
docs: none
---
# 01: First ticket

## Parked
Which name does the option take?
```

`status` is one of `todo`, `in-progress`, `in-review`, `done`, `parked`. Other frontmatter keys are ignored; a missing or unknown `status` fails the link with `400:` and leaves the spec page unreadable, so run `scripts/tickets --check .scratch/<spec>/issues` first (the script ships in the `ember-build` skill folder, not in your project).

## Working example

Create the spec, link it and read the list:

```sh
mkdir -p .scratch/demo/issues
printf -- '---\nstatus: todo\n---\n# 01: First ticket\n' > .scratch/demo/issues/01-first.md
curl -X POST http://127.0.0.1:3000/api/sessions/<session-id>/build \
  -H 'content-type: application/json' -d '{"spec":"demo"}'
curl http://127.0.0.1:3000/api/builds
```

The second call answers the canonical issues directory on its first line, then `01 todo        -        First ticket` and `1 tickets: 1 todo`; the third lists `{"sessionId":"<session-id>","spec":"demo","total":1,"done":0,"parked":0,"building":false,...}`. Set the ticket to `status: in-progress` and the next poll answers `"building":true`; end the build and the entry is gone within 5 seconds.
