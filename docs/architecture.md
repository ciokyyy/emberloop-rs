# Architecture

Four subsystems carry almost all of Emberloop's behaviour, and each owns its
state in one place:

| Subsystem | Crate | Owns |
| --- | --- | --- |
| Proxy | `crates/proxy` | the model wire, compression, steering, usage |
| Tools | `crates/tools` | the workspace tools, served over MCP |
| Skills | `crates/tools` + `crates/daemon` | discovery, catalog, edits, provenance |
| Prompts | `crates/prompts` | every model-facing text, and its id |

A harness starts, and the proxy immediately becomes the only thing between it
and a provider. That is why a behaviour said once here reaches agy, pi, claude
and every ACP agent without an adapter change.

## The proxy

```mermaid
sequenceDiagram
  participant H as Harness
  participant P as Proxy (axum)
  participant S as Store (spill, splices, nudge)
  participant M as Model provider

  H->>P: POST /proxy/{token}/{wire path}
  P->>P: identify Session from the HMAC token
  P->>P: strip forged proxy markers
  P->>S: re-apply stored folds, splices and ctx placeholders
  P->>P: inject pinned prompts + proxy tool declarations
  P->>P: nudge gate, then preflight fold if input overflows
  P->>M: forward the request in the upstream wire
  M-->>P: stream
  P->>P: run proxy tool calls (compress, ...) and re-ask
  P-->>H: the stream, with proxy turns hidden
  P->>S: record usage, meter, events
```

- **Routing by Session token.** The path carries `hex(session_id).hex(hmac)`;
  the proxy verifies it with a secret generated once per daemon run, so no
  header maps a request to a Session. `crates/proxy/src/token.rs`.
- **Wire translation.** `WireKind` is one of Google, OpenAI Chat, OpenAI
  Responses or Anthropic, picked from the path. Internally every conversation
  becomes a neutral list of turns (`extract_core_contents`), the proxy's work
  happens there, and `write_core_contents` renders it back in the wire's own
  shape. System and developer items are written back byte for byte.
- **Policy and tool declarations.** `crates/prompts` holds every model-facing
  text under a stable id, with an embedded default and an optional override in
  `<config root>/prompts/<id>.md`. A Session pins its texts at start, so an
  override never changes a running Session. The proxy appends that text
  (`wire::inject_prompts_for_wire`) and the proxy's own tool declarations
  (`wire::inject_tools_for_wire`); harnesses are configured with an empty
  system prompt of their own.
- **Steering.** A queued steer is stored as a splice and re-attached to the
  tool-result turn it belongs to, byte-identically, on every later request. A
  splice is keyed by that turn's id and dropped when the harness drops the
  anchor. Nothing is re-serialised, so thought signatures and other opaque
  fields survive.
- **Carry.** Switching harness or model keeps the Session: `carry.rs` sanitises
  the stored turns (drops `_raw`, opaque parts and empty text, merges same-role
  neighbours) and writes them in the new wire's shape.
- **Usage.** Every response records usage from the request's own input count,
  not a running sum, and publishes events the web UI reads.

## Compression: the billion-context backend

Folding is the model's decision. The proxy declares `compress`, `decompress`,
`search_context` and `acp_status` on the wire and **runs them itself**: the
harness never sees a proxy tool call, and the model's fold request never reaches
the harness. Thresholds only nudge the model; the one automatic fold is the
preflight backstop described below.

```mermaid
flowchart TD
  R[request arrives] --> A[re-apply stored folds]
  A --> B[ctx arrival replacement]
  B --> C[nudge gate]
  C --> D{input over window?}
  D -- no --> E[forward]
  D -- yes --> F[preflight fold: oldest foldable run]
  F --> E
  E --> G{model calls compress?}
  G -- yes --> H[validate ranges, write block to spill/, swap turns for summary]
  H --> I[re-ask upstream with folded history]
  I --> E
  G -- no --> J[stream to harness]
```

**A fold is a stored block.** `compress(start, end, summary, topic)` validates
every range against the history as it is now, then replaces the range with one
summary turn. Validation is strict: bounds and a non-empty summary must hold for
every range or the call changes nothing; a range that cannot fold (it reaches
the latest user message, protected content, the preserved tail or a block
summary) is withdrawn with a `Warning:` line while the other ranges fold, and a
batch whose ranges all fail is refused. Turn 0 is never offered in the ranges
text, the latest user message is never folded, protected content ends a run,
typed user messages of up to 8,000 tokens (not injected sub-agent reports or batch notices) stay verbatim and end a run,
`preserve_recent_messages` (default 4) turns at the tail never fold, and a
tool call whose result would land outside the range is rejected because the
upstream would reject the split pair. The summary text is the model's; the
originals go to `<session>/spill/<block id>.json` and the visible turn keeps a
deterministic marker line, `📦 [acp] Compressed turns 12–40 into block b3`,
which `marker.rs` builds and matches in one place.

`decompress(block)` puts the original turns back. `search_context(query)` scores
the stored blocks and returns hits with a snippet; the summary is the only
record of a folded range, so the model is told to search before restoring.

**Two ways a fold starts.**

1. The model calls `compress`, either because it decided to or because a nudge
   asked. `nudge.rs` is a pure state machine persisted to `nudge.json`:
   - **first** fires at `max(min(75000, window / 2), window / 10)` once there
     is compressible mass, because a fold restarts the provider cache from its
     first turn;
   - **pressure** fires at `max_context_limit` (75% by default) and
     **emergency** at `emergency_threshold_percent` (95%); both win over the
     first nudge and need a benefit of at least `max(5000, window / 100)` tokens;
   - **tier2** fires when the block summaries hold at least 75000 tokens and
     more than the raw turns that could still fold (re-armed after one growth
     step): the nudge lists runs of adjacent summaries, and until the next
     compress a range made only of block summaries folds into one block;
   - **tier3** fires once when the active block count reaches 2000, while
     under pressure;
   - after a successful fold the gate stays shut, so the next nudge waits for
     50000 tokens of growth instead of firing on every step.

   The token count is a local estimate (`tokens.rs`): each CJK character is one
   token and the rest count `ceil(n / 4)`. Nudge timing, preflight folds, the
   tokens a fold saved and the context breakdown all read the same function, so
   they agree.
2. **Preflight**, the reference's backstop: if the request's own input exceeds
   the window, the proxy folds the oldest foldable run before forwarding, up to
   four times, and writes the summary itself. The model did not choose this
   fold, but the block and its spill file look like any other, so
   `decompress` restores it.

**Where it comes from.** The design follows the `billion-context` npm package
(its binary is `bili`), version 0.1.212, which is where the term and the
configuration names come from: `maxContextLimit` 75%, `emergencyThresholdPercent`
95%, `minCompressRange` 5000, `nudgeGrowthTokens` 50000, `maxEstimateHoldRounds`
2, `compress.preserveRecentMessages`, `compress.protectedTools`, and the
`defaultCountTokens` rule in its `kernel/src/tokenize.ts` (CJK one token per
character, otherwise `ceil(n / 4)`). Its oversized-result replacement (`CCR`,
`kernel/src/ccr.ts`) is the model for `ctx.rs`: the original is stored in the
spill dir and the turn keeps a placeholder naming a `ctx:` handle that `read` and
`ctx_search` page back, computed once so the prompt cache stays valid.

The port follows 0.1.212 for those names, that configuration and that model,
and ports selected 0.1.218 changes: a refused `compress` is journaled as a
`compress-refused` event, a range that cannot fold is withdrawn with a
`Warning:` line instead of failing the batch, and the range list states how many
runs it holds and asks for one range per line. Five changes are left out, with
the measured cost where it was measured: re-billed reasoning (159 of 3180
recorded `compress` turns carry thinking, about 600 tokens each, Anthropic wire
only), a duplicate fold summary (about 2.5% of a 75K-token context), a prompt
gate (about 450 tokens per request), receipt rewording, and tier-merge
splitting.

This project hides the duplicate fold summary instead: a successful `compress`
is recorded with each range's `summary` replaced by `(stored in block bN)`, so
the summary turn is the only carrier. A failed `compress` keeps its full
arguments.

Two deviations are this project's own: the first nudge threshold follows the
window rather than a fixed number, and phase 1 implements the backend natively
in Rust (`Compressor` trait, `NativeCompressor`) instead of supervising a `bili`
process. A proxy-backed compressor that implements the same trait is a later,
optional backend. Parity is checked by golden fixtures taken from the
reference's own tests rather than by documentation.

## Tools

```mermaid
flowchart LR
  H[Harness] -->|MCP stdio| M[rmcp server: crates/tools]
  M --> T[Toolbox]
  T --> F[read, edit, write, grep, find]
  T --> X[bash, background, execute]
  T --> G[code graph, browser, figcraft]
  T --> K[skill_search]
  T --> A[spawn, steer, stop, result, submit]
  T --> O[ctx_search, websearch, todo]
  X -->|output over the cap| S[(spill: ctx handle)]
  S --> O
```

`crates/tools/src/mcp.rs` advertises the workspace tools over `rmcp` and
dispatches calls into a `Toolbox`. Tool descriptions are not compiled strings:
they are prompt-store entries (`tool.<name>.description`), so the web UI can
rewrite one and the next Session's declarations carry it.

- **Files and shell.** `read` returns numbered lines and records them for the
  edit tool's anchors; `edit` takes a hashline patch against the view a read
  produced; `write` creates new files; `grep` and `find` search content and
  paths; `bash` runs a shell; `background` starts and reads long processes.
  `read`, `edit`, `write` and `bash` views reach any path the account can open
  (`~` expands, a relative path joins the project root) after symlinks;
  `grep` and `find` stay inside the project root (`jail.rs`).
- **`execute`** runs one Python script that calls the tools as functions, so a
  batch of reads or a loop costs one turn. It reaches every enabled `mcp.json`
  server and the other tools through the same `Toolbox`.
- **Large output** spills to a `ctx:` handle instead of the context window;
  `ctx_search` ranks the spilled text with BM25 and `read ctx:<id>:<start>-<end>`
  pages it.
- **Subagents** use `spawn`, `steer`, `stop`, `result` and `submit`; the daemon
  owns their Sessions and their reports reach the parent as steers.
- **Hosts.** The daemon serves the tools over MCP stdio (`emberloop-daemon mcp`),
  so a harness that speaks ACP and one that speaks MCP configuration reach
  identical tools.

The proxy's four tools are separate from this server: they are declared on the
model wire, dispatched inside the proxy, and never reach the harness.

## Skills

```mermaid
flowchart TD
  G[(~/.agents/skills)] --> D[discover: SKILL.md + frontmatter]
  P[(project .agents/skills)] --> D
  D -->|project wins same name| C[Session catalog, frozen at start]
  C --> W[proxy: system text of every request]
  D --> Q[skill_search: BM25 over name, description, headings, first 2 KB]
  F -->|root-named el://skills path, only agent origin| D
  F --> B[(.backup per skill, .locks per name)]
  F --> U[(.usage.jsonl)]
  V[web skill view] --> B
  V --> U
```

- **Discovery.** `skills.rs` reads every directory whose `SKILL.md` opens with
  frontmatter naming it (`name`, `description`, optional `metadata.origin`). A
  project skill wins over a global skill of the same name; a malformed skill is
  skipped with a warning so one bad file hides no other.
- **Frozen catalog.** At Session start the daemon writes `skill-catalog.md` into
  the Session dir from the `skill.catalog` prompt and the discovered lines
  (`runner.rs::freeze_catalog`). The proxy appends that text to every request, so
  a skill created mid-Session is readable by path but appears in the catalog of
  the next Session only. This is deliberate: the catalog is part of the Session's
  pinned prompt, and changing it mid-run would drop the prompt cache.
- **Search.** `skill_search` ranks with BM25 over the name, description, body
  headings and the first 2048 bytes of the body; descriptions are clipped to 150
  characters in a hit, and the limit defaults to 5 with a cap of 20.
- **Editing.** `read` shows a skill's root-named path
  (`el://skills/global/<name>/SKILL.md`); `edit` and `write` take that path and
  apply one patch, write or create at a time, refusing the short form. They
  refuse to touch human or downloaded skills, keep the newest 10 backups per
  skill, lock one skill name at a time, and require that the file be read
  earlier in the Session before a patch or a write. A disk path still works and
  skips every skill rule. Supporting files may sit only under `references/`,
  `templates/`, `scripts/` or `assets/`; `SKILL.md` is capped at 100000
  characters and a supporting file at 1 MiB.
- **Provenance.** `.agents/skills` plus `skills-lock.json` record every
  downloaded skill's source, path, hash and install mode, so an update is a
  re-install and a diff, not a silent overwrite.
- **Digest.** `emberloop-daemon digest` (`crates/daemon/src/digest.rs`) writes
  facts about the Sessions in a window to `index.md` and one file per Session,
  or to stdout. It picks top-level Sessions updated after `--since` (unix ms),
  oldest first, `--limit` of them (default 20), or exactly `--session`; a
  subagent's facts fold into its parent. Each file holds the prompt, the steers,
  the tool calls with their exit status and first error line, the errors, usage
  and compression count, never a judgement. `index.md` adds the skill table
  (root, origin, hidden, bytes, catalog exposures, module membership, reads from
  `.usage.jsonl`, files changed by nobody) and the unattributed changes. Env-file
  values and secret-shaped strings are redacted. The first line on stdout names
  the data root and the window, including `through`, the newest Session shown.
- **Retro.** `/ember-retro` in the composer expands to a read of
  `el://skills/ember-retro` (the skill is `disable-model-invocation: true`, so only
  the User starts it). The skill runs `emberloop-daemon digest --since <through of
  the newest <data root>/retros/*.md> --out <session dir>/digest`, reads
  `index.md` and the Session files, and changes a skill only when the same pattern
  appears in at least 3 independent Sessions, through the root-named
  `el://skills/...` paths. It writes its report to `<data root>/retros/<UTC>.md`,
  which the next retro reads for `through:` and for the outcome check of its
  changes.

## How the four fit together

```mermaid
flowchart LR
  PR[crates/prompts] -->|pinned text ids| PX[crates/proxy]
  PR -->|tool descriptions| TL[crates/tools]
  TL -->|catalog + skill files| SK[.agents/skills]
  SK -->|catalog text| PR
  PX -->|compress, steer, meter| ST[(Session store)]
  TL -->|spill, backups, usage| ST
  TL -->|events| UI[web]
  PX -->|events| UI
```

The prompt store is the seam: policy, tool descriptions, nudge bodies, reviewer
prompts and the skill catalog are all entries with an id, and the proxy and the
tool server read them at Session start. That is why a text fix lands once and
reaches both the wire and the MCP surface.

## Diagrams

The diagrams above are Mermaid and render on GitHub. They describe committed
behaviour: when a default changes, the table or number in this file changes in
the same commit.
