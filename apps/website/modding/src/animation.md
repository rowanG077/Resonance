# Edit a clip in Blender

Lloyd's [Traveller greeting](models.md#bind-a-greeting) lasts one second.
Try changing his wave while keeping the moment when control returns to
the player. A binary glTF 2.0 file (`.glb`) can hold several named
animations on the same rig. Rendering and gameplay attachments read
the same keys.

## Find the clip

Start with the model that will perform the motion. For the greeting,
open `mods/traveller/animations/traveller/greeting/animation.jsonc`.
Its `motion` is the [named clip](resources.md#replace-one-media-member)
`models/field/characters/lloyd/nobleman/motions#motion-112`. Extract
that clip to a separate [working mod](first-mod.md#start-a-mod).

```sh
./resonance mod init local/greeting-source
./resonance --no-default-mods assets export "models/field/characters/lloyd/nobleman/motions#motion-112" --to local/greeting-source
```

Open the exported `motion-112.glb` under
`local/greeting-source/media/models/field/characters/lloyd/nobleman/motions/`.
The original model's geometry is in `meshes/body.glb` under
`models/field/characters/lloyd/nobleman/` in your Steam library.

To change just the greeting, point its binding at your own single-clip
`wave.glb`. To replace the clip everywhere, save your edited GLB at
`media/models/field/characters/lloyd/nobleman/motions/motion-112.glb`
under your mod root. To publish several clips in one GLB, use a
[collection](resources.md#publish-a-shared-sheet-or-glb).

| What triggers the motion | Where to look |
| --- | --- |
| A field actor walking or idling | Follow `actors.jsonc` to the model's `model.jsonc`. Look in the part's `clips`. |
| An imported cutscene | Check `local_animations` in the field's `actors.jsonc`, then the shared banks in `bindings/animations.jsonc`. |
| A battle stance | In `battle/party/<character>/<costume>/party.jsonc`, look in each part’s `clips`. Update the body and outline together when they share a motion. |
| An authored attack | Look up the event's `pose.clip` in the action's `motions` map. Check for a [reference pose](#reference-relative-attacks) before editing. |

A clip row assigns one `motion` to a `resource_slot`. Include
`animation_resource` for a specific bank. To reuse a motion, add rows for
the other slots or banks with the same motion path.
Keep the first choice for automatic playback and avoid duplicate requests
on the same part. Slot numbers are local. Nobleman Lloyd's field idle is
slot 12 while his default battle idle is slot 0.

## Follow a shared field animation

In `bindings/animations.jsonc`, give each bank a unique `name` that
fields can select in `actors.jsonc`. The bank's `source` points to a
`motion` (a GLB path or a named clip) or a `resource` (another bank's
numeric ID).

```json
{
  "banks": {
    "77": {"name": "orchard/greeting", "source": {"motion": "orchard/motions#wave"}},
    "78": {"name": "orchard/farewell", "source": {"resource": 77}}
  }
}
```

Bank `78` uses bank `77`'s source motion and tracks. An alias chain must
end at a bank with a motion. The `bindings` array on the requested bank
(`78` here) selects actor and part overrides.

**Check the receiving actor.** In `fields/iselia-0340/scenario.sym`,
Colette plays `LloydMotionA009`. Look for `characters/lloyd/motion-a009`
under `banks` and inspect the `bindings` array for ID `196656`. Colette's row selects a different motion from Lloyd's.

```json
{
  "actors": ["models/field/characters/colette"],
  "motion": "fields/iselia-0340/motions/actor-00000002-part-0#resource-00030030",
  "parts": [0, 1]
}
```

The row applies to every listed part of every listed actor. To change
just the outline, split it into two rows with `[0]` and `[1]`, then
redirect the second row to a new GLB.

## Edit in Blender

1. Start an empty scene and set **30 fps** before importing. GLB times
   are in seconds. This rate lets you read motion frames directly in
   Blender. Keep the 120 fps setup for the separate
   [Prism Cross source](prism-cross.md#get-the-rig-into-blender).
2. Choose **File → Import → glTF 2.0** and open `motion-112.glb`. Set
   **Bone Dir** to **Blender (best for import/export round trip)**.
   Turn off **Guess Original Bind Pose** and enable **Disable Bone Shape**.
3. In the Action Editor select the imported action and check that it runs
   from frame 0 to 30. In Pose Mode,
   select `wrist-right`. **Key the original rotation at frames 0 and
   30 first.** Otherwise the new pose can persist to the end of the clip.
   At frame 15, rotate the wrist slightly and insert another rotation key.
   Set just the wrist rotation keys to linear interpolation and scrub
   through the action. You can import the body separately as a reference.
4. Select the motion rig and any transform helpers or `Clip timeline`
   object. Leave reference geometry out of the selection. Choose
   **File → Export → glTF 2.0**, **glTF Binary (.glb)** and **Selected
   Objects**. Choose **Active actions merged** to export only the
   active greeting and its helpers as one clip. Disable **Always
   Sample Animations** and **Optimize Animation Size** to keep fractional
   key times. This greeting needs no custom properties.
5. Follow [Substitute a clip](models.md#substitute-a-clip) to save the
   export as `wave.glb` in your copy of Traveller. Restart and replay
   the entrance. Check the wrist, outline and return to walking.

## Publish several animations from one GLB

Save the GLB as `_packed/gestures.glb` in your mod. Name each action with
letters A–Z or a–z, digits, hyphens or underscores. Use distinct names even
when ignoring case. From the mod root, run the following command with the
path to the Resonance executable on your system.

```sh
resonance assets index-glb orchard/motions _packed/gestures.glb
```

Save the printed JSON as `gestures.collection.jsonc` in the mod root.
The command works without an imported game. A clip called `wave` becomes
`orchard/motions#wave`. You can edit that public name or omit a row before
publishing. Keep each `clip` value equal to its name inside the GLB.
Another mod can replace just the wave with `media/orchard/motions/wave.glb`.

## Rig and channel rules

The **model GLB** supplies the target hierarchy and rest pose. Preserve
the `resonance_bone` property on each gameplay node, including rigid
parts without skins. Keep any `shadow_bounds` flags. Enable **Custom
Properties** on model export.
Keep parent objects such as the Armature. Moving one moves the attachments
at rest and during playback. Rest matrices must decompose into translation,
rotation and scale without shear. Identity components may be omitted.
Check the [mesh assignments](models.md#materials-and-draw-order) after
export because Blender can reorder meshes.

The **motion GLB** can include an editing rig or just the named nodes
it animates. Each joint name must be unique within the rig. Names match
directly regardless of node order. Supply exceptions in the binding's
`joints` map, from model joint to clip joint.

```json
{"joints":{"hips":"mo6-hips","cape":null}}
```

Here `hips` reads `mo6-hips` and `cape` stays unanimated. A field
binding can also set `joints` to a string naming an entry in the
`joint_maps` object of `bindings/animations.jsonc`. Unmatched
joints and missing channels keep the model's rest values in a standalone
clip. Changing the editing rig's rest pose alone leaves the model unchanged.

- Translation, quaternion rotation and scale each have their own key
  times and use `STEP`, `LINEAR` or `CUBICSPLINE`. The last key sets
  duration. Keep the animated `Clip timeline` node on a hold-only clip.
  The game controls playback speed, pauses, loops and events.
- Importers sample curved motion into linear and stepped keys. Check
  custom cubic curves after reimporting because Blender can replace
  tangents with automatic handles. Joints in a clip can share a sampler,
  and clips in a file can share time and value accessors. Export a single
  clip to edit it in isolation. When editing a GLB directly, check which
  joints use an array before changing it.
- Some transforms use two helper nodes whose combined motion preserves
  shear, reflections or zero scales. Keep both. Their transforms use
  [standard glTF animation](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html#animations).
- A clip with visibility changes can also carry `extras.resonance_visibility`
  on individual nodes. Preserve these custom properties and verify them
  after exporting. They use stepped 0 or 1 values at times in seconds.
  Every animation in the file shares these node properties. Use a
  separate GLB for clips with different visibility keys.

## Reference-relative attacks

An action's local motion name selects a `file` and optional `joints`.
Ordinary clips contain absolute local transforms. [Ghost Wolf](artes.md#read-the-two-hits)
also supplies a `reference` in its `motions` map.

```json
{
  "ghost-wolf": {
    "file": "battle/artes/ghost-wolf/ghost-wolf.glb",
    "reference": {"file":"battle/party/lloyd/default/motions#idle","frame":0.0}
  }
}
```

This GLB uses flat nodes with identity rest transforms. Battle preparation
samples the reference on the selected rig, adds translation and scale
offsets, and multiplies each reference rotation by its delta quaternion.
Adding scale works even at a reference scale of zero. Use the
[relative motion exporter](prism-cross.md#export-the-motion) for this
workflow. Update movement and contacts on the action timeline separately.

## Secondary motion

In `battle/party/colette/default/party.jsonc`, compare guard (slot 2)
with idle (slot 0). Guard selects hair, cape and shoulder cloth through
`pose_chains`. The listed chains use the displayed model's
`pose_attraction` (default 0.2) while other chains use `attraction`
(default 0). Field actors, model previews and battle bodies honor this
selection. Battle equipment uses ordinary attraction.

Find the chain by name in the part's `secondary_motion`. Its `joints` run
from the root to a terminal guide. Each joint has a `node` matching a GLB
joint name, plus `gravity` and `damping`, including on the guide.
Negative damping reverses velocity feedback. Check `preserve_rotation`,
`rotation_locks` (a pair of booleans in X, Y order) and any
`collision_plane` with its anchor, normal, offset and strength. Set
`"enabled":false` to compare the motion without simulating a chain.
If you rename it, update each `pose_chains` selection too.
