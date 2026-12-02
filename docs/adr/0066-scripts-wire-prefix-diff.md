# Wire dumps are compared by prefix, not by key set

Two `EMBERLOOP_PROXY_DUMP` bodies are compared byte by byte so a cold cache request is blamed on the bytes that moved instead of on the event that happened to precede it. Insertion order matters: an added key moves every byte after it, so it is reported even when a later key also changed.

Decisions this ADR takes over (the swept comments restated these):

- The first differing byte is reported with the JSON path that leads to it, and `--selftest` keeps the path arithmetic honest; exit status is 0 for equal, 1 for differing, 2 for an unreadable or unparseable file.
- A key set is not enough: an added key moves every byte after it, so it is reported even when a later key also changed.
- `}` versus `,` is the first byte that moved.

Modules: `scripts/wire-prefix-diff.ts`
