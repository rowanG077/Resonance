# Ghost Wolf modding example

Ghost Wolf is an additive arte for Lloyd. Full imports install it automatically
when the destination is missing or empty. The importer also archives and
replaces copies generated in the old JSON format, preserving any edits in
a hidden backup under the mods directory. To refresh a current-format copy,
move it outside the mods directory before importing.
To try edits in this source directory without loading the installed copy, run

```sh
cargo run --release -p resonance -- --assets local/all-assets --no-default-mods --mod mods/ghost-wolf
```

Edit the files and restart to prepare a new snapshot. Disabling the mod leaves
the base library unchanged. No asset preparation command, numeric registration
or reserved motion slot is needed.

Lloyd learns Ghost Wolf at **level 6**. It is not part of his starting techniques.
An existing save at level 6 or higher acquires it through ordinary level-up or
base-arte learning. Assign it in **Artes**; it is also available through the battle
Artes command and Unison loadout.

## Files to edit

| File | Purpose |
| --- | --- |
| `battle/artes/ghost-wolf/arte.jsonc` | Name, description, TP cost, family, range and learning rules. The directory is the arte's key. |
| `battle/artes/ghost-wolf/action.jsonc` | Named motion and its reference pose, gameplay timing, movement, contacts and full sound/effect keys. |
| `battle/artes/ghost-wolf/ghost-wolf.glb` | Exported motion deltas on named identity nodes. |
| `battle/effects/ghost-wolf/*/effect.jsonc` | Independent launch, vapor, impact, release and finisher effects, each with one root program. |
| `characters/lloyd/learning.patch.sym` | Adds this arte to Lloyd's existing learning entries without replacing them. |
| `battle/unison.patch.sym` | Adds Ghost Wolf’s placement for Unison Attacks. |
| `source/ghost-wolf.blend` | Editable animation controls, with local links to the character and reference pose. |

The learning patch maps `battle/artes/ghost-wolf` to its display order.
The Unison placement uses the same path for recipe matching by default.
Both patches preserve other entries.

The effects reference the imported texture
`battle/effects/common/textures/atlas-0-0-palette-0.ktx2`; this mod does not bundle
it. Audio refers directly to the publisher's named owners:
`audio/sounds/speech/battle/lloyd/voice-0104` and
`audio/sounds/effects/cue-0060`. These are full resource keys, independent of
runtime handles and original selector bindings.

## Animation source

The source links Lloyd's model, swords, textures, skeleton and reference idle pose
from an ignored local library, built from the cooked game resources. After
importing the game assets, run these commands from the repository root:

```sh
nix develop .#art --command python3 tools/ghost_wolf_blender.py prepare
nix develop .#art --command blender mods/ghost-wolf/source/ghost-wolf.blend \
  --python-expr "import bpy; bpy.context.preferences.filepaths.file_preview_type = 'NONE'"
```

The helper selects the declared body mesh and idle pose from `local/all-assets` and writes
`local/ghost-wolf-preview/preview.blend`. It prepares the linked dependencies;
it does not invent or alter the authored performance. Keep this library linked
when saving the source. Never pack or make the game meshes, textures, rigs or
reference action local to the distributable `.blend`. The Blender launch also
disables file thumbnails so saving does not embed a preview of game artwork.
Run the export helper after the final save and before committing: it also clears
Blender's cached native pose matrices from the source file. Ordinary Blender
Save can regenerate those caches. Blender backup files are ignored.

The accepted performance began as Python-generated poses. Those poses have been
transferred to an editable Blender rig; further animation changes belong in this
`.blend`. Blender constraints and ordinary keyframes drive the animation over a
linked reference pose. The exported GLB stores only reference-relative changes:
translation and scale differences, and rotations relative to that pose.
The motion's explicit `reference` in `action.jsonc` selects the local idle GLB
and frame zero. Encounter preparation captures that file and restores its pose
against the selected model's skeleton before installing the clip. Translation
and scale offsets add to the reference, including a reference scale of zero;
rotations compose with it. Ordinary motion entries without `reference` use
absolute GLB channels. No numeric slot or preparation command selects this mode.

1. Select **01 — Ghost Wolf controls** and use **Pose Mode**. The active action
   is **Ghost Wolf · pose adjustments**, a clean additive layer for further edits.
   The accepted performance remains on the base track.
2. Select a control, move or rotate it, and choose **K → Location & Rotation**
   to insert a keyframe. Use the Dope Sheet or Graph Editor to adjust poses and
   timing. The 25 visible controls include **Hips**, **Chest**, **Upper arm.L/R**,
   **Elbow.L/R**, **Forearm roll.L/R**, **Palm.L/R**, and **Thigh/Shin/Foot/Toe.L/R**.
   These are
   forward-kinematics controls: rotating an upper arm carries its forearm, palm
   and sword with it. Pose the legs and feet together when changing a planted
   stance.
3. The **Advanced · skin rings, fingers and attachments** bone collection exposes
   the finer deformation and grip controls. The visible character is bound
   directly to the control rig; a separate native rig follows it for export.
   Large changes to a shoulder arc may also need adjustments to these skin-ring
   keys; this preserves the native model's deformation controls rather than
   supplying a general-purpose autorig.
4. If editing the base NLA strip, press **Tab** in the NLA Editor to leave strip
   editing first. Exporting from strip editing omits the additive adjustments.
   Save the `.blend`, then run this from the repository root:

   ```sh
   nix develop .#art --command python3 tools/ghost_wolf_blender.py export
   ```

   This samples the saved animation, removes the locally referenced skeleton
   and pose, and writes `battle/artes/ghost-wolf/ghost-wolf.glb`. The intermediate
   absolute animation stays under ignored `local/`; exporting the native rig
   directly into the repository would reintroduce game data.
5. Restart the game to capture the edited motion and resource documents.

The detailed accepted performance remains on the NLA track
**BASE · authored performance (Tab to edit)**, above the linked
**REFERENCE · local native idle** track. For normal pose refinements,
key the active adjustment layer; its keys add to the base motion. To change the
underlying performance or its timing directly, select its
**Ghost Wolf · authored performance** strip in the NLA Editor and press **Tab**
to edit its FK action. Press **Tab** again to leave
strip editing. The base contains detailed converted curves, not a small set of
newly hand-authored poses.

The scene runs at **120 FPS**, frames **0–160**, for a 1⅓-second clip. Two Blender
frames represent one gameplay update; the three-update entry blend is applied
by the game. Preserve the scene rate and range when changing poses. If you
change the clip's duration, update the gameplay timeline too. The export helper
samples the constrained rig, retaining the editing controls in the `.blend`.

The preview's travel and half-turn illustrate the gameplay action at a nominal
target distance. Actual traversal and facing come from `action.jsonc`, so keep
changes to body timing coordinated with that timeline. Do not add the studio's
travel to the exported motion: the game already applies it.

## Gameplay timing

The arte costs **12 TP** and deals two physical, non-elemental hits at **90%**
and **150%** power, under normal defense, accuracy, guard and interruption rules.
Lloyd begins the right-hand cut before accelerating through the target. The
right blade follows through past his hip while the left prepares across his
chest; his counterclockwise turn carries the second, horizontal cut.

Traversal starts at gameplay update **16**, lasts **nine updates**, and aims
**70 units** beyond the target's root, with a **200-unit maximum total travel**.
The destination is captured when the dash starts; target motion during the
windup or pass cannot increase that limit. Within 130 units, Lloyd makes the
full pass behind the target. Farther away, he performs a short lunge that can
miss rather than crossing the arena. The distance changes continuously at the
limit, without a range threshold that abruptly cancels the dash. The 200-unit
budget preserves the verified 40–120-unit entries plus their 70-unit clearance,
with ten units of margin; it is an authored mod choice. The pass
is shorter from a close entry and remains limited by the arena boundary. Both
cuts are checked at starting distances from 40 to 120 units. Lloyd retains the
completed half-turn even when he cannot get behind the target; a follow-up arte may therefore face away from
an enemy trapped at the boundary. This is intentional.

The action lasts **56 updates**, including the three-update entry blend, with
**six updates** of recovery. Gameplay plays the clip through native frame **26.5**
(Blender frame 106), after the finishing half-turn, then blends back to idle.
This removes the long settling tail without changing either hit or the pass.
The editable source retains its full 0–160 frame performance.
A higher-level arte can chain at update **48**. With
Ability Plus equipped, three forward normal attacks can lead into Ghost Wolf,
Lightning Tiger, and Sword Rain: Alpha. A miss still completes the movement and
recovery; interruption stops the pass and clears its collision override.

The voice event uses Lloyd's imported “Take this!” recording by its full named
sound key. Native sword ribbons follow the blades. The effect bank
adds blue-white arte light and a stronger second impact while the animation
continues through contact. The design adapts Yuri's Ghost Wolf from Vesperia to
Lloyd's twin blades; it does not need Vesperia assets at runtime.

## Verification

The existing content regression admits this directory through the real typed
Library, applies both patches, captures the selected action/effect closure and
checks the animation:

```sh
cargo test --offline -p resonance-content ghost_wolf_assets_are_editable_with_imported_artwork
```

It checks that the motion contains no meshes, skins, images, materials, textures,
native hierarchy, rest transforms or external buffers. It binds the named tracks,
checks gameplay/animation timing, and prepares the imported effect texture through
the base library. This CPU check does not establish in-game playback or GPU output;
those require the current cooked base and the enabled mod.
