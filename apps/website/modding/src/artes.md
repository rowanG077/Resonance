# Artes, actions and Unison

[Ghost Wolf](https://github.com/rowanG077/Resonance/tree/main/mods/ghost-wolf)
lets Lloyd dash through a target and strike twice.
[Haste](https://github.com/rowanG077/Resonance/tree/main/mods/haste)
lets Raine speed up an ally. Load the two examples together to compare
a martial action with a spell.

```sh
./resonance --no-default-mods --mod mods/ghost-wolf --mod mods/haste --save-directory local/modding-player
```

## Reduce the TP cost without touching motion

Make a patch that depends on Ghost Wolf. Save it as
`workshop/wolf-cost/battle/artes/ghost-wolf/arte.patch.sym`.

```text
script assets;
use assets::Arte;

pub fn patch(original: Arte) -> Arte {
    let mut arte = original;
    arte.rules.tp_cost = 8;
    return arte;
}
```

```sh
./resonance --no-default-mods --mod mods/ghost-wolf --mod workshop/wolf-cost --check-mods battle/artes/ghost-wolf/arte.jsonc
```

Look for `tp_cost` of 8, down from 12. The `action` still points to
`battle/artes/ghost-wolf`. Replace `--check-mods` and its argument with
`--save-directory local/modding-player`, then level Lloyd up to 6.
Open **Tech** in the field menu to reach **Artes**. Select Ghost Wolf
for Lloyd, press **Confirm**, then hold and release your combo. You can
include **Attack** in a combo, but you can't assign it on its own.

In battle, release all directions before pressing a button-only combo.
For a directional combo, hold the recorded direction as you press the
buttons. Check TP before and after use without any TP modifiers. If you
put `wolf-cost` first, the loader has no inherited Ghost Wolf entry to patch.

## Give the player access

Open `mods/ghost-wolf/characters/lloyd/learning.patch.sym`.

```text
script assets;
use assets::Learning;
use std;

pub fn patch(original: Learning) -> Learning {
    return std::map::insert(original, "battle/artes/ghost-wolf", 260000);
}
```

This puts the arte on Lloyd's learning list. **260000 is a display order.**
The actual learning level of 6 and `learn_on_level_up` are in the arte's
`rules`. Loading a high-level save alone doesn't teach it. Exercise the
next qualifying learning event. If you intend an arte to be available
from the start of a new game, inspect `initial.techniques` on the
character and the starting [scenario](characters.md).

To add an independent move, use your own directory under `battle/artes/`,
give its `arte.jsonc` the new `action` key, put an `action.jsonc` at
that key, then insert the new arte key into a character's learning list.
Keeping a shared action key intentionally shares the performance.
For a complete walkthrough with your own animation, try
[Prism Cross](prism-cross.md).

## Choose how the arte is learned

Compare Ghost Wolf with the imported `battle/artes/item-rover/arte.jsonc`.
Item Rover requires level 28, angel progress of at least 1 and 50 uses of its parent,
`battle/artes/item-thief`. These conditions let the battle system attempt
to teach the move when the character uses an arte. Reaching level 28 alone
won't grant it.

- For a level reward like Ghost Wolf, set `required_level` and
  `learn_on_level_up`. Leave `menu.event_only` off and omit a route,
  parent and prerequisite groups.
- For a successor, study the parent's links and the child's
  `rules.learning` together. Each prerequisite group needs at least one
  learned arte from `any_of` with enough uses. Test the intended T/S path
  and the opposite path on separate saves.
- `minimum_angel_progress` checks Colette's story progress. Ring Whirlwind
  requires 1 and Grand Cross requires 2,000. Omit the field for no minimum.
- `excludes` and `minimum_angel_progress` apply to learning during combat.
  Adding only those fields to Ghost Wolf leaves its level grant intact.
  Check reserve members and scripted level gains too. Both can grant a
  level reward without consulting `learn_on_level_up`.

## Read the two hits

Open `mods/ghost-wolf/battle/artes/ghost-wolf/action.jsonc`. The `motions`
map gives the clip a local name and a reference pose. The martial
`execution.events` list contains pairs of gameplay update and event.
Here are some landmarks for following the full file.

| Update | What to look for |
| ---: | --- |
| 0 | Start the pose with a three-update blend and set the camera distance. |
| 6 | Play Lloyd's named voice. |
| 16 | Allow passage through the target, begin traversal, play the launch effect and open a 10-update contact at 90% power. |
| 26 | Turn and end pass-through. |
| 32 | Open the second contact for three updates at 150% power, with its own impact effect. |
| 48 | `chain_at` allows chaining into a higher-level arte. |
| 56 | The action duration ends. Recovery is six updates. |

The pass aims 70 units beyond the target and travels at most 200 units
over nine updates. Its endpoint is captured when the pass starts. Try the
move close to the enemy, out of range and near a boundary. A distant target
can escape the contact even when the animation plays correctly.

For a tuning exercise copy the entire Ghost Wolf example to
`workshop/short-pass`. In its `action.jsonc`, change the `traverse_target`
event's `max_distance` from 200 to 140. Load only that copy. At a starting
gap of 120, the old action could travel 190 to clear the target. The new
budget permits only 140. Check both hits and final facing before touching
the power values.

Keep events at the same update in their original order. Animation samples
and gameplay updates use different units. Stretching a GLB won't move the
contacts. An authored martial timeline also differs from the imported
`native_normal` action selected by `battle/profiles/lloyd/profile.jsonc`
under `normal_attacks.neutral`. Follow that action to
`battle/artes/normals/lloyd/neutral/action.jsonc` to see where the native
character and role are selected.

## Put Ghost Wolf in Unison

Read `mods/ghost-wolf/battle/unison.patch.sym`. It inserts the arte key
into `placements` with `distance: 80` and `duration: 62`. A learned
offensive arte targeting an enemy needs a placement to appear as a Unison
choice. Try assigning it after the story unlocks Unison Attacks.

A placement sets where and for how long the arte acts. Combination recipes
are separate ordered lists in `battle/unison.jsonc`. By default the arte
counts as its own ingredient. A placement's `matches` can make it count
as another ingredient while retaining its timing.

## Compare Haste

Raine learns Haste on a qualifying level-up from level 12. Find its
14 TP cost and ally targeting in `mods/haste/battle/artes/haste/arte.jsonc`.
Its `action.jsonc` defines a 240-update cast, 120-update recovery and
134-update release. Inside `execution.benefits` look for this pair.

```json
[12, { "kind": "haste", "percent": 20, "updates": 1800 }]
```

The benefit starts at release update 12. During an uninterrupted cast,
20% gives one extra action tick per five battle updates. It also speeds up
movement. Battle items and hit reactions retain their clocks. Reapplying
the spell replaces the bonus and restarts its lifetime. Try casting twice
on one ally and compare with another party member.

For a stronger variant change `percent` in a working copy and update the
arte description. The clock [visual](effects.md) and its ticking sounds
are scheduled separately. Raine's chant comes from
`battle/profiles/raine/profile.patch.sym`. Haste targets an ally, so it
doesn't appear in Unison.
