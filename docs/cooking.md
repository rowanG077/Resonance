# Asset cooking

`resonance-import DISC_1 DISC_2` extracts the supported North American
GameCube GQSEAF revision 0 disc images to `local/extracted-discs`, then cooks
one editable asset library. Each supplied disc replaces only its own extraction
directory; disc 1 is extracted before the disc-2 supplement.
The command uses `crates/importer`; it has no legacy fallback.

```sh
cargo run --release -p resonance-import-cli -- /path/to/Disc1.rvz /path/to/Disc2.rvz
```

Run without disc arguments to cook again from the retained extraction:

```sh
cargo run --release -p resonance-import-cli
```

Output defaults to `local/all-assets`, matching the engine's default asset path.
Use `--output DIRECTORY` for another destination. A full cook clears the target
directory before writing the generated library, including prior media and obsolete
files. It leaves `local/extracted-discs` and the original disc images alone.
Keep authored mods outside the output directory.

Recook libraries from format 143 or earlier in full. Format 144 maps shop stock,
crafting offers and learnable artes directly from full resource paths to their
order. Unison placements only need `matches` when they alias another arte.
Scenario dialogue lives in `scenario.sym` alongside its script.

Disc 1 is primary. Only five additional event-speech archives and four story
movies are read from disc 2. Shared assets cook once and the
disc-1 opening wins. Disc order and the supported edition are checked.

The decoders read native files from `local/extracted-discs`, with seekable archives
for speech and movies. Extraction is retained after cooking, including a failed cook. Each
explicit `extract` can also replace its selected disc independently. A disc-2 extraction
failure does not remove the already extracted disc 1.

For focused development work, explicit extraction and `cook-all` remain available:

```sh
target/release/resonance-import extract --disc /path/to/Disc1.rvz
target/release/resonance-import extract --disc /path/to/Disc2.rvz
target/release/resonance-import cook-all
```

`extract` reads the disc number from the image and defaults to
`local/extracted-discs/disc1` or `local/extracted-discs/disc2`. Use `--output`
to choose another directory.

`cook-all` uses `--extracted local/extracted-discs` and `--output local/all-assets` by
default. Category commands in `resonance-importer` can reuse that extraction
without reading disc images again. They require a current-format library and read
explicit prerequisites from earlier owners. Full scene and skill conversions rebuild
the selected package's model, texture, cut-in and weapon directories. Other focused
commands overwrite the files they emit and clean up according to their individual
ownership scopes. For a whole-library comparison, run a full cook in a disposable
output directory. Cooking does not preserve
source formatting or roll back failed writes. Keep authored mods outside its output.

Full imports also install the bundled [Ghost Wolf mod](../mods/ghost-wolf/README.md)
in `local/mods/000100-ghost-wolf`, which the game loads automatically. Use
`--mods-directory DIRECTORY` on both executables to choose another mods directory.
The importer preserves an existing installation. For the older generated JSON
format, both a full import and `migrate-saves` first archive the complete mod
in `.before-ghost-wolf-*/000100-ghost-wolf` under the mods directory and install
the current version. The importer prints the backup path for recovering edits.
To install the bundled version again, move that directory outside the mods
directory before importing. The example guide covers editing the resource
documents, patches and animation directly.

Progress is always written to stderr, with a numbered asset-type heading,
indented `i/N jobs` lines and further-indented counters within each job:

```text
[asset type 46/62] Cooking Movies
  Using 10 worker threads for 10 jobs
  [1/10 jobs] Movie: opening
```

Each job retains its name and number when running concurrently. Log lines can
arrive out of order. Speech counts lines within an archive, field rigs count
models within a field, and each original movie is copied once.
Each completed pass prints a wall-clock duration with the same asset-type
number and name, for example:

```text
[asset type 39/62] Field scenery and actors took 42.318 seconds
```

A failed pass also prints its elapsed time before the error. Timings include
waiting for that pass's workers. A successful full cook additionally prints its
total elapsed time. To capture your run and extract the timing lines:

```sh
cargo run --release -p resonance-import-cli -- cook-all 2>&1 | tee /tmp/resonance-cook.log
rg 'took .* seconds' /tmp/resonance-cook.log
```

Independent work within a pass uses `std::thread::available_parallelism()` to
detect the CPU allowance and start at most that many workers. Each pass finishes
before the next starts. Parallel passes include field scripts/collision, battle
party characters (each character's costumes remain ordered), battle equipment,
arenas, scenes, skills, enemy rules, field definitions, animation bindings,
music tracks and movies. Field source and
scenery conversion, field-local rigs, enemy media and enemy effects also run in
CPU-sized batches. Each batch converts concurrently and applies shared-owner
updates in the original order. Field actor finalization stays ordered, and field
141's shared scenery motion is published before its consumers are prepared.
Opened field archives are reused for actor finalization. Only one batch is held
in memory; there is no temporary cooked library.

Music/movie aliases are resolved before dispatch. Enemy motion and effect media
use their explicit native or maintained shared owners. Animation bindings
are converted in batches, each with its own cache, and merged in the original
order; other shared-owner passes keep their required ordering.
On failure, new work stops and active workers finish before the error returns.

## Conversion and publication

Each ordinary category function reads its native input, constructs the final
document or standard media and writes its named output. The coordinator calls
owners in explicit dependency order. Structured documents use their final editable
types; media use the existing Rust readers and encoders. No job graph, publication
registry, hashes, receipts or intermediate asset library is involved.

Cooking writes media directly to final paths and overwrites existing output;
structured documents are published directly to their typed entry paths. There is
no resolved-document splitting pass or interrupted-cook resume mode; rerun the
cook after a failure. The command reports the failing owner, and files may be incomplete
until the cook succeeds.

Focused development conversions use the replacement owner's CLI:

```sh
cargo run -p resonance-importer -- field-core local/extracted-discs local/field-review 330
```

Here `local/field-review` must already be a current-format library containing the
required shared prerequisites, for example a separate regular copy of your base.
The command replaces one field's readable scenario and collision. It
does not create a standalone runnable library. Do not rerun completed music,
speech or movie conversion to check an unrelated fix.

The importer copies original H4M movies directly and encodes audio recordings
as lossless FLAC. Cooking uses in-process codecs. Audio interpolation filters
are generated in Rust.

## Library and field preparation

The [asset guide](cooked-library.md) describes the editable contract:

- `content.jsonc` carries format **144** and the semantic game name.
- Typed resources are real directories with conventional entry files, such as
  `items/apple-gel/item.jsonc` and `fields/iselia-0332/field.jsonc`.
- `bindings/*.jsonc` adapts original numeric requests to full typed resource keys;
  ordinary authored additions require no numeric allocation.
- Fields reference real scenery, actors, collision and `scenario.sym`.
  Shared models live under `models/field/`; GLB motion bindings stay explicit.
- Music, sound and movie entries own their FLAC/recipe/H4M references under
  `audio/music/`, `audio/sounds/` and `movies/` respectively.
- Models/animations use GLB; textures use KTX2 with authored mip levels.
- Gameplay, UI, skit, portrait and world families have their own actual entries.
- JSONC replacements, adjacent `.patch.sym` transformations and `overlay.sym`
  compose through one admitted Library. Media remain ordinary file replacements.
- `scripts/` contains maintained behaviors and generated standard definitions.

References inside documents are relative to the library root. Neither paths nor
documents carry source/disc ownership, content fingerprints or source inventories.
Diagnostics and independent comparison evidence stay outside the library.

Field-local models are decoded from that field's original MAP slots, including
their own animation slots, textures and collision. Their media use fixed paths
under their explicitly field-owned model keys. Texture/clip reuse stays within
the declared owner or an explicit maintained shared dependency. Field order
and previously cooked files cannot change the generated paths or data. No shared
model source or naming catalogue redirects a model to another field's package.

Readable original scenarios retain their native selectors where those remain
necessary. Resource requests resolve through explicit typed bindings.
The explicitly maintained gameplay corrections (boat passenger heights, Shadow
following, Gnomette fade, wood cleanup, boulder retries and Niflheim
bookkeeping/visibility) are preserved as small authored corrections after native
extraction. These corrections do not rewrite resource IDs or modify modded cooked
scripts at runtime. The two obsolete checked-VM workarounds are replaced by
source-neutral VM semantics.

The runtime reads current cooked formats directly. Original-format asset readers
and compatibility adapters are not runtime fallbacks. Numbered directory mods and
explicit mod layers use the same current filesystem/Library contract. Other source importers must target that contract.

### Saves after format changes

The game reads version 31 (`resonance_persistence::VERSION`). A full import,
including `cook-all`, converts version 10 and 30 slots after cooking the assets
and installing Ghost Wolf. Extraction alone leaves saves untouched. Use
`--skip-save-migration` for an asset-only cook. To upgrade separately, close the
game and use the same paths as the player, for example

```sh
resonance-import migrate-saves --assets local/all-assets --mods-directory local/mods --save-directory /path/to/player-data
```

Omit `--save-directory` to use the [default player directory](installation.md).
The importer resolves old numbers through the base library's native bindings.
It validates converted checkpoints against the installed numbered mods and
checks the walkable ground for field saves. Before replacing a slot in
`saves/`, it writes a byte-for-byte copy to `backups/before-save-v31-*/saves/`.
Current slots are skipped. Unknown versions, missing resources and malformed
saves are reported individually and left in place. Fix the issue and rerun
`migrate-saves` to retry.

Quicksaves go into vacant regular slots. The importer archives each original
under the backup's `quicksaves/` directory after writing the new slot or
finding a byte-for-byte copy of the converted save in a regular slot.
Version 10 Niflheim quicksaves lack the temporary room and pre-challenge party
order. These resume at the scripted exit in Sybak with the dungeon restrictions
cleared. A solo challenge restores the available party in character order.

Current saves resolve owned and active resources by stable key. The game
validates them and normalizes bounded values before publishing live state.

Save migration leaves `config.toml` untouched. Back it up first. For a recent
`main` config with an obsolete `button_map` array containing 0 through 6 in
order, remove only that entry through its closing `]`. Keep `[keymap]`.
See [Upgrade your preferences](installation.md#upgrade-your-preferences)
for the exact block and instructions for older configs.

Saves record battle difficulty, controller modes and the T/S learning choice.
Without `config.toml`, an interactive load keeps that choice and enables
elemental learning if anyone knows an elemental variant. Loading alone does
not write a config. Once you save preferences, **Learn Elemental Artes** and
**Both T/S Arte Paths** apply to every slot. Turning either off can remove
learned artes and shortcuts on load. Check both options in title-screen
**Customize** before loading another slot that uses them.

Stored battle scenes use the current typed scene representation. The Ray
fixed-pattern recipe in
`crates/importer/src/battle_scene_package.rs::ray_recipe` translates its verified native
schedule and extracts heading, strike points, camera and color from the original
REL tables. Cooking includes the resulting typed recipe in the scene descriptor
and its normal resource preparation. Preparation resolves the declared contacts
and effects into `PreparedSpell`; transition clocks, TP payment, interruption and
released-effect ownership remain native. Changing this representation requires a
complete cook, including scenes that retain their existing native controllers.

## Authored events

The SymphoniaScript DSL and compiler ship with the cooking system. Authored code
is checked in as readable source and embedded with `include_str!`. Cooking copies
those behaviors and generates their standard definitions from the explicit enums
in `symphonia-constants`. The same declarations supply initial resource names;
there are no checked-in generated `.sym` files or parallel ID/name catalogues.
Model node names live in the GLBs; `resonance-script nodes MODEL.glb` generates
optional reference modules. Cooking generates only the few reviewed behavior
aliases stored alongside the ID declarations, with no skeleton hash registry. See [the standard definitions](../scripts/std/README.md).
Cooking checks entry types without executing behavior. Unknown resource IDs
remain usable through raw numeric service boundaries.
You can edit an existing gameplay script in the library or in the selected
directory mod. Re-enter the field or replay the skit to run the new source.
The loader compiles each scene's scripts and imports during preparation.
Running tasks keep their original programs. Save compatibility is independent
of these compilations. Restart after changing the mod order,
adding a file or editing metadata and its patches.
No stored hash or preload inventory must be repaired. Missing or invalid sources
fail with a source diagnostic; runtime never substitutes embedded defaults. See
the [language guide](symphonia-script.md) for the CLI, project layout and field
entry bindings. Battle-specific programs and preparation remain separate.

## Models and animations

Geometry remains GLB. Published textures use KTX2, including their authored mip levels. Animation clips use standard glTF 2.0
animation in GLB, with named rigs and one action per file. The publisher shares
converted clips through direct readable paths; fields keep their own selections.
Textures use BC7 with the encoder's Quality preset and preserve source zero alpha
exactly. Partial edge blocks retain the authored dimensions and mip chain.
Generic animation banks contain target bindings and GLB paths, not native curves.

Source-specific curve decoding, easing and time conversion stay in the importer.
Adaptive LINEAR/STEP keys preserve source curves through Blender's ordinary
importer; runtime also accepts standard CUBICSPLINE channels. Affine source keys
use a hierarchy of two standard TRS nodes to preserve shear. Rendering and
attachment queries use the same standard animation reader. See the
[animation authoring guide](motion-format.md) for the verified editor workflow.
Old motion JSON and its runtime reader are removed; the current version is declared by `resonance_content::library::VERSION`.

Fields use named, disjoint draw stages for scenery and actor body/outline passes.
Missing scenery sections retain their stage instead of shifting later materials
into actor ranges. Library admission rejects obsolete field ordering layouts.

## Validation and native coverage

Use checked parsers and named fields for asset layouts. Keep binary decoding in
the importer and define gameplay behavior in the runtime. Validate input data
without reproducing implementation quirks from another engine.

Finish the coordinated implementation before running final validation. Exercise
the complete cook and the supported field, battle, world, menu,
skit, save, movie and audio routes. Compare fresh native output with verified
Dolphin captures at native resolution, preserving existing thresholds. All
unattended playback stays silent. See the [oracle guide](../tools/oracle/README.md).

Successful conversion establishes coverage only for the declared supported scope.
It does not prove every native controller is implemented or every scene renders
correctly; native late-actor phases remain unsupported by the runtime. Continue
implementation when a concrete failure or original consumer proves a gap. Preserve the independent battle and field fidelity evidence.

The root descriptor owns the library format version; some independently versioned
protocol documents retain their own explicit version. Old aggregate packages and
inventories are unsupported. Shops, skits and locations use keyed entries; skit
skip permission and location entry overrides remain validated gameplay settings.
Skit exceptions are extracted from checked original instructions. Shop groups and world entry selection are translated recipes with
external source evidence; entry angles and heights come from the original REL constants.
Runtime callers still constrain skit skipping, and native placement, save admission
and battle lifecycle rules remain authoritative. Recook the complete library when
updating to these formats.

Party profiles contain validated standing-capsule dimensions.
The collider recipe preserves Resonance's maintained body envelopes; these are not
extracted original values, and authored MO/DM reception geometry remains separate.
The required `battle/defense-system.jsonc` declares composition, PA slots,
placement, deployment, repair/revival cycles, messages, sound and camera parameters
for the existing native controller. Repair cycles retain independent orbit counters,
increasing self-revival delays and the core defense ratio; native recovery owns
revival, protection, health caps and feedback.
Its placement/rate constants are extracted from the original REL, while the camera
restriction is an explicitly maintained Resonance setting. Source evidence and
source comparison evidence belongs outside the cooked library. Runtime reads the current named
rules and discovers their dependencies without a stored preload inventory.

## Input icons

Game UI cooking exports the full input atlas and its layout to
`ui/controls/input-prompts.ktx2` and `ui/controls/input-prompts.jsonc`, with the
CC0 license beside them. The defaults use 256-pixel tiles rendered from SVG.
The stored KTX2, layout and license are bundled only with the importer.
The viewer requires the cooked files and does not contain an embedded fallback.
The curated atlas contains 117 distinct controls, including L1–L5/R1–R5 and
readable START/BACK labels. It excludes mouse art, grouped keyboard-arrow islands,
unused generic shapes, duplicate aliases and LT/RT artwork. Physical key aliases
share the canonical icon at runtime. Keys and L/R use blue/gold, while A/B/X/Y
use green/red/blue/yellow. Each has a matching pressed frame. Source geometry and
lettering come from the Kenney pack.

All runtime button prompts share this atlas, including the post-battle Cook
prompt, inline manual/EX/item help, and script-created controller-help sprites.
The historical `ui/controls/gamecube.jsonc` name preserves the script's 32 image
indices; newly cooked banks contain only the three window ornaments. Button
slots resolve the current keymap and active device at draw time, including their
pressed states. Original controller images are neither loaded nor required.
Menu and battle atlas cooking clears obsolete controller pixels to prevent
accidental reuse.

To add just these files to an existing library:

```sh
cargo run -p resonance-importer -- input-prompts local/extracted-discs local/all-assets
```

Like other cooking steps, this overwrites existing output. Edit the KTX2
in place after cooking, or override it from a mod directory. The JSON's `size`
must match the image. `icons` and `pressed` map each name to its normal and pressed
`[x, y, width, height]` pixel rectangles. A mod can
change those rectangles or add icons for additional keys. Keep the `button`
fallback. Runtime preparation reads both files through the normal layered
library; missing or invalid files report an error. Use a fresh cook for an obsolete
library format; this focused command only replaces these files in an already current-format library.

The final composed SVG is stored at `resources/input-prompts/atlas.svg` alongside
the ready-to-cook KTX2 and layout. It is below 10 MB and uses normal Git storage.
Ordinary builds and cooking do not run SVG tooling. Composing just the SVG
requires only `python3 tools/build_input_prompts.py --svg-only` and leaves the
runtime texture/layout pair unchanged. Full generation rasterizes the composed
SVG once and publishes the SVG, KTX2 and layout after conversion succeeds; it
requires ImageMagick with librsvg and Rust, without Pillow. The viewer's normal
image loader owns texture decoding and errors; atlas preparation does not
decompress or specially validate the KTX2.
