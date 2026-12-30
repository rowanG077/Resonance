# Overworld travel and encounters

Open `world/world.jsonc` to find how the continents, movement settings,
encounters, models and script fit together. A simple change to flight speed
gives you a way to test this system without playing through to the airship.

## Slow down the Rheairds

Run `./resonance mod init workshop/scenic`, then create
`workshop/scenic/world/movement.patch.sym`.

```text
script assets;
use assets::WorldMovement;

pub fn patch(original: WorldMovement) -> WorldMovement {
    let mut settings = original;
    settings.flight_speed_multiplier = 2.0;
    return settings;
}
```

```sh
./resonance --no-default-mods --mod workshop/scenic --check-mods world/movement.jsonc
./resonance --no-default-mods --mod workshop/scenic --test-overworld
```

The imported multiplier is 4.0. Compare with
`./resonance --no-default-mods --test-overworld`. Fly the same straight
line at full speed after acceleration. The lower multiplier should make
the trip take longer. If you're tuning takeoff, inspect
`flight_acceleration_ticks` and `flight_clearance` separately.

`--test-overworld` starts a temporary exploration session above Sylvarant
with Rheairds unlocked. It skips battles, so use an ordinary play session
to verify combat changes.

## Set flight clearance

Fly over the Tower of Mana. Open
`world/locations/sylvarant/tower-of-mana/location.jsonc` and compare
its `flight_floor` with `world/movement.jsonc`.

- The tower's radius of 400 plus a margin of 50 protects a circle of
  radius 450. Inside it, the floor rises to at least 1,000. With 300
  units of flight clearance, the Rheairds need at least 1,300 units of
  altitude there. Keep height plus clearance within `maximum_altitude`.
- `active_only` defaults to `true`. Set it to `false` if the obstacle
  should remain when a script disables the location. For an obstacle
  independent of a location, add a circle to `flight_zones` in the
  movement file. Circles wrap across map edges. The highest floor wins.
- To change framing, edit `camera_distances`. Both `close` and `distant`
  have separate `foot` and `mounted` distances. Use `zoom_transition_ticks`
  for the time between views.

## Make an encounter predictable

Start on the grassy terrain near Iselia. In `world/encounters.jsonc`,
follow `sylvarant` → `regions` → `iselia` → `groups` → `grassland`. It
lists `pool-0501` and `pool-0502`. Each enemy symbol gets a random variant
when it appears. That variant selects one of the two pools. The first
pool offers three formations weighted 51, 30 and 19. The second has a
different set of opponents.

To practice [testing Wolf drops](enemies.md#guarantee-a-test-reward),
run `./resonance mod init workshop/practice`. Put the same single
choice in **both** files. Keep `hunting` so the
encounters still count toward Presea's Hunter title in the same group.

- `workshop/practice/battle/encounter-pools/pool-0501/pool.jsonc`
- `workshop/practice/battle/encounter-pools/pool-0502/pool.jsonc`

```json
{
  "choices": [
    { "formation": "battle/formations/wolf-x2-and-hawk", "weight": 100 }
  ],
  "hunting": {"group": 0}
}
```

```sh
./resonance --no-default-mods --mod workshop/practice --save-directory local/modding-player
```

Approach an isolated enemy symbol on the grass near Iselia. You should
face two Wolves and a Hawk. With **Combined Battles** enabled, nearby
symbols can join the fight. The road and forest have different pools.

To let a second formation through one time in four, give the first
weight 3 and the second weight 1 in both files. Weights must be positive
and the game uses their relative sizes. Repeated entries count separately.

The encounter grid runs 24 columns east and 18 rows south in 3,200-unit
cells. The symbol's cell gives a local region ID. The player's surface
selects the terrain within that region.

- Use one pool key for both variants or a pair for separate choices.
  To share all terrain choices, set `groups` to a region name whose
  groups are defined directly. In Tethe'alla check `later` separately
  for encounters from `later_story` onward.
- The continent's `arenas` table selects the setting for each terrain.
  Changing the grassland arena can change the background of many battles
  while leaving the opponents intact.

## Change a world pickup

[Inspect](resources.md#read-a-definition) `world/locations/sylvarant/item-discovery-strike-ring/location.jsonc`.
For a local test save its JSON at the same path under `workshop/scenic`.
Change `reward_item` from `items/strike-ring` to `items/apple-gel` and
update `name` to describe the new pickup. Leave the marker, event,
coordinates and order alone. Inspect the result with this command.

```sh
./resonance --no-default-mods --mod workshop/scenic --check-mods world/locations/sylvarant/item-discovery-strike-ring/location.jsonc
```

The pickup still uses the original location key, so test with a save that
hasn't collected it. A full inventory leaves an eligible pickup available.
A successful pickup records the key. An optional `required_character`
checks active formation. World script rules can change which locations
are active.

Positions use `[east, south]` map units. An omitted height follows the
ground. Zero means sea level. When two locations overlap, the first match
in ascending `order` wins, with the location key breaking ties.

Compare the pickup with `world/locations/sylvarant/iselia/location.jsonc`.

| To change | Edit |
| --- | --- |
| What the party sees | `marker` can be `"field_point"`, `"unmodeled"` or an object with a `model` key. |
| What the party can do | Set `interaction` to `active`, `blocked` or `disabled`. Keep the original `event.selector` for the same scripted event. |
| What the map lists | Set `map_listed` to show a visited location. Use `visit_alias` to record field visits under another location key. |
| Which shops appear | Give `shops` a list of shop keys. The last matching `shop_variants` threshold wins. |

For a shop change, look at Luin. Its `global` of 62 is a **word index**
in saved `script_globals`. Dialogue's `state_i8`, `state_i16` and
`state_i32` take byte offsets.

## Choose a return point

Iselia's `entry_overrides` contains a rule for direction 6, north.
Directions 0 through 7 run clockwise from east through southeast, south,
southwest, west, northwest, north and northeast. The first matching rule
applies. Give each rule a unique direction or omit `direction` on a
single rule that covers every approach.

| Put this in `placement` | Return the party to |
| --- | --- |
| `{"kind":"fixed","position":[9770,24160,0]}` | A fixed east, south and height position |
| `{"kind":"landmark_center","height":0}` | The center at sea level |
| `{"kind":"perimeter","allow_disabled":false}` | About 100 units beyond the radius while enabled |

On the rule itself, `mount` can be `foot`, `noishe`, `ship` or `rheairds`.
`heading` and `camera_yaw` use radians from zero up to but excluding 2π.
The game truncates these to the precision set in `world/movement.jsonc`.
Omit an angle to keep the usual return behavior. Zero sets a direction.

## Run a task on contact

To play music at a campsite, set the location's `event` to
`{"kind":"task","function":"camp::enter"}`. Add
`"automatic": true` alongside `event` to skip the prompt. Save the handler
as `scripts/camp.sym` in your mod.

```text
script field;
use game::world;
use game::audio;

asset CampTheme: audio::Music = "audio/music/rovers";

pub task enter(location: world::Location, direction: i32) {
    audio::music(CampTheme);
}
```

The task receives the location key and approach direction. Re-enter
the world to load the handler and the audio it declares.

Landmark tasks can use [field operations](symphonia-script.md#find-the-next-operation)
to play audio or skits, start battles and change maps. For a choice on the
world map, open a [script screen](interface.md#call-a-typed-submenu) with
`ui::open`. The world map has no field dialogue windows, actors, shops or
movie player. Both `--check-mods` and world loading flag unavailable calls
in the task and its helpers.

## Change travel music

Open `scripts/world/rules.sym`. Its `refresh` function controls availability
and markers. Its `music` function chooses a track by mount and music bank.
These rules use the world host. Run
`cargo run -p resonance-script -- api world` from a checkout for its operations.

For another original track, change the relevant `MusicId`. To use
[your own recording](audio.md#loop-your-own-music), return `audio::Music`. Add
`use game::audio;` and `use game::native;` to the imports. Replace the
`music` function with the following code, substituting your track key
for `audio/music/ship-theme`.

```text
asset ShipTheme: audio::Music = "audio/music/ship-theme";

pub fn music(mount: MountId, bank: MusicBankId) -> audio::Music {
    if mount == MountId::Ship {
        return ShipTheme;
    }
    if mount == MountId::Rheairds {
        return native::world::music(i32(MusicId::AviatorsRheaBird));
    }
    if bank == MusicBankId::TetheAlla {
        return native::world::music(i32(MusicId::WalkingOnTetheAlla));
    }
    return native::world::music(i32(MusicId::TheLandOfSylvarant));
}
```

Board and disembark. Only the ship should use your track. The other
branches translate the original selectors to music keys.

## Know which surface you're editing

Follow `world/sylvarant/continent.jsonc` to a cell's `terrain.jsonc`.
Check for an independent story variant in `alternate.jsonc` before
moving a coastline. Both versions have their own parts and collision.

Each terrain texture has its own [media name](resources.md#replace-one-media-member).
For example, part 0, slot 8 in Sylvarant's first cell uses
`world/sylvarant/terrain#column-00-row-00-part-0-slot-8`. Put your KTX2 at
`media/world/sylvarant/terrain/column-00-row-00-part-0-slot-8.ktx2` to repaint
that slot. Other cells keep their own images even if they started with
identical pixels.

To share one image across several tiles, put it at
`world/scenic/grass.ktx2` in your mod and redirect each chosen slot.
For example, save this as
`world/sylvarant/terrain/column-00-row-00/terrain.patch.sym`.

```text
script assets;
use assets::WorldTerrain;

pub fn patch(original: WorldTerrain) -> WorldTerrain {
    let mut tile = original;
    tile.parts[0].textures[8] = "world/scenic/grass.ktx2";
    return tile;
}
```

For a story variant, use `alternate.patch.sym` and `WorldAlternateTerrain`.
Check its texture slots separately since their order can differ.

Export the collision GLB as static Y-up triangles with **Custom Properties**.
Preserve winding and `order` where objects overlap. Set each object's
`surface` according to the route.

- Walkable surfaces include `grassland`, `road`, `wasteland`, `snowfield`,
  `desert`, `forest`, `deep_forest`, `beach`, `bridge` and `pier`.
- Ships need `water`. Overlapping land blocks them. For tight channels,
  check `ship_probe_half_extent` in the movement file. Both ship and
  ground probes need all four corners clear.
- A `barrier` also affects flight and camera clearance.

Check `surface_terrain` in `world/encounters.jsonc` and in the continent's
section of that file. Setting a surface to `null` prevents both encounters
and Rheaird landings there while leaving collision intact.

### Connect a pier

Add a pair to `docks` in `world/encounters.jsonc`. Both `land` and `sea`
take a `position` of `[east, south]` and an optional `height`. Test both
directions with a save that has the ship.

| Action | How the game picks a dock |
| --- | --- |
| Board on a `pier` | Last land endpoint less than 2,000 units away on each axis. Falls back to the first dock. |
| Disembark | Last sea endpoint less than 200 units away on each axis. |

An empty list disables transfers. If a new pier sends the ship across
the world, check the land endpoint and list order.

## Export a cinematic camera

Open `world/cinematics/izoold-to-palmacosta/cinematic.jsonc`. The
`camera` path leads to the ship sequence's GLB. The same export rules
apply to field `camera_tracks`, for example in
`fields/martel-temple-0309/scene.jsonc`.

1. Export exactly **one animation**. Keep the node names
   `Camera position` and `Camera target`, including spaces and case.
2. Animate the viewpoint's translation **and rotation** on
   `Camera position` to preserve roll. Give `Camera target` its own path.
   Parent transforms contribute to both paths.
3. Use seconds and glTF Y-up. Gameplay `[x, y, height]` becomes
   `[x, height, -y]`. Check the first and last shots for a reversed path
   or an unexpected tilt.

Keep original request mappings in `bindings/cameras.jsonc`. The cinematic
selects its world and maps local actor slots 1–9 to model keys. Check
timed dialogue, audio order and repeats against the scene clock when
retiming the camera. Changing the GLB alone leaves those cues in place.
`completion` can apply effects and select the `next` cinematic.

For a different horizon during the shot, set `presentation.fog_color`
to an RGB triple with channels from 0 to 255. In `world/world.jsonc`
the two `sky_fog_colors` follow the normal and late-story models in
`skies`. Hiding the sky leaves terrain fog active.
