# Give a boss a signature attack

In [the Glass Choir](martel-chamber.md), the party awakens a glass
Golem. Its raised fist warns you to move. As the Hollow Bell winds up,
a seal appears on the floor, then the strike drives a ring of glass up
through the stone. The player can back away, guard, or risk finishing
a combo before the blow lands.

![Shatter Chime in combat. The guardian has brought its fist down and ten prisms surround it.](images/shatter-chime.png)

Use the full room project for this chapter. If you haven't made a working
copy yet, copy [the entire mod](https://github.com/rowanG077/Resonance/tree/main/mods/martel-chamber)
to `workshop/choir-full`. All the paths below are inside that copy.
You can work on the effects before you play through the temple.

## Give the guardian a glass surface

Find `let mut glass` in [overlay.sym](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/overlay.sym).
The Golem already has the right shape and a good heavy swing. Keep the
mesh, skeleton, outline and animation slots. Change the surface on the
body, which is part zero.

```text
let mut glass = library.preview_models["models/previews/monsters/golem-0058"];
glass.parts[0].textures = ["models/previews/martel-chamber/hollow-bell/glass.ktx2"];
glass.parts[0].materials[0].blend = true;
library.preview_models = std::map::insert(library.preview_models, "models/previews/martel-chamber/hollow-bell", glass);
```

In the imported model, `shared.textures` supplies the default list. Giving
the body its own list overrides that default. The first material still
samples texture zero. Here the glass is an illustration painted for those
texture coordinates. Highlights and shaded facets are baked into the
picture. Alpha blending lets a little of the background show through.

**Try a repaint.** From a source checkout, use the [texture tool](interface.md#replace-pixels-while-keeping-the-layout)
to open the guardian's 1024 × 1024 sheet.

```sh
cargo run -p resonance-media-tools -- decode workshop/choir-full/models/previews/martel-chamber/hollow-bell/glass.ktx2 --output glass.png
```

The face is at the top center. The two round gold shoulder inlays sit
on opposite sides below it. Paint the gold rims red, keeping the alpha
channel and the position of each design. Save as `ruby.png`.

```sh
cargo run -p resonance-media-tools -- convert ruby.png --output workshop/choir-full/models/previews/martel-chamber/hollow-bell/ruby.ktx2 --transfer linear
```

Change both occurrences of `glass.ktx2` to `ruby.ktx2` in the overlay.
The first belongs to `statue`, the field model that appears as the engraved
block fades. The second belongs to `glass`. Follow that **model
key** to both of its consumers. The monster's `preview` selects the Monster
Book artwork. The enemy's optional `artwork` selects the battle model.
The `Some(original)` arm keeps the existing attachments and changes just
`model`. Both point at the same new entry. Ordinary Golems still point
at the original one.

## Paint the warning on the floor

```sh
./resonance --no-default-mods --mod workshop/choir-full --preview-effect battle/effects/martel-chamber/shatter-chime
```

Press **V** to look down on the ring. Pause, press **Home**, then step
with **Right**. Open the [particle program](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/battle/effects/martel-chamber/shatter-chime/effect.jsonc)
beside the preview.

- **Tick 0.** The seal is a single square. Its `fixed_world` orientation
  and X angle of −90° lay the picture on the floor. A small vertical
  offset keeps it clear of the floor surface. Change the Z angular
  velocity from 1.3 to −1.3 and reload with **R** to reverse the spin.
- **Ticks 42 and 43.** Ten clusters of prisms rise in two groups of five.
  Their X and Z offsets place them around a circle of radius 172. Change
  one offset to see which cluster it controls.
- **Tick 50.** Smaller splinters start flying outward. The glints and
  light use additive blending while the actual shards use alpha so
  their darker violet facets survive against a bright arena.

**Keep the base of a crystal on the floor.** The prisms are billboards.
They face the camera, so looking down on the ring tilts them. Press
**V** again for the front view. In the first `prism` spawn at tick 42,
temporarily change `birth.angles` from `[0, 0, -17]` to `[0, 0, 0]`.
Reload with **R** and step through ticks 42–50.

The upright sprite grows around its center. Its height starts at 16,
grows by 24 per tick and slows by 2.9 per tick. The center starts at 8,
rises by 12 and slows by 1.45. That's half of each value, so the bottom
edge stays at floor level. By the time you see tick 42, the first update
has made the prism 40 units tall and raised its center to 20.
For a taller crystal, try 30 for the first
number in `size_velocity` and 15 for the second number in `velocity`.
To keep this crystal upright from either view, also set `orientation`
to `"fixed_world"` in the `prism` template's `visual` block. This stops
all ten prisms from turning with the camera.

The separate [glass hit](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/battle/effects/martel-chamber/glass-hit/effect.jsonc)
borrows the same atlas. A single bright star and five chips mark a
contact. Change its `glint` color and preview it separately.

```sh
./resonance --no-default-mods --mod workshop/choir-full --preview-effect battle/effects/martel-chamber/glass-hit
```

## Time the blow

Read [the action](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/battle/artes/enemies/martel-chamber/shatter-chime/action.jsonc)
from top to bottom. This is a new martial timeline using one existing
motion twice.

```json
{{#include ../../../../mods/martel-chamber/battle/artes/enemies/martel-chamber/shatter-chime/action.jsonc}}
```

1. The slow pose and glowing circle give the player time to react.
   `reaction_armor` suppresses flinching for 50 updates. The boss can
   still take damage. Without it, a fast party can interrupt nearly
   every attempt.
2. The second pose starts partway through the same clip and speeds up
   the downswing. The fracture sound comes just before contact. With
   the [one-update delay](prism-cross.md#key-an-original-performance)
   before the first effect tick, the two waves of crystals start at
   action updates 43 and 44.
3. The contact is a cylinder centered on the body. It opens on update
   44 for six updates. The cylinder can hit one opponent per update.
   It skips opponents it has already hit, so it can catch several
   over those six updates without hitting anyone twice. Changing the
   number of shards has no effect on the damage radius.

**Experiment with reach.** Reduce `radius` from 210 to 120 for one
attempt. The outside edge now looks dangerous even though the attack
can miss a nearby fighter. Restore 210, or move the crystals inward
and shrink both dimensions of the seal to match the new range.

## Let the boss choose

At the end of the overlay, `chime` copies the first AI row and keeps
its `"walk"` approach and difficulty settings. The overlay raises
`approach_range` from 160 to 175 units, the maximum gap at which the
guardian can stop walking and start the attack. The action itself
sets the damage radius to 210 units.

Point `execution` at the new action and append the row to the copied
enemy's list.
Its weight of 55 competes with the two original weights of 50 when
all three actions are eligible. It doesn't mean a 55% chance.

For a quick rehearsal, temporarily replace the line containing
`std::list::push(warden.rules.actions.rows, chime)` with

```text
warden.rules.actions.rows = [chime];
```

Restart with the working copy and examine the glass block after solving
the puzzle. Try guarding once and moving clear once.

```sh
./resonance --no-default-mods --mod workshop/choir-full --save-directory local/modding-player
```

Restore the append before sharing the mod. Check that the guardian
can also use its two original attacks and that a regular Golem never
uses Shatter Chime. Check that victory
[restores the teleporters](martel-chamber.md#power-both-pads-and-preserve-the-original-story).
