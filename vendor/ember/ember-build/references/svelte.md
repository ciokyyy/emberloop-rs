# Svelte

**Load this reference when:** a ticket adds or changes a `.svelte`, `.svelte.ts` or `.svelte.js` file.

`svelte/` holds two third-party files from the Svelte team (see the heading in each for source and commit):

- `svelte/svelte-core-bestpractices/BESTPRACTICES.md`: runes and modern Svelte 5 rules (`$state`, `$derived`, `$effect`, props, events, snippets, `{@attach}`, keyed `each`, styling). Its `references/` folder holds one page per topic (`bind`, `each`, `snippet`, `svelte-reactivity`, `inspect`, ...).
- `svelte/svelte-code-writer/CODE-WRITER.md`: the `@sveltejs/mcp` CLI for current docs and an autofixer.

## How to use it

1. Read `BESTPRACTICES.md` once. Open a `references/` page only when the code in front of you uses that topic.
2. Check the docs, not memory, for anything newer than your training: Svelte is 5.x and SvelteKit is 3.x here. `npx @sveltejs/mcp list-sections`, then `get-documentation "<section>"`.
3. Run `npx @sveltejs/mcp svelte-autofixer ./<file> --svelte-version <version from web/package.json>` on each `.svelte` file you changed, before the check.

## Where this repository wins over the rules

- `web/AGENTS.md` and the surrounding components beat a rule. SvelteKit 3 here is an SPA (`adapter-static`, SSR off), so skip the SSR, `load` and form-action advice. Do not restyle code the ticket does not touch.
- The autofixer is advisory and noisy. It flags every timer started inside an `$effect` (for example `PlanCard.svelte`), and `class:` directives. Fix what your change introduced and what is truly wrong. Do not rewrite untouched code to silence it.
- The autofixer runs third-party code through `npx` and needs network. When that is unavailable, say so in the build log and rely on `bun run check`.
- `cd web && bun run check && bun run test` (and `scripts/check`) are the gate. A rule never replaces a failing test.
