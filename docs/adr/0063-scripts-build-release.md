# Icons and releases are rendered and stamped, never hand-edited

The installable app's icons are generated from `docs/logo.png` with the platform's own mask rules, so every platform crop keeps the mark on colour, and the release writes a raw binary plus the manifest `emberloop update` reads. Both are reproducible: `--check` fails when a committed artefact differs from a fresh render.

Decisions this ADR takes over (the swept comments restated these):

- Render the installable-app icons from the brand image; the platform owns the rounding, so every icon is full-bleed background with the mark inside the maskable 80% safe circle, and any Android mask, iOS squircle or favicon crop keeps the whole mark on colour.
- The mark's own area is cropped and fitted because the brand image is mostly background; the mark fits inside the central 80% of the width and a little air is added around it.
- PNG output is 8-bit RGBA with deflate, filter 0 and no interlace; 6 bits per channel keep the PNG small because the source dithers per pixel.
- Everything outside the 80% safe circle must be background and no pixel may be transparent.
- `scripts/gen-icons --check` fails when the committed icons differ from a fresh render.
- `scripts/release` builds the daemon as the next version and writes the release files: the raw binary and the `latest.json` manifest `emberloop update` reads; `--publish` uploads them as a GitHub release, `--major` steps the first number and `EMBERLOOP_VERSION` pins one.
- The daemon embeds `web/build` at compile time, so a release without a web build is not a release.

Modules: `scripts/gen-icons`, `scripts/gen-icons.ts`, `scripts/release`
