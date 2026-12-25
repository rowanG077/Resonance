# The Glass Choir

A detour in Martel Temple sends the party to a spring below the altar.
Climb the two flights around the water, explore the east treasury and
find the inscription to the left of the glass block. Listen for the optional skit
**Just Like the Professor** once control returns before the oracle.

Run from the game directory with an imported library. This uses your usual
save directory and keeps automatically installed mods such as Ghost Wolf
enabled. Add `--no-default-mods` to play with the chamber alone.

```sh
./resonance --mod mods/martel-chamber
```

To play on a copy, follow the [test save instructions](https://resonance-project.net/modding/first-mod.html#use-an-existing-save)
and add `--save-directory local/modding-player` to the command.

Open the temple door with the Sorcerer's Ring, then take the
teleporter in the hall. Start before Colette receives the oracle to
see both story scenes. Bring supplies and keep a save outside the
room. Step on the center of each floor seal. The first lights one
eye at the gate. The second lowers the entire grille. After
moving all four bands of light, pick up the Glass Orb where it lands and examine
the engraved block. Both teleporters come back to life when you defeat the
Glass Golem. On later visits the room remains part of the route in both
directions. Disabling the mod while saved here returns you to the world
map. Enabling it again restores any Glass Orb you were carrying.

The Glass Golem rushes through the front line and calls down crystals on
the farthest party member. Up close, watch for the second fist as it
finishes its spin. Once its HP falls to 60%, watch the floor.
The four puzzle colors return in turn, each followed by a wave of glass.
The hollow rings leave room to fight at its feet. Back away or guard
when the center fills in. If the Golem leaves a gold mark behind as it
slips past you, step off the mark before it bursts.

The Glass Golem always drops the [Momentum Ring](items/momentum-ring/item.jsonc).
Anyone can equip it. Each prior hit in the target's current combo adds
0.3% damage, reaching 15% on hit 51. A new combo starts at zero.

## Make your own version

Follow the [room tutorial](https://resonance-project.net/modding/martel-chamber.html)
or start with the [entry patch](fields/martel-temple-0307/scenario.sym.patch),
[field documents](fields/martel-chamber/), [scenario](fields/martel-chamber/scenario.sym)
and [skit](skits/martel-chamber-impressions/). The [overlay](overlay.sym)
gives the guardian its own glass material and chooses between
[six attacks](battle/artes/enemies/martel-chamber/) by distance and HP.
The Golem rig and clips come from the player's library. The
[Momentum Ring](items/momentum-ring/item.jsonc) reuses the Attack Ring
icon by key. The [Glass Orb](items/martel-chamber/glass-orb/item.jsonc)
uses its own image, drawn from an [editable SVG](source/glass-orb.svg).

The field's [scenario.sym](fields/martel-chamber/scenario.sym) owns the event
table and entry task. Follow its includes to the [gate](fields/martel-chamber/puzzles/gate.sym),
[towers](fields/martel-chamber/puzzles/towers.sym), [cutscenes](fields/martel-chamber/cutscenes/)
and [dialogue](fields/martel-chamber/dialogue.sym). To change just the gate
from a later mod, patch `fields/martel-chamber/puzzles/gate.sym` with a
`gate.sym.patch` in the same relative directory.

Preview the warning and impact for Shatter Chime or the four bands of
Glass Choir with either command. Press **V** to see the crystals from
above and **R** to reload edited models.

```sh
./resonance --no-default-mods --mod mods/martel-chamber --preview-effect "battle/effects/martel-chamber/shatter-chime#main"
./resonance --no-default-mods --mod mods/martel-chamber --preview-effect "battle/effects/martel-chamber/glass-choir#main"
```

The mod includes the generated models. To rebuild them, use Python 3.10+
from the repository root. The field generator builds both teleporter sockets
along with the room. The arena generator also writes the crystal clusters
and loose shards used by the boss. Neither generator needs an imported library.

```sh
python3 tools/martel_chamber.py
python3 tools/martel_chamber_arena.py
```

The field and its [battle arena](battle/arenas/martel-chamber/arena.jsonc)
read temple textures from the installed library. The field also loads
the hall's animated sigil above each socket. The spring uses jets
and spray from Thoda Geyser. The pools use Palmacosta's animated water
over an inlaid basin and submerged stonework.
