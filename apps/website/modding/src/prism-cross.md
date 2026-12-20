# Build an arte in Blender

Make **Prism Cross**, a new level 4 arte for Lloyd. He draws his arms
apart, two shafts of light cross, and a gold spark flies off the target
if he connects. You'll make the particles first, build a motion on
Lloyd's rig, then decide when the game should check for a hit.

![The two rays and the center flash at tick seven in Resonance](images/prism-cross.png)

The [finished project](https://github.com/rowanG077/Resonance/tree/main/mods/prism-cross)
is in `mods/prism-cross`. You can play it immediately. For the tutorial
start with an empty `workshop/prism-cross` directory. Load only one
version at a time. Both use the same keys.

## Plan the files

```text
workshop/prism-cross/
├── battle/
│   ├── artes/prism-cross/
│   │   ├── arte.jsonc
│   │   ├── action.jsonc
│   │   └── cross.glb
│   └── effects/prism-cross/
│       ├── flare/effect.jsonc
│       └── spark/effect.jsonc
├── characters/lloyd/learning.patch.sym
└── source/prism-cross.blend
```

The arte defines a menu entry and learning rules. The action directs
the movement, sound and contact. Each effect is an independent program.
The Blender scene is for editing. Players only need the exported motion
and the other runtime files.

## Build the crossing light

Create [`battle/effects/prism-cross/flare/effect.jsonc`](https://github.com/rowanG077/Resonance/blob/main/mods/prism-cross/battle/effects/prism-cross/flare/effect.jsonc)
inside the new directory. Here's the complete effect. For a first pass you can leave
just the first spawn in `programs[0]` and add the other two after you
see the ray.

```json
{{#include ../../../../mods/prism-cross/battle/effects/prism-cross/flare/effect.jsonc}}
```

Start the [effect preview](effects.md#preview-a-battle-effect) now.
No arte or character patch is necessary yet.

```sh
./resonance --no-default-mods --mod workshop/prism-cross --preview-effect battle/effects/prism-cross/flare
```

1. **Shape the ray.** Pause with Space and press Home for tick 0. The
   ray starts as a horizontal strip, then the spawn rotates it. For
   this quad, `Size.value` lists height first, then width. The third
   component is zero. Each update the strip gets 0.6 thinner and 6
   longer. Tick 0 already includes one update, so the ray's configured
   height and width of 10 and 58 appear as 9.4 and 64.
   Its center sits 61 units above the origin. Change the
   first component to 20, save and press **R**.
2. **Cross it.** Add the second spawn. The same template gets the
   opposite angle. Save, press **R** and step with Right. The second
   ray should appear at tick 3. Change the second `at` to 0 and reload
   to see both appear together. Restore 3 and the original thickness of 10.
3. **Mark the beat.** Add the halo at tick 6 and reload. At tick 7 you
   should see the picture above. Keep stepping and watch the rays narrow
   and fade. `lifetime` ends each particle even if it's still bright.

`bank-0` is local to this effect. Its first image supplies the ray in a
130 × 50 grid. The halo selects the second image with `"palettes": [1, 0]`
and uses a 64 × 64 grid. In each grid, `uv` gives the left, top, width
and height. The first color supplies the tint and opacity. With additive
blending the overlapping rays brighten each other.

To draw your own ray, make a transparent 128 × 32 image with a soft
white streak along its length. [Convert it to KTX2](interface.md#replace-pixels-while-keeping-the-layout)
and put it at `battle/effects/prism-cross/flare/ray.ktx2`. Keep the halo
on `bank-0`. Add this **second property** inside `artwork.textures`,
separated from the first by a comma.

```text
"bank-1": [{
  "images": [{ "image": "battle/effects/prism-cross/flare/ray.ktx2", "size": [128, 32] }],
  "sampler": { "wrap": ["clamp", "clamp"] }
}]
```

In `templates.ray`, set `visual.texture.slot` to `"bank-1"` and
`template.state.uv` to `[0, 0, 128, 32]`. Reload and check that only
the two rays change.

## Make the hit look different

Save this as [`battle/effects/prism-cross/spark/effect.jsonc`](https://github.com/rowanG077/Resonance/blob/main/mods/prism-cross/battle/effects/prism-cross/spark/effect.jsonc).

```json
{{#include ../../../../mods/prism-cross/battle/effects/prism-cross/spark/effect.jsonc}}
```

```sh
./resonance --no-default-mods --mod workshop/prism-cross --preview-effect battle/effects/prism-cross/spark
```

The large glint stays at the center. Four copies leave immediately along
two diagonals, then four more appear at tick 3. Opposite velocities keep
the burst centered. There is no height offset here. In battle the game
will supply the actual point of impact. An offset like the flare's would
make every hit sparkle above that point.

The spark's `dual` setting takes color from the glint and alpha from a
second, opaque image. That keeps the original brightness of the additive
artwork as the glint fades.

## Get the rig into Blender

For motion editing, use a source checkout, your imported assets, the
project's Rust toolchain, Python 3.14 and Blender 5.2. If you use Nix,
enter `nix develop .#art`. Run the following from the repository root.
The helper uses Cargo to run the project's texture decoder. Its first
run can take a while. If your library is outside `local/steam-assets`, add
`--assets "/path/to/library"` to both `prepare` and `export`.

```sh
python3 tools/ghost_wolf_blender.py prepare
```

The two Lloyd projects share a rig. The helper builds
`local/ghost-wolf-preview/preview.blend` from your own library. That file
contains the local meshes, materials, skeleton and idle reference.
Keep it under `local/`. The small authoring scene refers to it by a
relative Blender library path.

Create `workshop/prism-cross/source/`. Copy just
`mods/prism-cross/source/prism-cross.blend` into that folder. Open **the
copy**. Keep the directory depth shown above so the library resolves.

```sh
blender workshop/prism-cross/source/prism-cross.blend --python-expr "import bpy; bpy.context.preferences.filepaths.file_preview_type = 'NONE'"
```

Scrub from frame 0 to 96. Check that you see Lloyd, that the feet stay on
the floor and that the hands meet near frame 36. If the scene is missing
parts, close it without saving, run `prepare` with the correct
`--assets` directory and reopen it.

## Key an original performance

You can export the example as supplied, or keep just the rig and two
idle poses and animate everything in between.

1. Select **01 — Prism Cross controls**. Use **Pose Mode**. In the
   Dope Sheet's **Action Editor**, pick **Prism Cross**. This is the
   editable action. Leave the linked idle strip in the NLA Editor alone.
2. To start fresh, show all channels in the Action Editor. Deselect all
   keys, then box-select just the intermediate columns from frame 12
   through 78 and delete those keys. Keep 0 and 96. Scrub again. The
   character should hold the ready pose throughout.
3. Move the playhead to 24. Rotate the two **Upper arm** controls apart,
   bend the **Elbow** controls and turn **Chest** slightly. Use the
   transform gizmo or **R** to rotate. Select the controls you changed
   and use **Pose → Animation → Insert Keyframe** with rotation enabled.
   Scrub back to 0 and check that the pose changes smoothly.
4. Work through the timing below. Key **Hips** location when lowering
   the body. Bend the thighs and shins and counter-rotate the feet so
   they stay planted. View from the front and side to catch an arm
   passing through the torso.
5. For the crossing pose, use the **Forearm roll** and **Palm**
   controls to separate the hands in depth. Check the arcs a frame at
   a time. The hands can cross in silhouette without occupying the same
   space. Keep the root in place for this stationary action.

| Blender frame | Game update | Pose or event |
| ---: | ---: | --- |
| 0 | 0 | Start at the idle reference. |
| 12 | 6 | Dip and open the arms. |
| 24 | 12 | Gather overhead. The first ray starts here. |
| 30 | 15 | Hold the wide silhouette as the second ray appears. |
| 36 | 18 | Cross the arms. The halo appears and contact opens. |
| 42 | 21 | Follow through with the weight lower. |
| 50 | 25 | Let the body settle. |
| 64 | 32 | Open the arms again. |
| 78 | 39 | Ease back toward the idle pose. |
| 96 | 48 | Finish on the reference. |

| Frame 30 | Frame 36 |
| --- | --- |
| ![Open pose in Blender](images/gather.png) | ![Crossing pose in Blender](images/cross.png) |

**Three clocks matter.** Blender samples at 120 frames per second, the
battle advances at about 60 updates per second and the motion player
addresses frames at 30 per second. At the action's rate of 0.5 motion
frames per update, Blender frame 36 corresponds to motion frame 9.
Prism Cross uses `"blend": 0` so it reaches that frame on update 18.
Setting `"blend": 3` holds the full-body motion at its first frame
for three updates. The arms then cross on update 21 while contact
still opens on update 18.

The action queues the flare on update 11. Its first effect tick runs
on the next update. Preview ticks 0, 3 and 6 therefore put the first
ray, second ray and halo on updates 12, 15 and 18. If you shift the
crossing pose by four Blender frames, move the flare and contact events
by two updates.

## Export the motion

Save and close the working scene. Keep the linked assets external.
Create `workshop/prism-cross/battle/artes/prism-cross/` and run the
same helper with explicit input and output paths.

```sh
python3 tools/ghost_wolf_blender.py export --source workshop/prism-cross/source/prism-cross.blend --destination workshop/prism-cross/battle/artes/prism-cross/cross.glb
```

The exporter samples the constrained runtime skeleton and rewrites the
working scene with preview and pose caches removed. It writes the
animation as differences from frame 0 of Lloyd's idle motion. Only named
nodes and animation data go into `cross.glb`. Keep the intermediate
absolute export under `local/`. The `reference` below lets Resonance put
the motion back on the selected model.

## Bind the action and the learning rule

Put this in [`battle/artes/prism-cross/action.jsonc`](https://github.com/rowanG077/Resonance/blob/main/mods/prism-cross/battle/artes/prism-cross/action.jsonc).

```json
{{#include ../../../../mods/prism-cross/battle/artes/prism-cross/action.jsonc}}
```

The name `cross` connects `pose.clip` to `motions.cross` in this file.
The two trail events last ten updates. The flare and the sound are
directly on the timeline, so both can play on a miss. The five-update
`contact` window remembers which targets it has hit. A target that stays
in reach for all five updates takes only one hit. Melee contacts ignore
the default `cooldown` you may see in `--check-mods`. To strike twice,
add a second `contact` event as in [Ghost Wolf](artes.md#read-the-two-hits).
Only a hit asks for `spark`. Shortening an effect's lifetime won't shorten
the contact window.

Create [`battle/artes/prism-cross/arte.jsonc`](https://github.com/rowanG077/Resonance/blob/main/mods/prism-cross/battle/artes/prism-cross/arte.jsonc) beside it.

```json
{{#include ../../../../mods/prism-cross/battle/artes/prism-cross/arte.jsonc}}
```

Finally, save [`characters/lloyd/learning.patch.sym`](https://github.com/rowanG077/Resonance/blob/main/mods/prism-cross/characters/lloyd/learning.patch.sym).

```text
{{#include ../../../../mods/prism-cross/characters/lloyd/learning.patch.sym}}
```

The number 261000 controls list order. The arte's directory supplies
its identity. To give a second character a version, check that their
rig has the right bone names and reference pose before sharing a motion.
[Unison placement](artes.md#put-ghost-wolf-in-unison) is a separate choice.

## Test in combat

```sh
./resonance --no-default-mods --mod workshop/prism-cross --check-mods battle/artes/prism-cross/action.jsonc
./resonance --no-default-mods --mod workshop/prism-cross --save-directory local/modding-player
```

Use a [test save](first-mod.md#use-an-existing-save) with Lloyd below
level 4. Gain the level and open **Tech** in the field menu to reach
**Artes**. Select Prism Cross for Lloyd, press **Confirm**, then hold
and release your combo. Without TP modifiers it costs 7 TP.

At close range look for the cross, one hit and a burst at the point of
contact. Then use manual control to turn away from a distant enemy.
After turning, release movement before pressing a button-only combo.
If you recorded a direction, hold it as you press the buttons. On a miss
the cross should still play. Wait for the return to idle and watch the feet.

If the motion looks right in Blender but wrong in battle, check the
reference path, the export destination and the time conversions. If
the flash looks right in the preview but appears early, change its
action event or the spawn's `at` value according to which clock is off.
Restart normal gameplay after exporting a GLB or changing the metadata.
