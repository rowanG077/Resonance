# Add a field and connect its exits

Moonlit Pass makes a new stop on Ossa Trail. Walk the route once, then
open the files while the layout is fresh in your mind.

```sh
./resonance --no-default-mods --mod mods/moonlit-pass --save-directory local/modding-player
```

From the [Ossa Trail save circle](symphonia-script.md#check-and-play),
enter `0350` and take the side path that normally leads to `0351`. It now
leads to Moonlit Pass. Turn back to check the return route. Enter again,
cross the blue beacon, fight the Moon Wolf and continue into `0351`.

```text
fields/ossa-trail-0350
    │  changed exit
    ▼
fields/moonlit-pass  ── back ──► fields/ossa-trail-0350
    │  onward
    ▼
fields/ossa-trail-0351
```

## Create the destination

Open `mods/moonlit-pass/overlay.sym`. The first block inside the patch
builds the field.

```text
let mut pass = library.fields["fields/ossa-trail-0351"];
pass.script = "fields/moonlit-pass/scenario.sym";
pass.entry = None;
library.fields = std::map::insert(library.fields, "fields/moonlit-pass", pass);
```

This gives the pass a new key and its own script. Its scene, actors,
collision and audio choices still point at resources from `0351`.
The field's optional `entry` task runs independently of the scenario's
`entry` event. Clearing the copied task keeps the [supply quest](story.md)
reward in `0351` even if you load that mod before Moonlit Pass.

Ask Resonance for the document, even though there is no physical
`field.jsonc` at that path in the mod.

```sh
./resonance --no-default-mods --mod mods/moonlit-pass --check-mods fields/moonlit-pass/field.jsonc
```

Now open `fields/ossa-trail-0351/scene.jsonc` in your base. It links
meshes, materials, texture files and animation clips. The corresponding
`actors.jsonc` identifies available models. The field's collision GLB
determines walkable ground. Sharing those files lets you concentrate on
the new scenario. An edit to the shared scene will also affect `0351`.

## Route the player into the pass

The diff at `mods/moonlit-pass/fields/ossa-trail-0350/scenario.sym.patch`
changes the destination on one call. Compare these two lines from the diff.

```diff
-    native::change_field(field_id: fields::FieldId::OssaTrail0351, x: 11, y: 494, z: 543, yaw: 180);
+    native::change_field(field_id: "fields/moonlit-pass", x: 11, y: 494, z: 543, yaw: 180);
```

The named field path works in this argument because it expects a Field.
The coordinates and yaw remain numeric. Reusing the destination's geometry
means the old arrival coordinates still make sense.

Look just above `change_field` in the original `0350` script. It selects
`NextFieldEntry` and fixes the camera and its target at the entrance.
In `0351`, crossing a second line releases the camera. Moonlit Pass has
its own triggers, so its `entry` task calls `native::reset_camera_bounds();`
right away. This keeps the original orbit and lets the camera follow the
party all the way to the far exit.

## Read the scenario as a set of events

Open `mods/moonlit-pass/fields/moonlit-pass/scenario.sym`. These bindings
are the index to the script.

```text
events {
    entry entry;
    on scenario::EventKind::Spawned(1000) => back;
    on scenario::EventKind::Spawned(1001) => onward;
    on scenario::EventKind::Region(2000) => challenge;
}
```

- `entry` starts the music, selects a color setting, creates the
  [beacon particle](effects.md) and registers three line triggers. It
  calls `native::return_field_control(0)` before ending.
- The two automatic lines use 1000 and 1001. Follow those numbers to
  `back` and `onward`, then check the destination, spawn position and
  yaw in each `change_field` call. Both exits set `NextFieldEntry`
  first. Compare `back` with `spawned_1000` in the original `0351`
  and `onward` with `spawned_1001` in `0350`. These camera settings
  keep the cliff and tunnel walls out of the way on arrival.
- Touching line 2000 runs `challenge`. The task removes its touch triggers
  before starting the [sentry formation](enemies.md) in
  `battle/arenas/ossa-trail-1`. The defeat policy is Game Over.

Those numbers connect events **inside this scenario**. They have no
relationship to the field key or Monster Book number. Removing the
trigger avoids an immediate repeat in the current visit. The next field
preparation can create it again. A lasting quest outcome needs
[persistent state](story.md).

## Change the field without changing its neighbors

Copy `mods/moonlit-pass` to `workshop/evening-pass`. In its
`fields/moonlit-pass/scenario.sym`, change the entry call from
`native::audio_command("audio/music/rovers");` to
`native::audio_command("audio/music/on-the-very-edge");`. Load only that
copy. Listen on entry and after taking each exit. Re-enter to test
another edit to the selected script.

For a separate visual variant, copy `fields/ossa-trail-0351/scene.jsonc`
to `fields/moonlit-pass/scene.jsonc` inside the working mod. Add
`pass.scene = "fields/moonlit-pass/scene.jsonc";` before the overlay's
field insertion. In that copy, redirect a texture to your own KTX2. Keep
the other paths pointing at their original owners. Restart and compare
the two fields.

## When you move the terrain

A visible mesh and a walkable surface are separate. To change the latter,
supply a collision GLB and update the field's `collision` path. Preserve
triangle winding and export object custom properties. Field collision
uses `role` values `ground` and `lighting`. Actor collision uses `floor`
and `solid`. GLBs use glTF Y-up, while field particle coordinates use
Z-up. Check spawn points and both ends of each trigger in game.

`fields/settings.jsonc` holds shared settings such as blink cycles,
contact shadows and atmospheric defaults. A scene chooses which effects
to enable. To scope an atmosphere change to a single field, follow its
`scene` reference and edit its environment. See the
[field reference](https://github.com/rowanG077/Resonance/blob/main/docs/cooked-library.md#fields-settings-and-atmosphere)
for local overrides and conditions.

For a project with new meshes, collision, a puzzle, roaming enemies and
two scenes around a boss battle, [build the Glass Choir](martel-chamber.md).
