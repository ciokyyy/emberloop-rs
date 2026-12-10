# TypeScript

**Load this reference when:** a ticket adds or changes TypeScript.

## Give mixable values their own type

A bare `number` or `string` lets the compiler accept a swapped argument: kilometres for miles, a `ProjectId` for a `SessionId`, cents for dollars, a raw string for a validated one. Where that mix-up is realistic, give the value its own type. Where it is not, keep the primitive: wrapping every `string` is the speculative code the minimum-change rule forbids.

Two forms. Pick by whether the tag must exist at runtime.

```typescript
// Value object: a tagged wrapper. Costs one object at runtime; the tag can be read and switched on.
type Km = { unit: 'km'; value: number };
type Mile = { unit: 'mile'; value: number };
const toKm = (m: Mile): Km => ({ unit: 'km', value: m.value * 1.609344 });

// Branded primitive: no runtime cost, compile-time tag only.
type SessionId = string & { readonly __brand: 'SessionId' };
```

`toKm({ unit: 'km', value: 5 })` is a compile error, which is the point.

## Rules

- Parse and validate once, at the boundary (network, file, user input), and return the typed value. Code inside takes the typed value and never re-checks it.
- The single cast that creates a branded value lives in that parse function. A cast anywhere else is a review finding.
- A test for such a type asserts the compile error with `// @ts-expect-error` on the wrong call, so removing the type makes the test fail.

## Faster checks (measured 2026-11, scintilla-packages, 6 cores)

- TypeScript 7 (`typescript@7`, native) cuts `tsc --noEmit` roughly 2-3x on small packages. Plain `svelte-check` and `svelte2tsx` crash on it (sveltejs/language-tools#3063), so keep `typescript@~6` as `typescript` and run `svelte-check --tsgo` with `@typescript/native@npm:typescript@7`: about 2-4x faster, but it can report errors TS 6 does not, and older versions exit 0 when the compiler dies (#3127). Compare error counts against plain `svelte-check` before it replaces the CI gate.
- Turborepo caches `test` and `check` per package by input hash: an unchanged package reruns in about 0.1 s.
- Read the vitest summary line before optimising: `transform 86%, tests 4%` means the cost is module transform, not test count. With `@cloudflare/vitest-plugin`, `fsModuleCache: true` fails with `WebSocket ... Message is too large` (workers-sdk#16349), so the workaround stays.
