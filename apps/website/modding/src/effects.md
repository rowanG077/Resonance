# Battle and field effects

A spinning beacon in the field and the clock over a Haste target use
different resources. Start from the line that creates the visual. It
tells you which format to use.

## Preview a battle effect

You can open a single battle effect in its own window. Try the clock
from [Haste](artes.md#compare-haste).

```sh
./resonance --no-default-mods --mod mods/haste --preview-effect battle/effects/haste
```

Give the **resource key** of a standalone effect under `battle/effects/`.
Resonance reads the selected layers and runs the first program on a
stationary actor. The same scheduler and particle renderer run in combat.
The preview shows the visual in isolation, with no audio, battle or save.

| Key | What happens |
| --- | --- |
| Space | Pause or resume playback. |
| Left and Right | Pause and go back or forward one effect tick. |
| Home | Replay from tick zero with the same random seed. |
| V | Switch between the front view and a wider view from above. Each switch resets pan and zoom. |
| Up and Down | Zoom in and out. |
| W, A, S, D | Pan around the origin. |
| R | Read the mod files, models and textures again and restart the effect. |
| Esc | Close the preview. |

Use the tick number in the window title to compare two versions.
If you save a typo, check the terminal. A failed reload leaves the last
loaded version available. Correct the file and press **R** again.

The preview can mix sprites with 3D models. Try [the Glass Golem's
crystals](shatter-chime.md#grow-a-crystal-from-the-floor) and press **V**
to see how the facets look from above. The viewer has no fighter model.
Use a battle to check bone attachments and sprites that use `effect_group`,
along with target movement, camera changes and hits. Test field particles
in the field where they spawn.

## Spin the Moonlit Pass beacon

In `mods/moonlit-pass/fields/moonlit-pass/scenario.sym`, the declaration
`asset Beacon: Particle = "effects/moonlit-pass/beacon";` points at
`effects/moonlit-pass/beacon/particle.jsonc`. The entry task passes
`Beacon` to `native::create_particle`. The touch trigger for the battle
is a separate call.

Create `workshop/slow-star/effects/moonlit-pass/beacon/particle.jsonc`
with the following replacement. It reuses the example's star texture.

```json
{
  "sprite": {
    "texture": "effects/moonlit-pass/beacon/star.ktx2",
    "uv": [0, 0, 1, 1],
    "additive": true
  },
  "spin": 0.5
}
```

```sh
./resonance --no-default-mods --mod mods/moonlit-pass --mod workshop/slow-star --save-directory local/modding-player
```

Enter [Moonlit Pass](fields.md). Compared with the original spin of 1.5,
the beacon should rotate more slowly. Crossing it still triggers the
same fight. To change only the pixels, supply your own KTX2 at the star's
path. To give one of several beacons a different appearance, create a
second particle key and change just its call site.

## Move Haste's clock

Copy `mods/haste` to `workshop/high-clock`. Follow the three references
starting from `battle/artes/haste/action.jsonc` in that copy.

1. `execution.effects` schedules `battle/effects/haste` at update 12.
2. `battle/effects/haste/effect.jsonc` contains a first program that spawns
   named particles. Its `templates` define their geometry and appearance.
3. The artwork section maps `bank-0` to `battle/effects/haste/clock.ktx2`
   with a 256 × 256 coordinate grid. The face and hand select different
   rectangles in the same texture.

In the template named `clock-face`, change `state.offset` from
`[0, 95, 0]` to `[0, 115, 0]`. Make the same 20-unit vertical adjustment
to `clock-hand` while preserving its depth of 0.5. Move the counter plate
and digit templates from 51 to 71. Launch the edited copy and have Raine
cast Haste.

```sh
./resonance --no-default-mods --mod workshop/high-clock --preview-effect battle/effects/haste
./resonance --no-default-mods --mod workshop/high-clock --save-directory local/modding-player
```

The entire clock should now sit higher. If only the face moved, check the
other templates. If the digits slip, inspect their individual `birth`
overrides. A `null` component inherits a value. A zero overrides it.

## Read a battle schedule

Here is one actual instruction from the clock's program.

```json
{
  "at": 15,
  "kind": "spawn",
  "particle": "clock-hand",
  "birth": { "lifetime": 13, "angles": [null, null, -30] }
}
```

The program runs on its own timeline after the effect starts. This
instruction emits a hand at effect tick 15 with a 13-tick lifetime. The
first two angles are inherited. To make a repeating emission you can
set `repeat` and `every`. For example, 3 repeats every 5 ticks starting
at 15 give births at 15, 20 and 25. Equal-time events keep list order.

Check the action again. The `benefits` list controls the speed bonus and
`sounds` schedules the ticks. Editing the visual doesn't move either
of those. Keep these clocks aligned if you retime the cast.

The analogous Ghost Wolf effects under `battle/effects/ghost-wolf/`
reuse imported sprites and use separate keys for launch and impact.
A hit's impact depends on contact. An effect scheduled directly on the
action can play even if the attack misses.

## Repeat an emitter

For a preview experiment, replace the entire value of `programs` in your
clock copy with this array. Keep the existing templates and artwork.

```json
[[
  {
    "at": 2, "repeat": 3, "every": 12,
    "events": [
      { "kind": "spawn", "particle": "counter-digit", "birth": {
        "lifetime": 10, "random_draws": 1,
        "offset": [{ "min": -25, "max": -15, "step": 5, "draw": 0 }, null, null]
      }},
      { "kind": "spawn", "particle": "counter-digit", "birth": {
        "lifetime": 10,
        "offset": [{ "min": 15, "max": 25, "step": 5, "draw": -1, "reverse": true }, null, null]
      }}
    ]
  }
]]
```

Press **R** in the preview. Two digits appear together at ticks 2, 14 and
26. Add `"at": 2` inside the second spawn to delay just that digit by two
ticks in each pair. A group needs a positive `repeat` and at least one
event. Omit `every` for a same-tick burst. The whole program can contain
up to 65,536 events after expansion. A bank can hold 256 distinct
templates. When renaming one, update every spawn that uses it. Keep
`stun-bird` in the common bank because gameplay requests it by name.

## Share random values

The first birth reserves one sample with `random_draws`. Its `draw: 0`
uses that sample to pick −25, −20 or −15. The next birth looks back one
sample with `draw: -1`. Reversing the second range puts the two digits
equally far from the center. Omit `draw` for an independent choice.
Use **Home** to replay the same sequence.

To move an existing particle, use `set_motion` with `previous_spawn: 1`.
That selects the last birth in playback order. Sounds and notices don't
count. Set individual `angles` in degrees, add `angles_add` once or set
`angular_velocity` for a continuing spin. A missing lifetime leaves the
particle without a time limit.

## Reuse imported artwork

Shared banks such as `battle/effects/techniques/effects.jsonc` use numbered
programs. Preserve empty programs so later requests keep their positions.
Texture and palette choices are local to the bank. Keep the atlas coordinate
size when replacing pixels at a higher resolution. Preserve repeated images,
`null` slots and the order of `palette_sets`.

Check `visual.blend` for alpha, additive or subtractive blending. Depth
testing defaults to on. For a gradient, `brighten_primary_only` keeps the
second color fixed. For an emitter moving through a stored
[battle scene](artes.md#retime-angel-feathers), each `effect_paths` entry
needs a positive `member` and one to `duration + 1` XYZ `positions` in scene
space. The game samples one position per tick starting at initialization.
