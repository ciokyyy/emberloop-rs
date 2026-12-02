# jsdom needs the browser APIs the components assume

The unit tests run in jsdom, which has no layout, no `ResizeObserver`, no pointer capture and no Web Animations; test-setup.ts installs the smallest stand-ins so the virtualizer and Svelte transitions behave. A stub that fails the test when the real call is lost is preferred over one that silently passes.

Decisions this ADR takes over (the swept comments restated these):

- jsdom has no layout: every element measures 0×0 and there is no `ResizeObserver`, so a virtualizer would compute an empty window; the setup grows measured elements and names the scrollers the virtualizer must measure (feed and model picker).
- jsdom has no pointer capture, which bits-ui Select calls; the setup stubs it.
- Svelte 5.59 starts a dummy Web Animation for every transition and jsdom has none, so the setup finishes it at once; a test therefore sees one `animate` call per transition, after Svelte's delay animation.
- jsdom has no `PointerEvent`, so `fireEvent` would drop `clientX`/`clientY` without a stand-in.

Modules: `web/src/test-setup.ts`, `web/src/lib/components/Feed.test.ts`, `web/src/lib/components/FigcraftAgentHud.test.ts`
