# Enemies, formations and drops

Start with a Wolf near Iselia. Follow it through these files in your base
library to decide how widely a change should apply.

| File | Question it answers |
| --- | --- |
| `monsters/wolf-0017/monster.jsonc` | How much HP and EXP does it have? What can drop or be stolen? |
| `battle/enemies/wolf-0017/enemy.jsonc` | Which monster record, model, action and combat profile does it use? |
| `battle/formations/wolf-x2-and-hawk/formation.jsonc` | Which actors start together and how many of each? |
| `battle/encounter-pools/pool-0501/pool.jsonc` | How often is this formation drawn relative to the others? |

## Guarantee a test reward

Create `workshop/wolf-drops/monsters/wolf-0017/monster.patch.sym`.

```text
script assets;
use assets::Monster;
use std;

pub fn patch(original: Monster) -> Monster {
    let mut wolf = original;
    wolf.bonus_drops = std::map::insert(
        wolf.bonus_drops, "items/apple-gel",
        Monster::BonusDrop { chance: 100, count: 2, modifiers: false });
    return wolf;
}
```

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
on one owner can share a Happiness check. A zero chance disables a rule.
Adding another item key preserves this one. Inserting the same item on
the same owner again replaces its bonus rule.

## Reward the encounter instead

Restore `chance: 100` and `modifiers: false` for the next test.
To grant two gels once for the whole fight, move the patch to
`battle/formations/wolf-x2-and-hawk/formation.patch.sym` inside your mod.
Change every `Monster` in the program to `Formation`, including the import,
return type and `Formation::BonusDrop` constructor. The local name `wolf`
can be changed to `group` throughout for clarity.

```sh
./resonance --no-default-mods --mod workshop/wolf-drops --check-mods battle/formations/wolf-x2-and-hawk/formation.jsonc
```

Restart and fight the same group. Expect two bonus gels for the formation.
With both patches in place and room for six gels, you'd receive six.
Combined battles roll each participating formation in encounter order,
including repeated ones. Bonus rolls happen after ordinary drops, first
for monsters in roster order, then for formations.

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

To face two sentries, copy that file into the same path under
`workshop/twins`. Add `"count": 2` alongside `"enemy"` in the actor object.

```sh
./resonance --no-default-mods --mod mods/moonlit-pass --mod workshop/twins --save-directory local/modding-player
```

Follow the [detour](fields.md) and cross the blue beacon. Check that the
roster contains two Moon Wolves. Omitted positions use normal placement.
A reserve entry prepares an enemy for later use without spawning it.

To change only Moon Wolf's durability, edit `wolf.statistics[0].hp` in a
working copy of the overlay before inserting the monster. To change its
approach, inspect the base enemy's `rules.actions.rows`, which point to
executable actions. Changing a shared action affects all enemies using
it. Give the variant its own action key for an independent attack.
