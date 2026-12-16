# Overworld travel and encounters

Open `world/world.jsonc` to find how the continents, movement settings,
encounters, models and script fit together. A simple change to flight speed
gives you a way to test this system without playing through to the airship.

## Slow down the Rheairds

Create `workshop/scenic/world/movement.patch.sym`.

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

## Make an encounter predictable

Start on the grassy terrain near Iselia. In `world/encounters.jsonc`,
follow `sylvarant` → `regions` → `iselia` → `groups` → `grassland`. It
lists `pool-0501` and `pool-0502`. Each enemy symbol gets a random variant
when it appears. That variant selects one of the two pools. The first
pool offers three formations weighted 50, 30 and 20. The second has a
different set of opponents.

To practice [testing Wolf drops](enemies.md#guarantee-a-test-reward),
put the same single choice in **both** files.

- `workshop/practice/battle/encounter-pools/pool-0501/pool.jsonc`
- `workshop/practice/battle/encounter-pools/pool-0502/pool.jsonc`

```json
{
  "choices": [
    { "formation": "battle/formations/wolf-x2-and-hawk", "weight": 100 }
  ]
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

The encounter grid uses 24 columns and 18 rows of 3,200-unit cells.
The local region ID in a cell and the player's surface select a pair
of pools. In Tethe'alla the story stage can also change the pair.
The arena mapping is separate. Changing the grassland
arena in the continent's `arenas` table can change the background of
many battles while leaving the opponents intact.

## Change a world pickup

Open `world/locations/sylvarant/item-discovery-strike-ring/location.jsonc`.
For a local test copy it to the same path under `workshop/scenic`.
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

Positions use east and south map units. An omitted height follows the
ground. Zero means sea level. The marker, interaction and map listing are
separate. For comparison, inspect `world/locations/sylvarant/iselia/location.jsonc`
to see a modeled marker, shop key and direction-specific entry placement.

## Know which surface you're editing

Follow `world/sylvarant/continent.jsonc` to the selected cell's terrain
document. Story variants can use `alternate.jsonc` and different media.
Changing visible land alone won't change where a ship can sail. Collision
GLBs carry surface properties such as grassland, water and pier. Boarding
also needs dock endpoints from `world/encounters.jsonc`.

For travel music and refresh rules inspect `scripts/world/rules.sym`. The
world host has its own operations. Use `cargo run -p resonance-script -- api world`
from a checkout. The
[world reference](https://github.com/rowanG077/Resonance/blob/main/docs/cooked-library.md#world-terrain-encounters-and-locations)
also covers custom contact tasks and cinematics.
