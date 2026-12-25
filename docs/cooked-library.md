# Editing the asset library

The current library format is **153**. Its root `content.jsonc` identifies
`"game":"tales-of-symphonia"` and `"version":153`. Keep the generated base separate
from your mods because a full cook replaces its output. The importer writes
[corrections](../crates/steam-importer/src/corrections/README.md) directly into
the base. Run a full Steam import when [updating an older library](cooking.md#updating-an-older-library).
The [optional GameCube
mod](cooking.md#optional-gamecube-mod) uses ordinary mod paths and load order.

Use an editor and the filesystem to find, copy and change resources. Entry documents
are real JSONC files, not resolved views of hidden scalar files. Related media stay
with their owner; explicit references express intentional sharing. The repository's
[quick start](editable-content.md) demonstrates one edit. The
[modding tutorial](../apps/website/modding/src/index.md) walks through the
examples and shows how to combine layers.

## Resource owners

A resource key is its library-relative directory. For example, `items/apple-gel`
selects `items/apple-gel/item.jsonc`; its display name can change independently.
References to typed resources use full keys. References to media or supporting
documents name real files, including their extension. All paths use `/` from the
library root. Ordinary nested UTF-8 names need no encoding.

Several facets may share a directory without sharing ownership: an arte's rules
are `arte.jsonc`, its action is `action.jsonc`; a character's defaults are
`character.jsonc`, its learning contributions are `learning.jsonc`. Replacing one
facet does not replace the others. A skit called `portraits` is simply
`skits/portraits/skit.jsonc`; portrait artwork belongs to the separate `portraits/`
family.

| Content | Entry or supporting document |
| --- | --- |
| Items; equipment captions | `items/<name>/item.jsonc`; `equipment-descriptions/<name>/description.jsonc` |
| Characters; learning; shared growth | `characters/<name>/{character,learning}.jsonc`; `growth-profiles/<name>/growth.jsonc` |
| Titles; costumes; EX skills | `titles/<owner>/<name>/title.jsonc`; `costumes/<owner>/<name>/costume.jsonc`; `ex-skills/<name>/skill.jsonc` |
| Party creation and experience | `game/party.jsonc` |
| Cooking recipes and ingredient groups | `cooking/recipes/<name>/recipe.jsonc`; `cooking/groups/<name>/group.jsonc` |
| Cooking, foraging and EX configuration | `game/{cooking,foraging,ex-skills}.jsonc` |
| Shops; crafting recipes and vendors | `shops/<name>/shop.jsonc`; `crafting/{recipes,vendors}/<name>/{recipe,vendor}.jsonc` |
| Arte rules; actions; authored effects/projectiles | `battle/artes/<name>/{arte,action}.jsonc`; `battle/effects/<name>/effect.jsonc`; `battle/projectiles/<name>/projectile.jsonc` |
| Battle profiles; shared party rules | `battle/profiles/<name>/profile.jsonc`; `battle/party/rules.jsonc` |
| Party artwork; equipment | `battle/party/<character>/<costume>/party.jsonc`; `meshes/equipment/<name>/equipment.jsonc` |
| Enemy rules; native effect banks/action recipes | `battle/enemies/<name>/enemy.jsonc`; `battle/enemies/<name>/effects/effects.jsonc`; `battle/native-enemy-actions/<name>/actions.jsonc` |
| Formations; weighted encounter pools; arenas | `battle/formations/<name>/formation.jsonc`; `battle/encounter-pools/<name>/pool.jsonc`; `battle/arenas/<name>/arena.jsonc` |
| Stored scenes; battle events | `battle/scenes/<name>/scene.jsonc`; `battle/events/<name>/event.jsonc` |
| Shared combat settings | `battle/{unison,defense-system,recoil,projectiles,trails}.jsonc`; `battle/victory/groups.jsonc` |
| Fields and their supporting files | `fields/<name>/field.jsonc`, with referenced `scene.jsonc`, `actors.jsonc`, `scenario.sym` and collision GLB |
| Shared field models; previews | `models/field/<name>/model.jsonc`; `models/previews/<name>/model.jsonc` |
| Shared field configuration | `fields/settings.jsonc` |
| Skits; portrait artwork | `skits/<name>/skit.jsonc`; `portraits/<character>/<pose>/portrait.jsonc` |
| Music; effects and spoken sources | `audio/music/<name>/music.jsonc`; `audio/sounds/<name>/sound.jsonc` |
| Shared audio settings; menu cue selection | `audio/mix.jsonc`, `audio/synthesis.jsonc`, `audio/menu.jsonc` |
| Movies; fonts | `movies/<name>/movie.jsonc`; `fonts/<name>/font.jsonc` |
| World root; continents; terrain | `world/world.jsonc`; `world/<continent>/continent.jsonc`; referenced `terrain.jsonc` and optional `alternate.jsonc` |
| Locations; models; cinematics | `world/locations/<name>/location.jsonc`; `world/models/<name>/model.jsonc`; `world/cinematics/<name>/cinematic.jsonc` |
| World movement and encounters | `world/{movement,encounters}.jsonc` |
| Monster/figurine entries | `monsters/<name>/monster.jsonc`; `figurines/<name>/figurine.jsonc` |
| Screens and UI | `ui/menu.jsonc`, `ui/dialogue.jsonc`, `ui/title/title.jsonc`, `ui/boot/sequence.jsonc`, `ui/battle/battle.jsonc`, `ui/credits/credits.jsonc`, `ui/game-over/game-over.jsonc` |
| Menu labels and configuration | `game/options.jsonc`, `game/strategy.jsonc`, `game/menu/*.jsonc` |
| Authored modules and standard definitions | `scripts/**/*.sym` |
| Original request adapters | `bindings/*.jsonc` |

The table shows conventional owners; follow the references in your selected entry
for its actual media. Known names describe established roles. Labels such as
`unidentified`, `motion-N` and `cue-NNNN` preserve uncertainty rather than inventing
an identity. Independently owned files remain independent even when their initial
bytes happen to match. To separate an explicitly shared use, copy the media and
change that consumer's reference.

## Mod layers and typed patches

A mod is a regular directory containing library-relative files, without a
`content.jsonc`. Extract each download into its own directory before enabling it.
Automatic discovery ignores files, including ZIP archives. An explicit `--mod`
requires a directory. Use regular files and directories throughout the mod.
The loader rejects symbolic links and ignores hidden editor state.

Pass explicit mods in order:

```sh
resonance --assets /path/to/library --mod /path/to/translation --mod /path/to/balance
```

Automatic mods come from `local/mods` or `--mods-directory PATH`. Each visible
directory must have the form `NNNNNN-name` with six priority digits, a hyphen
and a nonempty name. Mods sort by full directory name, so
`000001-gamecube-augmentation` loads before `000100-ghost-wolf`.
Explicit `--mod` layers follow
in command-line order. `--no-default-mods` disables automatic discovery.

### Editing a script with a unified diff

Place a single-file unified diff next to the path it edits. For example,
[`fields/ossa-trail-0350/scenario.sym.patch`](../mods/ossa-duel/fields/ossa-trail-0350/scenario.sym.patch)
changes one argument in the first Sheena battle. Include context that identifies
the specific call. A patch can follow edits that shift the line numbers.
The filename selects the script. Paths inside the diff header are informational.

Layers apply in order. A later `.sym.patch` edits the current source, and a
later full `.sym` replaces it, including earlier edits. The loader rejects a
missing inherited file or a replacement and diff in the same layer. If the
context no longer matches, preparation reports the failing layer and patch.
Changing an existing scenario patch takes effect on the next preparation.
Restart after adding or removing files.

### Editing metadata

Use `item.patch.sym` for a typed patch to `item.jsonc`. Reserve `overlay.sym`
for a library-wide transformation. These scripts run during metadata composition
and cannot themselves be targets of a `.sym.patch` diff.

Resonance completes these steps for each layer before loading the next.

1. Loads full documents and media, including translations of those documents.
2. Runs adjacent typed patches, then the optional root `overlay.sym`.
3. Applies translations of inherited documents and entries the overlay added.
4. Resolves available voice bindings for the selected dub.

A full document replaces the earlier version. Media use the last selected file.
Distinct resource entries coexist. A typed patch transforms the inherited value
and preserves fields it does not change. A layer cannot supply both a full
document and its typed patch.

For example, `items/apple-gel/item.patch.sym` contains:

```rust
script assets;
use assets::Item;

pub fn patch(original: Item) -> Item {
    let mut item = original;
    item.price = 200;
    return item;
}
```

Patch types and nested constructors are generated from the real Rust/Serde
metadata definitions. Use `assets::Learning`, `assets::BattleProfile`
or the other registered document type for that target. Values
have copy semantics; changing a copy cannot mutate earlier layers. Collection
operations return new values and must be assigned.

A root `overlay.sym` uses `patch(original: Library) -> Library`. It can coordinate
resources and references, including additions or removals through typed maps.
For example, the Glass Choir overlay gives the Momentum Ring the Attack Ring's
icon and sets it as the Glass Golem's guaranteed first drop. Root maps
such as `items`, `characters`, `actions` and `learning` contain typed values;
binary media remain ordinary files outside script execution.

Removing a resource also requires updating consumers that still reference it.
Final cross-resource validation happens after all enabled layers, so independent
additions can refer to one another. Shop stock, vendor recipes and character learning use the full resource path as
the map key and an integer order as the value. Lower numbers come first. Ties
sort by the full path. Inserting a path again updates its order. Removing a path
removes that offer or lesson. Repeated ingredients, weighted choices and
timelines retain their sequence.

Static files accept JSON comments and trailing commas. Duplicate object keys,
unknown typed fields, invalid keys and required missing references are errors.
Some optional captions are intentionally retained as text values and diagnosed
when their consumer prepares them; normal mode can omit a broken optional caption
or artwork, while strict diagnostics rejects that failure. Do not infer that a
successful library open verifies every optional image, caption or native controller.

Patches execute synchronously during library admission, with no gameplay host,
suspension or filesystem writes. They compile with their inherited document or
Library schema. `resonance-script check` cannot check an asset patch by itself;
its `--assets` supplies standard gameplay modules, not an inherited patch target.
The [example mods](../mods/README.md) show complete supported patches and overlays.

## Native bindings and saved identity

`bindings/items.jsonc`, for example, maps original decimal selectors directly to
full item keys. Bindings adapt original script/native requests; they do not
register ordinary resources. Adding an item, arte, shop, formation or location
needs a keyed entry and actual references/acquisition, not an unused number.

Namespaces remain explicit. Cue and stream voice numbers have distinct binding
tables although both select the Sound family. Title, costume and party-model
bindings include their owning character. Field-local model selectors can override
shared routes. Fixed attachment slots, expression channels, native program indices
and script memory offsets remain scalar values where those are the real semantics.
Do not treat a prepared catalogue position as an original number.

Saves store stable resource keys for owned and active content. Reordering files
cannot redirect a saved item or location. Preview and load set unavailable
content aside before calculating stats or preparing scene assets. A later
save retains those keys for the next load with their definitions installed.
Missing fields return the party to the world map. Installing a learning
contribution does not grant an arte
merely because a loaded party already exceeds its required level.

Saves have their own explicit version. Current-format asset edits do not require
a content fingerprint or whole-library compatibility scan. See [saves](cooking.md#saves).
Preview, load and resave use the current keys and gameplay validation.

## Dialogue text and controls

Each scenario has one `scenario.sym` with its control flow and references to
[the script's named table](symphonia-script.md#editing-dialogue). Steam cooks
install a separate `scenario.messages` for each language when the script has
dialogue. For example, these files supply the same Iselia scene in two languages.

```text
fields/iselia-0332/scenario.sym
localization/english/fields/iselia-0332/scenario.messages
localization/french/fields/iselia-0332/scenario.messages
```

Keep the script's final `// localized messages` line. The reader appends the
selected table at that line before applying script patches and compiling.
A table contains only the `messages32` block and any alignment padding.
To translate dialogue, copy just the corresponding `.messages` file into
your mod at its library-relative path. Preserve line names and controls.
The other language directories are `spanish`, `german` and `italian`.

The Steam importer fills gaps in field dialogue from the same language's
companion scenario file. Three English travel prompts at the Tower of
Salvation come from the English text preserved in another region's files.
The importer uses English for `field-0238` line 593 in all four translations.
The French table uses English for the missing last page of `mizuho-0327`
line 129. French `iselia-0336` line 169 also uses English because
the French companion repeats Phaidra's earlier refusal when Colette is
ready. These passages keep the selected dub. You can translate them with
a [message patch](#add-a-language-in-a-mod).

To edit one line in English with a
[unified diff](#editing-a-script-with-a-unified-diff), use this template for
`localization/english/fields/iselia-0332/scenario.messages.patch` in your mod.
Replace the placeholder after `-` with the full `line_0018` declaration
from the imported English table, including its indentation and semicolon.

```diff
--- a/localization/english/fields/iselia-0332/scenario.messages
+++ b/localization/english/fields/iselia-0332/scenario.messages
@@ -20 +20 @@
-<original line_0018 declaration>
+    line_0018 = u"The door is locked.\0";
```

Keep the line name, terminating `\0` and any embedded `message_control(...)`
expressions. These expressions supply dynamic text, color, timing, voice cues
and numeric input. The compiler recalculates offsets when the text length
changes. Edit only the lines you need so other translations and gameplay
patches can change other parts of the same script. Re-enter the field or
replay the skit to pick up edits to an existing patch.

Steam scenarios use `u"..."` literals for UTF-8 text. Preserve the original
literal prefix when translating. The `InputGlyph` control selects a controller
glyph and uses the current input device's artwork.

For new authored dialogue, use the checked message templates and typed
substitutions in the [language guide](symphonia-script.md#message-templates).

### Add a language in a mod

Create a directory such as `localization/nl/` inside the mod. Its name is
the stable preference ID. Start with a lowercase ASCII letter and use lowercase
letters, digits, hyphens or underscores. Put the name players will recognize
in `localization/nl/language.jsonc`.

```json
{"label":"Nederlands"}
```

Enable the mod and choose **Customize → Text Language → Nederlands**.
Languages from enabled mods appear alongside the built-in choices. The
preference stores the ID. If the menu font lacks glyphs for the label,
the menu displays the ID. Supply font coverage for the translated dialogue.

Translate as much or as little as you want. For example, use this template
in `localization/nl/fields/iselia-0332/scenario.messages.patch` to change
one line of the Steam door prompt. Fill in the `-` line with the complete
declaration from the English table your mod inherits.

```diff
--- a/scenario.messages
+++ b/scenario.messages
@@ -20 +20 @@
-<original line_0018 declaration>
+    line_0018 = u"Op slot.\0";
```

A message patch edits the inherited table for the selected language. If a
mod adds a language with no table for that script, its first patch starts from
the English table as edited through that mod. Later English edits leave the
patched translation unchanged. Without a patch or a replacement the whole
table falls back to English. Use a complete `.messages` file when replacing
a table. A single mod can supply either form for a given path. Higher-priority
mods can patch the result. Diff headers are descriptive and the path of the
patch selects the target. The game validates the translated declarations
before applying `.sym.patch` changes to the combined source.

[Authored modules](symphonia-script.md#message-templates) can also end with
`// localized messages`. For `scripts/shop.sym`, put named messages and
typed templates in `localization/english/scripts/shop.messages` and
`localization/nl/scripts/shop.messages`. Keep all tasks, imports and asset
references in the shared module.

A script that refers to `items/apple-gel` uses that key in every language.
For Dutch, add `localization/nl/items/apple-gel/item.jsonc` with just the
property to translate.

```json
{"/text/name":"Appelgel"}
```

The item retains its price and other properties. Each JSON Pointer must
resolve in the underlying item or in a parent value supplied by the same
translation. To add a missing `details` field, replace `/text` with the
complete text object. Include any description you want to keep.

A later mod can edit the current file with a unified diff at
`localization/nl/items/apple-gel/item.jsonc.patch`. For example, to correct
the name in the translation above, use

```diff
--- a/item.jsonc
+++ b/item.jsonc
@@ -1 +1 @@
-{"/text/name":"Appelgel"}
+{"/text/name":"Appelgelei"}
```

**Patch the version supplied by the last mod that changed the item.**
If A translates an item and B replaces the item, C patches B's version.
Use B's Dutch translation file if it supplies one. Otherwise, make the
diff against B's full item file. The patch still applies only in Dutch.
A diff that still expects A's text will fail if the context no longer matches.

A diff on a translation edits its JSON Pointer entries. Removing a pointer
exposes the value underneath that translation. A second diff starts from the
result of the first. Replacing the whole item discards all prior translations
and diffs for it.

If a typed patch, overlay or voice binding changed the value, the current
file is the full JSON printed by [`--check-mods`](editable-content.md)
for the localized path with the preceding mods active. To change one
property without depending on the exact file text, supply a new sparse
`item.jsonc` under the language directory.

For an alternate image, place it at the same path under the language directory,
for example `localization/nl/ui/sign.ktx2` for an existing `ui/sign.ktx2`.
The script still requests `ui/sign.ktx2`. An image or property without a
translation keeps its ordinary value. Higher-priority resource replacements
and edits continue to apply.

Use this same path convention for artwork in a running field. For example,
`localization/nl/effects/field/textures/emotes.ktx2` replaces the emote atlas
as soon as the player switches to Dutch. Keep the sprite layout intact.
The field keeps the models, animation bindings and effect recipes it loaded
on entry. Editing a recipe such as `/effects/emote_texture` in
`fields/settings.jsonc` changes the path used when the field is built.

You can also change an item's `/icon/image` and `/icon/rect` together if
the translated artwork uses a different layout. When changing field
overlays, keep the same number of texture slots and leave the same slots
empty. The running field still refers to those slot numbers. If the slot
layout changes, the game cancels the language switch and keeps the previous
settings.

### Add a dub in a mod

The two language settings can use different IDs. **Text Language** supplies
messages, artwork and subtitles. **Audio Language** supplies files under
`audio/`, FLAC recordings, and the sound, music and voice binding documents.
The loader uses the same relative paths and translation patch rules for both.

For credits, put translated lines and picture references in
`localization/nl/ui/credits/credits.jsonc`. To replace the recording for
Dutch audio, supply `localization/nl/ui/credits/credits.flac`. Keeping
`music.path` unchanged lets players combine the new recording with any
translation of the credits.

For example, define `localization/nl/language.jsonc` as above and replace a
recording at `localization/nl/audio/sounds/my-mod/line/voice.flac`. The
script still loads `audio/sounds/my-mod/line`. Selecting Dutch audio plays
the replacement with any text language. The original recording supplies
languages without an override. A partial dub can also translate `sound.jsonc`
to point at a different recording or replace a silent line.

To add a new voice selector with a Japanese dub, use a `VoiceBindings` patch
in `bindings/voices.patch.sym` to assign an unused number to the English sound.
Assign the same number to the Japanese sound in
`audio/speech/japanese/bindings.patch.sym`. For selectors already in
`audio/speech/english/bindings.jsonc`, the loader keeps
using that catalogue's sound key to pair the recordings. The bindings
and the two sounds can come from different mods in any order. The dub
takes effect as soon as both recordings and their bindings are present.

When a mod edits that sound key, the loader keeps track of which properties
changed. For example, if you change only `/sample_rate` and a later mod
removes the Japanese binding, the original recording plays at your new
rate. To undo the rate override with a diff on that translation, apply it
before removing the binding. An edit to the length of a silent line
only applies to recordings that use a silence clock. Replacing the whole
`sound.jsonc` file supplies a new original recording.

On Ossa Trail, Lloyd, Genis and Raine speak at once. English ships their
reply as a group recording. Steam supplies three separate Japanese takes
under `line-0129`, `line-0130` and `line-0132`. The importer keeps those
takes and mixes a group reply in the base library at
`audio/sounds/speech/japanese/sce-021-030/ossa-trail-reply/voice.flac`.
Replace that file to change the group reply.

At Triet Ruins, two Japanese voice slots contain silence. The
[importer](../crates/steam-importer/src/audio_streams.rs)
uses Sheena's matching Thoda Geyser recordings for her reply and
vow. Editing `sce-031-040/line-0192` or `sce-031-040/line-0200` under
`audio/sounds/speech/japanese/` changes both scenes. To replace just the
Triet Ruins takes, use a typed `VoiceBindings` patch in
`audio/speech/japanese/bindings.patch.sym` to point selectors `1114748`
and `1114749` to your own sounds.

Sheena's first English introduction in Luin is silent in Steam. The importer
changes only `/source` on line 480 to play the recording from line 481.
The override lives in
`localization/english/audio/sounds/speech/english/sce-031-040/line-0480/sound.jsonc`.
Redirecting the shared cue in `bindings/voices.patch.sym` would also play
481 for both Japanese lines. Keep the two English catalogue entries distinct
so the loader can pair each with its own Japanese take.

Some Japanese dialogue in Altamira has no matching recording in the
Steam files. Those cues keep their original silence and timing.

An audio-only mod appears in the audio selector. Include message tables,
translated properties or artwork to offer the same ID in the text selector.
For a dub that only adds [movie soundtracks](#movies), register the choice with
`{"label":"Nederlands","audio":true}` in the same language file.

## Menu text and synopsis

Steam stores English metadata at the ordinary owner path. Each translated
JSONC file at `localization/<language>/<owner path>` maps JSON Pointers to
the values that differ, including translated line wrapping and artwork sizes.
An empty pointer addresses a whole string document. Translated images follow
the same directory layout. Unchanged values and images come from the base.
The reader applies these differences before evaluating the next mod layer.

Menu passages are strings or lists of strings with color/button controls. Preserve
format placeholders such as `%d` and intentional line breaks or trailing spaces.
A passage starts white. Named colors select the editable menu palette. Button
controls such as `{"button":"a_pressed"}` select the current prompt glyph.
See [item captions](#item-rules-captions-and-equipment-eligibility) for
an example that works in the inventory and Collector's Book.

`game/menu/synopsis.jsonc` keeps story entries, months and world labels. Each entry
owns its heading, title and ordered `text` lines; `""` preserves a blank line.
Optional `updates` replace text for the selected event state. An explicit empty
update displays no lines; removing it restores the default text.

`game/menu/manual.jsonc` owns chapter/topic order, `learned_flag` unlocks and inline
text. `game/menu/rename.jsonc` owns reset names, command captions and an eight-row,
thirteen-cell keyboard. Spaces are real selectable cells. Reset spellings can
intentionally differ from ordinary character names.

Other menu owners are `game/menu/{presentation,grade-shop,world-map,crafting,
monster-book,figurines}.jsonc`. Book entries are independently named resources
under `monsters/` and `figurines/`; a figurine references its preview model.
Grade-shop order, exclusions, benefit rules and prices remain explicit.

## Menu and dialogue images

UI image references pair a file with authored coordinates:
`{"image":"ui/menu/icons.ktx2","size":[128,128]}`. Rectangles and draw sizes use
those coordinates, independently of physical image resolution. Named item and
recipe icons belong to their entries and may use independent images.

`ui/dialogue.jsonc` names the font, symbols, shading, five patterns, lined/plain
fill, cursor and selection behavior. `ui/menu.jsonc` owns named drawing roles,
window styles, backgrounds, palettes, sprite rectangles and number colors. A
number color can be one RGBA value or a top/bottom pair. Preserve role names and
rectangle order where a consumer selects them. A missing optional portrait does
not remove unrelated UI.

Each window can supply its own `cursor` and `cursor_trail_alpha`. The latter
defaults to 128 and controls the seven fading copies in menus and dialogue
choices. Steam uses 255. The horizontal and vertical offsets in `flourish_outset`
place the upper-left ornament outward from its corner. The offsets in
`right_flourish_inset` place the lower-right ornament inward from its corner.

The optional dialogue `layout` selects horizontal and vertical `scale`, the
`speaker_width` multiplier for name lettering and the `head_clearance` between
the pointer and the speaker. The defaults are unit scales and 12 units of
clearance. In the menu atlas, `sprites.item_category_size` overrides category
icons' drawn dimensions. The Steam menu draws 64×64 texels in a 24×24 slot.

`ui/battle/battle.jsonc` names character/command roles and HP/TP colors.
`ui/game-over/game-over.jsonc` owns the background size and load/title captions.
`ui/credits/credits.jsonc` contains text blocks, pixel gaps and images with draw
sizes. Text is centered unless `align` says otherwise. `line_spacing`,
`style.line_height`, image `offset_x`, scroll speed/height and final hold control
the presentation. Image blocks do not advance the text cursor. Keep trailing
spaces when preserving imported centering.

The optional `background` path selects a video behind the scrolling credits.
Steam supplies `ui/credits/background.m1v`. The montage occupies the left
side. Set `style.movie_column_x` to center the roll at a horizontal pixel
coordinate in the video. The roll uses the full height of the recording
and measures glyphs with the dialogue font’s proportional widths. Steam
uses 896 in a 1280 × 720 frame. Omit the setting for a 640 × 480 column
fitted into the right half of the video.
To replace it, use an [MPEG-1 video](#movies) and leave space on the right.
Keep the text in the credits document so it stays editable. The `music.path`
recording (`ui/credits/credits.flac` by default) controls playback time.
The last frame stays visible during the final fade.
Omit `background` for the centered, full-width layout on black
used by GameCube credits.

`ui/boot/sequence.jsonc` is an ordered logo sequence with explicit image sizes,
fade timing and optional skip thresholds. `ui/title/title.jsonc` owns artwork,
choice positions, selected images, title fields, music, menu cues and the
optional [second opening](#movies).

Logo clocks use presentation updates (60000/1001 per second). `fade_ticks`
defaults to 64 and must be positive; fade_out_at follows fade-in, and natural
duration is fade_out_at+fade_ticks. Optional skip_after permits earlier fade-out
after fade-in. An empty sequence skips logos. Title artwork is centered in the
640×480 UI canvas, with explicit top edges, drawing order and named choices;
selected_image is optional and belongs to a choice. Changing image resolution
alone does not change these coordinates.

## Bitmap fonts

`fonts/dialogue/font.jsonc` and `fonts/battle/font.jsonc` reference their adjacent
atlases. `width`, `height`, `line_height`, common `glyph_size` and `advance` define
pixel coordinates and spacing. Each `glyphs` entry names its characters and atlas
`position`; optional `size`/`advance` override the defaults. For example:

```json
{"characters":"、､","position":[1,157],"advance":9}
```

Characters can share one bitmap; a character may occur only once. An array of
character strings concatenates without inserting spaces. To separate one glyph,
remove it from its shared entry and add its own. Authored text requires glyphs
for the characters it uses. In a dialogue font, the Unicode replacement character
`U+FFFD` marks the fallback rectangle. If a language name uses a missing
character or one mapped to that rectangle, both language selectors show
the language ID. Give each missing letter a real glyph to display the name.
Other characters, such as halfwidth and fullwidth kana, can still share a glyph.

Player-entered character and strategy names keep their original spelling in
saves. If the current font lacks a letter, the game displays the replacement
glyph, `?` or a space, in that order of availability. Switching back to a
font with the letter restores it on screen. Include a replacement glyph when
you supply a font so players can see where a letter is missing.

Keep metrics and positions consistent when rearranging the atlas. You can
increase the resolution without changing its authored coordinate grid.

## Textures and palettes

KTX2 owns pixels, color space, compression and mip levels. Replace only that file
for a pure texture mod. The reader does not consult a lower layer's image to infer
layout, and there is no per-image registration or JSON resolution patch.

KTX2 textures can contain RGBA8 pixels or BC7 blocks. Partial edge blocks
keep the original image dimensions. On GPUs without BC support, or when the
base dimensions prevent direct block upload, the renderer expands BC7 to RGBA8.
Material sampling settings remain with the material. UI references and effect atlas pages keep authored
`size` coordinates separately from physical KTX2 dimensions. A 4× image retains
the same rectangles and draw size unless you deliberately edit that coordinate
system. Model materials use normalized UVs for their two-dimensional textures.

Ordered image banks may contain `null` unused slots. Preserve positions selected
by scripts/materials. A slot may be a path or an object with `images` and `sampler`;
shared bank settings use `{"sampler":{...},"entries":[...]}`. An entry's sampler
replaces the whole shared value, and `{}` explicitly selects that schema's
defaults. Physical image banks default to clamp/linear; ordinary model samplers
use repeat/linear. Check the owning document before changing defaults.

`wrap` selects repeat, mirror or clamp per axis. Minification may select a mipmap
filter; magnification is nearest or linear. LOD bias/min/max and edge behavior
are sampling metadata, not additional image content. Preserve existing palette
and sampler choices while repainting.

Some native repeating textures use `coordinate & (size - 1)`. For non-power-of-two
sizes the importer stores the expanded image that reproduces that addressing.
Its binding's rational `scale` records the UV adjustment already applied to the
mesh; animated offsets follow it. Do not undo that scale while replacing pixels.

Location captions, emotions, endings and overlays use ordinary image banks under
`ui/location-titles/`, `ui/emotions/`, `ui/ending/` and `effects/overlays/`.
A field's `overlays` binds native requests to their concrete documents. Palette
positions and independent image choices retain meaning even if two images match.

Current button prompts use `ui/controls/input-prompts.jsonc` and its KTX2 atlas,
including normal/pressed rectangles and an explicit coordinate `size`.
`ui/controls/gamecube.jsonc` preserves the original 32-slot request contract;
button slots resolve the current keymap/device, while the remaining ornaments
stay artwork. Do not infer the active input mapping from a historical filename.
See [input icon production](cooking.md#input-icons) for rebuilding that atlas.

## Models, materials and attachments

Shared field models have `models/field/<owner>/model.jsonc`. A field's `actors`
list selects full model keys, reusable groups or local declarations. A local
entry can override `hidden_geometry`; omission inherits the model default, `[]`
shows all geometry. Field-owned native selectors and `local_resources` preserve
contextual precedence over standalone native bindings. Editing one shared model
affects its real consumers; use another keyed model for a local variant.

Models contain ordered `parts`; equipment uses inline `parts`/`layers`, and enemy
artwork contains its model/attachments directly. Optional `shared` textures,
clips and secondary motion supply missing values within one model. A part's own
value replaces the complete shared value; an explicit empty list can clear it.
There is no implicit inheritance between different files.

Keep part/layer/resource order: native animation and attachment requests can
address those slots. Main body and outline remain distinct parts. An absent
animation uses bind pose; an absent attachment uses the root, and additive
blending is off unless selected. Empty textures/materials and resource slot zero
can be omitted according to the owning schema.

On field scenery, `reset_pose: true` starts each sample at the mesh's rest pose.
The base clip plays first. Higher slots replace only the transform channels
and visibility they key. Clearing a slot reveals the active layers beneath it.
Omit this setting to preserve the last pose of joints without a controller.

The GLB owns hierarchy, rest transforms and joint names for both rendering and
gameplay attachments. Preserve each gameplay node's `resonance_bone` custom
property and enable custom-property export in Blender. Node-array order may
change. Ordinary grouping nodes retain their transforms. If a joint is renamed,
update clips, attachment names and visibility references together. There is no
parallel JSON skeleton or rest-pose file.

In field scenes, each mesh inherits visibility from its own `resonance_bone`
and all ancestor joints. Hiding a joint through `hidden_geometry`, a script
or an animation hides the geometry beneath it while keeping the skeleton and
its transforms active. Showing the parent again preserves any child joints'
own visibility settings. Meshes without a joint in their hierarchy remain
unaffected.

Display meshes/animation retain their published Z-up local basis. Collision and
camera GLBs use their declared Y-up convention. Changing only a display root's
basis changes its relationship to gameplay attachments; coordinate conversion
must cover the model, rig, motions and bindings together.

Battle bodies may provide `attachment_nodes`, mapping gameplay slots to exact
GLB joint names. `independent_layers` selects components with their own rig and
clock. Ordinary outlines follow the primary part. Equipment documents under
`meshes/equipment/` declare inline parts, trails and UV behavior. An item's
category determines whether its optional `model` attaches as a weapon or shield.
Omit `model` for equipment without a visual attachment.

An outline draws the far side of an expanded shell. If its triangles have
the same winding as the body, use `"cull": "front"`. Steam's separate
equipment shells already face inward, so they use the default back-face
culling. Reversing them again covers the blade with translucent black.

A model part's `materials` groups GLB mesh indices. For example,
`{"meshes":[0,2,3],"color":{"texture":1}}` assigns one recipe to three meshes.
Every mesh needs exactly one assignment. Texture indices select that part's
palette. Defaults are vertex color, opaque blending, depth writes, back-face
culling and repeat/linear sampling. Lower `draw_order` values draw first.
The Steam importer orders scenery by the model's draw groups and keeps the
original mesh order within each group. This matters when a translucent
foreground layer writes depth and would otherwise hide the layer behind it.
Mesh indices used by scripts stay unchanged.

Use `"blend": true` for standard alpha blending. Use `"additive": true`
for a glow that adds the source colour weighted by its alpha and leaves
the background contribution intact. Additive blending takes precedence
when both flags are set. Steam imports preserve this distinction on
models such as the Eternal Sword and its glow.

Physical/dynamic geometry instead has grouped `draws`: each names `meshes`,
ordered `recipe` color operations and texture-stage bindings. Operations include
multiply/replace/decal/blend/add/subtract/default-view texture and vertex-color
multiplication. A missing recipe uses vertex colors; `"inherit"` explicitly
requires caller material state. `textures:"caller"` selects caller-supplied
images. A `node` names the controlling GLB joint, not another mesh index.
Unrendered empty draws retain their explicit order. Do not rewrite unresolved
complex operations into simpler ones merely because a renderer omits them.

Trails name two or three primary-part joints in ribbon order and choose a
material in `battle/trails.jsonc`, or an inline material. Repeated joints are
valid. Linear RGB `color`, pixel `rectangle`, additive blending and optional
texture/source slot control appearance. No texture produces a solid trail.
Removing the part's trail disables it; missing optional joints/images are
reported through the consumer's diagnostics policy.

Figurines and previews may intentionally reference an existing character's GLB
and images, while retaining their own pose, scale and visibility. Copy a shared
file and change that preview's reference for an independent edit.

Scene materials can set `alpha_cutoff` from 0 to 255. The default value of 1
discards fully transparent samples. A value of 129 keeps samples with alpha
above 128. The cutoff applies independently of blending and depth writes.

A party model's optional `weapon_prop` names an `equipment` key, a
`minimum_game_clears` threshold and a nonzero `one_in` denominator. At encounter
entry a qualifying costume has a one-in-N chance to use that equipment's
appearance. The choice uses cosmetic randomness and leaves inventory and combat
attributes unchanged.

## Animation and secondary motion

Clips are standard glTF 2.0 animation in GLB: one performance, unique readable
joint names, times in seconds, and STEP/LINEAR/CUBICSPLINE channels. Curves and
actual duration are not duplicated in JSON. Unmatched joints/components retain
the selected model's own rest values. A binding's `joints` map supplies exceptions:
`{"hips":"mo6-hips","cape":null}` routes one channel and leaves another joint
unanimated. Node order is irrelevant to name binding.

A `SceneClip` row binds `motion` to explicit `slots`, optional native `banks` and
`pose_chains`. Keep different slot sets separate. Preserve the first choice used
by automatic playback and avoid duplicated requests within a part. Actor-targeted
shared animation bindings live in `bindings/animation-targets.jsonc`; native bank
selectors live in `bindings/animations.jsonc`. Field `local_animations` keep their
own targets. Each binding applies to every listed part of every listed actor.
For example, a Steam field can use one motion for the body and its outline
with `"parts": [0, 1]`. To change just the outline, split the row into two
bindings with `[0]` and `[1]` and edit the motion for part 1. Shared bank rows
select model keys, parts, GLBs and optional joint maps.

The character in a bank name identifies its default model. A script can
play the same motion on a different character. In Iselia field 340, for
example, Colette uses Lloyd's A009 motion. Check the target model's own
binding when editing that performance.

Within one GLB, several joints can share a sampler for a constant pose.
If you edit the GLB directly, give a joint its own sampler and output
accessor before changing the value for that joint alone.

Party artwork under `battle/party/<character>/<costume>/party.jsonc` has animation
groups selecting `parts` and shared clip lists; one part can belong to at most
one group. Known roles use readable idle/walk/guard labels. Unconfirmed roles
retain numbered labels. Shared clips can remain with their actual shared owner.

Action `motions` use local names rather than allocating gameplay slots. Each
Motion selects `file`, optional joint exceptions and optional `reference:{file,
frame}`. Without reference it uses ordinary absolute channels. With a reference,
encounter preparation restores reference-relative translations/scales/rotations
against the selected rig, including a reference scale of zero. The Ghost Wolf
example documents its tested source/export workflow.

The [animation guide](motion-format.md#edit-in-blender) gives editor settings:
use 30 fps for ordinary native-frame editing, preserve fractional keys, export
one action and keep transform helpers. That guide's editor workflow applies to
the GLB selected by current JSONC owners. Ghost Wolf's source deliberately uses
its separately documented 120 fps setup; do not apply another source's rate to it.
Animation-only GLBs do not need `resonance_bone` properties; model exports do.

A part's `secondary_motion` names hair/cloth chains and ordered GLB joints. The
last joint is the terminal guide. Gravity/damping accept one value or a matching
per-joint list. Damping is signed velocity feedback; negative values reverse it.
`attraction` defaults to zero. Field/preview clips selecting a chain use its
`pose_attraction` (default 0.2); battle dynamics use normal attraction. Rotation
locks and collision-plane anchor/normal/offset/strength remain explicit.
Rename a chain and its `pose_chains` references together; rename joints in both
the chain and GLB bindings.

## Texture-coordinate motion

Scene and preview `texture_animations` select a texture and a compact `sequence`.
The selected animation clock supplies ticks; one UV unit spans the whole image.

| Segment | Meaning |
| --- | --- |
| `{"kind":"scroll","ticks":1000,"step":[0.001,0.001]}` | Add that UV step each tick; optional `origin` supplies the first offset. |
| `{"kind":"cycle","ticks":500,"turns":[2,-5]}` | Two horizontal and five reverse vertical turns, wrapping phase. |
| `{"kind":"atlas","grid":[1,8],"interval":20}` | Row-major cells, twenty ticks per cell. `interval` defaults to 1, `first` to 0, `frames` to the grid. |
| `{"kind":"hold","ticks":20,"offset":[0,0.5]}` | Hold an offset; omitted offset is zero. |
| `[u,v]` | One explicit tick. |

A sequence can be one segment or an ordered list. `delay_ticks` holds the first
value; `loop_from` selects the beginning of the repeat. Both default to zero;
looping from the last tick holds its final value. Expansion is limited to 36,000
ticks. Field bindings put actor/texture/clock outside `motion:{kind:"timeline",
sequence:...}`; cinematic entries keep their own clock with the sequence.

Equipment's smaller procedural UV controls use `scroll` with `step_milli_uv`,
optional `offset_milli_uv`, or `atlas` with `rows`, `ticks_per_frame` and optional
frame order. They apply to primary/independent layers, with texture slot zero by
default. Steps are thousandths of a repeat per simulation tick, in −1000…1000;
offsets lie strictly within one repeat. Periodic attachment effects retain their
separate `effect_every_ticks`. Skeletal motion stays in GLB.

## Music, effects and spoken sources

Music entries own a recording and an optional room preset:

```json
{
  "file":"audio/music/old-familiar-scent/music.flac",
  "reverb":{"coloration":0.8,"mix":0.7,"decay_seconds":3.6,"damping":0.6,"predelay_seconds":0.08}
}
```

Copy the referenced FLAC into a mod to replace the recording. A new Music resource
needs its own `music.jsonc` and an actual typed consumer. `bindings/music.jsonc`
only adapts existing native song requests. A missing `reverb` leaves the current
live effects preset unchanged. Imported music recordings already contain baked
reverb; a replacement FLAC may deliberately be dry. A selected preset changes the
live effects bus, not the recording samples.

Music accepts mono or stereo 16-bit FLAC at 8–192 kHz for up to one hour.
Declare the total frame count. To loop a song, set both `LOOPSTART` and
`LOOPEND` Vorbis comments in zero-based sample frames. The end is exclusive.
A stereo frame includes both channels. The introduction plays once, then the
loop repeats without a crossfade. Omit both tags to play the song once.
Already playing music retains its selected file handle.

A Sound owner uses one of two actual representations:

```json
{"kind":"effect","file":"audio/sounds/my-mod/chime/recipe.jsonc"}
```

```json
{"kind":"voice","source":"audio/sounds/my-mod/line/voice.flac"}
```

An effect's `file` can directly name a FLAC, or a `recipe.jsonc` containing `wave`,
`silence` or `synthesized` playback. Effects keep cue volume, pan, shared voice
allocation, slot replacement and reverb behavior. A recorded Voice source can
have `sample_rate` to override its playback clock; FLAC header rate still describes
its stored samples. Voice and effect roles are checked at their real consumers.
A synthesized effect can supply an action voice, but a consumer requiring an
original recorded stream cannot accept that role interchangeably.

A wave recipe exposes explicit cue behavior:

```json
{
  "kind":"wave",
  "audio":"audio/sounds/my-mod/chime/audio.flac",
  "loop":{"start_frame":12000,"end_frame":48000},
  "gain":1,
  "sends":[0,0],
  "release_ms":5
}
```

The recipe's loop end is **exclusive**.
Omitting `loop` plays once. `gain` defaults to 1, `sends` to zero and `release_ms`
to 5. Absent `reverbs` inherits the selected studio. Release controls stopping,
not loop boundaries. Replacing a programmed cue with a recording replaces its
whole audible result; keep synthesis when instrument evolution matters.

Set `start_centered` to `true` to play the wave at center pan even when the
caller requests a different starting position. This preserves both channels of
a stereo recording. Distance still affects volume, and later pan commands still
move the sound. The default is `false`. Steam sets this on linked bank entries
of type 0 or 2, including mono recordings.

The Steam importer writes the same loop range into the effect recipe and FLAC
tags. Embedded ADX loop points take precedence. If the effect bank requests
repetition and the recording has no loop points, the whole recording repeats.
Linked stereo companions inherit their partner's flag without starting a second
loop.

An optional `alternatives` list lets a wave vary on each play. The mixer tests
each entry in order with a fresh roll and plays the first success. If all tests
fail, it plays `audio`. The choice lasts through all loops of that play. For
example, this cue selects one of three recordings with roughly equal odds.

```json
{
  "kind":"wave",
  "audio":"audio/sounds/my-mod/chime/third.flac",
  "alternatives":[
    {"chance_percent":34,"audio":"audio/sounds/my-mod/chime/first.flac"},
    {"chance_percent":51,"audio":"audio/sounds/my-mod/chime/second.flac"}
  ]
}
```

Use up to 255 alternatives with integer chances from 1 through 99. All files
share the cue's starting pan, gain, sends, release, reverb and loop settings.
Loop points must fit every file. The combined limit is 16 million decoded
samples across all channels. The mixer uses its own random stream, independent
of gameplay.

Recorded speech uses mono/stereo PCM16 FLAC, with playback rates in 8–96 kHz.
Wave headers supply actual channel count, length and source rate. Replacing a
recording updates its duration at the next preparation. A silent voice is an
explicit source clock, without an empty FLAC:

```json
{"kind":"voice","source":{"silence":{"frames":64000,"sample_rate":32000,"channels":1}}}
```

An effect can instead use `{"kind":"silence","frames":320,"sample_rate":32000}`
in its recipe. Silent instruments retain explicit frame/rate metadata beside their
pitch/loop settings. Silence is timing content, not a placeholder to be dropped.

`audio/sounds/speech/battle/<speaker>/`, `speech/events/<scene>/`, `speech/skits/`
and `speech/world/` keep named source owners. Unidentified recordings stay
explicitly numbered. Reused native selectors can target the same named owner;
independent owners are not merged because their samples match.
`bindings/sounds.jsonc` and `bindings/voices.jsonc` retain distinct native domains.
The Steam importer also keeps both voice catalogues in
`audio/speech/english/bindings.jsonc` and `audio/speech/japanese/bindings.jsonc`.
The keys in `bindings/voices.jsonc` stay stable. For Japanese audio the
loader pairs entries by selector and supplies the corresponding Japanese
sound definition at each shared key. This also covers scripts that refer
to a sound directly. Dialogue timing uses the selected recording or silence
clock. Steam's English skits use silent clocks and its Japanese skits play
the recorded lines.
Steam battle actions and shared battle calls can use different selectors for the
same recording. For example, shared selector 995 plays Kratos's Guardian line
from Steam row 776. The importer assigns a separate selector to native row 995.
Changing an existing binding redirects calls that use its numeric selector.
Fields and the world load a replacement on first use, even when the original
preload list names the previous sound. The battle transition plays its cue
directly, so the scene prepares that replacement on entry. Calls that name a
resource by path keep playing that resource.

`audio/mix.jsonc` owns the `voice_gains` and `music_gains` curves, named reverb
presets and field/battle auxiliary-bus selections. Steam applies a different
volume curve to speech in battle, stored in `battle_voice_gains`. Omit that
curve to use `voice_gains` everywhere. Each curve requires 128 nondecreasing
values from 0 to 1.
Reverb coloration, mix and damping range
0–1; decay is 0.01–10 seconds and predelay 0–0.1 seconds. `audio/menu.jsonc`
selects named navigate/confirm/back/error Sound owners and optional acoustics.
An edit to a shared sound affects all references; change the menu reference to
make a menu-only variant. `audio/synthesis.jsonc` holds shared synthesis tables.

The optional `scene_mix` in `battle/audio.jsonc` applies during martial and spell
scene reservations. Steam sets `music_percent` to 75, `fade_ms` to 750 and
`other_voice_percent` to 50. Music fades to that percentage of the current
setting and back when the last reservation ends. Other actors' voices are
capped at the specified percentage, preserving quieter conversation levels.
Both percentages accept 0–100. Omitting `scene_mix` leaves all levels unchanged.

Field dialogue completion uses the prepared recording/program clock and actual
consumed audio frames. Skit `media.speed` scales recorded playback rates.
The default playback rate is 1.0.
Synthesized voices keep their program clock and reject a
recorded-rate override. Battle stream pause/replacement retains submitted PCM
and release tails. Do not replace explicit silence, clocks or repeated events
with estimated durations or trim audio without checking dialogue and battle use.

## Programmed effects

A synthesized `recipe.jsonc` contains `programs`, sample bindings and initial
`voices`. For example, `"voices":[{"group":1,"notes":[{"program":88}]}]` starts
program 88. The group participates in shared voice-allocation limits. Note
settings default to key 60, velocity 127, pan 64, priority 10 and maximum voices
255; channel defaults to zero.

Programs are instruction arrays or explicit shared program paths under
`audio/effects/programs/<name>/program.jsonc`. A shared program owns its
`instructions` and sample bindings; it does not include another shared program.
Each cue retains its own notes, groups and routing. Conflicting sample bindings
for one selected sample ID are errors. Give a copied program a distinct local
sample selector when it must use different pitch/loop/source settings.

Sample FLACs remain under their actual shared owner, including
`audio/effects/samples/`. Editing one changes every referencing recipe. Program
and sample numbers are local code selectors, not resource keys. Preserve loop
targets, instruction order, waits, release behavior and correlated random tests.
A missing wait duration is not an explicit zero.

| Setting | Unit or arithmetic |
| --- | --- |
| `milliseconds`, `wait_ms`, `period_ms`, ordinary envelope attack/decay/release | Milliseconds. |
| Beat waits, `duration_ticks` | 384 ticks per quarter note; effects begin at 120 BPM, and a beat wait samples tempo when issued. |
| `set_volume.factor` | Divide by 127; offsets use levels 0–127. |
| `fade_volume.factor` | Divide by 128. |
| `scale_volume.factor` | Integer `(volume >> 5) * factor >> 7`, not a percentage. |
| `select_control.scale` | Signed 16.16 gain, shift right 16, clamp −8192…8191, then add 8192. |
| Vibrato/pitch-envelope `depth_8` | Semitones divided by 256. Other pitch fields name cents, semitones or Hz. |
| `pitch_sweep.period` | 16 ms steps; total change is `step_hz * period`; zero disables it. |
| Ordinary envelope sustain | Linear 0–32767. |
| DLS sustain | Logarithmic 0–193, through the attenuation table. |
| DLS timecents/scales | Signed 16.16; seconds are `2^(timecents/1200)` after dividing by 65536. −2147483648 means immediate time or no scaling, according to the field. |
| Allocation `set_age`/`add_age` | Preference 0–65535/signed change, not elapsed time. The initial age is 60000 over 7500 ms. |
| `random_branch.minimum` | Random byte at least this value; probability `(256-minimum)/256`. |

## Movies

The opening uses selector `0` in `bindings/movies.jsonc` by default.
Set `alternate_opening` in `ui/title/title.jsonc` to a positive movie
selector to play that movie at startup. Both selectors must be bound.
Steam sets it to `13`. Requests for `0` through `play_movie_blocking` or
`ReplayMovie` then alternate between `0` and the configured selector,
starting with `0`. Playback resolves the current bindings on request. The
`movies` list in `field.jsonc` records the choices discovered at import.
Named requests and all other selectors play their own recording, including
aliases of either opening. Omit the setting for a single opening.

`movies/<name>/movie.jsonc` names the video in `file` and the soundtrack
in `audio`. Both paths start at the library root. For example, the opening uses

```json
{
  "file": "movies/opening/movie.m1v",
  "audio": "movies/opening/audio.flac"
}
```

To change one recording, put a file at the same path in your mod. To
change the Japanese dub of the story introduction, replace
`localization/japanese/movies/story-introduction/audio.flac`.
**Audio Language** selects the localized FLAC and falls back to the base
file when a translation is missing. The story introduction and Great Seed
awakening each share their recordings with their unsubtitled replays.

**Text Language** selects the optional frame-cued `subtitles`.
A cue without lines clears text. Nonempty lines retain explicit pixel positions.
For a 1280 × 720 canvas, give each line a `widescreen_glyph_size` in
pixels, such as `[30, 33]`. The renderer crops the glyphs with the dialogue
font’s proportional widths. Omit this property for the original 640 × 480
layout. Steam’s ending uses the timing table for the selected text language.

Export the video as an MPEG-1 elementary stream (`.m1v`, 8-bit YCbCr
4:2:0, up to 3840 × 2160) at a constant frame rate. The player reads
the rate from the sequence header. Export each soundtrack as stereo
16-bit FLAC at 8–96 kHz with the total sample count in the header.
Start both files at time zero and match their durations. If you change
the cut or frame rate, retime the subtitle cues and check each dub.
Playback speed at 4K depends on the CPU and storage.

## Battle visual effects

Native banks use real `effects.jsonc` supporting documents, including
`battle/effects/common/effects.jsonc`, `battle/effects/techniques/effects.jsonc`,
and selected enemy/scene/arena banks (enemy banks are under their `effects/`
subdirectory). Authored actions reference independently
keyed `battle/effects/<name>/effect.jsonc` resources, whose first program is the
root. These retain the same program/template/artwork format; the typed reference
selects the owner instead of allocating an original effect number.

`programs` is an ordered program list, `templates` names particles, and `artwork`
contains texture scopes and inline models. Empty native programs are intentional
no-ops that retain their request index. Rename a template and every birth using
it together; the common `stun-bird` name is also selected directly by gameplay.

Schedules use battle ticks. An instruction such as
`{"at":10,"repeat":20,"every":2,"kind":"spawn","particle":"additive-shell"}`
emits twenty births two ticks apart. Defaults are at zero, repeat once and every
zero (a same-tick burst). A group has `repeat`, `every` and `events` with relative
times. Expansion preserves document order for equal times and permits at most
65,536 events per program. `previous_spawn:1` selects the latest earlier birth;
sounds/notices do not count as births.

Particle defaults leave motion, fades and counts zero and optional controls
absent; depth testing is enabled. Blend is alpha/additive/subtractive. No lifetime
means no lifetime limit. Birth overrides distinguish absence from explicit zero:
`"velocity":[null,0,null]` keeps X/Z and clears Y. A fixed value is a number;
`{"min":1,"max":5,"step":2}` selects 1, 3 or 5. `random_draws` allocates shared
samples; range `draw` references them from zero. Negative draw indices reuse prior
samples, and repeated references preserve correlation. `reverse` preserves the
sample while reversing its range. Omitted draw varies independently.

Use `brighten_primary_only` to brighten the primary color while keeping the
secondary gradient endpoint fixed. A `square_band` builds four connected
strips. Motion events can set individual XYZ `angles` in degrees, with `null`
preserving the current axis, or add an `angles_add` vector once. Ongoing
rotation uses `angular_velocity`.

Artwork scopes include actor, actor-secondary, scene, arena and retained numbered
banks whose exact role is unknown. Texture/palette selectors are local to the
bank. Atlas images declare their coordinate sizes; replacing physical resolution
does not change rectangles. Without exceptional `palette_sets`, selectors follow
image order. Keep explicit unavailable slots (`null`), repeated image choices and
set positions: they are behavior, not deduplication opportunities.

Inline artwork models refer to GLBs/clips and KTX2 files under their actual owner.
A missing optional model can be diagnosed and omitted in normal mode; strict
mode rejects it. Containing document/rule errors are not silently replaced.

## Arte rules, actions and learning

`battle/artes/<name>/arte.jsonc` owns `rules`, optional `menu`, `text` and a typed
`action` key. The adjacent `action.jsonc` is a separate Action facet. Change
`rules.tp_cost`, learning conditions or captions at their real owner, rather than
editing a global technique catalogue. Owner suffixes distinguish genuinely
different native variants; equal display names do not imply equal rules.

`menu` keeps TP-percent display, category rank, event-only visibility, ordered
`forget_with`, field-use and elemental-base choices. Cost, level, element and
Unison eligibility come from gameplay rules. An absent element is non-elemental;
explicit elemental variants are separate entries. An automatic elemental swap
costs the base arte's TP. Selecting a learned variant directly costs its own TP.
Optional caption failures are handled independently from valid rules.

`characters/<name>/learning.jsonc` maps full arte paths to integer display orders,
for example `{"battle/artes/ghost-wolf": 260000}`. Level, route, parent and
grouped prerequisites remain on the referenced arte. Level-up learning and
explicit acquisition retain their normal triggers. `initial.techniques` applies
when a new game starts.

An Action has local `motions` and `execution`. Authored `martial` actions have
`duration`, `recovery`, optional `chain_at`, optional `pose_sequence` and ordered
`[tick,event]` pairs. Authored `spell` actions have cast/recovery/duration,
origin, optional chant/release poses, keyed projectiles/effects/sounds and timed
benefits. Ghost Wolf demonstrates martial traversal, contacts and local motion
names.

For Steam's built-in spells, `rules.casting.action` in the arte selects
a shared release or stored scene. The library stores shared projectile
and support parameters in `battle/projectiles.jsonc` (table version 2).
`resident_spells` and `support_spells` use spell action numbers. For example,
`support_spells.236` holds the First Aid timing, artwork and recovery shared by
Raine, Kratos and Zelos. Fire Ball's velocities and release times are under
`resident_spells.204.release`. Editing the shared release affects all its
casters. Field healing uses the arte's separate `menu.field_use` entry.

`battle/enemy-ai.jsonc` controls the distance for immediate engagement,
attacker limits by party size and difficulty, and the back-row roll.
Individual enemies keep their action weights, target choices, conditions
and special behavior in their own `enemy.jsonc`.

In `bindings/martial-attacks.jsonc`, a callback's `launches` are elapsed
battle ticks including the pose blends. A directed shot can supply a local
`offset` and a `heading` in degrees. For Grand Chariot, `secondary` selects
the burst after the crossing rays. Translated notice text is stored in the
language overlays, so changing the shared releases affects every language.
A martial attack's optional `seal` describes its stat change, drain,
recovery penalty or Cyclone capture. The attack timeline supplies the
trigger and launch times.

A martial `sound` event names a cue and its playback priority. For example,
`[17, {"sound":{"cue":"audio/sounds/effects/btl/effect-058","priority":1}}]`
plays an effect on tick 17. Ordinary attacks use priority 1. Steam's
Guardian Field and Falcon's Crest callbacks use 2. A `heal_other_allies`
event can set an RGB `tint` to flash on allies in range.

The Haste example uses `{"kind":"haste","percent":20,"updates":1800}`.
The percentage is a bonus. During an uninterrupted cast, 20 grants one extra
action tick every five battle updates and 150 grants three extra ticks every
two updates. Battle items use `duration` for the same lifetime. Reapplying
Haste replaces the active bonus and restarts its clock.

Timeline ages are gameplay updates. GLB pose frames and rates use animation units.
Ordinary native playback advances 0.5 clip frames per update. Hit-stop, action
speed, spell-slot, condition and cosmetic clocks retain their distinct rules.
For authored martial actions, `events`, `duration` and `chain_at` use absolute
gameplay ticks. Only `pose_sequence` adds earlier blend holds to its pose times.
An `after_previous` pose follows the previous clip's final sample. Changing that
clip can move the next pose while a contact scheduled for tick 12 still starts
at tick 12.
Events on the same tick run in listed order, followed by any sequence poses.

`traverse_target` captures its endpoint at entry, uses a positive duration and
clearance, and moves beginning on its scheduled tick. Events at start+duration
run after the pass. Pass-through collision overrides end with the action or
interruption. TP admission/payment, targeting, accuracy, damage, recovery and AI
remain normal gameplay. Native-only specialized callbacks cannot be enabled by
inventing new JSON fields; use the supported authored event and projectile types.

Preparation captures the complete selected action/effect/sound/projectile closure,
including actions that may be learned during battle. Playback does no loose-file
loading. A new definition alone does not establish support for a new simulation
algorithm. The seven example mods demonstrate supported acquisition and execution.

## Normal attacks and native martial recipes

Party profile `normal_attacks` maps all seven roles—neutral, rising, thrust, low,
finisher, aerial-slash and aerial-thrust—to Action keys, reach, continuation and
optional `chain_retry_at`. Replace that Action with an authored martial action to
create a keyed attack. Imported Actions explicitly select `native_normal` with
`original_character` and `role`; their retained decoder inputs live in
`bindings/normal-attacks.jsonc`.

Imported arte actions may instead select `native_recipe`; their recipes and
owner bindings remain in `bindings/martial-attacks.jsonc`. These files expose
native behavior at a declared adapter, not a registration space for new artes.
Preserve actual native variant identities and explicit unsupported reasons.
Each binding selects a member and variant for one arte and character.
Several bindings can select the same track. Editing a shared track changes
every use of it, including elemental versions that share their base motion.

The character's `special_guard` in `battle/profiles/<character>/profile.jsonc`
names the guard arte, sound and optional voice. Its `effect` selects a
program from the shared technique effect bank. For example, Genis and Raine
share the Force Field track but use different voices and effects.

For native attacks, `shots` describes a volley, sweep or rain. The launch
times stay in `launches`. A `contact_burst` needs a connected hit, and its
impact effect is independent of the projectile's birth effect. A single
hammer's `ice` and `toss` bindings point to separate tracks. The alternate
track owns its poses, sounds and launch timing.

On a native attack, `chain_at` is the earliest tick for a follow-up.
Below `chain_delay.minimum_proficiency`, the battle adds `chain_delay.ticks`
to that time. Proficiency increases by one every 50 uses up to level five.
For example, Sword Rain Alpha opens at tick 57, with a 27-tick delay
below level four (200 uses). Both times already include pose holds.

The optional `landing` supplies the pose and settling time for an aerial
attack. The dive's `airborne` and `elemental` bindings select existing tracks.
Each selected track owns its hit elements. An attack that only waits for
the floor before returning to idle can specify `finish_pose` directly.
Gravity changes belong in `events` on both party and Unison tracks.
The engine handles collision with the floor, rebound motion, chance rolls
and transitions between attacks. A melee contact can use `body_joint` to
resolve a named joint such as `shoulder-right` on the current costume.

An optional martial `presentation` track schedules events on the action clock.
For example, `[20,{"cutin":{"duration":44,"hold_ticks":50}}]` shows a portrait
for 44 ticks and pauses combat for 50 ticks. Both begin at action tick 20.
Omit `hold_ticks` to keep combat running. The optional `image` selects a
zero-based entry in the stored skill's `cutin.images` list and defaults to zero.
The optional `costume_images` map overrides that index by party costume key.
Tall artwork moves up the side opposite the caster. Enemy physical actions use
`skill_presentation` to schedule the same commands on their own action clock.
An explicit notice such as `[14,{"notice":{"text":"Angel Transformation","duration":120}}]`
replaces the usual opening arte name. A track can show several localized
notices, each with its own start tick and lifetime.
The other events include `skill_effect`, `stage_tint`, `camera`,
`equip_skill_weapon`, `weapon_visibility` and `restore_weapons`. A skill effect
can name a `bone` on the actor's model. Setting `skill_effects` to true uses the
stored skill scene for startup and contact effects. A pose marked
`after_previous` waits for its predecessor to finish, including rate changes.

Native melee contacts start weapon ribbons by default. Set `manual_trails`
to true to leave ribbon timing to explicit `trail` events. Editing
`presentation` leaves this choice unchanged.

An `action_scene` reserves new actions while existing combat work continues.
`party_protection` sets protection in ticks. Recovery, defeat or interruption
releases the reservation. `transition_protection` supplies protection on its own.
The projectile origin `actor_floor` places the origin on the battle floor at
the actor's horizontal position.

Grounded up/down/side continuations select rising/thrust/low; aerial down selects
aerial-thrust and other aerial input selects aerial-slash. Omitted continuation
ends a normal combo. `chain_at` absent is not tick zero. A retry must be at/after
chain age and within duration; autonomous actors visit authored ages once, while
manual input retains buffering. First neutral/thrust/low forward movement keeps
a faster existing approach; later links use their assigned values.

Poses use body clip names such as idle, guard, hurt, cast, cast-opening,
knocked-down and get-up, or an explicitly unresolved slot label. Pose defaults
are rate 0.5, blend four ticks, start zero, clip endpoint and no repeat. Explicit
zero rates/blends remain meaningful. Hit kind and power are required; ordinary
defaults include inherited element, guard pressure 1, hitstun 20, cooldown 30,
stun chance 1%, stagger 1 and recoil pattern 1. Projectile hit omission inherits
its recipe; explicit zero power is a real override. Reach remains `[maximum,minimum]`
in world units, while pose start/end remain animation-frame values.

## Party rules and battle profiles

`characters/<name>/character.jsonc` selects `battle/profiles/<name>`.
`profile.jsonc` owns that character's combat profile, standing capsule, default
strategy, seven normal actions, chant sequence, casting voices, contact/Over Limit
sounds and item-use offset. Capsule/offset values use world units. The standing
capsules are maintained Resonance envelopes, distinct from posed reception geometry.

The `profile.voices` object now selects Presea's `charge` and `charge_failed`,
Colette's `stunned` and Raine's `item_discovery` lines. Omitting a selection
silences that line. When updating a mod that replaces an entire profile, copy
the relevant keys from the new import to retain these voices.

The defender uses `arte_guard_break` when an arte breaks guard and `fifth_hit`
on the fifth ordinary hit received in a combo. The first ordinary hit at 50%
HP or less uses `half_hp` once per battle. Party profiles omit that line, so
the actor stays silent on that hit. The attacker's `attack_nullified` and
`weakness_exploited` reactions share one opportunity per battle. An enemy
can consume it even though only party members say these lines.

Colette's `alternate_interrupted_cast` has the same chance as `interrupted_cast`.
The pair in `alternate_enemy_defeated` splits half the requests equally, leaving
the other half for `enemy_defeated`. Omitting either alternate field keeps
the corresponding ordinary line for every request.

Steam party profiles also bind `item_for_ally` and `aid_received`. Giving a
restorative item to another character uses the first line and lets the recipient
answer with the second. Party-wide recovery items let the other active allies
answer. Profiles without `item_for_ally` keep the ordinary `item_use` line.
Direct healing spells and party-wide heals request `aid_received` from each
recipient except the caster. Recover and Dispel include the caster. Repeated
healing circles do not request responses.

The optional `healing_target_lost` line can play once during an automatic
healing cast if the chosen ally falls or becomes petrified. The caster waits
for an idle voice channel and gives a due incantation precedence.

Optional `finishers` in a character profile are checked in list order. A rule
names an `output` arte and a `trigger`. The `overlimit_cast` and
`overlimit_attack` triggers replace a learned `input` after the specified
number of prior `uses`. A `chance_cast` trigger rolls for a replacement
after the caster meets all thresholds in `required_uses`. For example,
Colette needs 50 uses each of Holy Song and Judgment. Her `one_in` value
of 16 gives Holy Song a 1 in 16 chance of becoming Holy Judgment.
The `buttons` trigger checks Attack, Technique and
Guard held together with Delay Spell released. Rules can require `event_flag`
or `minimum_story`. Each martial output is available once per battle and can
grant a separate `learn_on_victory` arte. The hidden output stays unlearned.
Rules with the same output must agree on the victory reward, including its
omission. Both `maximum_hp_percent` and `hp_below_percent` take values from 1 to
100. The maximum includes equality. The button threshold requires lower HP.

`battle/party/rules.jsonc` contains genuinely shared technique/target strategies,
companion positioning/normal selection, elemental contacts, entry settings,
death-response pairs and rescue captions. It does not contain all character
profiles. References to characters, artes and sounds are full typed keys.
The optional `weapon_contact_sounds` map pairs weapon item keys with effect sound
keys. On neutral, non-projectile hits the equipped weapon overrides the character's
default contact sound. Explicit and elemental sounds take precedence.

Default strategy has named target/techniques/position choices. Shared target
handlers are nearest, farthest, leader, spread, flying, casting, lowest_hp and
protect; keep all eight mapping entries. Technique policies include at-once,
keep-reserve, retain, save, do-not-use, moderation, heal and support. Position
policies include frontlines, dont-pursue, hold-position and ranged modes.

TP reserves use inclusive boundaries. Offensive reserve, healing threshold and
idle-normal reserve are separate. Buff admission compares the clamped −8…8
entry roster average-level advantage against `buff_max_level_advantage`, including
equality; deaths do not recompute it. Healing/cures remain independent. Hold
Position suppresses autonomous actions, while explicit commands retain their
admission. Default ranged posture and an explicitly selected ranged order can
have different technique-opening filters; committed combos keep their own rules.

Shared movement includes idle arrival distance, formation radius/occupancy and
approach timeout. Equality at the occupancy distance is clear; approaching and
returning actors do not obstruct the stationary occupancy test. Colette's normal
selection uses airborne target height, body gap, posture and HP thresholds;
changing reach or artwork alone does not redefine those rules. Arte
`capabilities.ai_target_scope` and summon classification control autonomous
selection separately from released effect area and explicit commands.

Profiles use named species and size. Size small/medium/large/huge reserves 0/1/2/3
100-unit positioning cells and affects existing recoil/framing behavior; it does
not scale artwork. Recoil weight normal/light/heavy/grounded selects hit response,
with grounded preventing launches. `battle/recoil.jsonc` owns impulse settings.
Traits such as initially known weakness/resistance seed combat information;
current discoveries and scans remain gameplay state.

Casting lives in optional `profile.casting`. Defaults include base 120 ticks,
cast-opening/cast clips, opening/release start frames 0/1, rates 0.5 and blends
four ticks. Explicit release start zero differs from omission. Optional ends use
the clip endpoint; repeat, chant-once/loop starts and recovery gestures are explicit. Spell schedules
still decide when those gestures execute. `casting_voices` uses full Sound keys
and Arte-key overrides. The chant starts when the cast has `chant_ticks` plus
20 battle ticks remaining. The clock runs at 60 Hz. Replacing a recording keeps
the authored timing.

An arte can enable `rules.casting.fallback_when_idle` (default `false`). When
`fallback_ticks` is shorter than `chant_ticks`, the caster can speak the
fallback line at `fallback_ticks` plus 20 ticks remaining. This lets a shortened
cast use a line that still fits. The mixer skips it if that actor is speaking or
has speech queued. A missing fallback disables this second request.

Other ordinary profile defaults include idle_variation 30, stagger_threshold 100,
stagger_ticks 60, guard_reduction 75, guard_pressure_limit 10 and armor zero.
An omitted death_motion uses ordinary defeat behavior. Party guard pressure still
uses current maximum HP. Retain explicit native overrides rather than deleting
them because another character uses the default.

Expression channels keep their list order, with at most four. Texture roles eyes
and mouth select each costume's appearance bindings; explicit numbers select
palette slots, including independent channels that share one image. `frames`
counts vertical atlas rows; idle/active/rescue default to zero. Optional blink
frames and exclusions control blinking; an empty exclusion list allows every
expression. Story eye commands still address their established channel.

Omitted shadow uses the standard footprint; explicit `null` disables it. Scale
and RGBA color override its appearance. GLB `shadow_bounds:false` excludes a joint
from footprint bounds; preserve that custom property while exporting. Head and
Over Limit anchors name actual GLB joints. Head offsets are actor-local and follow
body scale/heading. `target_anchor` can use head, center or an independent named
bone/offset. Renaming the model's joints requires updating these references.

## Enemy rules

`battle/enemies/<name>/enemy.jsonc` owns `monster`, required `rules`, optional
`artwork` and optional native effects-bank key. Rules include profiles, capsules,
action rows, targeting and presentation. A row's `execution` points to an Action;
new authored martial/spell actions use the same executable owners as party artes.
Native Enemy Actions explicitly select their original enemy/attack and use the
retained `battle/native-enemy-actions/<name>/actions.jsonc` input.

Native recipes may contain their local attacks, contacts and projectiles; retain
their actual local names/selectors and explicit unsupported reason. Keyed authored
projectiles instead live under `battle/projectiles/` and can be reused by several
actions. Changing a shared definition changes all references; copy and redirect
one reference for independence. Do not substitute a raw original number for a key.

Enemy artwork refers to shared preview/body media or inline attachments/variants.
Omitting artwork deliberately creates an enemy without a visible body. Once
selected, its model/body mesh, rig and attachment structure are required: errors
there fail in both normal and strict modes. Designated texture, motion, trail and
effect-model handlers can instead report and omit that optional media in normal
mode; strict mode rejects those failures. These local optional handlers do not
make the selected body or attachment structure optional. Statistics, texture and
weapon variants remain separate selections; unresolved native variants keep their
explicit identity.

## Battle arenas, formations and Unison

An Arena's `arena.jsonc` contains ordered named layers with inline models,
placement/lighting/fog and optional native effects. The first layer supplies the
attachment skeleton; other layers may name a `joint` in it. `foreground:true`
draws after combatants, preserving layer order. Animation rate defaults to half
a clip frame per battle update. Optional `minimum_alpha` and arena `fade_step`
(default 24 opacity units/update) control camera-obstruction fades. Neutral RGB
tint is 64, opaque alpha 255. Meshes/images remain ordinary referenced media.

A Formation entry names keyed enemies, counts and optional `[x,z]` positions in
actor order. Count repeats adjacent identical actors. Omitted positions use
normal placement. Reserves declare additional prepared enemy kinds without
spawning them. `statistics_variant`, `texture_variant` and `weapon_variant`
default independently to zero; hidden_name and escape_restricted default false.
Music, celebration, victory performance and entry voices default to enabled.
Set `victory_performance` to false to skip victory poses and speech while
keeping the normal result lineup.

An EncounterPool's `pool.jsonc` contains ordered choices with full Formation keys
and positive weights. Repeated choices and order affect which draw selects an
encounter; keep them. Native request tables point to these entries, but new keyed
formations/pools do not need consecutive numbers or a global pool registration.
The draw uses the sum of the weights. Steam imports store the effective number
of draws per choice out of 100. The first choice includes draw zero and the
last stops at draw 99, so native weights of 20, 25, 35, 30 become 21, 25, 35, 19.

Only the initiating field symbol supplies the optional `hunting` rule for
Presea's Hunter title. The default `"model"` tracks five consecutive victories
against the same field model with Presea in slot one and under player control.
Steam pool zero uses `"skip"`. Other Steam pools use `{"group":6}`, for example,
so different field models can contribute to one group. With Presea in slot one,
even on Auto, a win in a new group sets its repeat count to zero. Four more
wins qualify. The repeat count stops at five. The initial group is zero,
so it can qualify in four wins.
Unrelated battles and escapes leave this group and its count intact. Presea
must be under player control to receive the title.

`battle/unison.jsonc` owns character-keyed `members`, Arte-keyed `placements`,
ordered combinations and host settings. A member selects an Action opener,
contact interval and optional Sound voice. A placement supplies distance, altitude and
duration. Its arte key is also its recipe ingredient by default. Set `matches`
only when the arte counts as a different ingredient. The alias keeps its own
placement and timing. A member can select a learned offensive arte for Unison
when it targets an enemy, has a placement and lacks the `summon` flag.
Elemental variants use their base arte’s placement. An arte without a placement
remains usable in normal combat.

The host sets three intervals in battle ticks. When an arte would finish
after the current deadline, `entry_recovery` extends the deadline past its end.
An overlapping arte that finishes sooner leaves the deadline unchanged.
`prelude.duration` controls the joint pose before a combination, and
`combination_recovery` extends the combination's duration.

Each combination has a keyed scene, explicit participant count, alternative
ordered ingredient lists, duration and optional camera pitch/native provenance.
Recipes retain repeated ingredients and selection priority. Empty alternatives
disable that combination. Native opener/matching inputs remain explicit adapters
under `bindings/`; authored additions need no invented native identity.

A combination's optional `execution` describes two participant roles. Each
role maps character names to scene tracks in `phases`, specifies visibility
and placement, and can schedule `events` on its own track clock. Preparation
accounts for intervening pose blends. The optional `voices` list selects an
ordered pair of characters, a `speaker` index (0 or 1) and a sound. Omitting
`execution` keeps the family's usual choreography.

A scene's `effect_paths` list contains a `member` and `positions` for each
emitter. Each position is a finite XYZ anchor in scene space, sampled once
per tick from initialization. Each path has at most `duration + 1` samples.

Stored scenes keep duration, action tracks, projectiles, camera and spell settings
in `scene.jsonc`, with their selected effects. Capture dependencies before use;
changing a descriptor does not implement an unsupported native scene controller.

A scene's optional `recovery` schedules a benefit independently of its
attacks. Tick 0 in `recovery.ticks` is initialization, 61 ticks after
release. Tick 1 is the first active update. For example, Healing Stream
checks allies at ticks `[31,57,83,109,135]`. Each tick starts a window of
`recovery.duration` updates. The `targets` entry selects the recipients
and `benefit` contains the amounts, timers and any Lucky check. A
`scene_target` stays bound to the ally selected at initialization.
An `area` checks the current positions of allies on each update.
`startup_member` selects the opening effect. The optional `recipient`,
`placement` and `flash` control feedback on each affected actor.

For a stored attack, set `spell_recipe.kind` to `fixed_pattern`. The scene's
`duration` is the number of active updates. The opening transition takes 60
ticks. Initialization follows on tick 61 and active tick zero on tick 62.
The pattern's `origin` determines where and when to capture its anchor.
`startup_member` selects the initial visual, with zero meaning none.
`startup_deferred` defers its first update. The optional `policy` can track
the target along the ground or capture a recipient inside a radius.

Each entry in `contacts` selects a zero-based `projectile` row and an active
`tick`. The first collision check is one update later. Omit `hit_variant` for
the projectile's primary hit. The optional `effect_members` play on the
creation tick at the same local `offset`, rotated by `heading_offset` in
degrees and the scene heading. The `effects` list schedules independent
visuals, such as the warning markers before Holy Lance lands.

For example, the following contact pairs two local effects with one shot
and aims at a fixed height.

```json
{"tick":36,"projectile":1,"hit_variant":0,"aim":{"at_height":80.0},"effect_members":[2,4]}
```

The optional `velocity`, `height_offset` and `departure_animation` apply
only to that launch. A pattern's `contact_sound` is a sound key and priority
played at the caster for each creation. `resident_banks` uses the common
and technique effect banks in slots 0 and 1. `hide_primary_weapons` hides
the equipped weapons during the cast release.

A `prayer` recipe supplies a `gesture` in the same format as a battle action
pose, the active `tick` to start it, and an optional `sacrifice` sequence.
Ally benefits still come from the scene's independent `recovery` section.

A `summon` recipe uses its own arrival clock after the entry animation.
Tick zero initializes the summon. Tick one starts active updates.
Its `effects` and `contacts` specify the point and heading of each emission.
The point is `"world"` or an `arrival` offset in local coordinates. The
heading is `"caster"` for the live direction or a `captured` angle relative
to the initial heading. The inclusive `blessing_ticks` window and
`blessing_radius` determine which allies receive the `blessing`. The
`title`, `voices`, `sounds`, `entry_effect`, `entry_sound` and focus
settings belong to that same scene.

A fixed pattern can show the scene's `cutin` artwork using
`spell_recipe.cutin`. The portrait runs independently of targeting. Its
`tick`, optional `voices` list of `[tick, sound-key]` pairs and optional
`reveal` triple of `[tick, title, duration]` use the
active scene clock after the opening transition. Voice ticks must increase
and stay within the active scene. Set `enemy_speaker` to an enemy key to allow
that enemy to speak the lines. Independently, `"enemy_portrait":{"kind":"shared"}`
enables the same portrait and hold for enemy casters. With
`"enemy_portrait":{"kind":"alternate","except":"battle/enemies/zelos-wilder-0235"}`,
the named enemy uses the party image and other enemies use the second entry in
`cutin.images`. Omitting `enemy_portrait` limits the portrait and hold to party
casters. Holy Judgment opens with its placeholder caption. Its `reveal` shows
the localized title at tick 150 for 90 ticks. Divine Judgment uses
`"deferred_notice":[82,150]` to skip the opening caption and show the localized
arte name at active tick 82 for 150 ticks, for both party and enemy casters.
Use at most one of `reveal` and `deferred_notice`.

A stored spell can set `caster_protection` to `{"armor":60}` or
`{"transition":300}`. The former resists interruptions. The latter uses
the protection applied during transitions. Both start at initialization
and leave party actions available. An independent `spell_reservation`
clears queued party techniques and applies `party_protection` to eligible
allies of a party caster. Until the
active tick `release_at`, a party caster blocks other actors from starting
actions and an enemy caster blocks other enemies. Ending the spell early
releases the reservation. The protection timers continue independently.

A fixed pattern's `opponent_stop_at` starts an opponent freeze on the active
scene clock. Its `opponent_stop_ticks` count can continue after the scene ends.
Time Stop starts at tick 282 and lasts 300 gameplay updates.

The `event.jsonc` file for a battle event selects its actors and readable
scenario. The game prepares sounds and music named in the compiled script,
including edits from `.sym.patch` files. It also resolves constant numeric
selectors and inline voice cues through the active bindings. For example,
changing a `play_sound` argument in Vidarr’s opening scene to
`sound_id: "audio/sounds/my-mod/chime"` only requires the script edit and
the new sound. If the script computes a selector at runtime, list its
possible resources in the event’s `audio` section.

Each party character's `victory.jsonc` maps costumes and gameplay selectors
healthy-party/injured-leader/ordinary/rare/flawless to motion paths and named local
timelines. Rare remains the one-in-ten ordinary alternative; story-specific
selection rules still apply. Timelines retain event order and explicit zero rates.
`battle/victory/groups.jsonc` keeps group selection order, participant and
leader keys, and correlated random-bit gates. For an ordinary exchange, every
entry in `requirements.conditions` must pass. Affection ranks start at zero.
For example, the imported exchange 27 checks `rank_below` 1 for Colette and
`rank_at_least` 3 for Genis. Colette must rank first and Genis fourth or lower.
The other requirements control participant availability, story limits,
previously heard exchanges, tie handling and when to draw a random number.
A mod can change these by exchange ID without editing voice files.
See the [eight corrected exchanges](../crates/steam-importer/src/battle_rules_extra/groups.rs).

`battle/defense-system.jsonc` owns its named enemies, exact arm joints, deployment,
repair/revival timings, messages and camera/settings. Joint order follows formation
arms. The native controller still owns its lifecycle. `battle/recoil.jsonc` retains
explicit recoil selectors and named character recovery bonuses. Changing labels
or array order must not redirect native requests.

## Fields, settings and atmosphere

Start at `fields/<name>/field.jsonc`. It selects `script`, scene, actors, optional
collision, audio choices, movie keys and optional battle music. For
example, `fields/iselia-0332/field.jsonc` is the original village field. Its adjacent
files are independently editable supporting documents; follow their full paths.

`fields/settings.jsonc` owns shared sprites, colors, the flashback mask, mouth/blink cycles, contact
shadow, toon ramp, fluttering particles, save-point notices and atmosphere defaults.
A scene explicitly selects it and may override complete settings locally. Omitted
values inherit where that schema defines inheritance; `{}` can deliberately
disable a particle set. Shared defaults alone do not enable an atmosphere component.

Blink and mouth cycles use ordered `{frame,ticks}` entries, repeating after the
last. Existing battle events use the shared blink sequence unless locally
overridden.

Steam imports set `effects.particle_only_actor_blend` to `true`. In these fields,
`ActorProperty::Blend` controls emitted particles independently of the model.
For example, wings keep their additive pass even when a script changes how
their sparkles blend. Set the option to `false` or omit it to apply the actor
override to meshes as well.

When replacing a memory circle, keep the field's model binding for selector
`536870912`. This binding selects the save-point notices even if the new
model omits `native_resource`. The game applies the glow to the circle actor.
Other actors can use the same model with ordinary lighting and culling.

Translate `/save_point/tutorial`, `/save_point/unlock` and `/save_point/no_gem`
in `localization/<language>/fields/settings.jsonc`. A scene's own `save_point`
replaces all three notices. Translate that set in the scene's localization file.
Each notice needs nonempty text or controls and can contain up to 128 spans.
Use named colors, buttons, `\n` and `\f`. Scenario expressions are unavailable.

Scene environment enables snow, drifting, fire, wind, heat_haze and lights by
listing them. Local properties replace whole shared properties. Conditions include
setting_nonzero, actor_exists, rendering_enabled or explicit always. Render inputs
0–7 are live scalar settings; `{setting:7,offset:1}` reads and offsets one. The
symbol scenery identifies the primary scenery actor.

| Component | Editing semantics |
| --- | --- |
| Drifting | Interval/lifetime, spawn position+step×sampled count, velocity, billboard size, color and sprite. |
| Snow | Count, inclusive horizontal/fall-speed ranges, player-relative height, size, color, fog and sprite. |
| Fire | Position/size/sprite for the existing two-layer fire behavior. |
| Wind | First+step×independent axis sample; false condition retains the last force. |
| Heat haze | Sprite, scroll, rotation, scale and alpha. |
| Lights | Target, ambient/color/attenuation and actor-following lights; a missing actor clears its light. |

Field particle positions use the field's Z-up world coordinates. Distances are
world units; colors/alpha are byte components. Tick fields keep the field simulation
clock. Use the explicit media references for local artwork instead of copying
all common atlases.

## Field and actor collision

A field's optional collision GLB contains ordinary mesh objects with `role`
custom properties: ground for movement and lighting for character-light selection.
Actor collision uses floor and solid. No geometry JSON wrapper is involved.
Export Blender Custom Properties. Names can change, but role and optional integer
`order` retain semantic/query priority. Newly unordered objects follow existing
ones. Preserve triangle winding, particularly for solid/overlapping geometry.

Collision GLBs use standard glTF Y-up with ordinary object transforms applied;
actor geometry remains model-local. Ground/floor/solid may set ignore_characters,
ignore_enemies, ignore_blocks, no_block_support or sliding. Lighting uses `light`
0–31 instead of collision flags. Remaining unresolved script-visible bits stay
in integer `attributes`. Empty collision declarations may be omitted.

Scenery doors live on primary-model hinge nodes, with door_action push/pull,
local door_approach position and signed door_angle_degrees about local Z.
Parent transforms and scenery placement move the interaction. Preserve its
resonance_bone selection and export custom properties. Remove all three door
properties to remove the interaction; no parallel door list needs updating.

## Skit availability and names

Each `skits/<name>/skit.jsonc` owns title, readable script,
skip permission, notification, order/replay_order and media. No global skit
catalogue or portrait subdirectory registers it. `bindings/skits.jsonc` only
preserves original request selectors. Display titles and resource keys are separate.

Notifications select entry/exploration triggers; exploration checks free movement
periodically. Story ranges are inclusive; required party keys mean active formation,
not merely recruited. Locations can select a named Field, an explicit field set,
any field, overworld or one continent. Conditions can combine flags, viewed skits,
member/item/title ownership and bounded values such as story, level, time or
affinity rank. An affinity rank declares its cohort explicitly. Conditions use
stable keys rather than an alphabetical or contiguous native field range.

Ordering uses the entry's stable key with order; replay order is separate.
Notification eligibility does not override the script's skip/lifecycle constraints.
An omitted title displays none. Preserve deliberate silent media clocks and the
selected `media.speed`; media selection/preparation remains explicit.

## Skit portraits

`portraits/<character>/<pose>/portrait.jsonc` owns artwork, independently of skits.
The current imported owners use `kind:"states"`, coordinate `size`, an `initial`
state name and a map from state names to full KTX2 files. Authored creation uses
the first frame of an observed native creation timeline when available. For
Presea's neutral portrait this is `states/state-0005.ktx2`, with the eyes and
mouth in place. The `resting` file retains the original base before tile copies.
A pure artwork mod replaces those images; it need not change metadata or native
bindings. The state names preserve structural combinations without claiming that
a base crop alone expresses a particular emotion.

The supported `layered` representation instead names a base and image map with
coordinate sizes. Optional named tracks contain repeat and ordered frames with
`duration_ticks` and an optional action. A State action selects a whole state;
a Layer action draws an image at its tile-grid position. Its whole rectangle
must fit inside the portrait canvas. The action must match
the document representation. No action leaves the canvas unchanged. A nonrepeating
track holds its last frame; eyes/mouth/talking and explicit expression commands
retain their actual playback controls.

`bindings/portraits.jsonc`, `bindings/portrait-tracks.jsonc` and
`bindings/portrait-copies.jsonc` retain original image/recipe/copy requests. Native
cutouts remain a complete representation for arbitrary valid native copy calls;
full states override explicitly mapped structural states. Do not reinterpret a
native recipe selector as a different character's eyes/mouth based on a filename.

Native/layered tile copying uses an eight-pixel coordinate grid. Images combined
without decoding must have compatible texture formats and whole-number resolution
scales. Replace a layered portrait's base and patches consistently. Full-state
artwork is already assembled; repainting it does not require rediscovering seams
or rebuilding a scalar cutout metadata file.

## Character names, starting state and growth

`characters/<name>/character.jsonc` owns name, optional full_name formatting,
initial playable state, growth and references to battle/world appearances.
To localize a default name, translate `/name` in the character document.
A player's saved rename takes precedence over the default name. The script
command `native::set_character_name` also saves a name. It resolves the
message when the command runs, so changing languages later keeps that
spelling. Keep intentional font spellings such as the original LIoyd when
preserving imported text.

HP/TP stats use whole points; strength, defense, intelligence, evasion and accuracy
support tenths. Growth uses inclusive ranges or a fixed number. Omitted gains
are zero. A shared growth profile is a typed key under `growth-profiles/`, not an
implicit second character definition. Title growth adds separately; ordinary
growth still performs its usual random draws, including fixed gains.

Initial state includes title/costume keys, owned titles, stats, equipment, level,
luck, EXP, affinity, Over Limit, techniques, shortcuts, cooking mastery and EX
skills. Equipment slots are weapon/body/head/accessory1/accessory2/arm; shortcuts
are neutral/up/down/side. EX gem slots are physical 1–4, with level 5 meaning a Max
gem. Defaults are level 1, luck 50 and zero for the optional counters. These apply
on creation, not to an already saved party.

`game/party.jsonc` sets the experience thresholds, members, formation, leader,
chef, starting inventory and gald, recipes, starting field, position, heading
and New Game Plus start. The game uses those values directly. Save loading
still applies the party limits. List experience thresholds in ascending order
by level, starting at index zero.
The last playable level is the final index or 250, whichever is lower. The
original curve has a trailing entry at 251. Equal thresholds can grant multiple
levels at once. Each gained level rolls growth for all seven stats, including HP
and TP. If the current and next levels have the same threshold before battle
EXP is awarded, the HP and TP growth skills skip their extra maximum HP and TP
rolls for that battle.
Noishe can remain a named nonplayable character without invented battle state.

## Titles, costumes and awards

A Title entry owns its character, menu `order`, optional growth/costume, text and keyed awards.
The menu sorts titles by ascending `order` (zero when omitted), then by title key.
When several owned titles unlock the same costume, the first supplies its caption.
Growth is whole HP/TP points and tenths for other stats. Omitted bonuses are zero.
Awards carry `order` and a level, combo, equipment or battle condition. All equipment
requirements must match, while each requirement permits its listed items/slots.
Equipment checks use the recipient's items by default. Setting `check_leader`
to true checks the first non-Auto party member's items, falling back to the
first battle slot. Steam uses this for Gilgamesh. Zelos remains the recipient.
Each character receives level notices first, then combo notices. Equipment
and other battle notices share a single `order`. Several awards on a title
give alternative ways to unlock it. The game grants the title once.

For example, Zelos's Tetra Slash title has this entry in `awards`.

```json
{"battle":{"order":13,"kind":"battle","manual":true,"check":{"kind":"normal_chain","minimum":3}}}
```

A battle award's `check` selects the [condition and its parameters](../crates/content/src/titles/awards.rs).
An optional `formation` restricts the encounter. `party_composition` counts
the named characters in the active roster. `at_entry` requires the recipient
to be available at entry and at victory. `manual` requires player control.
Live conditions such as `normal_chain` check control when the event happens.
Result conditions check it at victory.

An optional integer `battle_priority` on a title makes it compete for one
battle award per character. The lowest value among newly eligible titles wins.
Titles without this setting still unlock independently. Steam imports use this
setting for encounter overrides, battle entry checks, combat achievements,
result checks and level awards, in that order. Equal priorities use the first
qualifying combat event, then the award order above. A reserve member can earn
one ranked level title. This setting has no effect on titles granted by scripts.

Ranked entry and combat checks require the recipient to be available both at
the check and at victory. A ranked combo counts hits on either side while the
recipient is available. Unranked combos use the party's best combo. Ranked
Boorish General counts successful shortcuts across the party. Ranked
Commander-in-Chief credits the preferred leader when each strategy order takes
effect. Both require player control at victory.

A Costume entry owns its character and optional battle/field/world appearance
keys. Omitted field and battle models use the character's `initial.costume`,
even when a new run starts in another outfit. Omitted world models use the
character's `world` model.

A title's costume must belong to that same character. Owning the title unlocks
the separate costume selector. Equipping a title leaves the selected costume
unchanged. Default restores the story-selected appearance. Original title and
costume selector bindings remain owner-qualified under `bindings/`.

## Item rules, captions and equipment eligibility

`items/<name>/item.jsonc` owns category, eligibility, stack limit, field/battle-use
rules, statistics, properties, price, optional model/icon and text. Changing a
caption does not change the key. A texture-only icon edit changes its KTX2 file;
changing layout uses the entry's image/size/rect.

Keep `text.name` a plain string. Both `text.description` and `text.details`
accept plain text or menu text with
inline controls. For example, `["Press ", {"button":"x_pressed"}, "\nto activate it."]`
shows the configured button icon and starts the next line below it.

Category selects inventory/equipment semantics. Eligibility uses full Character
keys or the explicit all choice; omission permits nobody to equip it. Eligibility
alone does not turn an unrelated category into equipment. Default stack limits
are one for key items and twenty otherwise, unless overridden. Stats such as
slash/thrust/defense/intelligence/accuracy/evasion/luck retain signed bonuses.

Field and battle usability are independent flags with separate actions. Recovery,
revival, cures, herbs, transformations and encounter-rate changes use their actual
supported action types. Use whole numbers for recovery percentages, herb
percentages and flat HP or TP gains. Other flat herb bonuses support tenths
of a point. `transforms_to` is another Item key. The battle effect
determines its recipients. Set `records_gel_use` for gel history and
`records_potion_use` for Potion King credit. A committed party use credits
the recipient, including each ally reached by party recovery. Enemy uses,
scans and battle-wide effects grant no Potion King credit. Optional
view/attention select the associated menu or prompt.

Items from any inventory tab can appear in battle when they have both
`battle_usable` and an explicit `battle_use` action. The battle inventory
groups items by category. Within a category it lists original items in their
native order, followed by added items in key order.
The same order breaks ties between equipment upgrades of equal strength.

Equipment properties own their behavior: attack element, resistances/immunities,
regeneration, TP changes, combo effects and supported conditional properties.
Description keys select independent `equipment-descriptions/` entries. Their text
and suppresses references control Status captions, not the gameplay effect.
Lists retain deliberate order/repeats.

`combo_damage` adds `per_hit` percent for each prior hit in the target's current
combo, up to `limit` percent. The rate is rounded to a hundredth of a percent.
The Momentum Ring's rate of 0.3 reaches its 15% limit on hit 51. Each hit uses
the largest bonus among equipped items. Unison attacks receive no combo bonus.

Echo Charm's `free_arte_chance` uses the highest equipped percentage. Each time
the wearer spends TP on an arte, a successful roll makes their next arte in
that battle free. A free arte consumes the benefit without another roll.

`price` is the base sale value. Shop purchase/sale multipliers and per-unit rounding
remain gameplay rules. An added item needs no consecutive native ID. Add actual
shop/reward/script acquisition separately, and do not reuse another item's icon,
model or native behavior because transient indices happen to coincide.

## Cooking recipes and ingredients

`cooking/recipes/<name>/recipe.jsonc` owns order, optional icon/text, effects,
ordered required ingredients and Character-keyed cooks. Ingredient references
are Item keys or explicit choices from `cooking/groups/<name>/group.jsonc`.
A group owns its display name/icon and ordered item list. Each required entry
consumes an item; repeated ingredients and group order are meaningful.

Each cook has stars, three recovery values for mastery 0–2/3–5/6–8, and ordered
extra ingredients. Recovery is independent of stars. Inclusive from_mastery and
through_mastery default to 0 and 8 and cover whole grades. Conditional extras
can change one ingredient at a mastery boundary without repeating all others.

`game/cooking.jsonc` owns shared labels/effect names, likes/dislikes, the bonus EX
skill and affinity owner. Starting mastery belongs to the character's initial
state; saves retain their mastery, chef and fullness while using current recipes.

## Shops, crafting, EX skills and foraging

Each `shops/<name>/shop.jsonc` owns its name, stock and visited-shop references.
The `stock` map pairs each full item path with its display order. To add or
reorder an offer in a patch, assign the returned map to the shop.

```rust
shop.stock = std::map::insert(shop.stock, "items/unison-force", 5000);
```

Distinct shops keep independent stock. A new shop needs a field, script or
location that uses it. Crafting recipes define the resulting item and positive
ingredient counts. Each vendor's `recipes` map pairs full crafting recipe paths
with display orders. A vendor can offer several recipes for the same result.
`game/menu/crafting.jsonc` supplies shared labels.

`ex-skills/<name>/skill.jsonc` owns text, tendency, activation and supported rules.
Technical/strike tendency is explicit; omitted tendency is compound. Activation
defaults constant. Repeated stat-bonus entries retain independent rounding.
A playable character's optional `ex` record lists the choices for each gem level
and the compound skills in menu order. A character without that record can be
browsed in the EX menu and cannot equip a gem. Shared labels and gem Item keys
live in `game/ex-skills.jsonc`. Compound recipes name the eligible characters
and required skills. Native discovery selectors resolve through character-local
bindings. Equipped and saved skills use resource keys.

`game/foraging.jsonc` selects ordered pools of Item keys for named Fields. Selection
remains two-stage: pool, then item; a single pool skips the first random draw.
Repeated choices affect weighting. A field belongs to at most one area, and an
omitted field has no foraging food. Preserve those stages when editing probability.

## Options and strategy

`game/options.jsonc` owns captions, editor labels, themes, Reset defaults and
confirmation prompts. Volumes range from 0 to 127. Message speed counts updates
per character, with zero showing text immediately. The plain, ornate and gold
window styles select named menu art and seven-color themes. Explicit reset
colors override the theme. Changing window style resets its colors and selects
window-fill. Installing a mod or opening Customize preserves saved preferences.
Reset uses the edited defaults.

Without `config.toml`, interactive play starts with the gameplay, sound,
control and window theme defaults from this document. The startup language
and graphics settings stay in effect until you change them in Customize.
A loaded save supplies its own arte learning choices while New Game uses
the library defaults.

To translate Customize, put overrides in
`localization/<language>/game/options.jsonc`. For example, a Dutch mod can
rename the controls row and editor heading together and translate the display
preview countdown.

```json
{
  "/options/controls/name": "Besturing",
  "/labels/keymap_record": "Instellen",
  "/labels/display_timeout": "Terug naar vorige instelling over %d s."
}
```

Keep `%d` for the seconds remaining in `display_timeout` and `%s` for the
active graphics backend in `backend_current`. The `action_*` labels describe
the actions shown beside the player's bindings and in technique combo conflicts.
Both editors use `keymap_back`. Higher-priority mods can
[patch these translations](#add-a-language-in-a-mod) with `options.jsonc.patch`.

Use `localization/<language>/ui/menu.jsonc` for pause, save slot, camera and
area retry captions. In `/labels/pause_continue`, put `%s` where the current
button icon belongs, for example `"Druk op %s om verder te gaan"`.
Status, costume and technique captions live in
`localization/<language>/game/menu/presentation.jsonc`. Keep one `%s` for the
action in `tech_combo_host` and `tech_combo_combat`. In `tech_combo_replace`,
keep `{arte}` and `{name}` once each, in whichever order the language needs.

The `controls` defaults assign each of the seven disc button names to a unique
action. Reset converts them to physical keyboard and controller bindings.
The player stores one complete keymap in `config.toml`. Prompt artwork
uses the current bindings and device. Resolution uses physical pixels (1–8192 per
axis); display mode is windowed/borderless/fullscreen. Resolution and AA choices
use Confirm-driven dropdowns; navigating highlights rather than applies. Display
mode uses left/right. Display previews require Keep, otherwise Revert/Cancel or
15 wall-clock seconds restores the previous state. Only confirmed settings save.

Backend choices are automatic/dx12/vulkan/metal, restricted to compatible
available adapters; backend changes take effect after restart. An environment
override remains visible. Anti-aliasing selects supported off/SMAA/MSAA/S2x modes
with the engine's fallback behavior. These are rendering preferences, not content
identity or a schema-compatibility mechanism. Confirmation strings can change
without redefining the engine's forgetting conditions.

`game/strategy.jsonc` defines the action, skill/magic and position choices,
captions, lanes, presets and rename keyboard. Fixed strategy selectors
identify simulation modes across saves. Character eligibility uses full keys.
A preset has defaults and per-character overrides.

Editing orders leaves the preset names in the current text language.
Renaming a preset saves that name alone. The Strategy menu and battle quick
orders display the same names. Reset restores the selected preset's current
orders and lets its caption follow the text language again. Older saves
stored all three names together. The game preserves each stored name until
you rename or reset that preset.

The keyboard has nine rows of ten non-control Unicode characters each.
Spaces are selectable cells.

## World terrain, encounters and locations

`world/world.jsonc` selects continent documents, movement, encounters, readable
scenario, audio and shared models. Each continent selects terrain cells by explicit
coordinates. A cell's `terrain.jsonc` owns parts/collision; its optional story
variant uses separate `alternate.jsonc` and media. Base and alternate remain
independently editable, even if some initial geometry matches.

The two `sky_fog_colors` RGB triples in `world/world.jsonc` follow the normal
and late-story models in `skies`. A world cinematic can set
`presentation.fog_color` to override the horizon color for its duration.
Each channel ranges from 0 to 255. Hiding the sky leaves terrain fog active.

World collision GLBs use standard Y-up, custom surface/order properties and static
triangles. Surfaces include barrier, grassland, road, wasteland, snowfield, desert,
forest, deep_forest, beach, water, bridge and pier. Land/water/barrier control
walking/shipping, while pier permits boarding. Barriers still affect flight/camera
clearance. Export Custom Properties, preserve winding/query priority and disable
collision animation. Overlapping water/land retains its ship-query behavior.

`world/encounters.jsonc` owns each world's region grid, terrain-to-pool groups,
arenas, story alternatives and ordered docks. The 24×18 grid uses 3200-unit cells,
eastward columns and southward rows. Region IDs remain local grid selectors;
group/arena values are full typed keys. A region can explicitly share another
region's direct group definition; preserve early/later story behavior. Surface
mapping can suppress encounters and Rheaird landing without changing collision.

Dock endpoints use `[east,south]` and optional height. Last nearby endpoint wins;
embarking can fall back to the first dock. Boarding requires pier, with the
existing land/sea search extents. An empty dock list disables transfers.

`world/locations/<name>/location.jsonc` owns world, order, position/radius, display
name, interaction, optional marker/model, field/native task behavior, rewards,
required character, guidepost, shops and entry overrides. Contact order sorts by
order/key; overlapping first-match behavior remains. Resource identity is the
key, not the list position. Map points use the same selected locations; map_listed
controls visibility and visit_alias is another Location key.

Positions use east/south map units. Omitted height follows terrain; explicit zero
is sea level. Active/disabled/blocked interaction is independent of marker visibility.
A marker is field_point, unmodeled or a Model key. Shops and story-dependent
shop_variants reference Shop keys; the last matching threshold wins. Its `global`
is a **word index** in saved script_globals, unlike dialogue state_i8/i16/i32 byte
offsets. Keep explicit native event selectors when editing original behavior.

An active location with a `reward_item` key offers one pickup. An optional
`required_character` key limits it to parties with that character in formation.
A full inventory leaves the pickup available. A successful pickup records the
location key and disables it on refresh. The world script can override these
defaults in `world::rules::refresh`.

To run a task on contact, set `"event": {"kind":"task","function":"camp::enter"}`
and put the handler in `scripts/camp.sym`. Set `"automatic": true` to skip the
entry prompt. The task receives the location key and the approach direction.

```sym
script field;
use game::world;
use game::audio;
asset CampTheme: audio::Music = "audio/music/camp";

pub task enter(location: world::Location, direction: i32) {
    audio::music(CampTheme);
}
```

World entry prepares the task modules alongside the original scenario and
loads their declared audio. For travel music, `scripts/world/rules.sym` can
keep returning `MusicId` or return `audio::Music` keys. For example, add
`use game::audio;` and `use game::native;` to the existing imports, declare
the track and replace the `music` function. Use `native::world::music` to keep
an original track for a particular mount or region.

```sym
asset ShipTheme: audio::Music = "audio/music/ship-theme";
pub fn music(mount: MountId, bank: MusicBankId) -> audio::Music {
    if mount == MountId::Ship {
        return ShipTheme;
    }
    if mount == MountId::Rheairds {
        return native::world::music(i32(MusicId::AviatorsRheaBird));
    }
    if bank == MusicBankId::TetheAlla {
        return native::world::music(i32(MusicId::WalkingOnTetheAlla));
    }
    return native::world::music(i32(MusicId::TheLandOfSylvarant));
}
```

A location's `entry_overrides` is an ordered list; the first rule with an omitted
or matching `direction` applies. Directions must be unique; omit direction only
for a single unconditional rule. Directions 0–7 are east, southeast, south,
southwest, west, northwest, north and northeast. Placement is a tagged object:
`{"kind":"fixed","position":[10000,20000,0]}` in east/south/height units,
`{"kind":"landmark_center","height":0}`, or
`{"kind":"perimeter","allow_disabled":false}`. Optional `mount` is foot,
noishe, ship or rheairds. Optional `heading` and `camera_yaw` are radians in
[0,2π), then use the movement document's native quantization. Omission retains
the ordinary return behavior rather than inventing a zero-angle override.

`world/movement.jsonc` owns speeds, camera distances/zoom and clearance. Camera
close/distant ranges distinguish foot/mounted. Optional location flight_floor
adds height over its footprint+margin; active_only defaults true. Independent
flight_zones add circular obstacles. Overlaps use maximum height and footprints
wrap at world seams. Height+clearance must fit maximum altitude. Ground/ship probe
extents require all four corners clear; overlapping land blocks ship travel.

A camera GLB must contain exactly one animation and the named nodes
`Camera position` and `Camera target`. It uses standard Y-up coordinates and
seconds: gameplay `[x,y,height]` becomes GLB `[x,height,-y]`. Ordinary parent
transforms contribute to the sampled trajectories. Export viewpoint rotation on
`Camera position` as well as translation to preserve authored camera roll; the
target has its separate trajectory. `bindings/cameras.jsonc` retains original
requests. Cinematic resources own world, camera, keyed actors, timed dialogue,
presentation overrides, completion
and optional next cinematic. Actor controller slots remain local scalar roles.
Audio order/repeats and scene gameplay clocks remain explicit; the camera GLB
clock is separate. Copy shared artwork only when making an independent use.

## Readable scenarios and authored entries

Installed original scenarios are readable `scenario.sym` with `script scenario;`.
The selected source is authoritative and compiled during preparation from the
same captured modules/standard definitions as the rest of the scene. There is no
runtime source/binary fallback. Replace the source or supply a
[unified diff](#editing-a-script-with-a-unified-diff). See
[resource arguments](symphonia-script.md#resource-arguments-in-scenarios) for
using named resources in these scripts.

The existing tools can inspect/export original binary data outside the library:

```sh
cargo run -p symphonia-script-tools -- scenario decompile original.ssb work/scenario.sym --assets local/steam-assets
cargo run -p symphonia-script-tools -- scenario compile work/scenario.sym work/edited.ssb --assets local/steam-assets
```

Lossless disassemble/assemble commands remain useful for binary instruction
inspection. Their raw headers/registry/auxiliary layouts are explicit; changing
instruction sizes still requires keeping layout values consistent. An unchanged
readable decompile/compile preserves native bytes, widths and registry ordering.
Exporting an .ssb does not make it the installed resource: current entries select
.sym. Keep source-platform diagnostics and binary working files outside the library.

Optional Field `entry` binds an ordinary module/task with typed arguments.
`on:"arrival"` runs after arriving from another field; `on:"entry"` also runs
after restoring a save. Both wait until presentation is ready and player control
begins, retain foreground ownership while active and prevent saving while queued
or running. Modules and std imports come from the same captured namespace.
Use the [field-entry example](symphonia-script.md#running-authored-field-entries).
Model/world hosts retain their own APIs and execution restrictions.

## Checking an edit

For existing gameplay scripts in the selected base or mod directory, save
the source and re-enter the owning scene. The next preparation recompiles
the program and its imports. Active scenes retain their selected bytes and
stream handles. Restart to change the mod order, add paths
or apply metadata edits, including asset patches and overlays. A successful parse is not proof of valid image composition, rig binding,
clock alignment or executable native behavior. Normal diagnostics can omit
supported optional artwork/text failures; strict diagnostics exposes them as errors.
Required gameplay and final-reference errors remain direct failures.

Use the existing focused source, native fixture and installed rendering/audio
checks appropriate to the domain. Preserve their assertions and comparison
thresholds. The shipped example_mods gate checks all seven examples individually
and together through acquisition, battle and save keys. The [cooking guide](cooking.md)
explains fresh imports; the [quick start](editable-content.md#checking-an-edit)
links the normal authoring tools. No export/resolve/build command is needed to
make an ordinary filesystem edit visible after restart.

## Defaults and shared geometry

Omit only values whose actual schema default has the intended meaning. An empty
native effect program retains its request slot; an empty behavior object can
enable default behavior. Explicit zero colors, palette choices, rates and timing
are real values. Empty overrides may clear inherited settings. Do not strip them
indiscriminately to make a document shorter.

Within one model/equipment/effect owner, parts can explicitly share a GLB or image
while keeping separate placement, material, animation and attachment settings.
That edit reaches every reference. Copy the file and redirect a consumer for
independence. Neither equal bytes nor a previous cook chooses another resource's
owner; base/alternate terrain and unrelated owners remain independent.
