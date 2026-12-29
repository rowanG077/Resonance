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

Run `./resonance mod init workshop/wolf-cost`. This patch depends
on Ghost Wolf. Save it as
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
Open **Tech**, choose Lloyd and select Manual or Semi-Auto. Confirm the
neutral shortcut, select Ghost Wolf, then confirm again. In battle,
release the movement stick and press the Tech button. For a directional
slot, hold the assigned direction while pressing Tech. Left and right
share one slot. Check TP before and after use without any TP modifiers.
If you put `wolf-cost` first, the loader has no inherited Ghost Wolf
entry to patch.

The optional `mods/arte-bindings` example replaces Tech in the field and
in battle with Resonance's combo recorder. With that mod loaded, select a learned
arte and press **Confirm**, then hold and release your combo.
Both editors use the same `arte_bindings` list in the save. Recorded combos
still work after switching back to the stock editor. This beta requires that
list, so start a new game if your save uses the older shortcut arrays.

Check which version of an arte you edited. Several imported moves share
a display name. Automatic elemental substitutions charge the base arte's
TP cost. Selecting a learned elemental variant directly charges its own.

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

Keep events at the same update in order. They run before any
`pose_sequence` poses due then. Earlier blend holds shift the sequence's
pose times. An `after_previous` pose waits for the previous clip to finish.
The contacts, `duration` and `chain_at` stay on the absolute action clock.
If you stretch a GLB, check the [pose and hit timing](prism-cross.md).

## Change a normal attack

Follow `normal_attacks.neutral` in `battle/profiles/lloyd/profile.jsonc`
to `battle/artes/normals/lloyd/neutral/action.jsonc`. Its `native_normal`
execution selects a character and role from `bindings/normal-attacks.jsonc`.
To give Lloyd an original neutral attack, point that role at your own
martial action. Check three settings on the profile.

- `reach` is **[maximum, minimum]** in world units.
- `continuation` controls the next normal. Grounded up, down and side
  request rising, thrust and low. In the air, down requests aerial-thrust
  and other directions request aerial-slash. Omitting the continuation
  ends the normal combo.
- Put any `chain_retry_at` between the action's `chain_at` and its end.
  Omitting `chain_at` leaves no opening for a follow-up.

For imported artes with `native_recipe`, inspect
`bindings/martial-attacks.jsonc`. Several variants can use one track.
Launch ticks already include pose blends. A `contact_burst` needs a hit.
If chaining seems late, check `chain_delay`. Sword Rain Alpha opens at
tick 57 with a 27-tick penalty below proficiency 4 (200 uses).

To retime a portrait on a martial `presentation` track, compare
`[20, {"cutin": {"duration": 44, "hold_ticks": 50}}]` with the same
event without `hold_ticks`. Both show the portrait for 44 ticks starting
at tick 20. Only the first pauses combat. Enemies use `skill_presentation`
for these commands.

## Put Ghost Wolf in Unison

Read `mods/ghost-wolf/battle/unison.patch.sym`. It inserts the arte key
into `placements` with `distance: 80` and `duration: 62`. A learned
offensive arte targeting an enemy needs a placement to appear as a Unison
choice. Try assigning it after the story unlocks Unison Attacks.

A placement sets where and for how long the arte acts. Combination recipes
are separate ordered lists in `battle/unison.jsonc`. By default the arte
counts as its own ingredient. A placement's `matches` can make it count
as another ingredient while retaining its timing.

Elemental variants use their base placement. Summons are excluded.
Preserve recipe order and repeated ingredients. For example, Cross Thrust
accepts two copies of Sonic Thrust. Emptying a combination's `recipes`
disables it. Each combination selects a scene, participant count and
duration. Optional `execution` sets the two roles' phases, events and voices.

To adjust pauses, look under `host`. An arte that ends after the current
deadline extends it by `entry_recovery` past that arte's end. An earlier
finish leaves the deadline alone. `prelude.duration` times the joint pose
and `combination_recovery` adds time after the combination.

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

For voice timing, check the profile's `casting_voices`. The chant starts
with `chant_ticks` plus 20 battle ticks remaining at 60 ticks per second.
Replacing audio leaves this timing intact. If a cast can finish too soon,
enable `rules.casting.fallback_when_idle` on the arte and supply a shorter
fallback. The game tries it with `fallback_ticks` plus 20 ticks left if
the actor's voice channel is free.

## Retime Angel Feathers

For Steam spells, look up `rules.casting.action` in the arte. Some numbers
lead to shared releases in `battle/projectiles.jsonc`. Editing
`support_spells.236` changes First Aid for Raine, Kratos and Zelos in battle.
Field healing still uses each arte's `menu.field_use`. For Fire Ball's
velocity and timing, open `resident_spells.204.release`.

Angel Feathers uses action 267, a stored scene. In a Steam import the
caster gets 60 ticks of armor and the three feathers launch at active ticks
20, 28 and 36. To extend protection and advance the first launch, run
`./resonance mod init workshop/feathers` and save this patch as
`workshop/feathers/battle/scenes/angel-feathers-0267/scene.patch.sym`.

```text
script assets;
use assets::Scene;

pub fn patch(original: Scene) -> Scene {
    let mut scene = original;
    scene.caster_protection = Some(Scene::CasterProtection::Armor(75));
    match original.spell_recipe {
        Some(recipe) => {
            match recipe {
                Scene::SpellRecipe::FixedPattern(pattern) => {
                    let mut changed = pattern;
                    changed.contacts[0].tick = 18;
                    scene.spell_recipe = Some(changed);
                },
                _ => {}
            }
        },
        None => {}
    }
    return scene;
}
```

```sh
./resonance --no-default-mods --mod workshop/feathers --check-mods battle/scenes/angel-feathers-0267/scene.jsonc
```

Look for armor 75 and launch ticks **18, 28, 36**. The match leaves other
recipe kinds intact. This edit assumes a fixed pattern still has at least
one contact. In this scene all three contacts use projectile row 1,
the second row. Changing that projectile would affect all three feathers.

Count 60 opening ticks from release. The scene initializes on tick 61,
when protection starts. Active tick 0 follows on tick 62. Each contact's
`effect_members` play on its launch tick and collision checks start one
update later. Use `effects` for independent visuals such as early warnings.
For a moving emitter, see [scene paths](effects.md#reuse-imported-artwork).

Other scene clocks have different starting points. For a healing spell,
`recovery.ticks` counts initialization as 0. Each listed tick opens a
window lasting `recovery.duration` updates. A `scene_target` stays bound
to the original ally while an `area` checks current positions each update.
A summon starts its own clock after its entry animation.
