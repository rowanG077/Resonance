# Architecture and change review

Follow one definition from its author to its consumers. When adding a type
between them, identify what the new representation guarantees. A resource name
can become a checked catalogue handle, for example. A second table of the same
names and values usually means two places to fix a mistake.

## Where a change belongs

| Responsibility | Owner |
|---|---|
| Read and write manifests, JSONC, save slots, textures and other media | [formats](../crates/formats/src/lib.rs) |
| Decode the original data, resolve native selectors and publish a library | [importer](../crates/importer/README.md) |
| Check metadata, apply overlays, index resources and diagnose missing references | [content](../crates/content/src/library.rs) |
| Define script types, instructions and execution | [symphonia-script](../crates/symphonia-script/src/lib.rs) and its [VM](../crates/symphonia-script/src/vm.rs) |
| Translate source to executable modules | [compiler](../crates/symphonia-script-compiler/src/lib.rs) |
| Load source trees and expose authoring commands | [script tools](../apps/resonance-script/src/lib.rs) |
| Run field events and combat rules | [events](../crates/resonance-events/src/lib.rs) and [battle](../crates/battle/src/lib.rs) |
| Own the session, choose resources and translate decisions between scenes | [game](../crates/game/src/lib.rs) |
| Submit draws, handle devices and present results | [presentation](../crates/presentation/src/lib.rs) |

Keep CLI argument handling in the binaries. The importer package builds
`resonance-import` and `resonance-texture`. Its format readers share
checked output and publication. Runtime code can use the resulting library
without linking the importer. In [audio](../crates/audio/Cargo.toml), the
`cook` feature enables source conversion, `playback` enables streaming and
`device` adds platform output. A headless game build needs no audio device.

The website uses [formats](../crates/formats/Cargo.toml) without optional
features. `saves` adds the versioned player file and slot store. `media`
adds texture and model formats. Only the importer needs `encode` for GPU
compression. The game can export silent audio with `flac-encode` alone.

The `resonance-script` package builds both the host checker and the
standalone `symphonia-script` binary. To work on scenario decoding without
building the game, use

```sh
cargo build -p resonance-script --no-default-features --bin symphonia-script
```

### Declaring a resource

The [asset attribute](../crates/asset-schema-derive/src/asset.rs) derives
Serde and script metadata from the same fields. Use `strict` to reject
unknown fields, `snake_case` for named variants and `omit_none` for
optional fields whose absence means the default. Explicit Serde field
attributes override that last policy. Preserve the difference between
an omitted field and an explicit null when editing an existing format.

A [catalogue](../crates/content/src/resources.rs) owns the admitted rows.
Selecting a subset keeps a sorted index into that storage. Handles are
local to each view. Use a typed key when crossing views or saving state.
The [registry](../crates/content/src/resources/registry.rs) associates a
family with its schema, validation and native lookup rules.

### Following an encounter

1. [Capture](../crates/game/src/battle/encounter/named.rs) selects the
   formation, gear, actions and media from one library snapshot. Retain the
   definition when the next operation needs it. A catalogue's `lookup`
   returns the handle and definition from a single search. The same
   captured audio catalogue supplies admission and playback.
2. [Preparation](../crates/game/src/battle/encounter/preparation.rs) builds a
   candidate without changing the suspended session. Participant setup owns
   loadouts and models. Fitting a weapon records the primary model alongside
   its source, so a thrown weapon can use the matching appearance after a
   costume or equipment change.
3. [Effect banks](../crates/game/src/battle/encounter/preparation/banks.rs)
   share prepared artwork across names for the same source. Action binding
   expands child effects in the requesting bank before merging requests.
   The battle receives handles and prepared definitions. Rendering consumes
   the corresponding models and cues.
4. The [battle worker](../crates/presentation/src/battle.rs) opens audio,
   resolves icons and stage models, and takes the final file snapshot.
   It releases the source models and action bindings before handing the
   prepared battle and its visual inputs to the scene.

### Adding an item or a case

For an existing mechanic, start with [Echo Charm](../mods/echo-charm).
Its [item](../mods/echo-charm/items/echo-charm/item.jsonc) sets
`properties.free_arte_chance`. Its [overlay](../mods/echo-charm/overlay.sym)
selects a shop and reuses an icon. Another charm using this rule needs
content only. Check the [other examples](../mods/README.md) and
[script APIs](../scripts/README.md) before adding a host function.

Use the [battle fixtures](../crates/battle/src/tests/fixtures.rs) for deterministic
simulation and the [game helpers](../crates/game/tests/common/mod.rs) when a
test needs real session data. Share setup and vary the inputs and expected
observations together. Keep the failing case identifiable. In a timing test,
assert the frame and the outcome. A successful replay alone says little
about whether an attack connected.

The [battle trace driver](../crates/battle/src/tests/scenario.rs) runs
typed input rows and compares a projection of every sampled state. For
systems without a battle frame, `check_steps` accepts a state, rows of
input and expected output, and a function that advances the real system.

For example, the [guard test](../crates/battle/src/control/tests.rs) sets
two ticks of hit stop before testing release. Each row says what the
player should be doing after a tick. The second row catches early release
and the third catches a guard that stays active too long.

```rust
battle.trace_actor(
    PLAYER,
    [
        (Tick, (Activity::Guarding, true)),
        (Tick, (Activity::Guarding, true)),
        (Tick, (Activity::Idle, false)),
    ],
    |actor| (actor.activity, actor.guard.active),
)?;
```

With a current import in `local/steam-assets`, the existing example test
checks acquisition, execution and saves, including combinations of mods.

```sh
cargo test --locked -p resonance-game --features test-support --test example_mods -- --ignored --exact seven_examples_acquire_execute_and_save_alone_and_together
```

## Measuring a change

From the repository root, run

```sh
python3 tools/check-architecture.py --base HEAD --details
cargo fmt --all -- --check
cargo test --locked --workspace
```

The [architecture check](../tools/check-architecture.py) runs on Linux CI.
It rejects production functions over 500 lines, uncategorized workspace
packages and normal or build dependencies that point across or up a layer.
Runtime packages cannot depend on import or authoring tools. Development
dependencies can use fixtures from other layers.

The detailed report lists production functions above 150 lines, files above
1,000 lines and repeated windows of ten significant lines. Review those
locations when editing them. Some large files are documented catalogues,
and independent checks can deliberately repeat the same expected values.
Repeated windows can overlap. Use them to find candidates for sharing and
measure the actual lines saved separately.

Use the same revision and checker on both sides of a comparison. The report
counts physical Rust lines including comments, blank lines, test support,
and untracked sources visible to Git. It estimates test spans from paths
and conditional compilation, and function boundaries from formatted Rust.
Scripts, data files, and tools in other languages need a separate review.
The targets of 320,000 production lines and 150,000 testing lines guide
that review. Preserve diagnostics, safety checks and distinct assertions.

### First consolidation pass

The starting revision was `0d8ec94cc`. Reproduce the comparison against
that tree after committing with `python3 tools/check-architecture.py --base
0d8ec94cc --details`. The table groups moved files with their destination
on both sides. For example, audio includes the old device, cooking and
playback packages. The website has a separate workspace. Its sources
count toward Rust totals, while its lockfile is separate.

| Area | Production before | Production after | Tests before | Tests after |
|---|---:|---:|---:|---:|
| Presentation | 87,018 | 85,060 | 80,895 | 74,525 |
| Battle | 44,472 | 44,498 | 60,114 | 52,609 |
| Game and simulation memory | 50,635 | 50,425 | 55,253 | 50,046 |
| Events | 34,788 | 34,074 | 18,353 | 16,020 |
| Content, schema and model behavior | 48,520 | 46,101 | 17,875 | 17,424 |
| Audio | 10,922 | 10,549 | 9,772 | 7,564 |
| Scripting and script commands | 21,917 | 21,653 | 11,126 | 9,749 |
| Importers and texture command | 52,254 | 51,795 | 6,781 | 6,694 |
| Media, file formats and saves | 5,384 | 5,386 | 1,168 | 1,168 |
| Oracle | 4,502 | 4,543 | 1,707 | 1,707 |
| Constants, game command and website | 20,493 | 20,493 | 4,015 | 4,015 |
| **Total** | **380,905** | **374,577** | **267,059** | **241,521** |

Workspace packages fell from 30 to 18 and lockfile entries from 623 to
597. Fifteen production functions exceeded 500 lines at the start. The
largest now spans 487 lines. The encounter coordinator went from 1,774
to 458 lines. Its helpers still count toward the game total. The smaller
coordinator made ownership clearer, while the largest line savings came
from shared test setups and observations.
