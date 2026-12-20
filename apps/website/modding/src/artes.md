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
Both editors use the same `arte_bindings` list in the character's saved
`training` record. Recorded combos still work after switching back to the
stock editor. Start a new game if your save predates version 33.

Check which version of an arte you edited. Several imported moves share
a display name. Automatic elemental substitutions charge the base arte's
TP cost. Selecting a learned elemental variant directly charges its own.

Combo limits and repeat checks follow the arte that executes. Spells and
battle forms also use the variant's range. The command determines whether
the arte can start in the air. A spell released during an aerial attack
uses the learned spell directly.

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
- Set `menu.event_only` for scripted rewards. Both scripted rewards and
  elemental variants skip regular level grants and combat learning rolls.
  An elemental variant can still be learned through its own use count.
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
`pose_sequence` poses due then. An explicit `at` is an absolute update.
An `after_previous` pose waits for the previous clip to finish, including
its blend and any changes to playback speed.
The contacts, `duration` and `chain_at` stay on the absolute action clock.
If you stretch a GLB, check the [pose and hit timing](prism-cross.md).

## Track the attacker with a camera shot

Replace Ghost Wolf's update-zero `camera_distance` event with this entry
in `execution.events` to push in during the first strike and pull back
before the combo window opens.

```json
[0, {"camera_shot": {
  "vertical_fov_degrees": 40,
  "keys": [
    {"tick": 0,  "focus_offset": [0, 85, 0], "distance": 1700, "yaw": 0,  "pitch": 10},
    {"tick": 16, "focus_offset": [0, 85, 0], "distance": 950,  "yaw": 20, "pitch": 5},
    {"tick": 40, "focus_offset": [0, 85, 0], "distance": 1700, "yaw": 0,  "pitch": 10}
  ]
}}]
```

Use at least two keys. Ticks start at zero relative to the event and
increase through the last key, which ends the shot. Keep that key within
the remaining action duration. The focus follows the attacker's movement
root. The offset scales and turns with the actor, with Y pointing up.
Yaw starts at the side view and increases toward the actor's front.
In arenas with a camera wall, yaw turns from the normal tracking view
and stops at the wall even when the attacker turns around.
Positive pitch raises the camera. Use degrees, a pitch strictly between
−90 and 90, a vertical field of view from 1 to under 179 and a positive
distance. Keys in one shot interpolate through turns and zooms. Start
a new `camera_shot` event for a cut. Spell scenes and Unison take priority.
Dedicated Unison tracks and openers use the Unison camera.

## Change a normal attack

Follow `normal_attacks.neutral.action` in `battle/profiles/lloyd/profile.jsonc`
to `battle/artes/normals/lloyd/neutral/action.jsonc`. For a `normal` action,
edit `execution.track` to change the poses, hits, combo timing and recovery.
To share the attack, point another role at the same action and check that
the model has the motion slots and contact anchors it uses. You can also
assign a `martial` action with its own motions. Check three settings on the
profile.

- `reach` is **[maximum, minimum]** in world units.
- `continuation` controls the next normal. Grounded up, down and side
  request rising, thrust and low. In the air, down requests aerial-thrust
  and other directions request aerial-slash. Omitting the continuation
  ends the normal combo. Set `normal_attacks.rising.buffer_aerial_input`
  to `true` for a rising strike that reads buffered follow-ups as aerial
  inputs before lift-off.
- Put any `chain_retry_at` between the action's `chain_at` and its end.
  Omitting `chain_at` leaves no opening for a follow-up.

## Copy a technique from the game

Use `battle/artes/demon-fang-lloyd` as a starting point for a new sword
attack. [Export the two definitions](resources.md#export-an-edited-definition)
from the imported collection.

```sh
./resonance mod init workshop/echo
./resonance --no-default-mods assets export battle/artes/demon-fang-lloyd/arte.jsonc --to workshop/echo
./resonance --no-default-mods assets export battle/artes/demon-fang-lloyd/action.jsonc --to workshop/echo
```

In `workshop/echo/battle/artes/`, rename the exported directory from
`demon-fang-lloyd` to `echo-fang`. In the copied `arte.jsonc` set
`action` to `battle/artes/echo-fang`. Add the new arte key to the
character's learning table as shown above. The original and the copy
can now have different timings. Try increasing `execution.track.recovery`
by 17 ticks on the copy.

A `technique` uses motion slots on the acting model. The default `track`
works for any compatible skeleton. Keys in `variants` name battle profiles,
such as `battle/profiles/kratos`. A Narikiri Doll uses its own profile
to select the track, so the move stays the same when the wearer changes.

To use a GLB on a copied technique, find the pose's `clip` and add it to
the action's top-level `motions` map under that same name. For example,
`"motions": {"slot-110": {"file": "battle/artes/echo-fang/swing.glb"}}`
replaces that slot only for this action, including its alternate and
success tracks. Linked weapons still use the animation for the original
slot. Other poses still use the character's model. Use the same
`joints` and `reference` options as Ghost Wolf. A standalone `martial`
action can use arbitrary local clip names and named effects and sounds.

For a voice or sound on a technique timeline, use a sound resource key.
These two events play a call on entry and an effect six updates later.

```json
[
  [0, {"voice": "audio/sounds/speech/btlstr/line-0070"}],
  [6, {"sound": {"cue": "audio/sounds/effects/btl/effect-006", "priority": 1}}]
]
```

Replace either key with one from your mod. The same references work on
alternate tracks, in `voice_choice` and `weighted_voice`, and for the
success and failure lines of a steal. The cue must point to an effect.
To play a sound only on impact, give the hit an effect cue number.
For example, define an [effect sound](audio.md) at
`audio/sounds/my-mod/impact` and add a cue in `bindings/sounds.patch.sym`.
Cue numbers are shared across mods, so check that the number is free.

```text
script assets;
use assets::SoundBindings;

pub fn patch(original: SoundBindings) -> SoundBindings {
    let mut cues = original;
    cues[65000] = "audio/sounds/my-mod/impact";
    return cues;
}
```

On a copy of Item Thief, set `contact.hit.sound` to `65000` in
`track.steal.success_events`. A miss won't play the impact sound.

For custom artwork on a copied technique, set the arte's `skill` to a
scene in your mod. Its `effects` file supplies a private numbered bank.
Set `track.skill_effects` to `true` for timeline effects and melee hits.
If a character's track or its alternate requests skill effects, the
linked scene must include that bank.
For a custom projectile, use `emit_projectile` and set `bank` to 2 on
its birth, trail or ground effect. Member 0 disables that effect.
Projectile hit feedback still uses the shared technique bank.

A technique can also launch a named projectile, including from an alternate
or a successful steal. For example, `[6, {"projectile":{"member":"battle/projectiles/spark"}}]`
uses the projectile's own hit, feedback and rebound chain. Put those fields
in the projectile file. A numeric `member` selects a shared projectile row
and requires a hit on the event.

Keep gameplay times in elapsed updates. Adding a `pose_sequence` only
schedules poses. A few imported tracks use `blend_timing: true` because
their callbacks depend on the length of the equipped model's clips.
These tracks count blend holds and earlier contact completions when
converting to elapsed updates. Remove that flag when authoring elapsed
times yourself. Launch times are always elapsed. List them in tick
order so an opening shot or capture runs before its follow-up.

Start each explicit event by the track's final tick after timing conversion.
That includes poses scheduled with `at`. A pose using `after_previous`
can fall beyond that tick when a clip runs long.
Shared launches, shockwaves and presentation cues must fit both outcomes
of a steal. Contacts that start in time can finish after that tick.

A melee contact normally hits each target once. Imported technique tracks
set `rearm_on_blend` to `true` so a contact still open at the end of a
pose blend can hit the target again. Omit it on a `technique` track or
`martial` action to keep one hit per target across blends. The same rule
applies to regular fighters and Narikiri Doll wearers.

To put a target to sleep, add `"condition": {"condition": "sleep",
"chance": 75, "value": 0}` to a hit rule. Set `"stun_chance": 0` to
remove the default stun chance. Sleep interrupts actions for up to 180
updates before duration modifiers. Stun immunity and physical ailment
protection block sleep. Stun resistance shortens it. A physical cure or
the next damaging hit wakes the target before that hit rolls its own
condition. On a multi-hit arte, put sleep on the last hit for a single roll.

The active profile supplies the sound, voice and effect when its
`special_guard.arte` matches the guard, including a local action.
Companions skip automatic Special Guard during Over Limit. If the guard
requires Over Limit, the player must trigger it manually.

- `alternates` holds tracks chosen during combat. A diving attack checks
  whether the actor is already airborne. Keep the referenced slots when
  copying an action. Alternates play directly and cannot start another
  `lucky_alternate`, `steal` or `landing` branch. The selected
  track supplies its own combo window. If either entry uses `action_scene`,
  both must request the same protection at tick 0. A steal continuation
  cannot start a scene.
- Pow Hammer, Toss Hammer and Ice Hammer each use an ordinary
  `emit_projectile` event. In `track.lucky_alternate`, set `minimum_uses`
  to 1 to roll from the first use. The roll uses the actor's luck divided
  by `luck_divisor`. On success, `alternate` selects the track before
  elemental substitution. Edit its tick 0 `notice` to rename the throw.
- For repeated throws and rings, `track.hammer` chooses a projectile for
  each throw or ring member. Set `fallback.birth_effect` and `fallback.hit`
  for the ordinary shot. Each entry in `variants` pairs a `when` condition
  with a `projectile` containing its own `birth_effect` and `hit`. The first
  successful roll wins. Omit `variants` to always use the fallback.
  Both conditions require `minimum_uses`. With `kind: "luck"`, the chance
  in percent is luck divided by `luck_divisor`. With `kind: "element"`,
  the held element must match `element` before the roll. For example,
  `one_in: 4` gives a one in four chance. The imported throws try Toss
  before Ice.
- On a steal, `track.steal.luck_divisor` controls how much luck improves
  the item roll. Edit `success_events` to change when protection starts
  and how long it lasts. Events on the attempt tick run before the roll.
  Success events on that tick then run immediately. Poses that use
  `after_previous` keep the speed changes already applied before the roll.
  After blend timing
  is applied, each success event must fall on or after `attempt_at`. Shared callbacks
  such as shockwaves play only once. Remove `steal.bonus` to skip bonus projectiles,
  or change `bonus.odds` to adjust the use threshold, chance and count.
  A bonus scheduled after the attempt can fire on either outcome.
- Ice Hammer and Rising Phoenix have their own tracks. For a standalone
  move, point a new arte at either action and leave out
  `menu.elemental_base`. To enable automatic substitution, set that key
  to the original arte and set `rules.element` to the triggering element.
  `menu.elemental_uses` accepts 0 through 999 and counts the current
  use. Omit it to allow the first use. With elemental learning enabled,
  the variant becomes permanent
  after 50 uses of the variant itself. Each fighter can have one variant
  per base and element. Two fighters can use different variants for the
  same pair.
- `skill` in `arte.jsonc` points to a scene with effects, weapons or
  cut-in art. Enemies can use this artwork with their own timelines.
  Replacing the party action leaves their artwork intact. To give a new
  arte its own artwork, copy the scene and change the new arte's `skill` key.
  A skill scene used only for a portrait or a temporary weapon can omit
  `effects`.
- `weapon_model` assigns the equipped weapon to a model slot in an
  effect bank. Ray Thrust uses `"weapon_model": {"techniques": 0}` for
  its shared projectile effects. Keep that binding if you add a skill
  scene for a cut-in. Crimson Devastation uses `"weapon_model": {"skill": 14}`,
  which requires a `skill` scene on the arte.
- `unavailable` marks a menu entry without a playable track. Give it an
  execution and check `rules.capabilities.target`. If the target is
  `unavailable`, choose a valid target such as `enemy` for a sword attack.
  These entries require level 256. Set achievable learning requirements
  and add the arte to the character's learning list if it's missing.

The default track and each character variant can use one of
`lucky_alternate`, `steal` or `landing`. A `voice_choice`
needs at least one take. Repeating a take increases its chance of
selection. The loader reports the affected track and event index
when a command is incompatible with its action kind.

Link two martial artes or two spells. Match their target, offensive and
revival flags, aerial availability and `regal_family`. Their regular combo
families can differ. Neither can be a summon or require low HP or Over
Limit. A variant cannot serve as the base of another substitution.

An ordinary cast uses the variant's chant, name and release. A single-ally
spell can become an area spell centered on that ally. The variant's
`ai_target_scope` guides companion choices. If the element changes while
a companion approaches for a support cast, Auto reconsiders the spell
and its recipient. Once chanting starts, the choice is fixed.
Both use counts advance together on release or storage.
Interrupting the chant advances neither count.

For a chain or dive, the wait for landing starts one update after the
last contact or dive start, whichever comes later. Sounds, cut-ins,
collision cleanup and ending armor can still run during the wait.
Move other commands to or before the start of the wait.

### Time a projectile

Each entry in `track.shots` fires one projectile one or more times.
For example, this volley fires twice, then releases a burst at tick 40.
Moving the burst changes neither the first two shots nor their hit rule.

```json
[
  {
    "projectile": {"member": 25, "hit": {"kind": "slash", "power": {"percent": 60}}},
    "fire": "volley",
    "launches": [
      {"at": 28, "heading": 45, "offset": [0, 0, 200]},
      {"at": 28, "heading": -45, "offset": [0, 0, 200]}
    ]
  },
  {
    "projectile": {"member": 4, "hit": {"kind": "slash", "power": {"percent": 200}}},
    "fire": {"burst": {"effect": 75}},
    "launches": [{"at": 40, "offset": [0, 0, 200]}]
  }
]
```

Keep the launches in each entry in time order. Ticks include pose blends.
Use `origin`, `offset` and `heading` for volleys, bursts, rebounds and scattered
shots. A sweep or an opening shot takes only `at`. See Grand Chariot for
the full hit rules, Para Ball for a burst triggered by a rebound, and
Stardust Cross for an opening shot followed by scattered rain.

The game samples the origin when each shot fires. The default `actor_root`
starts at the attacker's feet. Use `actor_aim` for the attacker's center,
`target_root` for the target's feet or `target_aim` for its center.
The offset still turns with the attacker. The heading changes the shot's
direction in degrees. The projectile itself can still ask to start at a
joint or on the ground.

To delay Grand Chariot's burst by five ticks, save this script in your
mod as `battle/artes/grand-chariot/action.patch.sym`. The game compiles
the patch when it loads the mod. The two opening shots still fire at
tick 28. The burst keeps its forward offset of 200.

```text
script assets;
use assets::Action;

pub fn patch(original: Action) -> Action {
    let mut edited = original;
    match original.execution {
        Action::Execution::Technique(data) => {
            let mut attack = data;
            attack.track.shots[1].launches[0].at = 45;
            edited.execution = attack;
        },
        _ => {},
    }
    return edited;
}
```

To move the burst while keeping its original timing, replace the assignment to
`at` with the following line. The burst now starts 200 units from the
target's center in the direction the attacker faces on tick 40.

```text
attack.track.shots[1].launches[0].origin = Action::AttackOrigin::TargetAim;
```

To keep the original burst and add a weaker one, add `use std;` near
the top. Replace the line that sets `at` with these four lines.
The new shot uses the opening volley's 60% physical hit instead of the
burst's 200% lightning hit.

```text
let mut echo = attack.track.shots[1];
echo.launches[0].at = 45;
echo.projectile.hit = attack.track.shots[0].projectile.hit;
attack.track.shots = std::list::push(attack.track.shots, echo);
```

For a landing ring, set `landing.kind.chain.projectile` to a projectile
like the one above, with both `member` and `hit`. Landing triggers it.
A contact burst has its own `at`. A stat seal uses `at` for the first
strike and an optional `pinion` pair of `[tick, projectile]` for the
follow-up. Cyclone Seal uses two such pairs in `projectiles`.

Any track, including an alternate, can also use `hammer.times`.
A hammer volley throws once per tick in that list. A ring needs exactly
two ticks, one for the opening throw and one for the ring.

If chaining seems late, check `chain_delay`. Sword Rain Alpha opens at
tick 57 with a 27-tick penalty below proficiency 4 (200 uses).

To retime a portrait on a martial `presentation` track, compare
`[20, {"cutin": {"duration": 44, "hold_ticks": 50}}]` with the same
event without `hold_ticks`. Both show the portrait for 44 ticks starting
at tick 20. Only the first pauses combat. Enemies use `skill_presentation`
for these commands.

## Put Ghost Wolf in Unison

To change the opening strike, follow the character's `opener` key under
`members` in `battle/unison.jsonc`. An `opener` action stores its movement,
poses and hit events in `execution.track`. The member's `contact_ticks`
sets how long Unison waits for contact and can exceed the track duration.
You can also assign a `normal` or `martial` action. A battle form uses
its neutral attack for this strike. The opener's weapon visibility
changes end with the action, even on a miss.

Read `mods/ghost-wolf/battle/unison.patch.sym`. It inserts the arte key
into `placements` with `distance: 80` and `duration: 62`. A learned
offensive arte targeting an enemy needs a placement to appear as a Unison
choice. Try assigning it after the story unlocks Unison Attacks.

A placement sets where and for how long the arte acts. Combination recipes
are separate ordered lists in `battle/unison.jsonc`. By default the arte
counts as its own ingredient. A placement's `matches` can make it count
as another ingredient while retaining its timing.

An elemental variant uses its own placement and ingredient when present.
Otherwise it inherits both from the base arte. A physical variant runs
at least until the end of its attack. Unison excludes summons, special
guards, unavailable actions and artes that require low HP or Over Limit.
A [battle form](equipment.md) can only assign moves in its `unison_artes`
list. A listed base arte can still change element automatically. Unison
uses the base arte's recipe and counts the use toward the base alone.
A spell variant's longer placement extends the attack even when the
form lists only the base. A lucky alternate can also extend the attack.

Set `draw_resolved_start` to `true` on a placement to draw both partners
at their final starting marks from the first frame of a combination.
This keeps contact timing and hit positions unchanged.

Preserve recipe order and repeated ingredients. For example, Cross Thrust
accepts two copies of Sonic Thrust. Emptying a combination's `recipes`
disables it. Supply two arte keys per recipe, even in a larger party.
The game tries matching pairs in selection order until two distinct
characters can perform their roles. Only matching pairs request temporary
weapons, even when several combinations share a scene.

Each combination selects a scene, duration and two ordered entries in
`execution.roles`. For a scene track, map character keys to phase numbers
in `source.phases`. Use `form_phase` for an interchangeable form. For a
local martial track, set `source.action` to the action key. Use a named
sound key for `opening_voice`. The role's `events` pair an update number
with a callback. Keep same-tick callbacks in playback order, such as a
flash at the target's position. For a temporary weapon, `duplicate` equips
the first part in both hands and `release_bones` lists the attachment
points for the release effect. Use `forward_feedback` to start feedback at
the first positive `forward` movement or `traverse_target`. For a stationary
role, schedule a `feedback` callback at an explicit tick instead. If a form
replaces the dash, `forward_feedback` follows the new movement. Explicit
callbacks keep the original scene clock.

A prepared participant track has its own poses, contacts, effects and
shockwaves. Set `manual_trails` to true to supply your own trail events.
The loader rejects party-only fields such as `steal` on these tracks.

To adjust pauses, look under `host`. An arte that ends after the current
deadline extends it by `entry_recovery` past that arte's end. An earlier
finish leaves the deadline alone. `prelude.duration` times the joint pose
and `combination_recovery` adds time after the combination.

## Share benefits across spell types

A local spell's timed `benefits`, a scene's `recovery[0].benefits`, and an
ordinary support spell's `benefit` use the same operations. For example,
append `{"kind":"haste","percent":20,"updates":180}` to Fairy Circle's
benefits or give a local spell `{"kind":"tp","amount":10}` at its
release tick. An `hp` benefit defaults to `lucky: true`. A `stat` benefit
with `condition: "magic_attack_up"` uses
`percent` as a bonus to magic damage. Imported spells use 20 to match
Steam's multiplier. The support spell format also handles inspection, enchantments
and transferring TP to another character. An enchantment needs a
`rules.element` on each arte that uses the action. A `restore` benefit
takes a percentage from 1 through 100.

Items and spells accept the same `cure` and `grant` operations. To remove
ailments and temporary item boosts, use
`{"kind":"cure","scope":"ailments"}`. Use the `all` scope to remove
blessings as well. Choose `physical` for Panacea Bottle or `anti_magic`
for Remedy Bottle.

A local spell needs at least one projectile, effect, benefit or sound.
Keep each list in tick order, starting at zero or later and ending before
`duration`. Events on the same tick keep their order within the list.

Only effects aimed at the selected recipient can make a fallen or
petrified actor selectable. For example, an ally spell can heal first
and cure petrification later. A caster-only revival on an offensive
spell leaves its enemy selection unchanged. An `opponent_target` revival
lets the player select a fallen enemy while the battle is still active.

## Compare Haste

Raine learns Haste on a qualifying level-up from level 12. Find its
14 TP cost and ally targeting in `mods/haste/battle/artes/haste/arte.jsonc`.
Its `action.jsonc` defines a 240-update cast, 120-update recovery and
134-update release. In `execution.release.benefits`, find the following pair.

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

Follow `action` from the arte to the spell's `action.jsonc`. Set `rules.capabilities.spell` to
true for a cast and false for a physical action. To share the release between two
artes, set both `action` keys to the same value. Each arte keeps its own
targeting rules and TP cost. Set `rules.capabilities.target` for the
primary aim. Healing the caster during an enemy attack leaves the aim
on the enemy. Choose one of four values for `execution.release.kind`.
The caster's profile and the arte set the timing and gestures unless
you supply a timeline.

- `timeline` lets you specify `cast_ticks`, `recovery_ticks`, `fixed_timing`
  and optional gestures alongside the release events. See [Haste](#compare-haste).
- `support` describes a benefit and when to apply it. Edit
  `execution.release.spell` on `battle/artes/first-aid-raine` to change
  Raine's battle heal. Kratos and Zelos share a separate First Aid
  action. Its `effect` selects a bank and a member, for example
  `{"bank":"techniques","member":20}`. Use `common` for shared effects
  such as Purgatory Seal's. Changing the benefit keeps that artwork.
  Field healing uses each arte's `menu.field_use`.
- `resident` schedules contacts and effects using shared projectiles.
  See the Fire Ball example below.
- `scene` points to stored choreography by key. Multiple casts can
  share a scene. The spell uses the portrait from `execution.release.scene`.
  An enemy using the same arte for a physical finisher still gets its
  effects and portrait from the arte's `skill` scene.

Angel Feathers uses `battle/scenes/angel-feathers-0267`. The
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
recipe kinds intact. You can also remove all contacts and keep the
scene's effects and recovery. Here all three contacts use projectile row 1,
the second row. Changing that projectile would affect all three feathers.

For stored spells and summons, each projectile keeps its contact rules in
`hits`. The projectile's `default_hit` is a zero-based index into that list.
If `default_hit` is 1, editing `hits[1]` changes every contact that omits
`hit_variant` or explicitly selects 1. Set `"hit_variant": 0` on a single
contact to use the first rule instead. If the projectile has no default,
each contact must select a variant. To repair an unsupported rule, replace
its `null` slot with a hit definition. The corresponding `hit_errors`
message only applies while the slot is empty.

Count 60 opening ticks from release. The scene initializes on tick 61,
when protection starts. Active tick 0 follows on tick 62. Each contact's
`effect_members` play on its launch tick and collision checks start one
update later. Use `effects` for independent visuals such as early warnings.
For a moving emitter, see [scene paths](effects.md#reuse-imported-artwork).
For a portrait, `cutin.duration` controls how long the image appears.
Set `cutin.hold_ticks` separately to pause combat, or omit it to keep
the action moving.

The scene's `recovery` array holds one schedule per group of benefits.
Each schedule counts initialization as tick 0. Each entry in `ticks`
opens a window lasting `duration` updates. Pulses run in start order,
with ties resolved in array order. Each pulse applies its `benefits`
in order to each recipient with one flash and one effect.

All schedules must share a scene origin and the same `aid_response`
setting. A `scene_target` stays bound to the ally chosen at initialization.
An `area` checks allies' positions each update and an `opponent_area`
checks opponents. An area with `recipient_center` measures from the
target's feet. Match the area to the attack pattern's origin, for example
`caster_root` with `scene_caster_root`.

This example uses Fairy Circle's first two benefits and then freezes
opponents for 60 updates. Time Stop uses the same `stop` benefit on
schedule tick 283 for 300 updates.

```json
{
  "recovery": [
    {
      "ticks": [30], "duration": 1, "origin": "center",
      "targets": { "kind": "living_allies" },
      "benefits": [{ "kind": "hp", "percent": 75 }, { "kind": "cure", "scope": "ailments" }]
    },
    {
      "ticks": [45], "duration": 1, "origin": "center",
      "targets": { "kind": "living_opponents" },
      "benefits": [{ "kind": "stop", "duration": 60 }]
    }
  ]
}
```

Weak caps the heal. Move `cure` first to lift the cap before healing.
Add or remove individual `stat` entries to choose the boosts.
Holy Song grants a `physical_boost` that applies to attack and defense
after ordinary stat changes. For a 10% boost lasting 600 updates, use
`{"kind":"grant","buff":{"physical_boost":{"percent":10,"duration":600}}}`.
You can also grant `physical_barrier` or `magical_barrier` independently
of a cure. To prevent enemy hit contacts for 120 updates, use
`{"kind":"grant","buff":{"invulnerable":{"duration":120}}}`.
Recipients can still act, and periodic damage continues.

Sacrifice sets `defeat_caster` on its schedule. The caster loses all HP
once, before the earliest pulse of any schedule with that flag. You can
use `revive_by_distance` without this cost.

Use `stat` with `condition` set to `short_chant` or `long_chant` to change
the duration of new chants by `percent`. These conditions cancel each
other. They leave movement, attacks, chants already in progress, and
fixed-duration casts alone.

Use `restore` with a `percent` from 1 to 100 to heal living recipients
and revive fallen ones in the same pulse. A pulse containing
`resurrect` seeks a fallen ally. With `scene_target`,
a positive resurrection percentage
keeps applying the whole pulse to that ally each update after revival.
For example, a 30% resurrection over two updates can restore 60% of max HP.
Use a duration of one for a single application. Companions check the
entire pulse before choosing a heal or buff for a living ally.

A scene with `spell_recipe.kind` set to `summon` starts its own clock
after the spirit's entry animation. Schedule at least one contact. Tick
0 is arrival and the last valid contact tick is the scene's `duration`.
Collision checks start one tick after each contact. Put the effects and
blessing in the summon recipe. Spirit entry controls the other actors.
Omit the scene's `recovery`, `effect_paths`, `caster_protection` and
`spell_reservation`.
Set `rules.capabilities.summon` to true on every arte that uses this
release. The flag excludes the arte from Unison and also applies to
Summon Heart, which uses a fixed pattern without a spirit entry.

Sacrifice uses a fixed pattern with `policy.kind` set to `caster_pose`.
The caster starts the `gesture` at `policy.tick`. In the optional
`policy.lift`, `rise_speed` sets the distance per update, `rise_until`
ends the ascent and `fall_tick` starts the descent. The burst timing
lives in `effects`, so you can move it without changing the pose. Omit
an effect's `tick` to play it at scene initialization. Each contact selects
a `tick`, `projectile` and optional `hit_variant`. Repeat a tick for
simultaneous hits.

For `track_ground`, the interval includes `start` and stops before `end`.
Set `start < end` and keep `end` within the scene duration. For
`capture_recipient`, set `at` before the end of the scene. When a
different actor is captured, aimed projectiles follow that opponent's
position on each launch. A `scene_target` heal still goes to the ally
selected at initialization. An aim of `forward_cone` sets the launch
velocity from the target direction. Omit the contact's `velocity` for
`forward_cone` and for projectiles that aim at a target or take their
direction from a pair of bones.

## Edit a resident spell

Follow the arte's `action` key to `action.jsonc`. For a `cast` with
`execution.release.kind` set to `resident`, edit `execution.release.spell`.
Fire Ball has three entries in `contacts` at ticks 3, 11 and 19. Add this
fourth entry to keep the eight-tick spacing and change the launch direction.

```json
{
  "tick": 27,
  "projectile": 3,
  "velocity": [0.2, 0.1, 0.5],
  "aim": { "caster_above": { "center_height_scale": 2, "height_offset": 50 } }
}
```

Release is tick 0. Keep contacts in tick order. Several can share a tick,
as in Aqua Edge. The fourth shot starts moving on tick 28, so `duration`
must be at least 28. The caster's current body height sets the launch height.
Add an `offset` to spread shots around that point in the spell's local axes.
For a fixed pattern, use `"aim": "captured"` and an `offset` from the
spell's `origin` instead.

`projectile` indexes `records` in `battle/projectiles.jsonc`, starting at 0.
The spell's `volume`, `lifetime` and `turn` override shared settings for this
action. Contacts use `hits[0]` unless `hit_variant` selects another index.
Icicle uses 1 for its second hit. The optional `sound` plays once per shot
and requires an effect cue, such as Fire Ball's `"sound": {"cue": 81}`.
Set `hits[0].sound` to a numeric effect cue ID to play it on impact.
Use `startup` for the opening effect or `effects` for independently timed
visuals with their own placement.

Turning shots apply the launch heading once by default, while Aqua Edge
sets `turn.rotate_spread` to `true` to apply it twice.
Set `motion.world_direction` to `true` on the projectile to skip both
rotations and launch along the supplied velocity.
