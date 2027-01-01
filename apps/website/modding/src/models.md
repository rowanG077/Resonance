# Costumes, models and animation

The Traveller example gives Lloyd a new costume key while reusing installed
artwork. It also makes him perform a greeting as he enters a field. This
lets you learn how an actor, an outfit, a rig and a motion fit together
before exporting any artwork.

```sh
./resonance --no-default-mods --mod mods/traveller --save-directory local/modding-player
```

Make Lloyd the leader and head east from the Ossa Trail save point into
the next field. Look for the changed outfit, a short gesture, and control
returning after the gesture. Check **Status → Lloyd → Costume** for
**Custom**. With another leader you can distinguish the outfit assignment
from the conditional greeting.

## Give an outfit its own model

Open `mods/traveller/costumes/lloyd/traveller/costume.jsonc`.

```json
{
  "character": "characters/lloyd",
  "battle": "battle/party/lloyd/nobleman",
  "field": "models/field/traveller/lloyd"
}
```

The three appearances are independent. This costume selects the existing
Nobleman battle model, a new field model and, by omitting `world`, Lloyd's
usual world model. An omitted field or battle model falls back through
the character's initial costume.

Where is the field model file? Traveller creates the entry in `overlay.sym`.
These are the relevant lines inside its `Library` patch.

```text
let mut model = library.field_models["models/field/characters/lloyd/nobleman"];
model.native_resource = None;
library.field_models = std::map::insert(
    library.field_models, "models/field/traveller/lloyd", model);
```

The new entry shares the original mesh and texture references. Clearing
`native_resource` leaves the original selector with its original owner.
Inspect the resulting document directly.

```sh
./resonance --no-default-mods --mod mods/traveller --check-mods models/field/traveller/lloyd/model.jsonc
```

For a repaint that only applies to this costume, point the new model at
a new KTX2 path in your mod. Replacing a shared image at its original path
repaints every consumer.

Model textures also accept names such as `paint#coat`. Put the whole image
in `media/paint/coat.ktx2` and use `"paint#coat"` in the model's `textures`
list. A sprite region from an effect sheet cannot serve as a model texture.

Each part has its own lists of `textures`, `clips` and `secondary_motion`.
Omitted lists start empty. To change the same setting on a body and its
outline, edit both entries or loop over the parts in a script patch.
Preserve slot and part order where an attachment or animation addresses
a numbered part.

The native selector table in `bindings/field-models.jsonc` distinguishes
resident actors from standalone archive slots. A standalone slot below 53
uses `0x24000000 + slot` in that table. For example, Noishe keeps selector
`32` and the separate object in slot 32 has selector `603979808`. Refer to
each model by its own name in a script, for example
`library.field_models["models/field/unidentified/standalone-model-32"]`.
A field-local slot still takes priority when the original script requests it.

## Bind a greeting

Look at `mods/traveller/animations/traveller/greeting/animation.jsonc`.

```json
{
  "bindings": [
    {
      "actors": ["models/field/traveller/lloyd"],
      "parts": [0],
      "motion": "models/field/characters/lloyd/nobleman/motions#motion-112"
    }
  ]
}
```

The [named motion](resources.md#replace-one-media-member) `motion-112`
plays on part zero. The script uses the animation bank key
`animations/traveller/greeting`. That bank tells the engine which actor
and part receive the motion.

Read `mods/traveller/fields/ossa-trail-0350/scenario.sym.patch` in two
passes. At entry it calls `set_character_costume` with the character and
costume keys. Before returning field control it checks the leader, plays
the greeting once, waits for `ActorAnimation`, and restores automatic
animation. The wait and restoration are as important as selecting the clip.
Walking away should look normal.

When spawning an actor, choose a **character key** if the actor should
follow the party member's wardrobe. Choose an explicit **model key** when
the scene needs a particular costume even after an outfit change. For
example, a flashback can use `"models/field/characters/lloyd"` to show his
original outfit while the player continues to wear Traveller outside the
scene. See the [resource arguments](language-reference.md#resource-arguments-in-scenarios)
for the supported key types.

## Substitute a clip

1. Copy `mods/traveller` to `workshop/greeting`. Leave the paths inside
   the mod intact.
2. Put a compatible GLB with one animation at
   `workshop/greeting/animations/traveller/greeting/wave.glb`.
3. Set `motion` to `"animations/traveller/greeting/wave.glb"` in that
   copy of the bank. For a quick test without exporting anything,
   keep the original bank and change just `#motion-112` to
   `#motion-116`. Launch with `--mod workshop/greeting` alone.
4. Repeat the entrance and watch the hands, feet and return to walking.
   A frozen limb can indicate a joint-name mismatch. A looping clip can
   keep a wait from completing.

To make your own wave, [edit the greeting in Blender](animation.md#edit-in-blender).
The same chapter covers [joint names and model exports](animation.md#rig-and-channel-rules),
relative attack poses and hair or cloth simulation.

## Before removing Traveller

Saves can retain the costume key. Choose **Default** under
**Status → Lloyd → Costume**, confirm and save again before disabling
Traveller, or keep the dedicated save and mod together.

## Parts and visibility

A field's `actors.jsonc` lists individual model keys, reusable groups and
local entries in `models`. An entry can include a numeric `selector`
to override a shared route. Check `local_resources` for field-only IDs. A local entry like this one
starts with all geometry visible.

```json
{"model":"models/field/characters/lloyd/nobleman","hidden_geometry":[]}
```

Omit `hidden_geometry` to inherit the model's list. Nobleman normally
hides `kk01` and `kk00`. In a field, hiding an indexed joint also hides
meshes below it. The skeleton still moves. Showing the joint again
preserves each child's own visibility. Meshes with no indexed ancestor
or joint of their own stay visible.

For scenery, `"autoplay":true` starts the base clip on entry.
`"reset_pose":true` starts each sample at rest. Higher slots overwrite
only the transform channels and visibility they key. Clear a slot to
reveal the layers below it. Omit `reset_pose` to keep the last pose on
joints that no controller updates.

Keep the local Z-up basis of display meshes and clips. Collision and
camera GLBs use Y-up. Rotating a display root alone can move gameplay
attachments. Figurines and previews can reuse a body with independent
pose, scale and visibility. Copy the mesh and redirect just the preview
if it needs different geometry.

## Materials and draw order

The position of each entry in `materials` is the GLB mesh index. Each
mesh has one entry and each entry needs a `draw_order`. For example,
the fourth entry in the first part of the Nobleman model selects texture
0 from the part's `textures` list for mesh 3.

```json
{"blend":true,"color":{"texture":0},"draw_order":7}
```

Lower numbers draw first. Preserve Steam's draw groups when changing
materials. A translucent foreground that writes depth can hide a layer
drawn later. If an editor rearranges meshes, update the assignments and
check scripted mesh selections too.

| Setting | Effect |
| --- | --- |
| `color`, `multiply` | Select texture slots. Use two UV sets for [crossing water highlights](martel-chamber.md#tell-the-game-what-to-load). Vertex color contributes by default. |
| `blend`, `additive` | Both default to false. Enable `blend` for standard transparency. `additive` takes precedence and adds alpha-weighted color while preserving the background. |
| `alpha_cutoff` | Discard samples below this byte value. The default 1 discards transparent pixels. Use 129 to keep alpha above 128. |
| `depth_write` | Defaults to true, independently of blending and the cutoff. |
| `cull` | Defaults to `"back"`. Use `"front"` on an expanded outline shell with the body's winding. Steam's inward-facing equipment shells already use the correct winding for back-face culling. |

Model texture bindings use normalized UVs. `wrap_u` and `wrap_v` accept
`repeat` (default), `mirror` or `clamp`. Filtering defaults to linear.
Check `nearest_min`, `nearest_mag` and `mipmapped` before changing it.
Some imported repeating textures have expanded edges. Keep their per-axis
`scale` fractions when [repainting](interface.md#textures-and-palettes).
The mesh already includes the adjustment and animated offsets follow it.

Physical geometry has one row per draw in `draws`. Give the row an explicit
`draw_order` and a GLB `mesh` index. Omit `mesh` for an empty draw that
only sets material state. A `node` names a joint. Each
`recipe` runs in order from vertex color and can multiply, replace,
decal, blend, add or subtract textures, apply a default-view texture or
multiply by vertex color again. Omit the recipe for vertex color alone.
`"recipe":"inherit"` requests the caller's material state and
`"textures":"caller"` requests its images. Preserve empty draws and
the order of operations when changing a single stage.

## Equipment and trails

Follow `items/ancient-rod/item.jsonc` through its `model` key to
`meshes/equipment/ancient-rod/equipment.jsonc`. An item's category
determines whether its model attaches as a weapon or shield. Omit
`model` for equipment with no visible attachment.

- A battle body's `attachment_nodes` maps slots to exact GLB joint names.
  Lloyd's default body uses `kk00` and `kk01`. Equipment has numbered
  `parts` with ordered `layers`. Outlines normally follow the primary
  layer. Resources in `independent_layers` use their own rig and clock.
  Enemy definitions include their bodies and attachments directly.
- The rod's `trails` entry for part 0 connects `KI00_BONE01` and
  `KI01_BONE02` with `red-tapered` from `battle/trails.jsonc`. Give two
  or three primary joints in ribbon order. Repeats are valid. Remove
  that entry to disable the trail.
- You can supply an inline `material` with linear RGB `color`. Trails
  default to additive blending. For a textured trail, select a `texture`
  source (`common` or `enemy`), slot, palette and pixel `rectangle`.
  Set `material.fixed_variant` to `true` to keep the base palette and
  color during highlights and elemental attacks.
- A costume's optional `weapon_prop` changes appearance for an encounter.
  In `battle/party/zelos/narcissist/party.jsonc`, `minimum_game_clears`
  is 1 and `one_in` is 16. After one clear the selected `equipment` has
  a 1 in 16 chance to appear. Inventory and combat stats stay the same.

## Texture-coordinate motion

One UV unit spans the image. A scene part or preview's
`texture_animations` can pair a `texture` with a `sequence` of offsets.
Write the sequence as a list, even for one segment. The selected clock
supplies ticks. For example, this layer holds its first offset for twenty
ticks before starting to scroll.

```json
{
  "texture": 0,
  "interpolation": "scroll",
  "sequence": [
    {"kind":"hold","ticks":20},
    {"kind":"scroll","ticks":1000,"step":[0.001,0.001]}
  ]
}
```

| Segment | Result |
| --- | --- |
| `{"kind":"scroll","ticks":1000,"step":[0.001,0.001]}` | Start at the optional `origin` and add the step each tick. |
| `{"kind":"cycle","ticks":500,"turns":[2,-5]}` | Wrap twice horizontally and five times in reverse vertically. |
| `{"kind":"atlas","grid":[1,8],"interval":20}` | Show eight rows for 20 ticks each. Cells run left to right, then down. Defaults are `first` 0, `interval` 1 and `frames` equal to the full grid. |
| `{"kind":"hold","ticks":20,"offset":[0,0.5]}` | Stay at the given offset for 20 ticks. The default offset is zero. |
| `[0,0.5]` | Use this offset for one tick. |

`delay_ticks` holds the first value. `loop_from` selects the tick to
return to, so setting it to the last tick freezes the ending. Both
default to zero. The expanded sequence must fit in 36,000 ticks.

Field bindings put `actor`, `texture` and `clock` outside
`motion`. For a sequence, use `"kind":"timeline"` inside `motion`.
For continuous scroll, use `"kind":"scroll"` with `velocity`, as in the
[Glass Choir fountain](martel-chamber.md#tell-the-game-what-to-load).

Equipment uses `uv_animation` by part, with separate `primary` and
`independent` controls. The Ancient Rod's independent layer scrolls
texture 0 (the default) by `"step_milli_uv":[0,20]`, one vertical
repeat every 50 simulation ticks. Steps range from −1000 to 1000 and
optional `offset_milli_uv` from −999 to 999. For `atlas`, give `rows`,
`ticks_per_frame` and optionally a list of row indices in `frames`.
`effect_every_ticks` controls periodic effects separately.
