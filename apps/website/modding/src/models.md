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
repaints every consumer. Check each part's own settings as well as
`shared`. A part can replace the whole shared texture or motion list.
Preserve slot and part order where an attachment or animation addresses
a numbered part.

## Bind a greeting

Look at `mods/traveller/animations/traveller/greeting/animation.jsonc`.

```json
{
  "bindings": [
    {
      "actors": ["models/field/traveller/lloyd"],
      "parts": [0],
      "motion": "models/field/characters/lloyd/nobleman/animations/motion-112.glb"
    }
  ]
}
```

This sends one motion to part zero on a particular model. The script uses
the animation bank key `animations/traveller/greeting`. Supplying the
motion filename to that script argument would skip the bank that tells
the engine where it belongs.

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
scene. See the [resource arguments](https://github.com/rowanG077/Resonance/blob/main/docs/symphonia-script.md#resource-arguments-in-scenarios)
for the supported key types.

## Substitute a clip

1. Copy `mods/traveller` to `workshop/greeting`. Leave the paths inside
   the mod intact.
2. Put a compatible animation-only GLB at
   `workshop/greeting/animations/traveller/greeting/wave.glb`. For a first
   test, use another existing clip from the Nobleman rig locally.
3. Set `motion` to `"animations/traveller/greeting/wave.glb"` in that
   copy of the bank. Launch with `--mod workshop/greeting` alone.
4. Repeat the entrance and watch the hands, feet and return to walking.
   A frozen limb can indicate a joint-name mismatch. A looping clip can
   keep a wait from completing.

Export one glTF 2.0 animation per GLB. Keep unique joint names and the
source rig's transform helpers. Unanimated components use rest values.
A `joints` map can handle exceptions. The
[animation guide](https://github.com/rowanG077/Resonance/blob/main/docs/motion-format.md)
covers Blender settings and joint mapping. A model export has additional
rig requirements beyond an animation-only file.

Battle actions can also use **reference-relative** motion. Ghost Wolf
sets a specific idle clip and frame as its reference. Its GLB supplies
offsets relative to that pose, while movement across the arena comes
from the [action timeline](artes.md). Use its own
[Blender workflow](https://github.com/rowanG077/Resonance/tree/main/mods/ghost-wolf#animation-source)
for the 120 FPS source file. Ordinary absolute clips omit `reference`.

## Before removing Traveller

Saves can retain the costume key. Choose **Default** under
**Status → Lloyd → Costume**, confirm and save again before disabling
Traveller, or keep the dedicated save and mod together.
