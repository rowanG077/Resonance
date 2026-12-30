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
When copying another field, also check its optional `battle_music`
and `movies` list.

The field's optional `entry` task runs independently of the scenario's
`entry` event. Clearing the copied task keeps the [supply quest](story.md)
reward in `0351` even if you load that mod before Moonlit Pass.

Use public tasks for field entry points. Pass assets by family and key, for
example `{"family":"field","key":"fields/inn"}`. Declare screens inside
the script so the checker can verify their input and return types. The engine
supplies live actor handles when an interaction starts.

Ask Resonance for the document, even though there is no physical
`field.jsonc` at that path in the mod.

```sh
./resonance --no-default-mods --mod mods/moonlit-pass --check-mods fields/moonlit-pass/field.jsonc
```

Now run `--check-mods fields/ossa-trail-0351/scene.jsonc` on your base. It links
meshes, materials, texture files and [animation clips](animation.md).
The adjacent `actors.jsonc` identifies available models. The field's
collision GLB determines walkable ground. Sharing those files lets you
concentrate on the new scenario. An edit to the shared scene will also
affect `0351`.

## Route the player into the pass

The diff at `mods/moonlit-pass/fields/ossa-trail-0350/scenario.sym.patch`
edits the `change_field` call that sent the party to `0351`. Its
`field_id` argument accepts a Field, so the mod can use the path
`"fields/moonlit-pass"` here. It keeps the arrival position
`(11, 494, 543)` and yaw of 180° because both fields use the same geometry.

Look just above `change_field` in the original `0350` script. It selects
`NextFieldEntry` and fixes the camera and its target at the entrance.
In `0351`, crossing a second line releases the camera. Moonlit Pass has
its own triggers, so its `entry` task calls `native::reset_camera_bounds();`
right away. This keeps the original orbit and lets the camera follow the
party all the way to the far exit.

For a scripted camera path, follow the scene's `camera_tracks` and
use the [camera GLB export steps](world.md#export-a-cinematic-camera).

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

For a separate visual variant, [copy the JSON](resources.md#read-a-definition)
for `fields/ossa-trail-0351/scene.jsonc` to `fields/moonlit-pass/scene.jsonc`
inside the working mod. Add
`pass.scene = "fields/moonlit-pass/scene.jsonc";` before the overlay's
field insertion. In that copy, redirect a texture to your own KTX2. Keep
the other paths pointing at their original owners. Restart and compare
the two fields.

## When you move the terrain

A visible mesh and a walkable surface are separate. To change the latter,
give the pass its own collision GLB. Set
`pass.collision = Some("fields/moonlit-pass/collision.glb");` before
inserting the field. For stairs above a smooth collision slope, see
[the Glass Choir](martel-chamber.md#make-the-geometry).

In Blender, put a `role` custom property on each collision mesh object.
Export **Custom Properties**, static triangles and the original face
winding. Use glTF Y-up, so field coordinates `[x, y, height]` become
`[x, height, -y]`. Object transforms apply. Keep actor collision local to
the model so it moves with the actor.

| GLB | `role` | What it controls |
| --- | --- | --- |
| Field | `ground` | Walkable terrain |
| Field | `lighting` | Character lighting in the region. Set `light` from 0 to 31. |
| Actor | `floor` | A surface to stand on |
| Actor | `solid` | A blocking surface |

On `ground`, `floor` and `solid`, use the Boolean properties
`ignore_characters`, `ignore_enemies`, `ignore_blocks`, `no_block_support`
and `sliding`. Preserve the remaining script flags in the integer
`attributes`. Lighting reserves its low five bits for `light`.

If two surfaces overlap, keep their integer `order` properties. Objects
without an order come last. You can rename objects freely. Walk the new
route in both directions and check every spawn and both ends of each trigger.

## Move a door

Find the hinge node in the primary scenery GLB. Keep its `resonance_bone`
and export these three custom properties together.

- `door_action` selects `push` or `pull`.
- `door_approach` places the character in the hinge's local coordinates.
- `door_angle_degrees` turns the door about local Z. Use a magnitude of
  1–180° and change the sign to reverse the swing.

Moving a parent or the scenery moves the interaction too. If the character
walks through the door, check the approach point after those transforms.
To remove the interaction, remove all three door properties.

## Change the atmosphere

Try a light snowfall in the pass. In your copy of `scene.jsonc`, keep
`"settings": "fields/settings.jsonc"` and add this top-level property
just before `parts`.

```text
"environment": {
  "particles": [{"kind": "snow", "count": 256}]
},
```

Compare with `fields/flanoir-0311/scene.jsonc`. Both scenes inherit the
snow sprite, fall speeds and fog from the shared settings. Only the pass
overrides the count. The scene must list each effect it uses. A local
property replaces the whole shared value, so a custom `sprite` needs
its own texture and UV rectangle.

| In `environment` | What to adjust |
| --- | --- |
| `particles` with `kind: "snow"` | Up to 4,096 flakes. Height follows the player. Horizontal offsets and fall speeds include both endpoints. |
| `particles` with `kind: "drifting"` | Set interval, lifetime, velocity, size and color. Each axis starts at `spawn_position` plus `spawn_step` times a sample from `spawn_counts`. |
| `particles` with `kind: "fire"` | Set position, size and sprite for the two flame layers. |
| `wind` | Each axis samples independently from `first` in increments of `step`. When its condition turns false, the last force persists. |
| `heat_haze` | Set the sprite, scroll per tick, rotation, scale and alpha. Triet uses `"heat_haze": {}` to enable the defaults. |
| `lights` | Choose a target, ambient light, color and attenuation. Up to two lights can follow actors. Each clears when its actor disappears. |

Use field coordinates with Z up, world distances, field ticks and color
components from 0 to 255. In `fields/sylvarant-base-0281/scene.jsonc`,
wind, haze and dust all use `"when": {"setting_nonzero": 7}`. Other
choices include `"always"`, `"rendering_enabled"` and
`{"actor_exists": "scenery"}`. Here `scenery` is the primary scenery
actor. A live actor reference like `{"setting": 7, "offset": 1}` adds
one to the current value of render setting 7. Slots run from 0 to 7.

### Check the shared settings

- The scene's **top-level** `"particles": {}` clears the shared fluttering
  particles. Snow and dust use `environment.particles`.
- `fields/settings.jsonc` also supplies the contact shadow, toon ramp,
  sprites, palette and flashback mask. `blink` and `effects.mouth_cycle`
  repeat ordered `frame` and `ticks` pairs. Battle events share the blink
  cycle unless overridden.
- Steam sets `effects.particle_only_actor_blend` to `true`. A script
  changing `ActorProperty::Blend` can change the sparkles while the wings
  stay additive. Set it to `false` or omit it to affect meshes too.

## Replace a memory circle

Read `fields/ossa-trail-0349/actors.jsonc` with `--check-mods`. Save the
JSON at the same path in your mod. Change the save-point model
in both `models` and `native_models`. Keep selector `536870912` in the
latter. It selects the notices even if your model omits `native_resource`.
The glow belongs to the circle actor, so other actors can reuse the model
with ordinary lighting and culling.

The shared `save_point` contains `tutorial`, `unlock` and `no_gem`. A scene
override replaces all three. Give each notice 1–128 spans of text or
controls. Named colors, buttons, `\n` and `\f` work here. Keep scenario
expressions in scripts.

[Translate](localization.md#patch-a-translation) the shared notices in
`localization/<language>/fields/settings.jsonc`. Look at the French file
for examples of `/save_point/unlock` and numbered spans such as
`/save_point/tutorial/0`. Translate a scene override in the matching
scene localization file.

## Add a service to an existing actor

A field's `interactions` list lets a mod run a task when the player talks to
an actor. In `overlay.sym`, import `assets::Field` and append a binding to the
field you want to change.

```rust
let mut office = library.fields["fields/flanoir-0319"];
let desk = Field::Interaction {
    actors: [48, 46],
    task: "visitors::desk::interact",
};
office.interactions = std::list::push(office.interactions, desk);
library.fields["fields/flanoir-0319"] = office;
```

Look up the `ActorInteraction` callbacks in the field's scenario. Each listed
actor must have one and can belong to only one binding in the field.
The first actor present in the scene takes priority, even if it is invisible
or interaction is disabled. In Flanoir the counter takes priority over the
clerk. The other actor keeps its original interaction. Run `--check-mods`
to check the task signature and the listed callbacks before playing.

Create `scripts/visitors/desk.sym` with a task taking one `actors::Actor`.
Call `await actors::interact(actor)` to run the original scenario callback.
To present choices, open a [typed screen](interface.md#call-a-typed-submenu)
and match on the reply.

Use `field::choose` for a single page of choices. Number lines from one
and include both ends of the selectable range. The reply is the chosen
line number, or zero if the player dismissed the window.

```text
script field;
use game::actors;
use game::battle;
use game::field;
use game::story;

asset Visitors: battle::Formation = "battle/formations/visitors";
asset Forest: battle::Arena = "battle/arenas/forest";
message prompt = "What would you like to do?\nExpeditions\nPractice";

pub task interact(actor: actors::Actor) {
    let line = await field::choose(prompt, 2, 3);
    if line == 2 {
        await actors::interact(actor);
    } else if line == 3 {
        let result = await battle::start(Visitors, Forest, battle::DefeatPolicy::ResumeEvent);
        if result == battle::Outcome::Victory {
            story::set_named_flag("visitors/practice-won", true);
        }
    }
}
```

Replace the example keys with the formation and arena from your library.
The outcome can be `Victory`, `Defeat` or `Escaped`.
The `GameOver` policy ends the game on
defeat. Choose `ResumeEvent` to handle a loss in the script.

## Change a single encounter

Use `battle::start_with` for temporary battle settings. This example lets the
first party member fight alone. Import `game::party` alongside `game::battle`.

```text
let fighter = battle::Fighter::Member(party::formation_at(0), battle::Control::SemiAuto);
let empty = battle::Fighter::Empty;
let options = battle::Options {
    coliseum: true,
    music: battle::Theme::Default,
    lineup: battle::Lineup::Selected([fighter, empty, empty, empty]),
};
let result = await battle::start_with(Visitors, Forest, battle::DefeatPolicy::ResumeEvent, options);
```

- Select one to four distinct current party members, including reserves.
  Empty slots are skipped. Use `battle::Lineup::Party` to keep the usual party
  and controls.
- Coliseum rules disable items and escape. Use `battle::Theme::Track(theme)`
  for a specific `audio::Music` asset.
- The lineup and its controls exist only in the battle. Cancelling leaves
  the field party intact. A completed battle still applies its normal results,
  including changes to vitals, progression and inventory.

## Work with the party

- `party::formation()` copies the current order into eight slots. Match
  `party::Slot::Member(character)` and `party::Slot::Empty`. A copy kept in a
  local variable survives an awaited battle. `party::formation_at(i)` takes
  a zero-based occupied slot.
- `party::remove_member` and `party::add_member` change the active formation.
  Both return whether the formation changed. Removing the last member
  returns `false`. Add their replacement first. `party::leader()` and
  `party::set_leader` read and change the saved leader. During a scene,
  `actors::show_member` and `actors::show_leader` control the visible model.
- `battle::set_control` changes the saved setting and returns its old value.
  Read it without changing it using `battle::control`.
- `party::item_stack_limit(item)` includes the item's own limit and New Game
  Plus benefits. `party::give_item` and `party::take_item` require a positive
  count and return `false` without changing stock if the full amount won't fit
  or isn't available.
- `party::equip_item` and `party::unequip_item` return true only when the
  equipment changes. If an item is unavailable, incompatible or cannot be
  returned to a full stack, the operation returns false and leaves inventory
  unchanged. Use `party::EquipmentSlot::Narikiri` to inspect or remove a doll.
- `party::recover(character)` restores that character's HP and TP and clears
  ailments. Use `party::adjust_vitals` to affect the whole party.
- Use a unique key for `story::named_flag` and `story::set_named_flag`.
  Menu scripts can read the same saved flag.

## Move the player

Keep field control until the move finishes. Returning from the task or calling
`field::release_control()` hands movement back to the player, even with no stick input.

```text
let actor = actors::controlled();
actors::move_to(actor, 120, 40, 0, actors::Pace::Speed(5));
while actors::is_moving(actor) { await field::next_update(); }
```

A fully blocked speed move stops. Check the actor’s position if reaching the
destination matters to the next step.

## Leave the scene

A successful `field::change` or `world::enter` replaces the source scene and
ends its tasks. Finish persistent work before requesting the transfer.
A released task waits for field control before a transfer starts.
Pass an exit direction from 0 to 7 to `world::enter` or `world::Destination::Landmark`.
These are the eight directions used by landmark entry overrides.

Run `cargo run -p resonance-script -- api field` to list the signatures,
including camera controls, actor motion, travel, skits, audio, timers,
equipment, recipes, titles and artes. Use asset declarations for resource
arguments. Slot numbers, raw addresses and packed selectors used internally
by the original scenarios are specific to those scripts.
