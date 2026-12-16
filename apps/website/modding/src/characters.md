# Characters, growth and skills

Think about **when** your change should apply. Starting money, a gain at
the next level and a newly equipped EX skill take effect at different
points in a playthrough.

## Give a new party spending money

Create `workshop/starter/game/party.patch.sym`.

```text
script assets;
use assets::PartyRules;

pub fn patch(original: PartyRules) -> PartyRules {
    let mut party = original;
    party.initial.gald = 500;
    return party;
}
```

```sh
./resonance --no-default-mods --mod workshop/starter --check-mods game/party.jsonc
./resonance --no-default-mods --mod workshop/starter --save-directory local/modding-player
```

Check `initial.gald` in the first result. Start a **new game** and check
the party's funds as soon as the menu is available. Expect **1,000 Gald**.
The metadata starts the party with 500. The opening setup in
`fields/new-game-settings/scenario.sym` adds another 500 in `sub_087B`.
That same task also grants items and raises Lloyd to level 3.
Combine this mod with [Pear Gel](items.md) to afford a purchase. Loading
an established save uses the player's saved money.

The rest of `game/party.jsonc` includes initial members, active formation,
leader, chef, inventory, recipes, start field and experience thresholds.
The thresholds use the level as their index. Keep them in ascending order.
Two equal thresholds can give multiple levels in one battle.

## Change Lloyd's growth

Open `characters/lloyd/character.jsonc`. The `initial` section includes the
default title and costume, equipment and stats. The `growth` section is
used for future levels. In the imported entry, Lloyd's initial block sets 200 HP
and his HP gain ranges from 58 to 65.

For a local experiment copy the whole file to
`workshop/starter/characters/lloyd/character.jsonc`. Under `growth`,
change `"hp": [58.0,65.0]` to `"hp": 70.0`. Leave `initial.stats.hp`
alone. Keep a test save with Lloyd at level 3 for the next exercise.
Gain a level wearing the starting Swordsman title and with extra HP
growth skills disabled. The base gain should now be 70. A loaded
character keeps HP already earned.

Some entries refer to a shared `growth-profiles/<name>/growth.jsonc`.
Check who else uses a profile before changing it. HP and TP use whole
points. Other growth stats support tenths. Title bonuses add separately
to ordinary growth.

## Award a new title

Create `workshop/starter/titles/lloyd/orchard-apprentice/title.jsonc`.

```json
{
  "character": "characters/lloyd",
  "order": 500,
  "text": {
    "name": "Orchard Apprentice",
    "description": "A little stronger with every harvest."
  },
  "growth": { "hp": 5.0, "strength": 0.3 },
  "awards": {
    "first-harvest": { "kind": "level", "minimum": 4, "order": 0 }
  }
}
```

Restart, load the level 3 save and gain a level. Check for the title
notice, then equip it and gain another level. The title now contributes
another 5 HP and 0.3 strength to his growth. The top-level `order` places
the title in the menu. The award's own `order` sorts notices of its kind.
A title can also have combo or equipment conditions.

A title can unlock a [costume](models.md) for the same character. Choosing
a title and changing the current outfit are separate actions.

## Trace an EX skill

Lloyd's `ex.levels` lists `ex-skills/strong` as a level 1 choice. Find
`ex-skills/strong/skill.jsonc` in the base and copy it to the same path
under `workshop/starter`. In its `stat_bonuses` list, change the strength
bonus from 5 to 10 percent. Restart and compare the same character's stats
with the skill equipped and unequipped.

This changes Strong for everyone who uses that skill. To change only the
choices available to Lloyd, edit his `ex.levels` instead. Keep each bonus
entry intact where independent rounding matters. The shared menu labels
and gem item keys live in `game/ex-skills.jsonc`.

### Change a compound recipe for one character

Lloyd's `ex.compounds` lists compound skills in menu order. Follow
`ex-skills/self-cure` to `ex-skills/self-cure/skill.jsonc`. Its
`combinations` list pairs eligible characters with the skills they must
equip. Lloyd shares a recipe with Presea and Sheena. To let him use Strong
in place of Tough, copy the file to the same path under `workshop/starter`.
Replace the value of `combinations` with this array. The first recipe
now belongs to Lloyd alone.

```json
[
  {
    "characters": ["characters/lloyd"],
    "requires": ["ex-skills/immunity", "ex-skills/strong", "ex-skills/vitality"]
  },
  {
    "characters": ["characters/presea", "characters/sheena"],
    "requires": ["ex-skills/immunity", "ex-skills/tough", "ex-skills/vitality"]
  },
  {
    "characters": ["characters/genis"],
    "requires": ["ex-skills/immunity", "ex-skills/magical", "ex-skills/e-guard"]
  },
  {
    "characters": ["characters/raine"],
    "requires": ["ex-skills/immunity", "ex-skills/tough", "ex-skills/e-guard"]
  }
]
```

Check the merged result before playing.

```sh
./resonance --no-default-mods --mod workshop/starter --check-mods ex-skills/self-cure/skill.jsonc
```

Equip Lloyd with Strong (level 1), Vitality (level 2) and Immunity
(level 4). Put him in the battle party and fight once. The effect applies
in that first battle, even if the player has never discovered Self Cure.
After victory, check Lloyd's EX menu. Switch Strong back to Tough and
the new recipe stops matching. Presea and Sheena still use Tough.

For combat behavior, follow Lloyd's `battle` reference to
`battle/profiles/lloyd/profile.jsonc`. For which artes he can learn, open
`characters/lloyd/learning.jsonc` and continue to [artes](artes.md).
