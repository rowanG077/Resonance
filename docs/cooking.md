# Asset cooking

## Steam source

Run the importer from the directory where you want to play. Supply the
installation folder containing `TOS.exe` and `P12E`.

```sh
resonance-import steam "/path/to/steamapps/common/Tales of Symphonia"
resonance
```

The importer always uses `local/steam-assets` for the library and `local/mods`
for mods, relative to the current directory. The game loads both by default.
Run the importer outside the Steam installation. If `local/steam-assets`
already exists, it must be empty or contain a cooked library.

A full import builds the new library beside the old one and checks it with
the runtime reader before replacing the entire old directory. Allow enough
space for both copies and keep mods outside the library. An interruption
during installation can leave the previous directory inside the adjacent
temporary directory.

The importer writes [script, dialogue, sound and visual corrections](../crates/steam-importer/src/corrections/README.md)
directly into the Steam library. For a blank or placeholder message it uses
the same slot from the matching language's companion file when available.
Keep the library private because it contains game assets.

Each scenario uses one shared script with
[separate message tables](cooked-library.md#dialogue-text-and-controls)
for all five text languages. In **Customize**, choose text and artwork
independently of English or Japanese audio. The importer extracts the
original MPEG-1 video from each Steam movie and converts its ADX audio
to separate FLAC files. The credits use the same formats.

## Updating an older library

The GameCube importer (format 144) installed a version of Ghost Wolf that
prevents the Steam library from loading. If you're upgrading from that
importer, move `local/mods/000100-ghost-wolf` outside `local/mods` before
running a full Steam import. This preserves your edits and lets the importer
install the updated example.

If you have the former `local/mods/000000-patches` folder, move it outside
`local/mods` so its changes won't run twice. Run a full Steam import to get
the corrected base, even if the previous library already used format 153.
Keep personal edits in your own mod.

If your mod replaces base assets, check its [martial events](cooked-library.md#normal-attacks-and-native-martial-recipes),
[movies](cooked-library.md#movies),
[party profiles](cooked-library.md#party-rules-and-battle-profiles) and
[music gains](cooked-library.md#music-effects-and-spoken-sources).

## Optional GameCube mod

The same visual enhancements are on both North American discs (GQSEAF
revision 0). Supply one RVZ, ISO, GCM or GCZ image. To install the base and
the mod together, run

```sh
resonance-import steam "/path/to/steamapps/common/Tales of Symphonia" --gamecube "/path/to/Disc1.rvz"
```

To add or refresh the mod, run this from the same directory as the Steam import.

```sh
resonance-import augment "/path/to/Disc2.iso"
```

Both commands generate a mod in `local/mods/000001-gamecube-augmentation`.
It adds the original scripted wings, sharper Sylvarant terrain, selected
world models and textures, missing scenery masks, heat haze, refraction
and selected battle particles and artwork. The Steam library supplies the
scripts, translations, gameplay and audio.

The game loads the mod automatically. To compare the base alone,
run `resonance --no-default-mods`. To disable just this mod, move the generated
directory outside the mods directory and restart the game.

Keep personal changes in a higher-numbered mod. Running `augment` again
replaces the generated mod and leaves the Steam library and player data
untouched. Leave the hidden `.resonance-gamecube` file in place so the
importer recognizes the generated directory. Keep the files private because
they contain original game assets.

## Bundled example

Full imports also install the bundled [Ghost Wolf mod](../mods/ghost-wolf/README.md)
in `local/mods/000100-ghost-wolf`, which the game loads automatically.
An existing installation stays in place. To refresh the example, move
the previous copy outside the mods directory before importing again.

## Focused updates

After a full import, use `--category` to update selected resources,
including their corrections and translations. To refresh Iselia's field
script, run

```sh
resonance-import steam "/path/to/steamapps/common/Tales of Symphonia" --category field-scripts --id 332
```

The [Steam importer guide](../crates/steam-importer/README.md) lists the
available categories and prerequisites. Use a full import to update
scenery, actor bindings or audio. Refresh the GameCube mod separately
with `augment` if its inputs have changed.

## Library and field preparation

The [asset guide](cooked-library.md) describes the editable contract:

- `content.jsonc` carries format **153** and the semantic game name.
- Typed resources are real directories with conventional entry files, such as
  `items/apple-gel/item.jsonc` and `fields/iselia-0332/field.jsonc`.
- `bindings/*.jsonc` adapts original numeric requests to full typed resource keys;
  ordinary authored additions require no numeric allocation.
- Fields reference real scenery, actors, collision and `scenario.sym`.
  Shared models live under `models/field/`; GLB motion bindings stay explicit.
- Music and sound entries own their recordings and recipes under
  `audio/music/` and `audio/sounds/`. Movie entries reference MPEG-1 video
  and FLAC soundtracks under `movies/`.
- Models/animations use GLB; textures use KTX2 with authored mip levels.
- Gameplay, UI, skit, portrait and world families have their own actual entries.
- JSONC replacements, adjacent `.patch.sym` transformations and `overlay.sym`
  compose through one admitted Library. Media remain ordinary file replacements.
- `scripts/` contains maintained behaviors and generated standard definitions.

References inside documents are relative to the library root. Neither paths nor
documents carry source/disc ownership, content fingerprints or source inventories.
Diagnostics and independent comparison evidence stay outside the library.

Field-local models have fixed paths under their field's model keys.
A model can reuse textures and clips through explicit shared dependencies.

Readable original scenarios retain their native selectors where those remain
necessary. Resource requests resolve through explicit typed bindings.
The importer corrects boat passenger heights, Shadow's followers and Niflheim
encounter rewards in the field scripts. Mods can edit the resulting files
with ordinary script diffs.

The runtime reads current cooked formats directly. Original-format asset readers
and compatibility adapters are not runtime fallbacks. Numbered directory mods and
explicit mod layers use the same current filesystem/Library contract.

### Saves

Current saves resolve owned and active resources by stable key. The game
validates them and normalizes bounded values before publishing live state.

Saves record battle difficulty, controller modes and the T/S learning choice.
Without `config.toml`, an interactive load keeps that choice and enables
elemental learning if anyone knows an elemental variant. Loading alone does
not write a config. Once you save preferences, **Learn Elemental Artes** and
**Both T/S Arte Paths** apply to every slot. Turning either off can remove
learned artes and shortcuts on load. Check both options in title-screen
**Customize** before loading another slot that uses them.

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
Steam textures retain the authored dimensions, mip chain and alpha values.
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
external source evidence.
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
The camera restriction is an explicitly maintained Resonance setting.
Source evidence belongs outside the cooked library. Runtime reads the current named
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

To customize the controls, override the KTX2 and layout from a mod directory.
The JSON's `size` must match the image. `icons` and `pressed` map each
name to its normal and pressed
`[x, y, width, height]` pixel rectangles. A mod can
change those rectangles or add icons for additional keys. Keep the `button`
fallback. Runtime preparation reads both files through the normal layered
library. Missing or invalid files report an error. To restore the defaults
and refresh the rest of the menu artwork in a current Steam library, run

```sh
resonance-import steam "/path/to/steamapps/common/Tales of Symphonia" --category menu-art
```

The final composed SVG is stored at `resources/input-prompts/atlas.svg` alongside
the ready-to-cook KTX2 and layout. It is below 10 MB and uses normal Git storage.
Ordinary builds and cooking do not run SVG tooling. Composing just the SVG
requires only `python3 tools/build_input_prompts.py --svg-only` and leaves the
runtime texture/layout pair unchanged. Full generation rasterizes the composed
SVG once and publishes the SVG, KTX2 and layout after conversion succeeds; it
requires ImageMagick with librsvg and Rust, without Pillow. The viewer's normal
image loader owns texture decoding and errors; atlas preparation does not
decompress or specially validate the KTX2.
