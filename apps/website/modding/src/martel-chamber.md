# Build the Glass Choir in Martel Temple

What would happen if the teleporter took Colette to the wrong room?
We'll put a new room between two existing ones, lay out a path above
a spring and build a puzzle with four bands of light. We'll use the same
field for a treasure chest, two roaming enemies, an optional inscription
and a glass block that turns into the Glass Golem.

![Four bands of light surround the west pillar. An engraved block stands beyond the pillars.](images/glass-choir.png)

## Play the finished room

Get [the complete mod](https://github.com/rowanG077/Resonance/tree/main/mods/martel-chamber)
and keep its folders together under `mods/martel-chamber`. The models,
collision and audio are ready to use. Start with a
[copy of a save](first-mod.md#use-an-existing-save) from before Colette
receives the oracle, or play from a new game.

The command below runs just the chamber. Other mods' saved items and
artes [return when you enable them again](layers.md#disable-a-mod-and-keep-playing).

```sh
./resonance --no-default-mods --mod mods/martel-chamber --save-directory local/modding-player
```

On the first visit, open the door with the Sorcerer's Ring. Take the
teleporter in the hall. After the conversation, try the optional skit
**Just Like the Professor** or set off around the spring. Each stairway leads
to a landing. Explore the side passage on the east landing before you
head to the upper gallery.

**Play before reading on if you want to discover the puzzle yourself.**
The rest of the chapter explains its rules and the encounter. Take a save
before entering. Both pads stay off until the guardian falls.

## Build a first room you can walk around

Start a separate directory, `workshop/choir`, beside the game. We'll use
the same keys as the finished version, so load just one of these mods at
a time. The first version only has the floor, architecture, camera and
a way back. This gives you a place to try changes before introducing
the battle and story.

The field and the [battle arena](#build-a-round-arena) have separate
generators. You can finish this walkable version with just the field
generator. Leave the arena for the full mod.

### Make the geometry

The [Python source](https://github.com/rowanG077/Resonance/blob/main/tools/martel_chamber.py)
builds the meshes from points, colors and triangles. Run this from the
repository root with Python 3.10 or later. If you're using a game download,
save the linked source as `tools/martel_chamber.py` under the game
directory and run the same command there. The generator reads the
temple floor from your imported library. If yours lives elsewhere,
change the path after `--assets`.

```sh
python3 tools/martel_chamber.py --assets local/steam-assets --output workshop/choir
```

It writes four GLBs, including the grille and orb. If you
prefer to start with the supplied models, copy `choir.glb` and
`ground.glb` from the example's `fields/martel-chamber/` into the same
relative directory under `workshop/choir`.

The field borrows its stone, carving and arches from the player's
installed temple. You don't need to copy texture files into the mod.

Open `walk` in the generator. Each cross section of a path is a tuple
`(north, height, west edge, east edge)`. Look at two rows in `EAST`.

```python
(1440,   0, 1010, 1630),
(2130, 240, 1010, 1630),
```

This stairway is 620 units wide. It climbs 240 units over a run of
690. The west stairway mirrors the X coordinates. Both routes meet at
`NAVE`. A second, narrower flight on `BRIDGE` leads to `CHOIR`.

`walkway_segment` builds two versions of each flight.

- **Visible geometry.** `choir.glb` has sixteen treads. Each rises 15
  units. `slab` makes a horizontal quad, and `panel` maps four corners
  to a rectangle of the temple texture. The bronze parts use vertex
  color. `Mesh.band` joins two circles to form a lip or a tapered wall.
- **Walkable geometry.** `ground.glb` has a continuous slope. The player
  climbs it smoothly. The generator splits the walkways at shared edges
  and leaves gaps for the pillars and inscription. A column in the visible model
  alone can't block movement. The collision node carries
  `extras.role = "ground"`.

Look down at the fork before the stairs. The stones keep the same size
as the walkway widens. In `tile_floor`, lay a single grid across all
landings. Cut each tile at the walkway boundary with `clip`. Derive the
texture coordinates from the resulting X and Y positions. Mapping a
whole rectangular texture onto the four corners of a wedge would make
the paving fan out.

![The spring separates the two flights of stairs.](images/choir-stairs.png)

The script uses X east, Y north and Z up. The generator stores the visible
part in the field rig's coordinates on bone 0. For the collision reader
it writes glTF Y-up coordinates `(x, z, -y)`. The north pad at
`(0, 6200, 480)` therefore lies over `(0, 480, -6200)` in the collision file.

### Tell the game what to load

Create the following four text files in `workshop/choir/fields/martel-chamber/`.
First write `field.jsonc`. The containing folder gives the field its
key, `fields/martel-chamber`. Every path inside the document starts at
the content root.

```json
{
  "script": "fields/martel-chamber/scenario.sym",
  "actors": "fields/martel-chamber/actors.jsonc",
  "scene": "fields/martel-chamber/scene.jsonc",
  "collision": "fields/martel-chamber/ground.glb",
  "audio": {"music": ["audio/music/search-a-seal-sylvarant"]}
}
```

Write `scene.jsonc`. Its first part is the room. Its other two parts
are the original teleporter from the temple hall, used twice. Each part
has its own texture slots, numbered from zero.

```json
{{#include ../../../../mods/martel-chamber/fields/martel-chamber/scene.jsonc}}
```

Mesh 0 uses the baked clay of the hall. Mesh 1 uses the second sheet
for the columns. Mesh 2 takes its arches from the altar. Look at `panel`
in the generator. It divides pixel coordinates by 1024, the side length
of each of these square images, to get UV coordinates. A replacement
sheet with the same layout can change the look of the entire room.
Mesh 3 uses the bronze colors in the GLB. Mesh 4 carries translucent
light. Mesh 5 samples the circular inlays from the block room. Look
at `round_tile` to see how to sample a circle from a square atlas.

Meshes 6, 7 and 8 carry the jets, foam and spray. In `fountain`, trace a single jet
from the lip of the cup to the pool. Each step in the mesh represents
the same time interval. The steps get farther apart as the water
falls, so a moving highlight accelerates along the arc. Each stream
starts at a different point in the repeating water texture.

Open `texture_animations` at the bottom of `scene.jsonc`. Actor
`999996` is the main scenery. Its texture slots 4, 5 and 6 use the water,
foam and spray from Thoda Geyser. Try changing the V velocity of the first
entry from `-0.032` to `-0.016`. The jets flow half as fast while the
ripples at their feet and the bright streaks of spray keep moving at
their original speeds.

Mesh 9 covers both the basin and the water below the walkways. Open
`fields/palmacosta-0054/scene.jsonc` and look at the second part.
Its material uses the same water texture for `color` and `multiply`.
The trick is in the mesh. In `pool`, follow the two sets of texture
coordinates from the field positions to `TEXCOORD_0` and `TEXCOORD_1`.
Mirror the second set horizontally and scale it by 1.1. As the texture
scrolls, different highlights cross each other.

Copy the first texture animation to actor `999996`, slot 7. Keep the
effect clock, the slow diagonal drift and the wave. Thoda Geyser uses
the same motion with a different surface texture.

Give the player something to see through the water. Mesh 10 uses the
painted harbor bed from Palmacosta, 215 units below the surface. The
walkways have stone footings 74 units below it. The shallower fountain
has a circular inlay on its floor. Draw these opaque meshes before the
transparent surface, then draw the jets and foam. Stand still to see
the ripples move, then walk along the edge to see the stonework shift
against the bed.

![Submerged stone footings beneath the water on either side of the entrance.](images/choir-water.png)

The hall's teleporter spans two meshes. The carved socket is part of
the floor in `part-0.glb`. The generator's `teleporter_bases` cuts out
the recess, fits it into each landing and carries the surrounding
paving up to its rim. The joint named `warp01` in `part-1.glb` carries
the animated sigil above it. Give both copies the original materials,
texture and autoplay clip. Sections 10 and 2 have different scenery
actors so you can position the two copies independently.

The glow uses `blend` so you can see through its edges.
`depth_write: false` keeps those transparent edges from hiding the next
patch of light. `draw_order` puts this mesh after the stonework.

Compare the walkway lamps from the bottom and top of the stairs.
In the generator, `lamp` surrounds each globe with thin translucent
spheres. The inner spheres have the highest opacity. As you look
farther from the center, fewer layers overlap and the glow fades.
That gives the lamp a round halo even from directly overhead.

In `actors.jsonc` prepare the party's field models.

```json
{"models": [{"group": "party"}]}
```

Finish with this entire `scenario.sym`.

```text
script scenario;
use std::scenario;

events {
    entry entry;
    on scenario::EventKind::Spawned(604) => back;
}

pub task entry() {
    native::clear_event_bit("martel-chamber/in-transit");
    native::audio_command("audio/music/search-a-seal-sylvarant");
    native::set_effect_setting(-1, 0, 240, 246, 255);
    native::configure_rendering(scenario::RenderingCommand::Enabled, scenario::RenderingToggle::Enabled);
    native::set_camera_target_actor(scenario::ActorSelector::Controlled);
    native::set_actor_position(scenario::ActorSelector::SecondScenery, 0, -2776, 0);
    native::set_actor_position(scenario::ActorSelector::ThirdScenery, 0, 3424, 480);
    native::set_camera_target_offset(0, 0, 86);
    native::set_camera_orbit(310, 0, 0, 1980);
    result = native::set_camera_property(scenario::CameraProperty::FovHundredths, 3900);
    native::create_confirmed_circle_trigger(604, 24, 1, 307, 0, 0, 0, 100, 1);
    native::return_field_control(0);
    end;
}

pub task back() {
    result = native::select_camera(scenario::CameraSelector::NextFieldEntry);
    result = native::set_camera_property(scenario::CameraProperty::PositionMinY, -520);
    result = native::set_camera_property(scenario::CameraProperty::TargetMinY, 617);
    result = native::set_camera_property(scenario::CameraProperty::PositionMinZ, 1396);
    result = native::set_camera_property(scenario::CameraProperty::TargetMinZ, -113);
    result = native::set_camera_property(scenario::CameraProperty::PositionMaxZ, 1396);
    result = native::set_camera_property(scenario::CameraProperty::TargetMaxZ, -113);
    native::set_camera_orbit(307, 0, 0, 1890);
    native::change_field("fields/martel-temple-0307", 0, 2775, 0, 0);
    end;
}
```

The `entry` task runs when the party arrives. The camera follows the
controlled character, with its target raised 86 units above the floor.
The orbit's last number is distance. The field of view is in hundredths
of a degree, so `3900` means 39°. The call to `return_field_control`
lets the player walk.

Why move the south pad to Y = −2776? The joint in the hall mesh
already sits at Y = 2775.7. Moving its scenery actor by −2776 puts it
at the entrance. Adding 6200 to that offset places the other copy at
the far end. Its landing is 480 units higher.

In `back`, `NextFieldEntry` sends the following camera settings to
`0307`. They match the original exit in `0309`. The bounds hold the
camera above the hallway and the angle looks along it, so the walls
stay clear of the leader when you return. When connecting to a different
room, look for an existing exit that arrives at the same spot.

The entry pad needs a matching interaction. Read the nine arguments
to `create_confirmed_circle_trigger` in order.

| Value | Meaning |
| --- | --- |
| `604` | Local event key. Confirmation calls the task registered under `Spawned(604)`. |
| `24` | Show the Warp prompt. The pillars will use `9` for Operate. |
| `1, 307` | Destination metadata for this interaction. The `back` task chooses the actual field. |
| `0, 0, 0` | Center of the entry pad in field coordinates |
| `100, 1` | Radius and height of the interaction area |

### Change the destination of the existing teleporter

Open `fields/martel-temple-0307/scenario.sym` in your imported library.
Find `spawned_501`. Keep the original teleport animation through
`enable_mapped_input()` and edit the destination at the end of the task.

Copy the example's
[scenario.sym.patch](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/fields/martel-temple-0307/scenario.sym.patch)
to `workshop/choir/fields/martel-temple-0307/scenario.sym.patch`.
The [diff](scripts.md) keeps the hallway's departure animation. Its last
two calls mark the crossing and send the player into the new field.

```text
native::set_event_bit("martel-chamber/in-transit");
native::change_field("fields/martel-chamber", 0, 0, 0, 180);
```

The prototype clears the flag immediately. The full room uses it to
distinguish a warp from loading a save on the very same pad.

The path selects the field. The next three values put the leader in the
middle of the pad. The heading faces into the room. On the way back
you land at `(0, 2775, 0)` in `0307`. That's a confirmed trigger. You
can walk away without being sent straight back.

```sh
./resonance --no-default-mods --mod workshop/choir --check-mods fields/martel-chamber/field.jsonc
./resonance --no-default-mods --mod workshop/choir --save-directory local/modding-player
```

Take the teleporter, climb both flights and return by the entry pad.
Try changing the orbit distance from `1980` to `1650` and enter again.
You'll see more detail and less of the route. Only the entry pad works
in this prototype. Keep your earlier save to try the full version.

## Complete the room

Keep `workshop/choir` for camera and geometry experiments. Copy the
whole `mods/martel-chamber` directory to `workshop/choir-full` for the
remaining steps. Switch the command's `--mod` path to
`workshop/choir-full` and restart the game. The following sections
describe that working copy. Open
[scenario.sym](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/fields/martel-chamber/scenario.sym)
alongside the chapter. Its event table and `entry` task connect the
[separate parts of the field](scripts.md#split-a-field-into-puzzles-and-cutscenes).

| To edit | Open under `fields/martel-chamber/` |
| --- | --- |
| The two floor seals and grille | `puzzles/gate.sym` |
| Energy bands, moves and the Glass Orb reward | `puzzles/towers.sym` |
| The party's arrival and the tablet scene | `cutscenes/arrival.sym` and `cutscenes/inscription.sym` |
| The glass block and the scenes before and after battle | `pedestal.sym` and `cutscenes/warden.sym` |
| Shared camera moves and handoff to the player | `camera.sym` and `cutscenes/common.sym` |
| Roaming encounters and the two warp pads | `patrol.sym` and `teleporters.sym` |
| All the room's lines | `dialogue.sym` |

### Stage the interruption

Both temple exits set `InTransit`. In the chamber, `entry` checks and
clears it before playing the arrival. Look for `MartelTempleFirstRingDoorOpened`,
the story stage at which the original altar expects Colette. On that first
crossing, `arrival` temporarily selects Lloyd and places Colette, Genis
and Kratos around him. On later trips, `receive_leader` brings through
the player's chosen leader alone.

Open `fields/tower-of-mana-0369/scenario.sym` in your library. Follow
`sub_09A4` into `spawned_2801`. The arrival animation lives in the
script. You can find the same motion in Thoda Geyser `0010`, event
`1032`, and the solo arrival in Tower of Salvation `0150`, event `400`.

`prepare_arrivals` sets up the cast on the sigil with zero width,
radius and opacity, at three times normal height. `materialize` plays
`MagicalFade` and runs the two loops from the original event. The first
counts from 0 through 30 to restore the proportions and collision radius.
The second takes 50 ticks to finish bringing the character into view.

![Lloyd appears on the sigil before his companions.](images/choir-incoming.png)

Keep the Tower of Mana's timing. Lloyd appears first, Colette and
Genis together 100 ticks later, then Kratos after another 100 ticks.
Each group spends 81 ticks materializing. That leaves 19 ticks to walk
before the next group starts. Change the walking destinations to suit
the new room.

```text
call materialize;
native::move_actor(1, 32, 410, 0, 4);
native::yield_command(scenario::WaitCondition::Ticks, 19);
```

`move_actor` starts the walk and the script continues immediately.
`face_actor_after_movement` waits for that actor to finish.
Once everyone is clear of the pad, Colette turns to Lloyd.

![The party steps off the teleporter in groups.](images/choir-arrival.png)

![Colette looks back at Lloyd and wonders where the teleporter has taken them.](images/arrival.png)

```text
native::set_actor_heading(2, 61);
native::set_actor_heading(1, 235);
native::set_actor_heading(9, 240);
native::yield_command(scenario::WaitCondition::Ticks, 12);
native::configure_dialogue(scenario::DialogueSlot::Main, scenario::DialogueFlag::AutoSide,
    scenario::DialogueAnchor::Actor, 2, 0, 0, u16(colette), u16(wrong_turn));
call wait_line;
```

`2` is Colette's actor in this scene. The two `u16` references point at
entries in `messages32` at the bottom of the script. The first obtains
her current name from the game. The second gives her words.

```text
wrong_turn = j"That's odd. This usually takes us\nstraight to the altar...\0";
```

Change just that line, keep the terminator `\0` and reload the save
outside the room. Use `\n` to control where the text wraps. The
`wait_line` task waits for the main window to close. Without it,
Kratos's next line could replace Colette's while you're still reading.

After Kratos answers, call `end_scene`. Fade the whole view to black,
remove the companions and restore the player's chosen leader. The
temple hall's `sub_4369` shows how to hide the change of shot. Set both
camera rates to 1 and wait for `WaitCondition::Camera` before fading
back in. Return control once the fade finishes. Use the same task
after the guardian's defeat.

`Visited` remembers this conversation
across a save and reload. A player installing the mod later
still encounters the new room. The script skips the exchanges that
depend on the early party.

The [skit](just-like-the-professor.md) uses a separate entry notification in
`skits/martel-chamber-impressions/skit.jsonc`. Before the oracle, with all four
characters in the formation, look for **Just Like the Professor** when
control returns.
The prompt lasts up to 30 seconds of free control and won't appear
again once you've watched the skit.

### Put a chest in the east gallery

![The party receives a Life Bottle in the east treasury.](images/choir-chest.png)

Prepare `models/field/props/treasure-chest/interactive` in
[actors.jsonc](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/fields/martel-chamber/actors.jsonc).
Keep the `native_models` entry too. Selector `2147418368` is the
engine's slot for the standard animated chest. It selects a model. Each
individual chest gets its own **flag** to remember whether you opened it.

```text
asset Supplies: Flag = "martel-chamber/supplies";
```

A `Flag` names a saved yes or no value. It has no file. Give it a stable
path with your mod's name at the front. That keeps your chest independent
of both the original numbered chests and other mods. Two chests with
the same path share the same state, even in different fields.

In `entry`, use that flag with a reward, a kind, three coordinates and
a heading. The script imports `std::treasure` for the kind.

```text
native::create_treasure_chest(Supplies, "items/life-bottle",
    treasure::TreasureKind::Chest, 2040, 2540, 240, 0);
```

The regular chest interaction plays the opening motion, gives the
reward and remembers the opened chest after the player acknowledges
the message. Try swapping in `"items/apple-gel"`. Test with an unopened
chest. Changing the reward leaves the saved flag in place.

### Lower the grille from two landings

The spring splits the approach in two. Each landing has a floor seal
that lights one eye at the gate. Try stepping on the same seal twice,
then step on the other one.

![An illuminated seal on the east landing faces the matching light at the gate.](images/choir-seal.png)

Read `gate` and `east_seal` together. The game calls `Region(623)` when
the leader steps on the turquoise center of the east seal. A polygon
tests the leader's position directly. Its four corners form a 60 by 60
square around `(1320, 2400)` at height 240. The last argument gives it
130 units of height. Walking across the bronze rim leaves it inactive.

```text
native::create_area_trigger(623, 1290, 2430, 240, 1350, 2430, 240, 1350, 2370, 240, 1290, 2370, 240, 130);
```

Each side has a saved flag. A new activation lights the matching pair
of inlays and calls `press_seal`. Play `effects::EffectId::MechanismSignal`
for the click. If either flag is still clear, return immediately.
The player keeps moving and the grille stays fully raised.

When both flags are set, aim the camera at actor 85, the stationary
collision box spanning the bridge. Start the stone door sound from
the temple hall (`cue-0241`) and lower actor 84 by 400 units in one
80-tick movement. Set `HeadingLock` so the gate stays square to the
bridge. Keep both sounds out of `light_east` and `light_west`. The
game also calls those tasks when restoring a saved room.

Try switching the camera straight from the leader to actor 85. With
the normal follow rates, the first step of that long pan takes the
camera over a hundred units. To soften the start, `frame_gate` uses
the cosine of an angle that advances five degrees each tick. At zero
degrees the full offset puts the camera over the leader. At 90 degrees
it is halfway to the gate. At 180 degrees the offset reaches zero.

Set both camera rates to 1 during this move so each offset takes
effect immediately. Hold the view still while the grille sinks, play
the same 36 steps in reverse, then restore both rates to 11 before
giving the player control.

When loading a save, reconstruct the height from the two flags. Test
all four combinations, especially a save made after lighting the west
seal first. Either order must work.

### Build a puzzle with three pillars

Place the tablet to the left of the engraved block, behind the pillars.
Keep its collision hole, reading trigger and camera target aligned.
The leader can read the inscription before or during a move.

```text
native::create_confirmed_circle_trigger(606, 15, 0, 0, -510, 5410, 480, 128, 130);
```

Prompt 15 reads **Read**. Confirmation starts `inscription`. The
camera first frames the letters, then shows the pillars while the
remaining lines play. To change the rules, edit `summon`, `transfer`
and `unite` alongside the code in `operate`.

![A close view of the ancient inscription explains how to select a band.](images/choir-inscription.png)

The four bands are moving trails of light. Watch a single color for
a few seconds. Two bright points sweep around opposite sides of its
pillar. Old particles fade behind them. Call a band and the light
streams out of the pillar, then curls around the party leader while
you walk.

![The current follows Lloyd towards the next pillar.](images/chime-echo.png)

Look at `currents` and `operate` side by side. The first is a background
event, started once by `spawn_event(630)`. The second runs only when a
player presses **Operate**. They share the band owners and the selected
band. Keep the two loop counters separate so a player input can't
interrupt a drawing pass halfway through.

### Follow one move

`west`, `middle` and `east` write a pillar number and call the same
task. Look at how little state you need to store.

| Local memory | Purpose |
| --- | --- |
| `0x0800` | Selected pillar, numbered 0 to 2 from west to east |
| `0x0804` | Selected band, or −1 for none |
| `0x0810` and `0x0814` | Count and narrowest band on that pillar |
| `0x0820` | Whether the puzzle is complete |
| `0x0840` | Four pillar numbers, one per band, widest first |

Start at the west pillar and press **Operate**. Scanning the four
owners finds band 3 last. It's the narrowest. Over 18 ticks, `0x0918`
goes from 0 to 18. The current's center moves from the pillar to the
leader. Even while the leader moves, the band still belongs to the
west pillar.

Choose the west pillar again to cancel. Choose an empty pillar to
send the light there. Both actions let `0x0918` fall to zero, drawing
the light back into its assigned pillar. Try to follow band 3 with
band 2. The destination already holds a narrower band. The comparison
`3 <= 2` fails, so the player keeps the selected light and can try
another destination.

The minimum is 15 transfers. The final one calls `condense`, removes
the three Operate prompts and draws all four trails into a single
Glass Orb above the golden pillar. This is where the original temple
puzzle cue plays. Leave during an unfinished puzzle and the transfers
reset. Once the orb forms, the solved state survives a reload.

![Four streams meet above the golden pillar and form the Glass Orb.](images/choir-orb.png)

### Animate a current

`currents` advances the angle five degrees per tick. The two
trigonometry functions return 4096 for a value of one. Multiply by
the radius before dividing to keep the curve smooth.

```text
memory::i32[0x093C] = native::cos_degrees(memory::i32[0x0938]) * memory::i32[0x0934] / 4096;
memory::i32[0x0940] = native::sin_degrees(memory::i32[0x0938]) * memory::i32[0x0934] / 4096;
```

Add the offsets to the center for the first point and subtract them
for the second. A second phase drives a wave up and down along the
trail. The two calls to `create_particle` use the field's orb sprite
and the palette entry for this band. An opacity of 153 and a change
of −4 per tick give a trail about half a revolution long.

Try making both lifetimes 12 instead of 38. You'll see two short
comets. Restore 38, carry a band across the platform and watch the
camera. The inner boundary, event 620, frames all three pillars.
The outer boundary, 621, releases the camera so the leader stays
in view when you leave.

### Reward the party and finish the route

Follow actor 82 in `condense`. Its horizontal position changes by the
same amount each tick. Its height drops with the square of the elapsed
time. The orb bounces once and rests between the middle and east
pillars. `offer_orb` places the **Grab** prompt on that spot.

![The small Glass Orb waits on the floor between the pillars.](images/choir-pickup.png)

The chamber inherits the stone door sound from the hall. Add the
switch click, the arrival sound and the puzzle jingle to the effects
in `field.jsonc`. Play the jingle once when the light condenses.

```text
native::play_sound_simple("audio/sounds/effects/cue-0319", 0);
```

Declare the item and a saved flag for the interval between solving
the puzzle and taking the reward.

```text
asset Orb: Item = "items/martel-chamber/glass-orb";
asset OrbWaiting: Flag = "martel-chamber/orb-waiting";
```

Set `OrbWaiting` when the orb lands. On entry, that flag restores the
orb and its prompt. Only `pick_up` should remove them and give the
player the item.

```text
native::remove_confirmed_triggers(607);
native::clear_event_bit(OrbWaiting);
native::despawn_actor(82);
result = native::change_item_count(Orb, 1);
```

Open **Items → Key Items** and select **Glass Orb**. Save and reload.
The puzzle should be complete, the engraved block ready for the orb
and both teleporters still dormant.

![The orb in the inventory has a bright star inside a blue sphere.](images/orb-inventory.png)

The [source drawing](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/source/glass-orb.svg)
uses a 512 × 512 canvas. Export it with transparency and
[convert it to KTX2](interface.md#replace-pixels-while-keeping-the-layout)
with `--format rgba8 --transfer linear`. Keep `orb.ktx2` beside the
item definition. Look for `write("orb")` in the field generator to
find the 3D sphere, its shell and two intersecting streams of light.

```json
{{#include ../../../../mods/martel-chamber/items/martel-chamber/glass-orb/item.jsonc}}
```

### Give the skulls somewhere to roam

The first `spawn_enemy_actor` in `entry` sets up the western enemy.

```text
native::spawn_enemy_actor(
    5000, "battle/encounter-pools/martel-chamber/patrol", Temple,
    -740, 935, 0, 90, 2, 6, 5500, "models/field/props/encounter-skull",
    0, 0, 0, 175, 0
);
```

- `5000` identifies this actor. `Temple` selects the Glass Choir arena
  for whichever formation the pool draws.
- The skull starts at `(-740, 935, 0)`, facing 90°. It moves at
  speed 2 and speeds up to 6 on alert.
- `5500` is the shared encounter event. The field model controls
  what you see while walking around.
- In the last line, behavior `0` turns toward the player on alert
  and steers home past the radius of 175. The second skull starts
  on the bridge at `(625, 3050, 240)` facing the other way. This keeps both away from the
  entrance. Try a smaller radius if you're designing a narrower room.

Contact with either skull calls `patrol` through
`ActorInteraction(5500)`. Pay attention to which value the script
needs **before** the battle and which it needs **after** it.

```text
memory::i32[0x080C] = memory::i32[0x0024];
result = native::start_enemy_battle(memory::i32[0x080C], battle::BattleDefeatPolicy::GameOver);
if (memory::i32[0x0024] == battle::BattleOutcome::Victory) {
    native::despawn_actor(memory::i32[0x080C]);
};
```

At first `0x0024` contains the actor you touched. The battle will
write its result there, so the script saves the actor in `0x080C`.
On victory it removes that skull. The other can keep roaming.

Open [`battle/encounter-pools/martel-chamber/patrol/pool.jsonc`](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/battle/encounter-pools/martel-chamber/patrol/pool.jsonc).

```json
{{#include ../../../../mods/martel-chamber/battle/encounter-pools/martel-chamber/patrol/pool.jsonc}}
```

Each draw has two chances in three to pick the new patrol formation,
a Zombie and a Spider. The remaining chance selects the installed
Zombie formation. To test a formation in isolation, temporarily keep only its choice in the array.
Restore both choices before sharing the mod.

### Build a round arena

The field and battle use different models. You can climb a flight of
stairs in the field. The combatants need a level surface. We can make
the two places feel connected by carrying over a few recognizable details.

![The guardian and the party fight on an inlaid stone platform. A ring of lamps lights the same arches as the north end of the field.](images/rotunda.png)

Open the [arena generator](https://github.com/rowanG077/Resonance/blob/main/tools/martel_chamber_arena.py).
Save it next to `martel_chamber.py` if you're following along outside
the repository. It imports the field's `Mesh`, `gallery` and `shaft`
helpers. The following command rebuilds the two arena models,
[arena.jsonc](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/battle/arenas/martel-chamber/arena.jsonc)
and the [crystal models](shatter-chime.md#grow-a-crystal-from-the-floor)
for the Golem's attacks.

```sh
python3 tools/martel_chamber_arena.py --output workshop/choir-full
```

1. `rotunda` lays down the altar medallion. It joins strips of clay
   paving to a circular border using the same braid as the bridge.
   Keep the top near height zero. The dark paving beyond the gold rim
   gives crystals a surface to grow from when the Golem attacks near
   the edge. Moving the art won't change the fighters' movement limits.
2. Place twelve joints around the central platform. The angle of
   joint `i` is `2π × i / 12`. Its position and rotation put the
   center of one wall panel on the ring, looking inward.
3. `bay` builds one section of wall in local coordinates. Its arch
   spans twice `HALF`. A pillar at one end meets the next section,
   so we only have to build one pillar per panel.
4. `arena` writes one layer per joint. Each layer uses the same
   `arcade.glb`. A near wall can fade to zero without hiding the far
   wall. The central platform stays put when the camera turns.

Try changing the lamp's `glow.halo` color and rebuilding. Check one
skull encounter and the boss fight after a restart. Both choose the
same `Temple` asset in the scenario. Replacing the layer once changes
all twelve lamps in both fights.

### Give the Glass Golem a body

Trace the Golem puzzle in the original room `martel-temple-0308`.
When a Golem becomes a block, the field spawns actor 5000 with
`FieldModelId::SealDoor`. Despite the name, that asset is the engraved
cube. Prepare `models/field/props/seal-door` in `actors.jsonc` and
reuse it as actor 80. Enable its model collision, tint the stone blue
and lower its opacity so the orb can shine through the glass.

![The guardian starts as the temple's engraved block.](images/hollow-bell.png)

`enable_block` adds the Examine prompt after the puzzle. On a
reload, the presence of the Glass Orb enables it again. In
`challenge`, consume the orb once, animate the sphere into the
center of the cube and shrink it as it enters.

The temple block room already contains a Golem. In `overlay.sym`,
`statue` copies that field model, gives it the guardian's glass texture
and publishes it at `models/field/martel-chamber/warden`. Add this key
to the field's `actors.jsonc` so it is ready when the player interacts.

`challenge` spawns it as actor 81. Put both models at the same floor position. Expand the Golem's root
bone from a compressed pose while fading out the block and the orb.
The two lines below run inside the same 51-tick loop.

```text
result = native::set_actor_property(80, scenario::ActorProperty::Opacity, 105 - 105 * memory::i32[0x0808] / 51);
result = native::set_actor_property(81, scenario::ActorProperty::Opacity, 5 * memory::i32[0x0808]);
```

![Halfway through the change, the guardian's shoulders and arms are visible through the glass.](images/choir-awakening.png)

Despawn the block and orb and leave time for the player to see what
emerged. Keep that shot visible for the battle transition. The shatter
uses the last field image for its fragments. A white fade here would
turn every fragment white. Use `NextSceneClearShade` to start the
return from battle in white, as the Tower of Mana does before Iubaris.

```text
native::set_transition_mode(scenario::TransitionMode::NextSceneClearShade, 255);
result = native::start_battle(Warden, Temple, battle::BattleDefeatPolicy::GameOver,
    "audio/music/the-struggle-to-survive", 0, 0, 0, 0, 0, 0, 0, 0);
```

![Fragments of the golem and the chamber reveal the battle arena.](images/choir-shatter.png)

Follow `Warden` from the typed asset declaration at the top to
[`battle/formations/martel-chamber/warden/formation.jsonc`](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/battle/formations/martel-chamber/warden/formation.jsonc).

```json
{{#include ../../../../mods/martel-chamber/battle/formations/martel-chamber/warden/formation.jsonc}}
```

The guardian fights alone. Escape is restricted. The music is
**The Struggle to Survive**, the game's monster boss theme.

Open [the overlay](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/overlay.sym)
to see how the two [battle records](enemies.md) work together.

1. Make a copy of `monsters/golem-0058`. Give it the next unused
   number above the current Monster Book entries, the name Glass Golem
   and the location Glass Choir. Change its first statistics row to
   4,200 HP, 205 attack and thrust, 95 experience and 90 Gald.
   Insert it under `monsters/martel-chamber/hollow-bell`.
2. Copy `battle/enemies/golem-0058`, point its `monster` at the new
   record and insert it under the enemy key used in the formation.
   Keep the skeleton and motions. Give the copy a faceted glass
   surface, raise `walk_speed` to 4.1 and replace its action list
   with six moves. At 60% HP the boss plays the four bands from the
   puzzle as a sequence of blows. The [next chapter](shatter-chime.md)
   shows how to time those blows and teach the boss when to use each
   move. Ordinary Golems keep their original art, moves and statistics.

The Glass Golem awards the [Momentum Ring](equipment.md) through
the ordinary battle results screen. Replace the first drop on the
copy before inserting it into `library.monsters`.

```text
golem.drops[0] = Some("items/momentum-ring");
golem.drop_chances[0] = 100;
```

The second drop still has its own roll. The boss only fights once,
so the field script never needs to grant the ring or track its pickup.

To try a gentler encounter, lower `golem.statistics[0].hp` to `2200`.
Restart and try both a patrol and the challenge. Only the challenge
should change.

### Power both pads and preserve the original story

Victory sets the saved flag `Energized` and removes the block's
interaction. `power_pads` then creates the two Warp prompts. The
camera follows the north pad as the light rises.

![The hall's animated sigil and column light up after the Golem falls.](images/choir-powered.png)

Read `sub_0000` and `spawned_10003` in the original hall script.
The teleporter has an animated floor model, two spinning rings and
a column of light. The column rests 250 units below the floor.
Moving the column underground still leaves its emitter running.
In `pad_rings`, start each column with zero layers. That keeps the
actor available for distance checks and saves 120 particle births
per tick while the party works on the puzzle.

On activation, set `EmitterParameter2` to 60, start the rising orbs
and move the column up over 45 ticks. The high bit of the last
argument selects a duration.

```text
native::move_actor(memory::i32[0x096C], 0, memory::i32[0x0970],
    memory::i32[0x0974], -2147483648 | 45);
```

Victory raises both columns at once. After the camera shot,
`watch_pads` checks the leader's distance from each pad. Walk off
the sigil and the column sinks. Wait until it reaches the bottom
before setting the layer count back to zero. Try stepping back on
halfway through the descent. The light should rise again smoothly.
The south pad
sits at `(0, 0, 0)` and the north pad at `(0, 6200, 480)`. Both
handlers call `warp`. It centers the leader, releases the column
at tick 50, and stretches the silhouette as it dissolves. The hall
and the altar use the same 120-tick departure and 60-tick pause.

| Trip | Arrival |
| --- | --- |
| Hall `0307` into the Choir | South pad facing north |
| South pad into the hall | Original pad, with the original hallway camera |
| North pad into altar `0309` | Original arrival at `(1, -20, 6)` facing north |
| Altar back into the Choir | North pad facing south |

The [return patch](https://github.com/rowanG077/Resonance/blob/main/mods/martel-chamber/fields/martel-temple-0309/scenario.sym.patch)
changes the preload and ordinary destination in `spawned_1100`. The
hallway camera now belongs to `return_pad`. Leaving it on the altar
exit would clamp the view to the wrong end of the Choir. Preserve the
branch for `ColetteOracleReceived`. It calls the game's departure scene
before normal travel resumes.

Neither patch advances the story. The altar still sees
`MartelTempleFirstRingDoorOpened` on the first arrival and runs the
oracle scene itself. On later visits the party crosses the room in
either direction without repeating the puzzle or battle.

## Test a new version

Run the following checks after changing the room or overlay.

```sh
./resonance --no-default-mods --mod workshop/choir-full --check-mods fields/martel-chamber/field.jsonc
./resonance --no-default-mods --mod workshop/choir-full --check-mods monsters/martel-chamber/hollow-bell/monster.jsonc
```

The first report should list the inherited temple sound effects.
The second should show the boss's name, HP and guaranteed ring drop. To test removing
the mod, load a copy of a save from inside the room with the mod
disabled. The party should return to the world map. Re-enable the
mod and load the original slot to resume inside the room.

| Try this | Check the result |
| --- | --- |
| Enter the room and stand on either pad | No Warp prompt or active column |
| Open the chest, then return after a save and reload | The opened chest gives no second reward |
| Walk across the rim of a seal | The switch stays silent and the gate stays still |
| Step on the center of one seal twice | One click and one lit eye. The grille stays fully raised |
| Step on the center of the other seal | The camera pans once and the grille sinks in a single motion |
| Read the stone | The camera shows the inscription, then the three pillars |
| Select the same pillar twice | Its band returns without changing ownership |
| Try a wider band on a narrower one | The band stays selected and another destination still works |
| Fight one skull and avoid the second | The first disappears on victory. The other goes away when the boss scene begins |
| Complete the arrangement | The puzzle jingle plays and the orb drops to the floor |
| Reload before pickup | The orb still glints on the ground. The three Operate prompts stay gone |
| Grab the orb and reload | You have one Glass Orb. The floor is empty |
| Examine the block | The orb goes inside, the block becomes a Golem and the guardian fights alone |
| Win the battle | Receive the Momentum Ring. Both pads activate. The orb and the block are gone |
| Leave south and come back | Both pads work. The party doesn't repeat the scene |
| Take the north pad and return later | The oracle runs on schedule. The return route still passes through the Choir |

For a further project, [write the party's optional conversation](just-like-the-professor.md)
or [change the boss's drops](enemies.md).
