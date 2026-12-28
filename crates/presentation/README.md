# Profiling the presentation crate

Run from the repository root after [importing Steam assets](../../README.md#build-and-run).
Use a working graphics backend and fresh output paths. For comparisons, keep the
route, assets, build profile, display, resolution and antialiasing fixed. Avoid
concurrent builds and captures.

## Frame timing

```sh
cargo run --locked --profile release-fast --bin resonance -- \
  --perf-overlay --perf-dump local/performance/play.jsonl
```

By default, F3 toggles the overlay and F4 saves recent samples. The log measures
wall time between frames, including VSync and stalls. To compare smoothing,
disable experimental high FPS in Customize for the baseline, then repeat with
`--speculative` and a new dump path. Use normal speed for timings.

On Linux, Resonance opts out of transparent huge pages for its process to
avoid stalls during page collapse. Check for `THP_enabled` set to `0` in
`/proc/<pid>/status`. A rejected request logs a warning and play continues.

For a repeatable windowed run, the classroom benchmark writes `frames.jsonl`
and `probe.json` in a new directory. The last argument sets field time in seconds
(minimum 30).

```sh
cargo run --locked --profile release-fast -p resonance-presentation \
  --example frame_benchmark -- local/performance/classroom 1920x1080 90
```

Append `profile` for stage timings and GPU timestamps where supported. GPU
timestamps cover the render graph and exclude CPU preparation and presentation.
On Linux, prefix the command with `python3 tools/with_virtual_display.py --`
to run on a private Xvfb display.

## Scene residency and transitions

Check resource reuse across field reentry, overworld travel and battle handoffs.

```sh
RESONANCE_TEST_ASSETS="$PWD/local/steam-assets" \
  cargo test --locked --profile release-fast -p resonance-presentation --lib -- \
  --ignored --exact --test-threads=1 \
  field_ui::resident::tests::boot_and_field_reentry_reuse_uploaded_ui
```

Trace preparation work or time repeated transitions separately.

```sh
python3 tools/residency_probe.py local/steam-assets --trace
python3 tools/residency_probe.py local/steam-assets --resolution 1920x1080 \
  --benchmark-rounds 11 --jsonl local/transitions.jsonl
```

Trace scopes overlap. Use `transition.total_ms` in the benchmark log for elapsed
time through GPU completion of the opening frame. Benchmark mode disables the
minimum battle shatter duration. Report the first round separately from repeat
visits. For screenshots, replace `--trace` in the first command with
`--captures local/residency`. Benchmarks reject screenshot readbacks.
