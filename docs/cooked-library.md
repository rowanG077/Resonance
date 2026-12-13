# Editing the asset library

The current library format is **142**. Its root `content.jsonc` identifies
`"game":"tales-of-symphonia"` and `"version":142`. Keep the generated base separate
from your mods: a full cook replaces its output. Older layouts require a fresh
cook; changing the descriptor number does not convert their files.

Use an editor and the filesystem to find, copy and change resources. Entry documents
are real JSONC files, not resolved views of hidden scalar files. Related media stay
with their owner; explicit references express intentional sharing. The repository's
[quick start](editable-content.md) demonstrates one edit and the seven example mods.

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
| Fields and their supporting files | `fields/<name>/field.jsonc`, with referenced `scene.jsonc`, `actors.jsonc`, `messages.jsonc`, `scenario.sym` and collision GLB |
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

A mod is a regular directory or ZIP containing library-relative files, without a
`content.jsonc`. Directory mods are convenient while editing. ZIP paths name the
same root files directly. Symbolic links and nonregular content are rejected;
use copied files/directories. Hidden editor state is ignored.

Pass explicit mods in order:

```sh
resonance --assets /path/to/library --mod /path/to/translation --mod /path/to/balance
```

Automatic mods come from `local/mods`, or `--mods-directory PATH`. Their names
must be `NNNNNN-name` or `NNNNNN-name.zip`: exactly six priority digits, a hyphen
and a nonempty name. They sort by full name; explicit `--mod` layers follow in
command-line order. `--no-default-mods` disables automatic discovery.

For each layer, Resonance applies full documents/media, then adjacent document
patches, then its optional root `overlay.sym`. A full document intentionally
replaces that document; media use the last selected file. Distinct resource
entries coexist. A patch transforms the inherited value and preserves fields it
does not change. A layer cannot supply both a full document and its patch.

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
metadata definitions. Use `assets::Learning`, `assets::BattleProfile`,
`assets::Messages` or the other registered document type for that target. Values
have copy semantics; changing a copy cannot mutate earlier layers. Collection
operations return new values and must be assigned.

A root `overlay.sym` uses `patch(original: Library) -> Library`. It can coordinate
resources and references, including additions or removals through typed maps.
For example, the shipped Momentum Ring overlay changes its item's icon using a
base item and inserts a `Shop::Stock` contribution into `library.shops`. Root maps
such as `items`, `characters`, `actions` and `learning` contain typed values;
binary media remain ordinary files outside script execution.

Removing a resource also requires updating consumers that still reference it.
Final cross-resource validation happens after all enabled layers, so independent
additions can refer to one another. No automatic conflict repair runs. Ordered
contributions carry `order` and sort by `(order, key)`; timelines, repeated
weighted choices, ingredients and other meaningful lists retain their sequence.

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
cannot redirect a saved item or location. Required missing content fails by key;
installing a replacement mod does not allocate a substitute. New-game defaults
apply only at creation. Installing a learning contribution does not grant an arte
merely because a loaded party already exceeds its required level.

Saves have their own explicit version. Current-format asset edits do not require
a content fingerprint or whole-library compatibility scan. Unsupported save
versions require a new game; changing a version number is not migration. Preview,
load and resave use the current admitted keys and gameplay validation.

## Dialogue text and controls

A field's `messages` reference selects one ordered `messages.jsonc` list. Preserve
positions, including empty strings, because original message requests select list
indices. Replace the complete list for a full translation, or patch an inherited
`assets::Messages` value to change selected entries. There is no file per message.
A required messages path must name a real table; a consumer without dialogue may
omit its optional reference.

A message is a string or an ordered list of strings and controls. `\n` starts a
line and `\f` starts a page. Ordinary punctuation is literal text. For example:

```json
["Welcome to Iselia!", [{"actor_name":"colette"}, ", wait!"], ""]
```

| Control | Meaning |
| --- | --- |
| `actor_name` | Current saved character/actor name; original controls retain their native selector form. |
| `item_name`, `title_name`, `technique_name` | Corresponding localized label; preserve the existing expression/selector contract when editing original messages. |
| `number` | Literal or calculated integer value. |
| `color` | `white`, `blue`, `red`, `purple`, `green`, `cyan`, `yellow` or `flashing`. |
| `delay` | Updates per revealed character; zero is immediate, −1 restores the player's setting. |
| `voice` | Original voice selector, or `"stop"`; it crosses the explicit voice bindings. |
| `number_input` | Editable digit count, 1–10. |

Expressions such as `{"number":{"add":[{"state_i32":2064},1]}}` retain the scenario
interpreter's arithmetic. `state_i8`, `state_i16` and `state_i32` use byte offsets
in scenario state. Indexed references, comparisons, bitwise operations and
assignments keep their ordered operands. `evaluate` executes without printing.
These are retained native message expressions, not the asset patch interface.
Unsupported original service calls report their named function and arguments.
For new authored dialogue, use the checked message templates and typed
substitutions in the [language guide](symphonia-script.md#message-templates).

## Menu text and synopsis

Menu passages are strings or lists of strings with color/button controls. Preserve
format placeholders such as `%d` and intentional line breaks or trailing spaces.
A passage starts white. Named colors select the editable menu palette; button
controls such as `{"button":"a_pressed"}` select the current prompt glyph.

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

`ui/battle/battle.jsonc` names character/command roles and HP/TP colors.
`ui/game-over/game-over.jsonc` owns the background size and load/title captions.
`ui/credits/credits.jsonc` contains text blocks, pixel gaps and images with draw
sizes; ordinary text is centered unless `align` says otherwise. `line_spacing`,
`style.line_height`, image `offset_x`, scroll speed/height and final hold control
the presentation. Image blocks do not advance the text cursor. Keep trailing
spaces when preserving imported centering.

`ui/boot/sequence.jsonc` is an ordered logo sequence with explicit image sizes,
fade timing and optional skip thresholds. `ui/title/title.jsonc` owns artwork,
choice positions, selected images, title fields, music and menu cues. Follow these
references rather than assuming a shared atlas entry or numeric screen slot.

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
remove it from its shared entry and add its own. A fallback covers only explicitly
listed characters. Added text still needs actual font coverage. Keep metrics and
positions consistent when rearranging the atlas; higher-resolution pixels alone
do not require changing its authored coordinate grid.

## Textures and palettes

KTX2 owns pixels, color space, compression and mip levels. Replace only that file
for a pure texture mod. The reader does not consult a lower layer's image to infer
layout, and there is no per-image registration or JSON resolution patch.

The importer stores each authored mip in BC7. Partial edge blocks keep the
original image dimensions. On GPUs without BC support, or when the base dimensions
prevent direct block upload, the renderer expands the stored pixels to RGBA8.
Material sampling settings
remain with the material. UI references and effect atlas pages keep authored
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

The GLB owns hierarchy, rest transforms and joint names for both rendering and
gameplay attachments. Preserve each gameplay node's `resonance_bone` custom
property and enable custom-property export in Blender. Node-array order may
change. Ordinary grouping nodes retain their transforms. If a joint is renamed,
update clips, attachment names and visibility references together. There is no
parallel JSON skeleton or rest-pose file.

Geometry visibility binds a mesh to its nearest ancestor with `resonance_bone`,
or to itself if it has that property. Hiding that joint's geometry keeps its
transform and skeletal descendants active. `hidden_geometry` names those GLB
joints. Unparented meshes have no joint visibility binding.

Display meshes/animation retain their published Z-up local basis. Collision and
camera GLBs use their declared Y-up convention. Changing only a display root's
basis changes its relationship to gameplay attachments; coordinate conversion
must cover the model, rig, motions and bindings together.

Battle bodies may provide `attachment_nodes`, mapping gameplay slots to exact
GLB joint names. `independent_layers` selects components with their own rig and
clock; ordinary outlines follow the primary part. Equipment documents under
`meshes/equipment/` declare weapon/shield `kind`, inline parts, trails and UV
behavior. An item's optional `model` selects that EquipmentModel key; omitting it
means no visual attachment, without a placeholder model or native-ID allocation.

A model part's `materials` groups GLB mesh indices. For example,
`{"meshes":[0,2,3],"color":{"texture":1}}` assigns one recipe to three meshes.
Every mesh needs exactly one assignment. Texture indices select that part's
palette. Defaults are vertex color, opaque blending, depth writes, back-face
culling and repeat/linear sampling. Existing `draw_order` values preserve draw
priority; lower values draw first. `multiply` and captured-scene images retain
their explicit meanings.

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
own targets. Shared bank rows select actual model keys, parts, GLBs and optional
joint maps, not a second curve format.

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

`audio/mix.jsonc` owns the 128-entry dialogue gain curve, named reverb presets and
field/battle auxiliary-bus selections. Reverb coloration, mix and damping range
0–1; decay is 0.01–10 seconds and predelay 0–0.1 seconds. `audio/menu.jsonc`
selects named navigate/confirm/back/error Sound owners and optional acoustics.
An edit to a shared sound affects all references; change the menu reference to
make a menu-only variant. `audio/synthesis.jsonc` holds shared synthesis tables.

Field dialogue completion uses the prepared recording/program clock and actual
consumed audio frames. Skit `media.speed` scales recorded playback rates; imported
skits use 1.000875. Synthesized voices keep their program clock and reject a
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

`movies/<name>/movie.jsonc` selects `file` and optional frame-cued `subtitles`.
A subtitle cue without lines clears text. Nonempty lines retain explicit pixel
positions. The importer copies each original H4M once. To replace a movie, put
an MKV in your mod and change the `file` reference to its library-relative path.
Playback selects the first audio track in either format.

Use one Motion JPEG track with full-range 8-bit YCbCr frames up to 3840×2160
and stereo FLAC audio at 8–96 kHz. Disable Matroska lacing so each video
frame and audio packet has its own timestamp. Keep the first presentation at time zero,
the default frame duration between 10 and 100 ms, and the audio and video
lengths within 100 ms of each other. Movies can have up to 100,000 frames
and last up to one hour. Playback speed at 4K depends on the CPU and storage.

Keep a constant frame rate for the story introduction or retime its subtitle cues.

This FFmpeg example keeps the first soundtrack and exports a replacement movie.

```sh
ffmpeg -i replacement.mp4 -map 0:v:0 -map 0:a:0 -c:v mjpeg -q:v 3 \
  -pix_fmt yuvj420p -c:a flac -sample_fmt s16 -ac 2 replacement.mkv
```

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
explicit elemental variants are separate entries. Optional caption failures are
handled independently from valid rules.

`characters/<name>/learning.jsonc` is a map of stable contribution names to
`{arte:<full key>,order:<integer>}`. Patch this map to add a learnable arte without
replacing other contributions. Level/route/parent/grouped prerequisites remain
rules on the referenced arte. Level-up learning and explicit acquisition retain
their normal triggers; `initial.techniques` is a new-game choice, not a load hook.

An Action has local `motions` and `execution`. Authored `martial` actions have
`duration`, `recovery`, optional `chain_at`, optional `pose_sequence` and ordered
`[tick,event]` pairs. Authored `spell` actions have cast/recovery/duration,
origin, optional chant/release poses, keyed projectiles/effects/sounds and timed
benefits. Haste demonstrates the spell path; Ghost Wolf demonstrates martial
traversal, contacts and local motion names.

Timeline ages are gameplay updates. GLB pose frames/rates are animation units;
ordinary native playback advances 0.5 clip frames per update. Hit-stop, action
speed, spell-slot, condition and cosmetic clocks retain their distinct rules.
Equal-time events retain order. Pose sequences account for authored blend holds;
absolute event ages do not silently move when the clip changes.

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

`battle/party/rules.jsonc` contains genuinely shared technique/target strategies,
companion positioning/normal selection, elemental contacts, entry settings,
death-response pairs and rescue captions. It does not contain all character
profiles. References to characters, artes and sounds are full typed keys.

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
and Arte-key overrides. Preserve chant/fallback ticks and explicit disabled
choices; selecting another recording does not erase those clock semantics.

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
Music, celebration and entry voices default enabled.

An EncounterPool's `pool.jsonc` contains ordered choices with full Formation keys
and positive weights. Repeated choices and order affect which draw selects an
encounter; keep them. Native request tables point to these entries, but new keyed
formations/pools do not need consecutive numbers or a global pool registration.

`battle/unison.jsonc` owns character-keyed `members`, Arte-keyed `placements`,
ordered combinations and host settings. A member selects an Action opener,
contact interval and optional Sound voice. A placement selects `matches` (another
Arte key), distance, altitude and duration; matching identity is separate from
placement. Split/edit one placement without changing its match key when existing
combination recipes should still recognize it.

Each combination has a keyed scene, explicit participant count, alternative
ordered ingredient lists, duration and optional camera pitch/native provenance.
Recipes retain repeated ingredients and selection priority. Empty alternatives
disable that combination. Native opener/matching inputs remain explicit adapters
under `bindings/`; authored additions need no invented native identity.

Stored scenes keep duration, action tracks, projectiles, camera and spell settings
in `scene.jsonc`, with their selected effects. Capture dependencies before use;
changing a descriptor does not implement an unsupported native scene controller.
Battle event `event.jsonc` selects its actors, readable scenario and optional text.

Each party character's `victory.jsonc` maps costumes and gameplay selectors
healthy-party/injured-leader/ordinary/rare/flawless to motion paths and named local
timelines. Rare remains the one-in-ten ordinary alternative; story-specific
selection rules still apply. Timelines retain event order and explicit zero rates.
`battle/victory/groups.jsonc` keeps group selection order, participant/leader keys,
conditions and correlated random-bit gates: set/clear bits are not interchangeable
with a nominal independent percentage.

`battle/defense-system.jsonc` owns its named enemies, exact arm joints, deployment,
repair/revival timings, messages and camera/settings. Joint order follows formation
arms. The native controller still owns its lifecycle. `battle/recoil.jsonc` retains
explicit recoil selectors and named character recovery bonuses. Changing labels
or array order must not redirect native requests.

## Shared field settings

`fields/settings.json` owns common field effects, sprite colors, mouth and blink
cycles, contact shadows, the toon-lighting ramp, fluttering particles and save-point
messages. A field's `scene.json` selects it with `"settings": "fields/settings.json"`.
Edit this shared document once to change all fields that use the setting.

`effects.sprites` uses named drawing roles, such as `smoke`, `station-halo`,
`electric-spark` and `lightning-bolt`. Edit each role's texture, UV rectangle and
playback settings directly. These role names are fixed; no numeric sprite lookup
or separate recipe files are needed.

`blink` and `effects.mouth_cycle` use timed atlas frames, for example:

```json
"blink": [
  {"frame": 0, "ticks": 4},
  {"frame": 1, "ticks": 4},
  {"frame": 2, "ticks": 4},
  {"frame": 0, "ticks": 121}
]
```

Timing uses 60 ticks per second and repeats after the last entry. Battle events
inherit this same blink sequence; an event's inline `blink` array overrides it.
Event and actor documents use the library version in `content.json`.

A scene can override `blink`, `contact_shadow`, `toon_ramp`, `particles` or
`save_point` directly. Omission uses the shared value; an override replaces that
complete setting. An explicit `"particles": {}` disables those particles in that
field. A particle recipe may override its `palette`; omission uses the shared
`effects.palette`, so changing that palette updates sprites and fluttering particles together.
Empty `movies` lists are omitted. Door interaction settings live on their model hinges.

Save-point text uses ordinary strings with named color controls, for example:

```json
"no_gem": [
  "You do not have a ", {"color":"cyan"}, "Memory Gem",
  {"color":"white"}, "."
]
```

The shared `save_point` object contains `tutorial`, `unlock` and `no_gem`.
Available colors are white, blue, red, purple, green, cyan and yellow. Line and page
breaks remain `\n` and `\f`. Fields with a save-point model use these shared
messages automatically; a scene's `save_point` object provides a local replacement.
These literal notices do not interpret script expressions.

`effects/field/textures/field-effects.ktx2` is the common atlas used by contact
shadows, station effects and fluttering particles. Their UV settings select the
appropriate regions. There are no per-field copies of that atlas and no separate
version tag inside the settings document. Asset-library versioning remains in
`content.json`.
Other shared atlases have descriptive names: `particles.ktx2`,
`sparks-and-rays.ktx2` and `lightning-and-flames.ktx2`. Field atmosphere also shares
`particles.ktx2`, `dust.ktx2` and `heat-haze.ktx2`; local artwork can use its own path.

## Skit availability and names

`skits/mappings.json` connects game IDs to named skit folders. Most names follow
the displayed title. Untitled overworld conversations use descriptive names such
as `colette-making-friends` and `preseas-flying-charms`; these names do not add an
on-screen title. Identical dialogue-free stubs share `empty` or `empty-padded`,
and the two identical Lloyd portrait demos share `lloyd-portrait-demo`. The two
empty owners preserve their distinct existing binary files, including padding.
Every ID remains independently addressable. To customize one shared ID, copy its
folder and change that ID's mapping in the mod.

`skits/catalogue.json` describes prompts, replay order and resource options. A
prompt can look like this:

```json
{
  "id": 1,
  "title": "What's the Temple Like?",
  "trigger": "entry",
  "story": [1000, 101000],
  "party": ["lloyd", "colette", "genis"],
  "location": "sylvarant"
}
```

`entry` checks when entering a field; `exploration` checks every twenty seconds
of free exploration. The trigger is independent of the ID. If several entries
qualify, the last one in the list wins. `preview_order` is a separate ordered list
for replay. Party requirements mean every listed character must be in the active
formation, not merely recruited. An omitted party list imposes no restriction.
Character references inside conditions use those same names, for example
`{"member":"sheena"}` or `{"range":{"value":{"affinity_rank":"raine"},"max":1}}`.
Affinity rank compares companions, including those outside the formation; Lloyd
is excluded and ties favor the existing character order.

Omitting `story`, `location` or `condition` removes that restriction. Story ranges
are inclusive. Locations can be `any_field`, `overworld`, `sylvarant`,
`tethe_alla`, or a named selector such as `{"field":"iselia-0331"}`. Names resolve
through `fields/mappings.json`. An inclusive field range is written as
`{"fields":{"from":"palmacosta-0054","through":"palmacosta-0055"}}`.
The range follows game field IDs between those endpoints, not alphabetical order.
An absent boundary resource can be written as `{"id":94}`; keeping this boundary
preserves its condition even though no installed field has that ID.

Conditions can read the known saved values `"story_progress"` and `"world_side"`
(zero for Sylvarant, one for Tethe'alla). For example,
`{"range":{"value":"story_progress","min":1000,"max":101000}}`.
The other sixteen state-word indices remain explicit `{"global_word":3}` selectors:
the available evidence does not establish reliable semantic names for them.
An absent resource title displays no title unless the prompt supplies one. Skip
permissions remain independent per ID, including IDs sharing a folder.

Thirteen unbound speech groups contain only silence clocks. Their labels use
`skits/unassigned/silence-0068-001`. They have no skit title, speaker or FLAC file.
The 31 unreferenced event clocks similarly use `events/unassigned/silence-001`.
These remain addressable by their existing IDs. Event names use attributable
speakers or explicit descriptive roles, such as `virginia-diary-keeper`; the four
`virginia-diary` entries describe their content without claiming a voice identity.
The bounded speech review leaves 257 recordings explicitly `unidentified`: no
unambiguous speaker is established by their dialogue and actor evidence.

## Skit portraits

`skits/portraits.json` owns portrait images and their eye, mouth and extra-overlay
tracks. `skits/catalogue.json` owns availability, preview order, resource options
and speech selection. The only library version is in `content.json`.

Portrait artwork is grouped by character, for example
`skits/portraits/lloyd/neutral.ktx2`, `neutral-eyes-1.ktx2` and
`neutral-mouth-1.ktx2`. Pose names describe the reviewed artwork; Colette's
`plain-collar-*` variants distinguish their visible clothing without assigning
a story state. Each named entry in `images` lists its base image first, then its
patch images in order. `mappings` connects machine image IDs to those names.
Each image entry declares `{"image":"path.ktx2","size":[128,192]}`.
The size defines tile coordinates and the canvas layout; KTX2 carries physical
pixels. Replacing the artwork at higher resolution preserves the layout.
Keep coordinate sizes and patch positions on the eight-pixel grid.
Portrait tiles are combined on the GPU without decoding, so every image of one
portrait must share one texture format (BC7 as cooked) and the same whole-number
resolution scale: replace a portrait's base image and its patches together.

The `animations` object contains named, shared drawing recipes. Each recipe's
`ids` list states exactly which selectors use it. A recipe name is representative
artwork, not a restriction on which character may use it: images and animation
selectors are independent. Rename a recipe freely; its selector list preserves
its meaning. To customize one selector, move that ID into a copied recipe.
The `still` definition contains selectors with no automatic drawing tracks.

```json
"lloyd/neutral": {
  "ids": [0],
  "eyes": {
    "repeat": true,
    "frames": [
      {"duration_ticks":181,"image":1,"position":[64,128]},
      {"duration_ticks":9,"image":2,"position":[64,128]}
    ]
  },
  "mouth": {
    "repeat": true,
    "frames": [
      {"duration_ticks":9,"image":3,"position":[88,176]},
      {"duration_ticks":9,"image":4,"position":[88,176]}
    ]
  }
}
```

Use `eyes`, `mouth` and `extra` only when a track exists. Each contains 1–255 `frames`
and an optional `repeat` boolean, which defaults to false. `duration_ticks` is
an actual frame duration at 60 ticks per second (1–32767). Without repetition,
the last frame holds. Original eye/mouth phase offsets, talking state and explicit
expression controls still apply; the mouth returns to its resting frame when
not talking.

`image` selects a slot in that portrait's image list. Omit it to leave the current
canvas unchanged for a frame. `image:0` copies from the current canvas, which may
already contain earlier patches. `position` is a pixel offset and defaults to
`[0,0]`. Patch results persist; extra overlays draw first, then eyes, then mouth.
The image files remain editable KTX2. These compact recipes describe controlled
patch drawing; scenario programs remain `.ssb` and are outside this review.

## Field atmosphere and rendering inputs

`fields/settings.json` holds shared `environment` properties for `snow`,
`drifting`, `fire`, `wind`, `heat_haze` and `lights`. A scene enables only the
components it lists. For example, all four Flanoir scenes use:

```json
"environment": {"particles": [{"kind":"snow"}]}
```

Change the shared snow properties to edit all four fields. Add `"size":18` beside
`"kind":"snow"` to change just that emitter. Each local property replaces the
whole shared property; nested objects and arrays are not recursively merged.
`"wind":{}` and `"heat_haze":{}` enable their shared recipes. Omitting a component
disables it, even when shared defaults exist. There is no preset catalogue or
additional file to follow.

Conditions use `when`. Omit it for unconditional effects, or use
`{"setting_nonzero":7}`, `{"actor_exists":{"setting":7}}`, or
`"rendering_enabled"`. An explicit `"always"` overrides a shared condition.
Settings 0–7 are existing live field-rendering inputs. Fixed rendering values
are plain integers; `{"setting":7}` reads a live value, and
`{"setting":7,"offset":1}` adds an integer offset. `"scenery"` names the primary
scenery actor. These forms also apply to texture animation bindings.

Particle coordinates retain field Z-up space. Distances use field world units;
updates run at 60 ticks per second. Sizes are full billboard dimensions.

| Effect | Editable properties |
| --- | --- |
| `drifting` | `interval_ticks`, actual `lifetime_ticks`, `spawn_position`, `spawn_step`, `spawn_counts`, `velocity_per_tick`, two-component `size`, `color` and `sprite`. Each axis independently samples `spawn_position + spawn_step * integer(0..spawn_counts)`. |
| `snow` | `count`, inclusive integer `horizontal_offsets`, `spawn_height` above the player, inclusive integer `fall_speed_per_tick`, `size`, `color`, `fog_color`, `fog_range` and `sprite`. Existing snow offsets are `[-1023,1024]`. |
| `fire` | `position`, `size` and `sprite`. This uses the existing fire effect: two layers every four ticks, lasting 61 and 31 ticks. |
| `wind` | `first`, `step`, `count`. Each axis independently samples `first + step * integer(0..count)`. When its condition becomes false, wind retains its last force. |
| `heat_haze` | `sprite`, `scroll_per_tick`, `rotation_degrees`, `scale` and `alpha`. |
| `lights` | `target` (normally `"scenery"`), `ambient`, `color`, `attenuation` and a `lights` list. Each light specifies `actor`, vertical `height` and `intensity`; it follows that actor's current position. Missing actors clear their lights. |

Colors and alpha use 0–255 components. Sprite texture paths refer directly to
KTX2 images, with UV rectangles selecting the desired artwork.

## Field and actor collision

A field's optional `collision` path names one `collision.glb`. It contains ordinary
mesh objects with `role` custom properties: `ground` for movement and `lighting`
for character-light selection. Actor models use the same optional path with
`floor` and `solid` roles. Models without collision omit the property entirely.
Dynamic resources also point directly to floor/solid GLBs; there is no JSON
geometry wrapper or per-file version.

Edit these files in a glTF-capable mesh editor. Enable custom-property export
in Blender. Object names are yours to change; the `role` determines the meaning.
The optional integer `order` preserves query priority when an editor sorts or
renames objects. Newly added objects without an order follow the existing ones.
Geometry uses standard glTF Y-up coordinates; ordinary object transforms are
applied when reading. Actor geometry remains local to its model. These collision
GLBs convert coordinates at loading; existing display-model conventions are
unchanged.

Ground, floor and solid objects expose these optional boolean properties:

| Property | Meaning when true |
| --- | --- |
| `ignore_characters` | Player and enemy queries skip this geometry. |
| `ignore_enemies` | Enemy queries skip this geometry. |
| `ignore_blocks` | Block collision queries skip this geometry. |
| `no_block_support` | Pushable blocks cannot use this geometry for support. |
| `sliding` | The ground applies the existing sliding behavior. |

Lighting objects use `light` (0–31, default 0) to select the character light.
The remaining `attributes` integer preserves unresolved script-visible bits;
it defaults to zero. Use the named properties for the bits they represent.
Lighting meshes do not accept collision flags. Triangle winding and query order
matter, especially for solid volumes and overlapping floors. Empty field/model
collision declarations and unused empty groups are omitted.


## Scenery doors

Door interaction settings are custom properties on the hinge node in the primary
scenery GLB (`meshes/part-0.glb`). There is no separate door list in `scene.json`.
In Blender, select the hinge and edit these **Custom Properties**:

```json
"door_action": "push",
"door_approach": [-122.5, -55.287, 0],
"door_angle_degrees": -30
```

`door_action` is `push` or `pull`, selecting the character's opening animation.
`door_angle_degrees` is the signed rotation around the hinge's local Z axis.
`door_approach` is the character's standing position relative to the hinge, in
model units. Moving, rotating or scaling the hinge or its parents moves the
interaction with it; translating the scenery also moves the interaction.
Facing follows the hinge's scaled axes, rounded down to whole degrees as before.

Keep the hinge's existing `resonance_bone` property so scripted selections and
opening animation still reach it. Equal node names do not merge hinges. Joint
names may also be used by animation tracks, so keep those bindings consistent
when renaming a model node. Remove all three `door_` properties to remove that
interaction. Export GLB with **Custom Properties** enabled.

Scenery retains its model coordinate convention. These local offsets follow the
model's axes; Blender's glTF axis conversion applies when editing the scene.

## World terrain

Each grid cell has a `terrain.json` beside its meshes, textures and
`collision.glb`, for example
`world/sylvarant/terrain/column-00-row-00/`. A cell with a story-dependent variant
also has `alternate.json` and files prefixed `alternate-`. The continent's
`world.json` selects these paths; neither variant needs a separate model wrapper
or a base/alternate directory tree. Each terrain document owns its `parts`
directly and refers to its collision GLB.

Open `collision.glb` in Blender to edit its geometry. Each mesh object's custom
properties contain `surface` and `order`. Set `surface` to one of `barrier`,
`grassland`, `road`, `wasteland`, `snowfield`, `desert`, `forest`, `deep_forest`,
`beach`, `water`, `bridge` or `pier`. Ordinary land is walkable; `water` supports
ship travel; `barrier` blocks both. A `pier` also permits ship boarding. Barriers
still contribute to flight and camera clearance. The `order` property
sets collision-query priority and survives object renaming or editor sorting.
New mesh objects need a valid `surface`; an omitted `order` places them after the
existing objects. Group transforms and ordinary indexed or unindexed triangles
are supported. Collision is static; export as GLB with **Custom Properties**
enabled and animations disabled.

The collision file follows standard glTF Y-up coordinates. Blender displays
height on its Z axis; moving an object up 10 units raises that collision surface
10 gameplay units. Existing visual meshes retain their current model-coordinate
convention. Preserve face winding: world queries use upward-facing triangles,
and overlapping water/land faces have specific ship behavior. The engine reads
current geometry and properties directly, with no JSON geometry fallback.

Editing the base collision changes only the base variant; copy and edit the
alternate file separately when both should change. Root `content.json` owns the
format version. World model, terrain, continent and cinematic documents do not
repeat it. Field and actor collision use the roles described above.

## Character names, starting state and growth

`game/characters.json` contains named entries for the party and Noishe. The
`mappings` object connects gameplay IDs to those names. Edit `name` to change the
default display name in menus and dialogue. A saved custom name still takes
precedence. `full_name` is an optional format such as `"{name} Irving"`; omit it
to show only the current name. Original display spellings such as `LIoyd` are
preserved; `I` and `l` have separate dialogue-font glyph entries.

Playable entries have `initial` and `growth`. For example:

```json
"lloyd": {
  "name": "LIoyd",
  "full_name": "{name} Irving",
  "initial": {
    "stats": {"hp": 200, "tp": 26, "strength": 44, "defense": 16,
              "intelligence": 40, "evasion": 64, "accuracy": 76},
    "equipment": {"weapon": "wooden-blade", "body": "soft-leather"}
  },
  "growth": {"hp": [58, 65], "tp": [4, 6], "strength": [3.8, 5],
             "defense": [2, 2.4], "intelligence": [1.2, 2],
             "evasion": [0.7, 1.3], "accuracy": [0.7, 1.3]}
}
```

Stat values are points: HP/TP are whole numbers; strength, defense, intelligence,
evasion and accuracy support tenths. Growth ranges include both endpoints. A
single number means a fixed gain. Omitted stats or gains are zero. Title growth
is added separately from `game/titles.json`, including the initial-title bonus
when no active title is supplied. Every stat keeps its usual random draw even
when the gain is fixed.

Zelos and Kratos use `"growth": "magic-swordsman"`, referring to the shared
`growth_profiles` entry in this same file. Edit the profile to affect both, or
replace either reference with a local stat/gain object to make it independent.
Their starting stats and equipment remain separate.

In `initial`, omitted `level` means 1 and omitted `luck` means 50. Experience,
affinity, Over Limit and technique balance default to zero. These are starting
values; changes do not overwrite state already stored in a save. Equipment uses
`weapon`, `body`, `head`, `accessory1`, `accessory2` and `arm`, with names from
`game/items.json`. Missing slots start empty. Starting `techniques` is a list of
names from `game/techniques.json`; `shortcuts` maps `neutral`, `up`, `down` and
`side` to those names. Eligibility and level learning stay in the technique
catalogue. Initial recipe mastery (`cooking`) uses names from `game/cooking.json`,
for example `"cooking": {"sandwich": 3}`; `ex_gems` uses physical slots 1–4, each with `level` and an optional named `skill`. Level 5 means a Max gem.
Compound-skill lists use names from the character’s EX compound mappings in
`game/ex-skills.json`. Omit unused starting state.

The top-level `experience` object maps each level to its total required EXP.
Preserve contiguous level keys. The final original thresholds are retained,
including the terminal entry. Noishe needs only a name; it has no playable state.

## Cooking recipes and ingredients

`game/cooking.json` owns cooking rules and captions. The recipe `mappings` keep
saved recipe IDs stable; edit named entries such as `sandwich`, `curry` and
`paella`. Each recipe has `text`, one `effects` list, ordered `required`
ingredients and nine named `cooks`. Effects use names such as `hp_recovery`,
`revive` or `defense_boost`; their displayed captions live in `effect_names`.

An ingredient is an item name, such as `"beef"`, or a named group selection,
such as `{"any": "greens"}`. Groups contain a display `name`, an `icon` and an
ordered list of item names. Group order affects which ingredient a random draw
selects. Ingredient list order and repeated ingredients are meaningful: each
entry consumes one item. There are no persistent group IDs.

A cook has `stars`, three `recovery` values for mastery 0–2, 3–5 and 6–8,
and an optional ordered `extras` list. Recovery is authored independently of
stars. Extra ingredients can have inclusive `from_mastery` and `through_mastery`
limits, omitted for 0 and 8 respectively. Bounds cover complete mastery grades.
For example, Zelos's sandwich extras are:

```json
[
  {"any": "meat-and-fish", "through_mastery": 2},
  {"any": "seafood", "from_mastery": 3},
  {"any": "greens"},
  {"item": "tomato", "from_mastery": 3},
  {"item": "cucumber", "from_mastery": 6}
]
```

This changes the first ingredient at mastery 3 without repeating the rest of the
list. There are no inherited recipe templates or patch operations. Missing
extras means no extra ingredients. Empty ingredients are omitted.

`preferences` uses character names with item-name `likes` and `dislikes`; an
omitted character has neither. `genis_bonus_ex_skill` names a skill from `game/ex-skills.json`, normally
`genis-personal`. Changing starting mastery in
`game/characters.json` affects new games. Existing saves retain their recipe IDs,
mastery, chef selection and fullness, and use the current recipe rules.

## Options and preferences

`game/options.json` owns all 23 option names/descriptions, editor labels, themes,
reset defaults and arte-forgetting confirmations. Both field and title menus read
this document through the active library, including enabled mods. Option keys are
engine meanings, such as `message_speed`, `combined_battles`, `learn_both_arte_paths`,
`display_mode`, `resolution`, `anti_aliasing`, `graphics_backend`, `vsync` and
`experimental_high_fps`; their menu order
is fixed by the engine.

Defaults use names: `difficulty` is `normal`, `hard` or `mania`, and `window` is
`plain`, `ornate` or `gold`, matching `ui/menu.json`. `background` is
`cracked-stone`, `rough-stone`, `fine-grain`, `speckled`, `small-stones` or
`window-fill`. The last uses the selected window's fill. The existing options
menu cycles Normal/Hard; the Mania caption and saved value are retained.

Themes contain seven named RGBA colors. Omit `defaults.colors` to use the selected
window's theme. Include an explicit full color object for different reset colors.
Changing window style in the menu resets colors to that style's theme and selects
`window-fill`. Editing a theme therefore changes both style selection and the
reset palette when that theme is the default; no copied default palette is needed.

`defaults.controls` maps buttons to actions, for example:

```json
{
  "a": "attack", "b": "techniques", "x": "defend", "y": "menu",
  "l": "delay_spell", "r": "target_change", "z": "unison_attack"
}
```

Each action occurs exactly once. The `actions` object owns their displayed
captions. Button glyphs come from the named menu artwork; the options document
contains no sprite numbers. `color_groups` and `volume_channels` use meaningful
keys. Volumes retain the 0–127 scale, `message_speed` is updates per character
(0 means immediate), and colors are `[r, g, b, a]`.
`defaults.display_mode` is `windowed`, `borderless` or `fullscreen`;
`defaults.resolution` is `[width, height]` in physical pixels (each 1–8192).
Resolution opens a scrollable dropdown on Confirm; navigation only highlights a
choice, and Confirm applies it. Anti-Aliasing uses the same dropdown interaction.
Neither row responds to Left/Right. Accepted AA choices apply immediately and save
on exiting Customize. Display Mode still uses Left/Right. Applied resolution and
display-mode changes preview immediately in Customize. Keep accepts
the preview; Revert, Cancel or 15 seconds without confirmation restores the previous
settings. The timeout uses wall-clock time, independent of gameplay ticks and pause.
Only confirmed settings can be saved on exiting Customize. Borderless fills the desktop;
fullscreen selects the matching monitor mode with the highest refresh rate,
or keeps the current monitor mode if the render size has no matching mode.
Windowed uses the selected render size as its window size.
Monitor-dependent modes wait until the window's monitor is known and target that
monitor explicitly. On Wayland, Fullscreen uses borderless desktop fullscreen;
the selected render resolution is retained without requesting an exclusive mode.
The resolution choices combine common presets with the current monitor's physical
desktop size (labelled Native) and advertised video modes, without duplicate sizes.
Sizes exceeding the GPU or saved-settings limits are omitted. Changing monitors
refreshes the choices without changing the selected resolution automatically.
The current valid custom config/CLI size remains selectable, so accepting it
without navigation preserves the size and does not open another confirmation.
`defaults.graphics_backend` is `automatic` (the default), `dx12`, `vulkan` or
`metal`; `opengl`, from before OpenGL was removed, reads as `automatic`. The selector offers Automatic plus compatible backends
detected on the active GPU with the renderer's required features and limits.
Software adapters on a different GPU are not offered. Automatic prefers DirectX 12 on
Windows, Metal on macOS and Vulkan on Linux; a missing saved backend falls back
to an available backend. Backend changes save when you exit Customize
and take effect after restarting the game. The menu shows the current
backend and whether `WGPU_BACKEND` overrides the saved choice. Discovery preserves
the saved preference even when it is unavailable on the current GPU. Existing libraries
may omit this option and default; the loader supplies them without re-cooking.

`defaults.experimental_high_fps` is a boolean, false by default. Customize shows
it as **Enable experimental high FPS**. It smooths movement above 60 FPS, applies
immediately, and saves when leaving Customize. `--speculative` forces it on for
the current run; replays and deterministic captures disable it. Existing options
documents and saved preferences may omit it; no re-cook is needed.

`defaults.anti_aliasing` is `off`, `smaa_low`, `smaa_medium`, `smaa_high`,
`smaa_ultra`, `msaa2`, `msaa4` (the engine default), `msaa8` or `smaa_s2x`.
One selector exposes only choices supported by the GPU's scene color and
sampled depth formats. Unavailable MSAA choices fall back to 4× MSAA, or
SMAA Ultra if necessary; unavailable S2x falls back to SMAA Ultra.
The renderer uses spatial [SMAA](https://www.iryoku.com/smaa/) with real
area/search lookup textures. All presets and S2x share one reconstruction pipeline. S2x preserves the two MSAA samples, calibrates
hardware sample ordering, reconstructs each using its subpixel area tables,
and averages the results in linear light. Edge detection uses encoded color; sRGB input reads are re-encoded for its thresholds.
SMAA decodes filtering inputs and encodes the reconstructed output through sRGB
views. S2x runs before scene effects;
regular SMAA runs after those effects. No AA mode uses frame history or jitter.
UI and movie cameras never run the morphological pass; shared scene/UI targets
use matching MSAA counts to preserve composition. Refraction preserves
per-sample depth coverage at MSAA silhouettes.

The options document requires the desktop/AA options and their reset defaults.
Re-cook `game/options.json` after updating the engine; the console screen-position
option and offsets are no longer part of the schema.
Empty option descriptions are omitted. Other descriptions and confirmation
messages preserve explicit newline characters.

The `confirmations` keys are `forget_elemental_artes`, `forget_arte_paths` and
`forget_artes` (both). Their text is editable; the engine still decides when each
confirmation is necessary and applies the same learning/forgetting rules.

`defaults` defines the menu's Reset action. Existing config and saved gameplay
preferences keep their current values and representation. Opening options does
not apply a mod's reset defaults automatically. When no config exists, the engine
still supplies its initial user-preference defaults. The library's options file
is admitted when the page is opened, so a broken optional options document does
not prevent unrelated gameplay.

## Strategy

`game/strategy.json` owns choices, captions, formation lanes, presets and the
preset-name keyboard. Each named group (`action`, `skill_magic`, `position`) has
its own `mappings` from saved choice ID to option name. These IDs also select
engine behavior and menu order. Rename an option by updating its mapping and
preset references; keep its ID stable for saved games.

An option's `text` contains its display `name` and one or two `description` lines.
Line breaks and spaces are intentional. `characters` lists eligible party names;
omit it to allow every character. Restricted choices no longer use bitmasks.
Fixed position choices have a `lane`: `front`, `middle` or `rear`. Position ID 0
(`move-freely`) uses the nine named character `default_positions` instead.

`preset_mappings` keeps the three saved preset IDs. A preset has a displayed
`name` (up to seven ASCII characters), one set of named default orders, and
optional character overrides containing only the changed choices. For example:

```json
"reserve": {
  "name": "Reserve",
  "default": {
    "action": "attack-close",
    "skill_magic": "save",
    "position": "move-freely"
  },
  "characters": {
    "raine": {"skill_magic": "keep-reserve"},
    "zelos": {"skill_magic": "keep-reserve"},
    "regal": {"skill_magic": "keep-reserve"},
    "kratos": {"skill_magic": "keep-reserve"}
  }
}
```

The defaults apply to characters without an override; an override changes only
its named choices. Existing saves keep personal strategies, edited presets and
preset names. Resetting a preset uses the current library definition.

`keyboard.rows` contains nine strings of ten ASCII cells. Keep spaces, including
trailing spaces: they are selectable blank cells. `keyboard.actions` names the
six action captions. The unused three mode captions are omitted when blank.
`labels` owns the page title and Orders, Rename and Default captions. Invalid
optional text is diagnosed independently from gameplay rules.

## EX skills and foraging

`game/ex-skills.json` owns EX skill rules, captions, character choices and gem
items. `mappings` connects machine/saved skill IDs to names. Each skill has its
`text` beside its rules. A skill’s `tendency` is `technical` or `strike`; omitted
means a compound skill. Omitted `activation` means `constant`. Empty stat bonuses,
absent save-point costs and absent combinations are omitted.

`stat_bonuses` is a list of `{ "stat": "strength", "percent": 5 }` entries.
Each bonus is rounded independently, so repeated entries are meaningful. Other
stat names are `defense`, `accuracy`, `evasion`, `max_hp`, `max_tp`, `luck` and
`intelligence`. `save_point_tp_cost` sets the special field-healing cost. Engine
behaviors use the mapped skill identity; renaming its key requires updating its
references and mapping. The nine Personal skills have character-specific keys,
such as `genis-personal` and `presea-personal`, while retaining their game captions.

Each character’s `levels` lists four named choices at gem levels 1–4, preserving
menu order. `gem_items` names the inventory items for levels `1` through `4` and
`max`. Each character’s `compounds` maps saved discovery IDs, starting at zero,
to named compound skills. Keep these IDs stable when editing an existing game.

A compound skill owns its `combinations`. Shared requirements appear once:

```json
{
  "characters": ["lloyd", "sheena", "regal"],
  "requires": ["strong", "tough"]
}
```

Each mapped character needs exactly one combination for that skill. To give one
character different requirements, move that character to a separate combination.
Requirement order is preserved in the menu. Editing a shared combination changes
all its listed characters. Initial gems, equipped skills and known/recent compound
skills live in `game/characters.json`, using these same names. Existing saves
retain their equipped IDs and compound discovery indices.

`fields/foraging.json` owns Presea’s available food. `pools` lists item names;
`areas` groups named fields with the ordered pool choices they share. Field names
come from `fields/mappings.json`. There are no copied field IDs. Each field belongs
to at most one area. The game selects a pool, then an item within it; a single
pool skips the first random draw. Pool/item order and repeated choices affect
selection and weighting. Keep the two stages when editing probabilities. Omitted
fields have no foraging items. Source declarations without a field resource are
not published.

## Titles, growth and awards

`game/titles.json` owns title captions and rules. Its `mappings` groups title IDs
under character names. For example, `mappings.lloyd["22"]`, `mappings.zelos["12"]`
and `mappings.kratos["10"]` select `tetra-slash`. Editing that definition affects
all three. To make an independent version, copy the definition under a new name
and change that character's mapping. Keep the numeric IDs for existing saves.

```json
"tetra-slash": {
  "growth": {"hp": 2, "strength": 0.2},
  "text": {"name": "Tetra Slash", "description": "Your title description."}
}
```

Growth is added on every level. `hp` and `tp` use whole points; `strength`,
`defense`, `intelligence`, `evasion` and `accuracy` use tenths of a point. Omitted
stats add zero. Omitted `growth` means no bonus. Different definitions can have
the same display name; `zelos-magic-swordsman` and `kratos-magic-swordsman` have
different bonuses and remain independent.

A title's optional `costume`, such as `"nobleman"`, unlocks an outfit from that
character's `battle/party/<character>/mappings.json` in Status's separate costume
selector when the title is owned. Equipping a title never changes the selected
costume. Omit `costume` for titles that unlock no outfit. The selector's Default
entry restores the story-selected outfit. A named alias selects the first matching
costume ID.

`awards.levels`, `awards.combos` and `awards.equipment` are ordered lists. Keep
list order to preserve award notices. A level rule can be
`{"character":"lloyd", "title":"grand-swordsman", "minimum":20}`.
Equipment requirements use item names from `game/items.json` and slots `weapon`,
`body`, `head`, `accessory1`, `accessory2` and `arm`. Each requirement matches any
listed item in any listed slot; all requirements must match. Other event and
battle achievements retain their existing behavior.

## Item rules, captions and equipment eligibility

`game/items.json` owns every item's rules and text. Its `mappings` object resolves
machine IDs to the named entries in `items`, such as `apple-gel` or `wooden-blade`.
Edit the named entry; menus, inventory and dialogue substitutions use that same
entry. Editing a displayed name does not rename its stable key. Artwork remains
under `meshes/equipment/`, with its own item-ID mappings.

An entry can look like this:

```json
{
  "category": "gel",
  "field_usable": true,
  "battle_usable": true,
  "price": 50,
  "transforms_to": "lemon-gel",
  "field_use": {"kind": "recover", "hp": 30},
  "attention": "low_hp",
  "text": {
    "name": "Apple Gel",
    "description": "A gelatin-based medication.",
    "details": "Restores 30% of Max HP."
  }
}
```

`category` selects the inventory category and equipment slot. Names include
`gel`, `bottle`, `herb`, `dual_blades`, `staff`, `armor`, `helmet`, `shield`,
`ring` and `key_item`. `characters` is a list such as `["lloyd", "kratos"]`,
or `"all"`; omitted means nobody can equip it. Eligibility alone does not make
an unclassified item equipment. A key item has a stack limit of one; other items
have a limit of twenty. Set `stack_limit` to override it.

`stats` contains only the item's bonuses, using `slash`, `thrust`, `defense`,
`intelligence`, `accuracy`, `evasion` and `luck`. For example,
`"stats": {"slash": 100, "accuracy": -5}`. `properties` contains additional
non-default effects, such as `"attack_element": "fire"`, elemental `resistance`,
`immunities`, `hp_regeneration` or `tp_discount`. Omitted properties have no
effect. `properties.descriptions` selects named status-page descriptions from
`equipment_descriptions` in this same file:

```json
"equipment_descriptions": {
  "third-tp-cost": "Consume 1/3 less TP",
  "half-tp-cost": {
    "text": "Consume 1/2 less TP",
    "suppresses": ["third-tp-cost"]
  }
}
```

For example, an item can use `"descriptions": ["half-tp-cost"]`. Descriptions
control only the Status page. Gameplay still comes from properties such as
`tp_discount`. A shared text edit affects every item that selects it. Add a new
name directly to this dictionary; descriptions have no machine IDs or mapping
file. Use a plain string unless the description suppresses another. Suppression
hides the other caption when both are equipped and does not change its gameplay
effect. Description lists keep their order, including intentional repeats.
Omit a description reference when an item needs no status-page text.

Field and battle usability are independent. `field_use` describes field actions:
`recover` uses HP/TP percentages and optional `party: true`; `revive`, `cure` and
`transform` select their named operations. A herb such as
`{"kind":"herb", "stat":"strength", "amount":10}` adds ten stat points.
Use `percent: true` for a percentage increase. Stat points support tenths;
percentages are whole numbers. `encounter_rate` uses `aura: "holy"` or
`aura: "dark"`. `transforms_to` names another mapped item; omitted means there
is no transformation. Optional `view` selects an item-opened book or map, and
`attention` selects its battle-use prompt.

`price` is the base sale value; shops apply their purchase multipliers. Missing
flags are false, missing stats/prices are zero, and missing text description or
details is empty. Preserve the mappings when changing captions. Adding an item
requires the next consecutive ID and a unique named entry. The format contains
no source-platform, archive, ownership or content-identity metadata.

## Technique rules, captions and learning

`game/techniques.json` owns each technique once. Its `mappings` connects menu and
battle technique IDs to names such as `demon-fang-lloyd` and
`demon-fang-zelos-and-kratos`. Identical captions do not imply identical rules;
the owner suffix distinguishes these genuine variants. Change the displayed
caption without changing the stable key.

Each entry under `techniques` contains `rules`, optional `menu` settings and
`text` (name and description). For example, edit
`techniques.demon-fang-lloyd.rules.tp_cost` to change its TP cost everywhere.
Elements and learning references use names. Zero/false/absent ordinary settings
are omitted. An omitted element means no element; the default target is `enemy`
and the default casting effects are `standard`.

`menu` retains only separate choices: `tp_percent`, category marker `rank`,
`event_only`, the ordered named `forget_with` list and a `field_use` action.
Cost, element, level, parent and Unison eligibility come from the battle rules.
Menu captions and script technique names use the same `text` entry. An invalid
optional caption does not disable its rules or another technique's caption.

`characters` maps the nine playable IDs to learning-list names. Each `learning`
list contains ordered technique names. Automatic level learning selects entries
with levels 1 through 250, no T/S or event-only route, and no parent or grouped
prerequisites. This is separate from the battle `learn_on_level_up` flag.
The session and menu documents no longer repeat these technique tables.

The seven elemental variants have explicit editable entries. Runtime loading
does not recreate them from their base technique. Their battle activation logic
still uses the established elemental-variant rules. The unused zero slot is not
stored. `unassigned-144` and the two numbered Colette Listra entries retain
unresolved identities rather than invented names. Casting-scene IDs in party
voice policies belong to a different namespace from this mapping.

## Martial techniques

`battle/party/techniques.json` keeps technique tracks in one document. Start at
`techniques.demon-fang.variants.lloyd`, for example. Character variants are
named; Rising Falcon distinguishes grounded, airborne and Rising Phoenix
tracks. Each technique's `mappings` connects runtime variant IDs to these names;
the top-level mapping names the technique owners. `bindings` retains the
technique/character selections used by gameplay.

Empty variant slots are absent. Real conversion failures retain an explicit
`unsupported_reason`; successful tracks contain their settings directly. Event
times, chaining, recovery and pose frames use the same units as normal attacks.
The alternate hammer and successful theft events belong to the same technique.

Repeated contacts and projectile releases use names in that technique's
`contacts` or `projectiles` section, for example `[16, {"projectile":"projectile"}]`.
Single-use definitions stay inline. Editing Demon Fang's shared projectile
changes all three character versions. To make one release independent, replace
its name with a copy of the definition. Shared definitions cannot reference
other definitions or files. Omitting a projectile's `hit` inherits its existing
hit recipe; explicit zero values remain meaningful.

`unassigned-action-51` and `unassigned-action-141` through `unassigned-action-145`
preserve real tracks
whose purpose has not yet been confirmed. Their numbered variants are an open
naming gap, not guessed character or technique identities.

## Enemy rules

The `rules` section of `battle/enemies/<enemy>/enemy.json` keeps action choices
and their named `attacks`, `projectiles` and `contacts` together. An action selects an attack
such as `{"attack":"attack-1"}`. Its timeline uses events such as
`[74,{"projectile":"projectile-1"}]`. Edit that projectile once to change every
shot using it. Set `definition.contact.bypass_guard` on the shot to let a
physical hit interrupt guard. Magic still allows special guard.
Names are local to the file and can be renamed with their uses.
These are ordinary names; there are no hashes, inheritance chains or extra files.

Absent flags are false, optional values are absent, and lists are empty.
Returning to formation defaults to true; body opacity defaults to 255 and model,
shadow, effect and overlimit scales default to 1. Timing, damage and other required
values remain explicit. Short numeric arrays and timeline entries stay on one
line; longer numeric arrays wrap across lines.

For a scripted entrance, `presentation.opening.entrance.reveal_at` sets the first
update that shows the entering enemy and its equipment. Omitting it shows the
enemy from the start. Movement and entrance effects continue before the reveal.
When an entrance shows the HUD, `hide_combat_indicators` hides the target markers
and Unison gauge until the entrance ends. It defaults to false.
An `animation_rate` cue changes the speed of the enemy’s current pose. A rate of
zero holds the pose while the camera and other actors continue moving.

## Empty assets

A speech mapping may contain a named silence clock, for example:

```json
{"name":"skits/whats-the-temple-like/colette-003","silence":{"frames":64000,"sample_rate":32000,"channels":1}}
```

This preserves timing without an empty FLAC or a PCM allocation. To add speech,
replace the mapping value with the FLAC path relative to `audio/speech/`.
Skits use this same mapping. Their catalogue selects voice IDs and a shared
playback speed:

```json
"media": {"ids": [131072, 131073], "speed": 1.000875}
```

Omit `speed` for normal playback. The multiplier applies to the current FLAC header
or silence clock, rounding down to a whole playback sample rate. Imported skits
use `1.000875` to preserve their original timing. To voice a silent skit, replace
its speech mapping with a FLAC path. This requires no catalogue change or
separate skit speech mapping. Changing that FLAC's length or rate updates playback and subtitle
timing on the next preparation. The explicit ID list selects available lines;
scenario scripts are not scanned at runtime.
Silent effects share `audio/effects/silence-320-frames.json`, a small `kind: silence`
definition with `frames` and `sample_rate`. Change a cue's mapping to give it an
audible replacement. Programmed effects can contain silent instrument entries
such as `"silence": {"frames": 16, "sample_rate": 22050}` instead of `path`.
The sample's pitch and loop settings still apply; frame counts include any
separate repeated-loop frames. No empty effect or instrument FLAC is needed.

Physical source directories use `null` for absent members. They do not create
`empty.json` payload files or empty texture catalogues. Texture banks with real
images, including intentional transparent artwork, remain editable KTX2 assets.

## Unison attacks

`battle/unison.json` keeps the team-attack rules together. `characters` uses the
names from `battle/party/mappings.json`; each character chooses a named `opener`
and an optional `voice`. Omit the voice for silence. `openers` contains the shared
opening tracks, and `hits` contains their shared contact recipes. A shared edit
affects every character using it. The team's `contact_ticks` interval defaults
to the track's `duration`; Genis and Raine retain their distinct longer interval.
Event times and durations are combat ticks.

`placements` groups techniques that share their distance, altitude and duration.
Names come from `game/techniques.json`. Altitude defaults to zero; a zero duration
is an authored value and does not decide whether the technique is usable.

```json
{
  "techniques": [
    "demon-fang-lloyd",
    { "technique": "demon-fang-zelos-and-kratos", "matches": "demon-fang-lloyd" }
  ],
  "distance": 350,
  "duration": 65
}
```

An ordinary name also names its matching group. `matches` makes another
character's technique count as the same ingredient in combination recipes.
The document's `mappings` bridges machine matching IDs to those group names.
To change one technique's placement independently, move its selection to a new
placement block. Keep its matching group when its recipe identity should stay
the same. Distances and altitude use battlefield coordinates.

`combinations` is an ordered list; earlier entries have selection priority.
Each entry names its existing `battle/scenes/` scene and lists alternative
recipes using matching-group names:

```json
{
  "name": "Pow Blade",
  "scene": "pow-blade-0301",
  "recipes": [["tiger-blade", "pow-hammer"], ["tiger-rage", "pow-pow-hammer"]],
  "duration": 100
}
```

Ingredient order and repeated ingredients are meaningful. All alternatives need
the same two-to-four participant count, inferred from their lengths. An empty
recipe list disables selection and requires an explicit `participants` count.
`camera_pitch` defaults to zero. The host settings retain the four relative
party placements, spacing, distance limits, colors and prelude camera; each
character's voice is edited beside its opener.

## Battle formations

`battle/formations.json` contains named groups under `formations`. The `mappings`
object binds each machine request ID to one group. Several IDs can share the same
formation; an edit to that named group affects all of them.

```json
{
  "actors": [
    { "enemy": "wolf-0017", "count": 2 },
    { "enemy": "boar-0030", "position": [300, 100] }
  ],
  "escape_restricted": true
}
```

Enemy names come from `battle/enemies/mappings.json`. Actors appear in the listed
order; `count` repeats an identical actor consecutively. Omit `position` for
automatic placement, or supply `[x, z]` in battlefield coordinates. `variant`
selects the enemy's statistics variant; `texture_variant` and `weapon_variant`
select appearance alternatives. All three default to zero. `hidden_name` hides
that enemy's battle label and defaults to false. Optional `reserves` declare
additional enemy kinds needed during the encounter, using the same `enemy` and
`hidden_name` fields. They do not spawn actors.

Music, victory celebration and entry voices are enabled by default. Set
`play_music`, `celebrate` or `entry_voice` to false when needed. Escape is allowed
unless `escape_restricted` is true. Explicit unsupported appearance instructions
keep their `unsupported_reason`; these remain preparation errors when selected.

Each entry in `pools` lists the machine pool `ids` sharing its ordered `choices`.
A choice supplies a formation request ID and a positive relative `weight`:

```json
{
  "ids": [0, 400],
  "choices": [
    { "formation": 102, "weight": 30 },
    { "formation": 103, "weight": 70 }
  ]
}
```

Use `mappings` in this same document to look up each choice's named formation.
Choices retain request IDs even when two IDs share a group, and their order
controls which random draws choose each encounter. To edit one shared pool
independently, move its ID to a new pool entry. Keep every existing formation
and pool ID represented; adding a new formation uses the next request ID and
its own mapping. No new files or media conversion are needed.

## World encounters and docks

`world/encounters.json` names the two worlds and each encounter region. A region's
`id` is the number used by its world's 24-column, 18-row `grid` and the existing
Noishe unlock flags. Grid columns increase east; rows increase south; each cell
covers 3,200 map units. Renaming a region does not change its ID.

`groups` uses terrain names such as `grassland`, `forest` and `beach`. A number
selects the same battle encounter group for both enemy symbols; `[first, second]`
selects their distinct groups. These are group IDs in `battle/formations.json`,
not formation IDs. Omitted terrains use the document's explicit `default_group`.
For example:

```json
"iselia": {
  "id": 0,
  "groups": {"grassland": [501, 502], "road": [503, 504], "forest": [505, 506], "bridge": [503, 504]}
}
```

A string in `groups` shares another named region's inline groups in the same
world. References are direct: there are no chains. Tethe'alla regions may supply
`later` groups, selected when the story counter reaches `later_story`. Omitting
`later` keeps that region's early groups. A string in `later` shares the target's
later groups, or its early groups if it has no later override. Editing a shared
owner updates its references; replace a reference with an object for a local edit.
Each world's `arenas` maps all ten terrain names to battle arena IDs. Later
encounters use the same arena selection.

The shared `surface_terrain` map selects battle terrain by the named collision
surface. For example, `"pier":"bridge"` uses bridge battles while retaining pier
boarding behavior. An absent or null entry suppresses encounters and prevents
Rheaird landing. A world's optional map overrides just the listed surfaces.

`docks` is an ordered list of `land` and `sea` endpoints. Each endpoint has an
integer `[east, south]` map `position` and optional `height` (default zero).
Order matters: the last nearby endpoint wins, and embarking falls back to the
first dock when no land endpoint is nearby. Docks have no fixed count; an empty
list disables embarking/disembarking. Boarding requires a `pier` surface;
land endpoints use a 2,000-unit search box and sea endpoints use a 200-unit box.
Unused native endpoint words, source diagnostic labels, and unused original
streaming-priority tables are not published.

## World landmarks and guideposts

`world/landmarks.json` contains ordered `sylvarant` and `tethe_alla` location
lists. A location owns its optional `reward_item`, `required_character` and
`guidepost`; there are no separate reward/party tables or guidepost file.
`required_character` uses a party name (`lloyd`, `colette`, `genis`, `raine`,
`sheena`, `zelos`, `presea`, `regal` or `kratos`). Rewards are one item, using the
item IDs in the `mappings` object of `game/items.json`.

Hidden developer labels use their established purpose: character affinity events,
item discoveries, tutorials or guidepost regions. Unassigned disabled locations
retain explicit identifiers. Two original development captions remain because
field menus refer to them (locations 282 and 304); the source caption text is
preserved. Event IDs, contact order and displayed location/region captions do not
change when cooking these descriptive hidden labels.

```json
{
  "id": 45,
  "name": "Stone Marker",
  "position": [10000, 20000],
  "radius": 80,
  "marker": "unmodeled",
  "guidepost": {"region": "Triet Desert", "discovery_flag": 901}
}
```

The map menu uses these same entries through its direct
`world_map.landmarks` reference in `game/menu-data.json`. Rename a location or
move its `position` here to change both world travel and the map display. Map
points are derived at 200 world units per image pixel. `map_listed: true` includes
the location in the menu once visited; omission hides it. The menu lists visited
places in numeric ID order, independently of contact priority in this document.

Locations can own `shops: [0, 1]`, referring through `world_map.mappings` to the named shops in
`game/menu-data.json`. Omission means no shops. Optional `shop_variants` select a
replacement list when a saved script global reaches a threshold, for example
`{"global": 62, "at_least": 500000, "shops": [16, 50]}`. The last matching variant
wins. `global` is the word index in saved `script_globals`; these numeric state
selectors remain the stable references used by this landmark document; shop
captions and stock are editable under their named menu owners. An optional
`visit_alias` records another location's ID as visited, as the two ruined/rebuilt
Luin entries do with location 7. Omission records this location's own ID.

The position above is an editing example. Positions use `[east, south]` map
coordinates. Omitted `height` follows terrain; explicit `height: 0` means sea
level. Interaction defaults to `active`; `disabled` suppresses contact and
`blocked` keeps the existing blocked-entry behavior. `automatic` defaults to
false, and absent `entry_overrides` means ordinary return placement.

A marker is `field_point`, `unmodeled`, or an object such as `{"model": 11}`.
Model IDs use `world/markers/mappings.json`. Sylvarant uses the local ID;
Tethe'alla adds 256, so local marker 16 uses mapping 272. This is the same world
namespace convention used by locations. An omitted marker means
`none`; marker visibility and interaction are independent. Field points retain
the existing foot-only contact behavior; unmodeled locations retain their
location behavior without drawing a marker model.

Marker artwork lives in named folders such as `world/markers/novas-caravan/`,
`luin-ruins/`, `luin-rebuilding/`, and `ozette-destroyed/`. Each has a `model.json`,
its GLB and textures directly beside it. Animated portals also have a
`portal-loop.glb`. The two worlds share `stone-guidepost/` and `discovery-point/`;
their portal models remain distinct. Common `luin-cliffs.ktx2`,
`ozette-ground.ktx2` and `portal-glow.ktx2` live directly in `world/markers/`.
Editing one of these files changes all references to it. To customize just one
use, copy the resource and change that model's path or its single mapping entry.
For example, a mod containing `{"272":"my-guidepost"}` in the marker mappings
changes Tethe'alla's guideposts while retaining every other base binding.

The first matching location wins overlapping contact checks, so list order is
intentional. IDs remain independent of position in the list: reordering entries
does not retarget scripts, rewards or requirements. The current script/save
namespace distinguishes Sylvarant and Tethe'alla. The current game services and
save state accept IDs 1–98 and 257–337 respectively; adding locations beyond
those ranges requires further runtime work. Keep existing IDs with their
locations unless the referring scripts are edited too.

A guidepost's `region` is its displayed caption. `discovery_flag` records that
it has been read and is set along with optional `unlock_flags`. There are no
null flag slots or source string-pointer IDs. The guidepost sequence follows
location order across Sylvarant and then Tethe'alla; the world script iterates
that sequence to update discovered markers.

Entry overrides preserve their authored order. `direction`, when present, is
0 east, 1 southeast, 2 south, 3 southwest, 4 west, 5 northwest, 6 north, or 7
northeast. `heading` and `camera_yaw` are radians; an omitted value retains the
ordinary return behavior. A mount override names `foot`, `noishe`, `ship` or
`rheairds`. `placement` explicitly selects `fixed`, `landmark_center` or
`perimeter`. Unknown/native placeholder location captions and marker-model
names still need further review.

## Camera animation and cinematic settings

Camera motion is a standard GLB animation with two named animated points:
`Camera position` and `Camera target`. The first carries the viewpoint and full
camera rotation, including roll; the second carries the authored target point.
These are animated scene nodes. Keep their names, but their node order and parent groups
can change. Translating or rotating a parent group moves the corresponding path.
The reader supports static transforms and linear, step and cubic interpolation.

GLB coordinates use Y-up and timestamps use seconds. Gameplay coordinates
`[x, y, height]` correspond to GLB `[x, height, -y]`. Each GLB contains one
animation. In Blender, use 30 fps to match the resource-frame clock and export
both points together as one animation (the **Active actions merged** export
mode). Keep animations enabled. Retain the two points when adding an editor
camera or a tracking constraint for preview. Export the position node's rotation
as well as its translation. Runtime playback preserves that rotation, including
roll. Actor-relative aiming overrides use the authored up direction.

A field's `scene.json` maps its existing camera resource IDs directly to GLBs.
A single trajectory normally uses `camera.glb`; multiple trajectories use
`camera-1.glb`, `camera-2.glb`, etc. Rename the file and update that path to give
an identified scene a more descriptive name. Script IDs stay unchanged. The two
title backgrounds share their paths under `ui/title/`.

`world/cinematics/mappings.json` selects named scene folders, such as
`izoold-to-palmacosta`, `thoda-geyser-outbound` and `rheairds-run-out-of-mana`.
Each actor's model, GLB and clips sit directly beside `cinematic.json`, with names
such as `lloyd-rheaird.json` and `lloyd-rheaird-motion-0.glb`. The `actors` object
maps local controller IDs to these model paths. Its separate presentation settings
keep those same IDs; renaming a file does not change actor dispatch.

Common textures live in `world/cinematics/artwork/`, named after their first
scene/actor owner. A shared image edit affects every model that references it.
Copy the image to a new path and update one model's texture reference to make
an independent edit. Meshes, material choices and animation bindings remain
independent: no complete cinematic body matched another byte for byte.
The `unassigned-ranch-explosion` scene retains its unknown ranch identity;
its explosion and smoke actors still have descriptive roles. The two ordinary
world encounter symbols retain numbered variants because their narrower identities
are unsupported by the existing evidence.

World cinematics have a direct `camera` path and can contain timed `dialogue`
lines in `cinematic.json`. Omitted dialogue means no lines. `presentation.actors`
contains only overrides; omission keeps a model's ordinary depth/blend/opacity
and UV behavior. Empty audio lists, false `before_dialogue`/`background`/`white`,
absent intro fades and empty flash lists can be omitted. Audio events preserve
list order, including deliberate repeats. Frame/tick numbers in these gameplay
settings retain their documented clocks; the camera GLB itself uses seconds.

## World movement and flight clearance

`world/movement.json` owns shared movement and camera coefficients. Camera
ranges name their view and mount category:

```json
"camera_distances": {
  "close": {"foot": 1200, "mounted": 2800},
  "distant": {"foot": 1800, "mounted": 3400}
}
```

`mounted` covers Noishe, Rheairds and the ship. A view change or mount transition
uses the existing `zoom_transition_ticks` easing. Distances use game world units;
controller tick settings use the 60 Hz update clock. `heading_quantization` and
`camera_yaw_quantization` are scene-transfer steps per radian.

A location in `world/landmarks.json` can own an optional `flight_floor`:

```json
"flight_floor": {"height": 1000, "margin": 50}
```

It uses the location's position and radius, extended by `margin`. The example
sets a minimum obstacle height of 1000; the movement document's shared
`flight_clearance` is applied above that height. `active_only` defaults to true:
the floor disappears when the location's interaction is disabled. Set
`"active_only": false` for a permanent obstacle. Removing `flight_floor` removes
this additional floor; terrain clearance still applies. Height plus the shared
clearance must fit below `maximum_altitude`.

Independent circular obstacles stay in `movement.json` under
`flight_zones.sylvarant` or `flight_zones.tethe_alla`. Each contains `position`
(`[east, south]`), `radius` and `height`; an omitted world list means no extra
circles. Overlapping circles and location floors use the greatest height, and
footprints wrap across world seams. Zone list order does not change the result.

The `collision` object in `world/movement.json` contains the neighborhood
`radius`, `ground_probe_half_extent` and `ship_probe_half_extent`, all in world
units. Ground and ship queries require clearance at all four probe corners.
There is no separate collision-rule file or numeric response matrix. Ship travel
rejects overlapping land even when a water face is encountered first.

## Victory selection, defense and recoil

A character's victory costumes select `healthy-party`, `injured-leader`, `ordinary`,
`rare` and `flawless` performances. These are gameplay selection roles, not names
for the gestures. Colette's story state and Presea's recovery have existing special
selection rules; Colette can also use the flawless slot regardless of party damage.
The rare slot is the one-in-ten alternate to the ordinary slot. Independent costume
clips remain separate; identical choreography still shares a named timeline.

`battle/victory/groups.json` is an ordered list. Character, participant and optional
leader names resolve through `battle/party/mappings.json`. Group IDs, conditions,
priorities and encounter request IDs remain explicit. An ordinary group's gate
specifies random sample bits: `{"set":[0]}` requires bit 0 to be one;
`{"clear":[0,1,2]}` requires those three bits to be zero. These preserve the exact
sample tests and correlations, not just the nominal probability. Voice bindings
are unchanged.

`battle/victory/lineups.json` contains the ground-plane `[x, z]` positions for
the `two`, `three` and `four` featured characters. Each row has four slots.
Dialogue participants take the first slots in their listed order. For an ordinary
celebration the winner goes first, followed by active party members who gained a
level, in party order. Spectators fill the remaining slots. A single featured
character stands at the center of a party arc. A missing or malformed lineup
file uses this arc with the selected speaker at its center in tolerant mode.
Set `fixed_result_view` in an
arena's `arena.json` to hold the camera directly in front throughout its zoom.

`battle/defense-system.json` names its four component enemies through the existing
enemy mapping. `arm_joints` lists the core GLB's four exact joint names in formation
arm order. A model edit can rename these joints by updating the bindings too;
there is no runtime dependency on a PA name prefix. Deployment uses a named body
motion selector. Repair timings, percentages, placement and messages stay together.

`battle/recoil.json` maps hit recoil request IDs to `horizontal` and `vertical`
impulses. The IDs remain explicit so reordering JSON cannot redirect a hit.
Guard recovery bonuses use character names from the party mapping. Only the nine
playable characters have default bonuses; original unused catalogue rows are not
published. Formation `statistics_variant` selects that enemy's independent stats
and reward row. `texture_variant` selects an atlas row and `weapon_variant` a carried
weapon variant. These three choices are independent; unsupported identities remain
numbered rather than receiving invented names.

## Defaults and shared geometry

Identical mesh parts within one model, equipment item or effect bank can reference
one GLB. Their ordered part declarations, material settings, attachment roles and
animation choices remain separate. Editing that GLB changes all its references;
copy it and change one part's `mesh` path for an independent edit. Distinct model
owners and the base/alternate world terrain remain independently editable.

Enemy actions omit an empty `policy`; its default has no special restrictions.
Monster List entries omit empty `weaknesses` and `resistances`, and all-neutral
`affinities`. Preview parts omit all-zero `uv_offsets`. Nonzero settings stay
explicit. An absent UV list supplies zero for every material, while a provided
list preserves material order, including any zero rows among nonzero rows.

Other empty or zero values can be meaningful: an empty effect program keeps its
request slot, an empty behavior object enables that behavior with defaults, and
zero colors or palette selections are actual drawing values. Empty overrides may
also intentionally clear inherited settings. Do not remove them indiscriminately.
