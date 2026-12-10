# Emberloop

Emberloop orchestrates AI coding Sessions across harnesses, proxies, and tools inside a Project.

## Language

**Project**:
A folder Emberloop runs Sessions in, with a name, a root path and the MCP tools it enables. Re-adding a folder makes a new Project with a new id.
_Avoid_: workspace, repo

**Project page**:
The page at `/p/<id>/project/<tab>` that holds a Project's General, Rules, MCP tools, Env and Skills settings.
_Avoid_: workspace settings, project preferences

**Rules**:
Standing instructions kept in `RULES.md` and sent with every turn after the system prompt, capped at 8 KiB with a truncation marker. Global Rules load first, Project Rules last.
_Avoid_: custom instructions, system prompt

**Subagent**:
A persistent child Session spawned by a parent Session to perform a specialized role and report back through parent steers.
_Avoid_: Child bot, helper agent

**Reviewer**:
A Subagent with role `spec`, `standards` or `design` that audits changes against a ticket and starting point (`design` only for tickets that change the user interface, by comparing screenshots of the build with the prototype); singleton per parent and role, using fixed role-specific model settings.

**Worker**:
A Subagent with full file-editing and shell capabilities that executes delegated implementation tasks.

**Scout**:
A read-only Subagent for codebase research and exploration whose file-editing and write tools are disabled and whose shell access runs through an exploration gate.

**Elephant**:
The main Session in the Elephant-Goldfish model: it holds the full project context, runs the review skills and spawns Goldfish reviewers, then decides what to do with their reports.

**Goldfish**:
A read-only, stateless, one-shot Subagent started with `spawn role=goldfish` and a persona. It sees only the artifacts it is pointed at, not the Elephant's conversation. It reports once through `submit`, is then stopped automatically, and cannot be steered or prompted again.

**Intelligence Tier**:
An abstract capability level (`smol`, `mid`, `top`) chosen by a parent when spawning a Worker, Scout or Goldfish, mapped in settings to a concrete model and reasoning effort.

**Fallback Ladder**:
An ordered list of model and reasoning-effort rungs assigned to a Reviewer role or Intelligence Tier, tried sequentially when a Subagent run fails with an error.

**Goldfish Tier Ladder**:
The `goldfish_tiers` Fallback Ladder an Intelligence Tier picks for a Goldfish, kept separate so reviewers can run a model family different from the Elephant's; an empty ladder inherits the matching `subagent_tiers` ladder.

**Skill Retro**:
A Session the User starts to review many recent Sessions and change skills from patterns that repeat across them.
_Avoid_: background review, skill review

**Session archive**:
The cold copy of a Session's files, one SQLite file `archive.db` shared by every Session. A file is **hot** while it sits in the Session dir and **cold** once it is stored in `archive.db` (`events/`, `splices.jsonl`, `spill/`). `seen/` and `exec/` are deleted at archive time and never stored. Restoring writes the cold files back. Event rows (everything but assistant and thinking chunks) are searchable, live and after archiving.
_Avoid_: backup, snapshot

**MCP host**:
The one long-lived pool, inside the daemon, that owns the MCP servers Sessions share instead of starting their own. A Session's `emberloop-daemon mcp` process asks it to list tools and to run a call; it never starts a shared server itself.
_Avoid_: hub, gateway, proxy

**Sharing scope**:
How widely one running MCP server is shared, set per server in `mcp.json`: `root` (default, one copy per Project root), `global` (one copy for every Session) or `session` (one copy inside the Session's own tool process, for a server with per-client state).
_Avoid_: mode, isolation level
