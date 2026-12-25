# Battle and field effects

A spinning beacon in the field and the clock over a Haste target use
different resources. Start from the line that creates the visual. It
tells you which format to use.

## Preview a battle effect

You can open a single battle effect in its own window. Try the clock
from [Haste](artes.md#compare-haste).

```sh
./resonance --no-default-mods --mod mods/haste --preview-effect "battle/effects/haste#main"
```

Give the bank's resource key followed by [`#name`](#name-several-programs-in-one-bank).
Here the bank is `battle/effects/haste` and the program is `main`.
The same scheduler and particle renderer run in combat.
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

Run `./resonance mod init workshop/slow-star`, then create
`workshop/slow-star/effects/moonlit-pass/beacon/particle.jsonc`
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

1. `execution.release.effects` schedules `battle/effects/haste#main` at update 12.
2. In `battle/effects/haste/effect.jsonc`, `programs.main` spawns named
   particles. Their `templates` define the geometry and appearance.
3. The artwork section maps `bank-0` to `battle/effects/haste/clock.ktx2`
   with a 256 × 256 coordinate grid. The face and hand select different
   rectangles in the same texture.

In the template named `clock-face`, change `state.offset` from
`[0, 95, 0]` to `[0, 115, 0]`. Make the same 20-unit vertical adjustment
to `clock-hand` while preserving its depth of 0.5. Move the counter plate
and digit templates from 51 to 71. Launch the edited copy and have Raine
cast Haste.

```sh
./resonance --no-default-mods --mod workshop/high-clock --preview-effect "battle/effects/haste#main"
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

## Change the flash on a fire hit

Put this in `battle/effects/tints.patch.jsonc` in your mod. Land an
unblocked Fire Ball to see the target flash orange.

```json
{
  "elements": {
    "fire": { "contact_color": [192, 96, 32, 255] }
  }
}
```

In `battle/effects/tints.jsonc`, each element has a `contact_color` for
the target and a `contact_effect` for the extra hit particles. Set
`contact_effect` to a common bank program number or `0` to skip it.
`palette` and `color` affect particles that use `element_tint`. Both colors
use the first three bytes of an RGBA array. Use `neutral` for the flash
on hits without an element and leave `reserved` unchanged.

## Name several programs in one bank

An authored bank's `programs` map gives each schedule a name. All programs
share the bank's templates, textures and models. Add these two entries
alongside `main` in the Haste copy's `programs` map.

```json
{
  "flash": [
    {"kind": "spawn", "particle": "clock-face", "birth": {"lifetime": 12}}
  ],
  "tick": [
    {"kind": "spawn", "particle": "clock-face", "birth": {"lifetime": 30}},
    {"kind": "spawn", "particle": "clock-hand", "birth": {"lifetime": 30}}
  ]
}
```

In the spell's `execution.release.effects`, try `[12, "battle/effects/haste#tick"]`.
Martial actions, hit feedback and projectiles accept the same syntax.
To try the shorter flash on its own, run

```sh
./resonance --no-default-mods --mod workshop/high-clock --preview-effect "battle/effects/haste#flash"
```

Always include the program name, even for a bank with one program.
Names are case sensitive. Use 1–128 ASCII letters, digits, underscores
or hyphens. Adding or reordering names keeps existing references intact.

Inside a particle template, use the child program’s local name. For
example, `"bounce_effect": "flash"` runs `flash` in the same bank each
time a particle bounces. Use `"floor_effect": "flash"` for a single
emission on crossing the floor, or `"periodic_effect": {"member": "flash",
"interval": 3}` for a model particle that emits a flash every three ticks.
Choose one of these triggers. The program name stays stable when another
mod adds programs to the bank.

Treat the bank as one resource when replacing it or placing it in a
[collection](resources.md#group-definitions-in-a-collection). To change
just one schedule in a later mod, put a typed patch at
`battle/effects/haste/effect.patch.sym`. This example leaves the original
clock and the flash alone.

```sym
script assets;
use assets::BattleEffect;

pub fn patch(original: BattleEffect) -> BattleEffect {
    let mut bank = original;
    bank.programs["tick"] = bank.programs["flash"];
    return bank;
}
```

## Repeat an emitter

Replace `programs.main` in your clock copy with this array. Preview
`battle/effects/haste#main` to see the new sequence.

```json
[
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
]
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

A coordinate can also add several draws. In a birth, this example adds
two independent offsets on X and keeps the template's Y and Z.

```json
{
  "random_draws": 2,
  "offset": [
    [{ "min": -2, "max": 2, "draw": 0 }, { "min": -3, "max": 3, "draw": 1 }],
    null, null
  ]
}
```

Use at least two terms. Each term must be a fixed value or name a
`draw`. This works for `offset`, `velocity`, `size`, `uv`, `vertices` and
`vertex_velocity`. UV sums need integer terms and a result between
−32,768 and 32,767. Quad edits use four XYZ arrays in triangle strip
order, one per corner.

Radial quads use the same `uv_layout` setting as rings and shells.
Choose `{"kind":"repeat"}` to reuse a panel or `{"kind":"advance"}` to
advance one panel per segment.

To move an existing particle, use `set_motion` with `previous_spawn: 1`.
That selects the last birth in playback order. Sounds and notices don't
count. Set individual `angles` in degrees, add `angles_add` once or set
`angular_velocity` for a continuing spin. A missing lifetime leaves the
particle without a time limit. Use `local_jerk` to replace the change in
acceleration per tick. The three components use the emitter's heading
at birth. For example, `[0, -0.05, 0.05]` adds downward and forward
acceleration on each update. Set the vector to zero to stop changing
acceleration.

To draw a trail along a projectile's flight, put a particle in its
`birth` effect. Set `follow_origin` to true, choose `{"kind":"ribbon"}`
for the visual geometry and use `{"MotionTrail":{"width":2.5}}` for
`state.geometry`. Set `state.geometry_count` to the number of segments
to retain. Five segments connect the last six world positions, including
the current head. Use a positive width and segment count and leave
`owner_bone` unset. A stationary projectile ages the tail in place.

## Reuse imported artwork

Shared banks such as `battle/effects/techniques/effects.jsonc` use numbered
programs. Preserve empty programs so later requests keep their positions.
Texture and palette choices are local to the bank. Keep the atlas coordinate
size when replacing pixels at a higher resolution. Preserve repeated images,
`null` slots and the order of `palette_sets`.

Omit `palette_sets` or use `[]` to let set zero follow image order.
An entry can be one image index for every selector or a list of image
indices by selector. For example, `[0, [1, null, 2]]` makes set zero
always use image zero. In set one, selectors zero and two use images one
and two. Selector one and any higher selectors are unavailable. Use
`[[]]` for a set with no available selectors.

Each entry in `artwork.textures` can use a standalone KTX2 or a
[named sprite](resources.md#replace-one-media-member). Prism Cross and
Ghost Wolf both use this glint.

```json
{
  "image": "battle/effects/techniques/sprites#glint",
  "size": [32, 32]
}
```

To repaint the glint everywhere, supply a single KTX2 at
`media/battle/effects/techniques/sprites/glint.ktx2` in your mod.
The replacement can be 64 × 64. Particle UVs still use the 32 × 32
coordinate space in `size`. For a dual texture, check both the color
and opacity pages.

To change only Prism Cross, load a mod after it with your new KTX2 at
`battle/effects/my-mod/spark.ktx2` and this patch at
`battle/effects/prism-cross/spark/effect.patch.sym`. It changes only the
glint's color image. The opacity mask still comes from
`battle/effects/common/sprites#opaque`.

```text
script assets;
use assets::BattleEffect;

pub fn patch(original: BattleEffect) -> BattleEffect {
    let mut effect = original;
    match effect.artwork {
        Some(artwork) => {
            let mut art = artwork;
            art.textures["bank-0"][0].images[0].image = "battle/effects/my-mod/spark.ktx2";
            effect.artwork = Some(art);
        },
        None => {},
    }
    return effect;
}
```

Check `visual.blend` for alpha, additive or subtractive blending. Depth
testing defaults to on. For a gradient, `brighten_primary_only` keeps the
second color fixed. For an emitter moving through a stored
[battle scene](artes.md#retime-angel-feathers), each `effect_paths` entry
needs a positive `member` and one to `duration + 1` XYZ `positions` in scene
space. The game samples one position per tick starting at initialization.
