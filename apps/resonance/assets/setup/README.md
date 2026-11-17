The first-run screen embeds these files; no cooked game assets are required.

- `window-frame.png` and `menu-pattern.png` are rasterizations of the matching
  SVGs in `apps/website/static`, at their original dimensions.
- `logo.png` is `resources/logo.svg` rasterized to fit 320 × 240.
- `kalam.ttf` is the website's `kalam-regular.woff2` decompressed without changing
  its outlines. Its SIL Open Font License is included in `kalam-OFL.txt`.
- DejaVu Sans and Sans Mono provide readable body text and diagnostic output,
  including punctuation absent from Bevy's subset font. Their redistribution
  license is included in `DejaVu-LICENSE.txt`.
- `import-profile.json` contains per-stage timings from a 12-worker Steam import.
  The animation adjusts these estimates as stages finish on the player's machine.

The window and menu colors follow the website's existing Tales-inspired styling.

## Measuring Steam imports

Run these commands from the repository root with the path to the folder containing
`TOS.exe`.

```sh
cargo build --profile release-fast -p resonance-import-cli
python3 tools/profile-import.py --steam "/path/to/Tales of Symphonia" --cores 1 2 4 8 16 --fresh
```

The profiler runs a full import for each CPU budget. It keeps logs and a separate
`local` directory under `target/import-profiles`. Allow enough room for both the
previous import and its replacement. On Linux it sets CPU affinity and prefers
faster cores. It caps the requested budgets at the available CPU count and
records the worker count reported by the importer.

Omit `--fresh` to resume completed runs. With multiple samples the animation
interpolates per-stage durations in inverse CPU count. Rebuild Resonance after
profiling to embed the new timings.

## Manual layout and spoiler checks

```sh
cargo test -p resonance first_run::tests::setup_screen_spoiler_gate_and_layout -- --ignored
```

This writes review PNGs to `target/setup-review`, including the compact 800 × 640
layout, without reading or changing an installed library.
