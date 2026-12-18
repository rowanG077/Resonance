# Give a boss a signature attack

In [the Glass Choir](martel-chamber.md), the party awakens the Glass
Golem. Its raised fist warns you to move. As the Golem winds up,
a seal appears on the floor, then the strike drives a ring of glass up
through the stone. The player can back away, guard, or risk finishing
a combo before the blow lands.

![Shatter Chime in combat. The guardian has brought its fist down and clusters of glass rise through the floor.](images/shatter-chime.png)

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

## Grow a crystal from the floor

Pause at tick 50 and switch views with **V**. Look at the two smaller
crystals branching off each tall one. Their silhouettes change with the
view because each cluster is a 3D mesh. The floor seal stays flat.

The `prism` template uses `kind: "model_particle"`. Follow its
`binding.slot` to entry `0` in `artwork.models`. Its first layer loads `battle/effects/martel-chamber/glass-choir/cluster.glb`.
The bottom of each crystal extends below the mesh origin. The arena
hides those roots, giving the glass a broad base as it breaks through.
The standalone preview has no floor, so you can see both ends.

The `prism` template uses three settings to make it grow.

- `model_ground_relative` places the mesh at floor height. Its origin
  stays still throughout the effect.
- `angles` starts with −90° around X. This turns the mesh's local Z
  axis up. Each spawn changes the second angle to vary the direction
  the smaller crystals lean.
- `geometry.Size` scales the mesh along its local axes. The first
  two values keep the base at 75% of its original width and depth.
  The third starts at 0.02, just 2% of full height. Negative
  acceleration slows the rise as the tips reach their full height.

To try a taller cluster, change the third number in `Size.velocity`
to `0.19` and the third in `Size.acceleration` to `-0.019`. Press
**R**, then step through ticks 42–52. The roots stay in place.
To change the shape, edit `glass` in `tools/martel_chamber_arena.py`
and regenerate the [arena and models](martel-chamber.md#build-a-round-arena).

The separate [glass hit](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/battle/effects/martel-chamber/glass-hit/effect.jsonc)
borrows the same atlas for the star and spins five copies of
`shard.glb` away from the contact point. Change its `glint` color and preview it separately.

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

At the end of `overlay.sym`, `cut` copies the first row from the ordinary
Golem. It keeps the walking approach and difficulty settings. Setting
`return_to_formation` to `false` lets the guardian keep pressing forward
between swings. Every other row inherits that choice and the
`DoNotRepeat` rule.

Follow the three distances for Shatter Chime.

```text
let mut chime = cut;
chime.execution = Some("battle/artes/enemies/martel-chamber/shatter-chime");
chime.weight = 30;
chime.approach_range = 102;
chime.range = [0, 215];
```

The boss can **choose** Chime when the gap between bodies is at most
215 units. It then **walks** until the gap is at most 102. When the
fist lands, the action checks for **contact** within 210 units of the
Golem's center. A player who backs away during the windup can escape.

| Move | Eligible when | What to watch for |
|---|---|---|
| Double Cut | Gap 0–180 | One slow spin with two sweeps, right fist first and left fist second |
| Shatter Chime | Gap 0–215 | A slow, protected slam that hits all around the boss |
| Prism Rush | Gap 155 or more | The Golem spins through the front line, then lowers its arms as it turns back |
| Crystal Rain | HP 88% or less | Three delayed strikes aimed at the farthest party member |
| Glass Choir | HP 60% or less, once | Four bands alternate between a hollow ring and a filled disk |
| Afterimage | HP 60% or less, gap 0–200 | A harmless dash leaves a gold trap at the starting point |

If only Double Cut and Shatter Chime qualify, Chime gets 30 chances
out of 68. The first row also serves as a fallback when the target is
out of range. Keep a basic attack there.

**Rehearse one move.** Replace the final assignment to
`warden.rules.actions.rows` with these lines. Clearing the predicate
allows the single remaining move to repeat.

```text
chime.requirements.predicates = [];
warden.rules.actions.rows = [chime];
```

Restart with the working copy and examine the glass block after solving
the puzzle. Try guarding once and moving clear once.

```sh
./resonance --no-default-mods --mod workshop/choir-full --save-directory local/modding-player
```

Restore the full list before the next exercise.

```text
warden.rules.actions.rows = [cut, chime, rush, rain, choir, echo];
```

## Make each fist hit as it passes

Open `battle/artes/enemies/martel-chamber/double-cut/action.jsonc`.
The spin clip makes one full turn in four animation frames. It starts
at tick 20 with a four-tick blend. After the blend, the clip advances
at 0.05 frames per tick. The two `animation_rate` events speed
it up to 0.1 at tick 30 and slow it back to 0.05 at tick 64. By tick 70
the Golem has turned once and can ease back into its resting pose.

Double Cut follows a curled finger inside each fist. On this model,
`"body_bone": 25` selects the right finger (`ns_Bone_yubi02_02_R`)
and `"body_bone": 14` selects the left (`ns_Bone_yubi02_02_L`).
These joints sit near the middle of the clenched fists, so the inner
edge of each sweep can catch a fighter standing close to the Golem.
Each fist gets a 15-tick contact window, starting at ticks 30 and 50
respectively. Try guarding the first sweep and stepping away before
the second.

Prism Rush uses `"groups": [0, 1]` to select both hand markers
(`at00_Bone_te_L` and `at01_Bone_te_R`) in one contact window.
Either fist can catch a passing fighter, with at most one hit per fighter.
The Golem walks until the gap is at most 400 units before starting
the rush. If you increase `rush.approach_range` too far, the first
fist can swing past before the Golem reaches its target.

## Turn the puzzle into an attack

The four bands from the pillars return in order from widest to narrowest.
Each band lights up 41 ticks before the first crystals rise. Try the
effect from above with **V**.

```sh
./resonance --no-default-mods --mod workshop/choir-full --preview-effect battle/effects/martel-chamber/glass-choir
```

| Hollow ring on beats 1 and 3 | Filled disk on beats 2 and 4 |
|---|---|
| ![A cyan ring leaves bare stone at the Golem's feet.](images/choir-outer.png) | ![The gold disk covers the center and leaves the party safe outside it.](images/choir-inner.png) |
| Get close or stay beyond the outer edge. | Back away or guard. |

Open [the action](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/battle/artes/enemies/martel-chamber/glass-choir/action.jsonc)
beside [the effect](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/battle/effects/martel-chamber/glass-choir/effect.jsonc).
The first and third contacts use a `ring` with radius 235 and width 250.
The bright band runs from 235 to 485 units. The other two contacts
use a `cylinder` of radius 187. Players can read the attack by shape
even with the sound off.

The markings appear 46 ticks apart. The action requests the effect at
tick 0. Because the effect starts one update later, effect tick 0 falls
on action tick 1. The first crystals rise at effect tick 41, right as
contact starts at action tick 42. The next three contacts start at
action ticks 88, 134 and 180.

Each wave of glass starts at the inside of the marked area and spreads
outward. For the first ring, compare the `spire` spawns at
effect ticks 41 and 43. The first eight clusters grow at radius 313,
then the next eight rise at radius 401. Both rows stay within the
marked band. The camera pulls back for all four strikes. Reaction
armor ends just after the last strike, leaving time to counterattack.

**Try it first.** In the overlay, temporarily change
`choir.requirements.hp_percent` to `Some(100)`. The `priority` flag
makes the boss choose Choir as soon as it qualifies. Keep
`once_per_battle` enabled so you can also see it return to its other
moves. Restore `Some(60)` afterward.

## Leave a trap on the floor

Crystal Rain places a projectile at the target's feet three times,
at ticks 0, 21 and 42. Open
`battle/projectiles/martel-chamber/fall/projectile.jsonc`.

```json
{{#include ../../../../mods/martel-chamber/battle/projectiles/martel-chamber/fall/projectile.jsonc}}
```

`target_floor` takes the target's position when the projectile appears.
Zero velocity keeps the mark there as the target runs. At age 39 the
crystal lands. With `survives_contact` and `repeat_limit` set this way,
two characters standing together can each be hit once per crystal.

A projectile runs tick 0 of its `birth` effect when it appears and
tick 1 during the same update. In both `fall` and `mirror`, the six
`spire` clusters start at effect tick 40. That puts them on the first
update that can hit a fighter, when the projectile is 39 ticks old.

Try interrupting the Golem as soon as the first circle appears.
Watch what happens to the crystal above it.

Compare this with `mirror/projectile.jsonc` in the same directory.
Afterimage uses `actor` as its origin, leaving the gold mark where
the Golem started. The mark bursts at tick 39 while the Golem is
still moving. Step outside the mark and use the time it takes the
Golem to turn around to counterattack.

Finish by checking that a regular Golem still uses its original attacks
and that victory in the chamber
[restores the teleporters](martel-chamber.md#power-both-pads-and-preserve-the-original-story).
