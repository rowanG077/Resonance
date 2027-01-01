# Enemies, formations and drops

Start with a Wolf near Iselia. Follow it through these files in your base
library to decide how widely a change should apply.

| File | Question it answers |
| --- | --- |
| `monsters/wolf-0017/monster.jsonc` | How much HP and EXP does it have? What can drop or be stolen? |
| `battle/enemies/wolf-0017/enemy.jsonc` | Which monster record, model, action and combat profile does it use? |
| `battle/formations/wolf-x2-and-hawk/formation.jsonc` | Which actors start together and how many of each? |
| `battle/encounter-pools/pool-0501/pool.jsonc` | How often is this formation drawn relative to the others? |

## Give the Wolf a weakness

The monster's `affinities` set incoming damage and the Monster Book icons
together. To change one element in a patch that imports `assets::Monster`,
write `wolf.affinities.fire = Monster::Affinity::Weak;`. This keeps the
Wolf's other affinities intact. In a full monster definition, the same
field can describe several elements at once.

```json
{
  "affinities": { "fire": "weak", "ice": "resistant", "water": "absorb" }
}
```

In this example fire deals 1.5 times the usual damage, ice deals half,
and ordinary water hits heal the Wolf. Unison Attacks treat `absorb` as
`normal`. Use `immune` to prevent damage without healing. Omitted elements
default to `normal`.

The book lists `water`, `wind`, `fire`, `earth`, `lightning`, `ice`, `light`
and `darkness` in that order. It groups `resistant`, `absorb` and `immune`
under Strong. Use `neutral` for non-elemental damage, which has no book
icon. The separate `attack_element` sets the monster's outgoing element.

## Set ordinary drops and steals

Each of the two `drops` slots has its own roll and discovery flag. Use
`null` to clear one slot without moving the other. Omit `drops` to leave
both empty in a full definition.

```json
{
  "drops": [{ "item": "items/apple-gel", "chance": 25 }, null],
  "steal": { "item": "items/apple-gel", "chance": 10 }
}
```

Use percentages from 0 to 100. Here the Wolf has a 25% base chance to
drop an Apple Gel and a separate 10% base chance for a successful steal.
Stealing leaves the victory roll intact. To allow Rover to steal only
Gald, leave `item` out of `steal`. For an extra reward that leaves both
book slots intact, add a bonus drop.

## Guarantee a test reward

Run `./resonance mod init workshop/wolf-drops`, then create
`workshop/wolf-drops/monsters/wolf-0017/monster.patch.jsonc`.

```json
{
  "bonus_drops": {
    "items/apple-gel": { "chance": 100, "count": 2, "modifiers": false }
  }
}
```

Use a percentage from 0 to 100 for `chance` and a quantity from 1 to 255
for `count`.

```sh
./resonance --no-default-mods --mod workshop/wolf-drops --check-mods monsters/wolf-0017/monster.jsonc
```

Check both `bonus_drops` and the original `drops`. To repeat the same fight
reliably, set up [both practice pools](world.md#make-an-encounter-predictable)
with just the two Wolves and a Hawk. Load them alongside `wolf-drops`.

```sh
./resonance --no-default-mods --mod workshop/practice --mod workshop/wolf-drops --save-directory local/modding-player
```

Leave room for four gels and approach an isolated enemy symbol on the
grass near Iselia. Keep **Combined Battles** off to exclude nearby groups.
Each defeated Wolf rolls once, so this test grants four bonus gels.
The Monster Book's ordinary discovery slots stay intact. The game totals
identical rewards and reports overflow if you cannot carry them all.

When the test works, lower `chance` to 25 for a one-in-four chance per
Wolf. Set `modifiers` to `true` if Technical Smash, item bonuses and the
combined-battle multiplier should influence the chance. Eligible entries
on one monster or formation share one Happiness check when it could improve
their chances. A zero chance disables a rule.
Adding another item key preserves this one. Inserting the same item on
the same owner again replaces its bonus rule.

## Reward the encounter instead

Restore `"chance": 100` and `"modifiers": false`. To grant two gels once for
the whole fight, move the same file to
`battle/formations/wolf-x2-and-hawk/formation.patch.jsonc` inside your mod.
The contents stay the same.

```sh
./resonance --no-default-mods --mod workshop/wolf-drops --check-mods battle/formations/wolf-x2-and-hawk/formation.jsonc
```

Restart and fight the same group. Expect two bonus gels for the formation.
With both patches in place and room for six gels, you'd receive six.
Combined battles roll each participating formation in encounter order,
including repeated ones. Bonus rolls happen after ordinary drops, first
for monsters in roster order, then for formations. Within each monster
or formation the game rolls bonus entries in item-path order.

Presea's Hunter title follows a different rule. Only the initiating field
symbol's pool supplies `hunting`. The default `"model"` counts five wins
in a row against the same field model with Presea player-controlled in
slot one. Use `"skip"` to ignore the symbol, or `{"group": 6}` to share
progress across different models. With Presea in slot one, a new group
needs a win and four repeats. Group zero starts selected. Auto can advance
the group count, but the award requires player control at victory.

## Build a distinct enemy from an existing one

The Moonlit Pass example creates a Moon Wolf without changing the original
Wolf. Read `mods/moonlit-pass/overlay.sym` from the second block onward.

1. Copy `monsters/wolf-0017`, find the highest current Monster Book number
   and use the next one. Set the new name and location. Insert the copy
   under `monsters/moonlit-pass/wolf`. The book number is for the book.
   The path is how the rest of the mod refers to it.
2. Copy `battle/enemies/wolf-0017` and point its `monster` field at the new
   Monster Book key. Insert that enemy at `battle/enemies/moonlit-pass/wolf`.
   Its existing art and attack references still work.
3. Open `battle/formations/moonlit-pass/sentry/formation.jsonc` in the
   example. Its single actor uses the new **enemy** key.

```json
{
  "actors": [{ "enemy": "battle/enemies/moonlit-pass/wolf" }],
  "entry_voice": false
}
```

To face two sentries, run `./resonance mod init workshop/twins`.
Copy that file into the same path under
`workshop/twins`. Add `"count": 2` alongside `"enemy"` in the actor object.

```sh
./resonance --no-default-mods --mod mods/moonlit-pass --mod workshop/twins --save-directory local/modding-player
```

Follow the [detour](fields.md) and cross the blue beacon. Check that the
roster contains two Moon Wolves. Omitted positions use normal placement.
For individual positions, split the pair into two actor entries and give
each a `position` of `[x, z]`. A reserve entry prepares an enemy for later
use without spawning it. Each actor selects its `statistics_variant`,
`texture_variant` and `weapon_variant` independently, defaulting to zero.

To change only Moon Wolf's durability, edit `wolf.statistics[0].hp` in a
working copy of the overlay before inserting the monster. To change its
approach, inspect the base enemy's `rules.actions.rows`, which point to
executable actions. Changing a shared action affects all enemies using
it. Give the variant its own action key for an independent attack.

## Change how the enemy fights

Follow a row's `execution` key to `action.jsonc`. Every enemy attack uses
`execution.track.attack`. For a physical arte, set the arte key and extra
hits in the attack's `physical` block. Give a contact burst its own
`physical.contact_burst.at`. Put [seal and projectile times](artes.md#time-a-projectile)
on the same elapsed clock as `events`.
Changing an animation blend leaves those release times unchanged.
When shortening a move, retime its events, launches and shockwaves to
start by its last tick. Active contacts can finish later.
The model supplies the motion slots. The physical track uses the artwork
of `physical.arte` when `skill_effects` is enabled. An event's optional
`skill` overrides the artwork for that event alone. A regular attack needs
an explicit `skill` for a cut-in, a skill effect or a projectile callback
using an effect from bank 2. Notices, camera changes, stage tints and
weapon visibility work without a skill scene. Only party attacks can use
`equip_skill_weapon`. For projectile effects, bank 0 provides common
artwork and bank 1 provides technique artwork. Bank 2 uses the enemy's
own artwork for `projectile` and `ground_projectiles` events, or the
linked skill's artwork for `skill_projectile`. Schedule `skill_voice` for
a line that requires a voice profile. Place camera and movement commands
directly in `events`.

A `release_spell` event names the
arte to release. To have an enemy chant a spell, give the row an arte
reference such as `"execution": {"spell": "battle/artes/fire-ball-genis"}`.
The enemy follows the arte's current action, including mod overrides.
A named spell row requires `rules.capabilities.spell` on the arte and
a `cast` action. Direct action keys accept `enemy`, `martial` or a `cast` with
a `timeline` release. Use a named spell row for other releases so the
engine can resolve its targeting, voice cues and release scene.
Only party members can use a scene with `spell_recipe.kind` set to
`summon`. Enemy spell rows, `periodic_spell.choices` and `release_spell`
events all check the linked release scene.
An immediate `release_spell` uses that scene's enemy portrait, hold,
voice lines and timed caption under the same conditions as a chanted cast.
It skips the chant and release animation. If the scene itself schedules a
`caster_pose` gesture, it plays on the enemy's model at the scene tick.
Its target comes from the spell arte, so the attacker can strike an opponent
and cast on an ally in the same move.
An enemy's own nonzero TP cost takes precedence for payment. Set the
row's `target_allies` and `target_policy` to match the spell. For example,
when replacing an attack with a heal, aim it at the enemy's allies.
For a direct timeline cast, the row supplies the aim for the whole
release, including all timed benefits. A self-targeting policy selects
the caster. Otherwise `target_allies` selects allies when true and
opponents when false. Named spells use the linked arte's target.

Sword Dancer's `rules.periodic_spell` targets the caster through the
secondary spell slot. Give it a positive `interval_ticks` and at least
one arte in `choices`. Use a `cast` with a `support` release or a
`timeline` release with timed benefits. Aim benefits at `ally` or `self_target`.
Stored scenes such as Nurse cannot run in this slot.

You can also give the row an authored [martial or spell action](artes.md).
Check for shared projectile keys under `battle/projectiles/` before editing
a shot. For an example with several attacks, see how the
[Glass Golem chooses](shatter-chime.md#let-the-boss-choose).

Keep the weights, conditions and target choices on this enemy for a local
change. To adjust how many enemies can attack at once, open
`battle/enemy-ai.jsonc`. Test with different party sizes and difficulties.
That file also controls the distance for immediate engagement and the
back-row roll.

If a new variant fights but has no visible body, check `artwork`. Omitting
it makes the enemy invisible. Once you select a body, the game requires
its mesh, rig and attachments even outside strict mode.

For a scripted entrance, open `battle/events/vidarr-opening/event.jsonc`
and follow `script` to the [scenario](scripts.md). The game prepares sound
and music keys named directly in the script, including changes from
`.sym.patch` files. If the script calculates which cue to use during
play, list the possible keys in the event's `audio` section.

## Choose an arena

The [world mapping](world.md#make-an-encounter-predictable) or the script
that starts a fight can choose the arena independently of the formation.
In `battle/arenas/<name>/arena.jsonc`, the first layer supplies the skeleton.
Later layers can attach to a `joint` on it. Layers with `foreground: true`
draw after combatants in list order.

Try the [round arena](martel-chamber.md#build-a-round-arena) to see how
the camera fades a wall. The wall's `minimum_alpha` sets its lowest opacity.
The arena's `fade_step` sets how fast it changes, normally 24 opacity units
per battle update. For a neutral tint use RGB values of 64 and alpha 255.

## Change the victory performance

Set `victory_performance` to false on a formation to skip poses and speech
while keeping the results lineup. To change one character's performance,
open `battle/party/<name>/victory.jsonc` and follow the costume and result
to the motion and timeline. For example, Lloyd's default costume uses
`battle/party/lloyd/default/victory#ordinary` for an ordinary win.
The rare alternative replaces one in ten ordinary performances.

For group exchanges, check `battle/victory/groups.jsonc`. Every entry in
`requirements.conditions` must pass. Affection ranks start at zero.
Exchange 27 uses `rank_below` 1 for Colette and `rank_at_least` 3 for Genis,
so she must be first and he must be fourth or lower.

An ordinary exchange uses `selection.gate` to test a 16-bit random draw.
For example, `{"mask": 7, "accepted": 0}` passes when the lowest three
bits are clear, giving a one-in-eight chance. The mask must be nonzero.
Every bit set in `accepted` must also be set in `mask`.
