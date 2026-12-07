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

`resonance-script` checks host APIs and translates scenarios. To work on scenario decoding without
building the game, use

```sh
cargo build -p resonance-script --no-default-features
```

### Declaring a resource

The [asset attribute](../crates/asset-schema-derive/src/asset.rs) derives
Serde and script metadata from the same fields. Use `strict` to reject
unknown fields, `snake_case` for named variants and `kind` for a tagged
enum with snake-case names. Preserve the difference between an omitted
field and an explicit null when editing an existing format.

| How a document stores a field | Declaration |
|---|---|
| An absent optional value is omitted | `asset(omit_none)` |
| A few named fields are omitted when equal to their type defaults | `asset(sparse(speed, flags))` |
| Most fields are omitted at their type defaults | `asset(sparse)` with `#[required]` on exceptions |
| A field starts at a specific value and is omitted at that value | `#[initial(1.0)]` on the field |
| Only differences from the record's own defaults are stored | `asset(overrides)` on a settings record |
| A record must pass its own validation at decode time | `asset(checked)` on a concrete struct with a `validate(&self)` method |
| Named fields also form a fixed engine table in declaration order | `asset(array)` on a homogeneous record |

Explicit Serde field attributes take precedence over `sparse` and
`omit_none`. Neither policy skips positional tuple elements. Use `overrides`
when the record has a custom default that differs from the field's type
default. Combining that default with `sparse` could discard an explicit
zero or false on save. See the
[technique definitions](../crates/content/src/arte.rs) for examples.

Use generated array conversions for homogeneous records such as
[contact sounds](../crates/content/src/battle_rules/party.rs). The named
fields follow element order. For an indexed table such as
[recoil](../crates/content/src/battle_recoil.rs), the request byte selects
a row directly. Each impulse in `battle/recoil.jsonc` lists horizontal
speed first, then vertical speed. Keep both row and component order stable.

`requirements!` checks related constraints in declaration order. Put bounds
checks before indexing and inexpensive checks before expensive ones. The
first failed rule supplies the root cause shown by callers, including
checkpoint recovery and mod validation.

### Publishing native identities

Use `ids!` for individual identities with independent names. For an
indexed table, [catalogue!](../crates/asset-schema-derive/src/catalogue.rs)
expands into the same declaration. Both supply the Rust enum and the
script names, documentation and initial resource keys. Each range declares
both ends, so adding a name without assigning it an ID fails the build.

- Use `plain` for IDs without resource keys, `named` for kebab-case keys
  and `numbered` to append the four-digit ID to a key. The `motion` tables
  use lowercase selectors.
- A directory string sets the prefix for following keys. A name before
  the directory sets the Rust variant prefix. Use `= "key"` for an
  exception within that directory or `= ""` for an unmapped member.
- Write the IDs as a list or an inclusive range followed by the names
  in order. A single name ending in `*` gets the padded ID appended to
  each variant, as in [formations](../crates/symphonia-constants/src/formations.rs).
  Duplicate IDs fail the build. Publication sorts by ID unless the table
  specifies `in_source_order`. [Treasure](../crates/symphonia-constants/src/treasure.rs)
  uses that option to publish scripted pickups after ordinary chests.

The modding guide and Rust use the same [story](../crates/symphonia-constants/story.md)
and [field flag](../crates/symphonia-constants/scene-flags.md) tables.
Add an alias once and name the rooms in its Field cell. The
[build script](../crates/symphonia-constants/build.rs) emits typed `ids!`
declarations. Each room still has a distinct `FieldNNNNFlag` type and the
script visitor traverses rooms in table order. A line break in a published
comment is written as `<br>` in a table cell.

### Selecting resources

A [catalogue](../crates/content/src/resources.rs) owns the admitted rows.
Selecting a subset keeps a sorted index into that storage. Handles are
local to each view. Use a typed key when crossing views or saving state.
The [registry](../crates/content/src/resources/registry.rs) associates a
family with its schema, validation and native lookup rules.

Use `Files::resource` when the caller must have prepared the resource.
Use `Library::entry` for one admitted definition and the catalogue for
a batch of lookups. Neither captures the entry's bytes in a snapshot.
For example, an encounter can use the suspended
field's music preference without loading its scenery into the battle.

For readers that accept either a library or standalone files, read the
selected bytes through the reader first. This records the dependency
and enforces cancellation and size limits. Then use
[`decode_selected`](../crates/content/src/library.rs) to reuse the
validated value when its path, bytes and Rust type match. An edited mod
file or a different requested type takes the normal decoding path. The
[selection tests](../crates/content/src/library/tests/metadata.rs)
exercise both cases.

The [field package](../crates/presentation/src/new_game/fields.rs) keeps
the menu, session data and event resources together. Entering a field
can share its prepared tables when the selected catalogues are identical.
An activation with a different set of available fields must keep its own
selection. Comparing only the number of fields would let one subset
serve a different one of the same size.

The [field probe](../crates/presentation/src/field_events.rs) explores
the choices for each registered target from a fresh start or checkpoint.
It shares menu input timing with the Iselia route tests. The probe
enumerates the choices that occur on each path. The route tests steer
the cursor to chosen answers with controller input.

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
   The [scene tables](../crates/game/src/battle/encounter/assets.rs)
   carry the same scene keys through binding for both a preview and a
   playable encounter. The battle receives handles and prepared definitions.
   Rendering consumes the corresponding models and cues.
4. The [battle worker](../crates/presentation/src/battle.rs) opens audio,
   resolves icons and stage models, and takes the final file snapshot.
   It releases the source models and action bindings before handing the
   prepared battle and its visual inputs to the scene.
5. On victory, [reward calculation](../crates/game/src/battle/rewards.rs)
   reads a single `MemberBonuses` record per character from
   `RewardModifiers.members`. It applies changes to a candidate party and
   random state. The results screen consumes the ordered `Awarded.notices`
   for maximum HP, TP and Happiness payouts without recalculating them.

Rust callers constructing a `CommonBody` share its `source` via
`Arc<battle_model::Party>`. The same descriptor can serve the preview
and the encounter. In [format 161](asset-catalogues.md) each part owns
its clips. A pose binds a clip by its resource slot. Keep slot names,
priority and order stable when changing the importer.

### Predicting a frame

The [scene declaration](../crates/resonance-events/src/lib.rs) puts the
initial state and prediction policy beside each field. Use the
[fork operation](../crates/resonance-events/src/prediction.rs) for state
whose backing storage must be detached before a speculative update.
Sharing immutable tables keeps a prediction from duplicating the library.

The [pose resolver](../crates/presentation/src/sparse_animation/affine.rs)
walks the same hierarchy for authored motion, live joints, attached actors
and predicted motion. Cache products before adding the inherited world
translation. A child can replace its parent's translation boundary, so
including the offset in the cached product would apply it twice.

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

The [scenario runner](../crates/content/src/scenarios.rs) creates a named
test for each case. Each input row gets a fresh fixture. A stage advances
the fixture and declares at least one observation. Use `actual => expected`
for a comparison that prints both values on failure, or a predicate when
checking a range or invariant. The [battle admission cases](../crates/battle/src/tests.rs)
check the actor roster, payment, and emitted actions at different stages
of one encounter. A standalone `observe!` block uses the same comparisons.

When several tests need the same starting state, put its construction in
one `setup { ... }` block. The [library cases](../crates/content/src/library/tests.rs)
give each named test its own writable fixture this way. For input rows,
the runner repeats setup before each row and prints the row on failure.
Use `@owned` when an operation consumes the fixture. The default binding
borrows it mutably. Keep observations beside each action or in the
shared driver that evaluates every row.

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

Use `commands!` when the expected observations change from step to step.
The driver can compare a live actor with the frame published to the
renderer. `Wait(n)` checks the final frame only. Use one observation per
tick for changes that must occur on an exact frame. Use `drive_until` with
a limit when the test concerns the transition and permits variable timing.

With a current import in `local/steam-assets`, the existing example test
checks acquisition, execution and saves, including combinations of mods.

```sh
cargo test --locked -p resonance-game --features test-support --test exploration -- --ignored --exact example_mods::seven_examples_acquire_execute_and_save_alone_and_together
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
The current milestone is roughly 320,000 production lines and 200,000
testing lines. The original proposal of 150,000 testing lines remains a
longer-term estimate. Preserve diagnostics, safety checks and distinct
assertions.

### Consolidation results

Reproduce the starting comparison with
`python3 tools/check-architecture.py --base 0d8ec94cc --details`.
Use the same formatter at every revision. The website has a separate
workspace. Its sources count toward Rust totals, while its lockfile
is separate.

| Stage | Production Rust | Testing Rust | Total Rust | Workspace packages | Locked packages |
|---|---:|---:|---:|---:|---:|
| Start `0d8ec94cc` | 380,905 | 267,059 | 647,964 | 30 | 623 |
| Package consolidation `da33f1323` | 374,577 | 241,521 | 616,098 | 18 | 597 |
| Runtime rebuild `4cefa9ebf` | 350,563 | 241,502 | 592,065 | 18 | 597 |
| Shared definitions and scenarios, format 161 | 326,686 | 215,960 | 542,646 | 18 | 597 |

The table groups moved files with their destination in each revision.
For example, audio includes the old device, cooking and playback packages.
The independent battle comparison code is part of presentation's test
total. The Oracle row covers the command-line tools.

| Area | Production start | Production 161 | Testing start | Testing 161 |
|---|---:|---:|---:|---:|
| Presentation | 87,018 | 77,958 | 80,895 | 66,897 |
| Battle | 44,472 | 38,710 | 60,114 | 45,932 |
| Game and simulation memory | 50,635 | 45,251 | 55,253 | 46,078 |
| Events | 34,788 | 29,519 | 18,353 | 14,078 |
| Content, schema and model behavior | 48,520 | 41,898 | 17,875 | 14,941 |
| Audio | 10,922 | 9,386 | 9,772 | 6,907 |
| Scripting and script commands | 21,917 | 19,585 | 11,126 | 9,213 |
| Importers and texture command | 52,254 | 46,913 | 6,781 | 5,820 |
| Media, file formats and saves | 5,384 | 4,235 | 1,168 | 994 |
| Oracle | 4,502 | 4,007 | 1,707 | 1,585 |
| Constants, game command and website | 20,493 | 9,224 | 4,015 | 3,515 |
| **Total** | **380,905** | **326,686** | **267,059** | **215,960** |

The first pass combined packages and shared test setups and observations.
Outside Rust, it added 70 lines of tabular test cases and a 241-line
architecture checker. The second pass added no scripts, fixtures or tools.
Workspace packages fell from 30 to 18 and lockfile entries from 623 to
597. Both counts held through the second pass. Fifteen production
functions exceeded 500 lines at the start. At the second checkpoint, the largest
spanned 470 lines. The encounter coordinator went from 1,774 to 458 to 415 lines.
Its helpers still count toward the game total.

The second pass removed 24,014 production lines and 19 test lines.
The largest changes affected how subsystems share data.

- Battle contact checks read the actors directly. They no longer need to
  copy a frame for the renderer. Combat and menu previews use the same
  arte and equipment bindings.
- Menu queries share their registration, backing data and caches across
  the two script hosts. Event handlers share command decoding, and the
  compiler reuses the control-flow analysis for lowering.
- Animation bindings select nodes from the decoded graph. Native draw
  passes share GPU bindings, and dialogue and menu surfaces share the
  UI renderer.
- Indexed identities and room aliases use the declarations above. Changes
  to those declarations must preserve numeric values, resource keys,
  order and the documentation exposed to script authors.

The format 161 pass removed 23,877 production lines and 25,542 testing
lines since the runtime rebuild. Two reference tables add 2,722 Markdown
lines. These supply the story and field identities used in both compiled
code and the modding guide. Include the tables when estimating the total
maintenance cost. The importer also writes more explicit clip and
material metadata in the installed library.

- A sound definition selects a recording or synthesis recipe directly.
  One command type carries shared action instructions from content through
  battle timeline binding. Individual clips and draw orders live on the
  part that uses them.
- Field resource selection, enemy actions, inventory rules and sprite
  slots keep their identities through preparation. Capture and playback
  can share the validated data while keeping mutable session state local.
- The [menu replays](../crates/game/tests/menus/menu_equivalence.rs) compare
  bundled and published stock programs with recorded results. The native
  and scripted paths were compared before the duplicate test controllers
  were retired. Keep those observations independent of any new implementation.
