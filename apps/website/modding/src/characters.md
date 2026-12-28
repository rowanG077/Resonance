# Characters, growth and skills

Think about **when** your change should apply. Starting money, a gain at
the next level and a newly equipped EX skill take effect at different
points in a playthrough.

## Give a new party spending money

Run `./resonance mod init workshop/starter`, then create
`workshop/starter/game/party.patch.sym`.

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
The last playable level is the final index or 250, whichever comes first.
Equal thresholds can give multiple levels in one battle. If the current and
next levels already share a threshold before battle EXP, the HP and TP growth
skills skip their extra rolls for that battle.

## Change Lloyd's growth

[Inspect](resources.md#read-a-definition) `characters/lloyd/character.jsonc`.
The `initial` section includes the default title and costume, equipment and
stats. The `growth` section is
used for future levels. In the imported entry, Lloyd's initial block sets 200 HP
and his HP gain ranges from 58 to 65.

For a local experiment save the complete JSON value as
`workshop/starter/characters/lloyd/character.jsonc`. Under `growth`,
change `"hp": [58.0,65.0]` to `"hp": 70.0`. Leave `initial.stats.hp`
alone. Keep a test save with Lloyd at level 3 for the next exercise.
Gain a level wearing the starting Swordsman title and with extra HP
growth skills disabled. The base gain should now be 70. A loaded
character keeps HP already earned.

Some entries refer to a shared `growth-profiles/<name>/growth.jsonc`.
Check who else uses a profile before changing it. Ranges include both
endpoints. Omitted gains are zero and fixed gains still consume a random
draw. HP and TP use whole points. Other growth stats support tenths.
Title bonuses add separately to ordinary growth.

To rename a character, edit `name` or translate `/name`. The optional
`full_name` format can include `{name}`. A name saved by the player or
`native::set_character_name` takes precedence even after a language change.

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

A title can unlock a [costume](models.md) for the same character. The first
owned title in menu order that unlocks an outfit supplies its caption. The
menu breaks ties by title key. Equipping the title leaves the outfit alone.

## Change the Tetra Slash award

Zelos earns Tetra Slash by linking an arte after three different types of
normal attack. To require four types, run
`./resonance mod init workshop/chain` and save this as
`workshop/chain/titles/zelos/tetra-slash/title.patch.sym`.

```text
script assets;
use assets::Title;

pub fn patch(original: Title) -> Title {
    let mut title = original;
    title.awards["battle"] = Title::Award::Battle {
        order: 13,
        manual: true,
        at_entry: false,
        formation: None,
        check: Title::BattleCheck::NormalChain { minimum: 4 }
    };
    return title;
}
```

```sh
./resonance --no-default-mods --mod workshop/chain --check-mods titles/zelos/tetra-slash/title.jsonc
```

Look for `minimum` of 4 and the inherited `battle_priority` of 20. The
patch replaces only the award named `battle`. Other awards on the same
title offer alternative ways to earn it. Update the description before
sharing the mod.

Test on a save where Zelos still needs the title. Equip Slasher, Super
Chain and Eternal to activate **Super Blast**, which lets him link an
arte after the fourth normal. Control Zelos and try neutral, thrust
(down), low (side) and rising (up), then link the arte after making
contact. Repeating a normal adds no new type. The game skips the finisher
and counts both aerials as one type.

When an award fails to appear, check these conditions.

- `manual` requires player control when a live event occurs, or at victory
  for a result check. `at_entry` requires the recipient to be available at
  entry and victory. Use `formation` to restrict the encounter.
- The lowest `battle_priority` among newly eligible titles wins one ranked
  award per character. Ties use the first qualifying combat event, then
  award order. Titles without a priority can unlock independently. Scripts
  can grant titles directly.
- An equipment award needs **all** its requirements. Each can allow several
  items or slots. `check_leader` checks the first non-Auto member's gear,
  falling back to the first battle slot. Gilgamesh uses this rule and still
  awards the title to Zelos.

## Trace an EX skill

Lloyd's `ex.levels` lists `ex-skills/strong` as a level 1 choice. Read
`ex-skills/strong/skill.jsonc` with `--check-mods` and save it at the same path
under `workshop/starter`. In its `stat_bonuses` list, change the strength
bonus from 5 to 10 percent. Restart and compare the same character's stats
with the skill equipped and unequipped.

This changes Strong for everyone who uses that skill. To change only the
choices available to Lloyd, edit his `ex.levels` instead. Keep each bonus
entry intact where independent rounding matters. The shared menu labels
and gem item keys live in `game/ex-skills.jsonc`. Declare a skill's
`tendency` as `technical` or `strike`. Omit it for a compound skill.
Activation defaults to constant. A character without `ex` can browse
the menu but can't equip gems.

### Change a compound recipe for one character

Lloyd's `ex.compounds` lists compound skills in menu order. Follow
`ex-skills/self-cure` to `ex-skills/self-cure/skill.jsonc`. Its
`combinations` list pairs eligible characters with the skills they must
equip. Lloyd shares a recipe with Presea and Sheena. To let him use Strong
in place of Tough, copy that definition to the same path under `workshop/starter`.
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

## Adjust a battle profile

Follow Lloyd's `battle` reference to `battle/profiles/lloyd/profile.jsonc`.
Look here for his default strategy, [normal attacks](artes.md#change-a-normal-attack),
special guard and standing collision capsule. The capsule uses world units.
Changing `profile.size` changes positioning, recoil and framing while
leaving the model's scale alone. After editing a rig, check the head,
target and Over Limit anchors against its joint names.

Set `profile.aerial_guard_motion` to a combat clip such as `"guard"` to
change the air guard without changing the hurt animation. To start an
interrupted transition from the pose on screen, enable
`profile.traits.blend_from_current_pose`.

If feet dip through the floor, list contact points relative to each
joint in `profile.sole_points`, for example `{"left_foot": [[0, 0, -2]]}`.
Use the joint names from your rig. The correction raises the drawing
and its attachments without moving the collision capsule.

Set `special_guard.arte` to assign a defensive move to this profile.
Once learned, the guard costs 10% of that fighter’s maximum TP before
discounts. That fighter cannot assign it to Unison or swap it through elemental
substitution. Another fighter can still use the same arte offensively.

A new character can reuse a battle profile or point to an edited copy.
Two optional sections at the top level of `profile.jsonc` control the
fighter's combat rules and automatic decisions. For example, these
settings give a fighter two normal attacks before EX bonuses and let
the AI open with a melee arte.

```json
{
  "combat": { "normal_combo_limit": 2, "arte_chain_limit": 3 },
  "companion_tactics": { "allow_melee_openers": true }
}
```

- `combat` defaults to three normals, no extra arte chain limit and
  automatic spell storage when Spell Charge is equipped. Set
  `automatic_spell_charge` to `false` for manual storage only.
  At `arte_chain_limit` preceding normal links, an arte requires Super Blast
  to continue the combo. `dagger_reach` shortens normal attack range with a dagger.
- `combat.weapon_attachment` defaults to `"by_part"`. Compare Sheena's
  `"paired_cards"` with Genis's `{"linked_string":{"motion_offset":60}}`.
  Check the attachment slots, skeleton and motion bank on a new model.
- `companion_tactics` can set follow-up attacks, opening HP thresholds
  and summon behavior in Over Limit. Colette's `throws` chooses between
  ground and flying targets. Its role names refer to the normal attacks
  in this same profile.

For a change to the whole party, open `battle/party/rules.jsonc`. It sets
companion positioning, target strategies, technique policies and contact
sounds. For example, `weapon_contact_sounds` can override a character's
ordinary neutral melee sound by weapon key. Elemental and explicit sounds
take precedence. Test companion behavior on Auto as well as by command.
Hold Position suppresses autonomous action and still accepts orders.

For a special move, compare Colette's `finishers` with her
[learning list](artes.md#give-the-player-access). The game checks finishers
in order. Once Colette has used both Holy Song and Judgment 50 times,
`one_in: 16` gives Holy Song a 1 in 16 chance of becoming Holy Judgment.
A chance replacement needs at least one entry in `required_uses`, with
each count between 1 and 999. Both the input and output need casting actions.
Other triggers can replace a cast or attack in Over Limit or check for
Attack, Technique and Guard held together with Delay Spell released.
If the output arte sets `rules.capabilities.requires_overlimit` or
`hp_below_percent`, those requirements also apply when selecting it.
The game checks replacements before paying the input spell's Over Limit
cost. A spending replacement pays once on release. Otherwise an input
that requires Over Limit pays at the start of the chant. A chance
replacement has no additional Over Limit cost.
Watch the HP boundary. `maximum_hp_percent` includes equality and
`hp_below_percent` requires strictly lower HP. A martial finisher can
trigger once per battle. To grant a separate arte afterward, use
`learn_on_victory`. All rules with the same output must agree on it.
If multiple Over Limit attacks qualify, the first match wins. If that
finisher has already been used, the original attack runs. For example,
Presea's stronger Beast finisher takes priority over her other one.

For a martial arte with `family: "finisher"` and `requires_overlimit: true`,
the target's current combo can span pauses between hits. Projectiles and
thrown weapons can keep the combo open during recovery if they can still
hit that target. The hold ends when the action finishes or is interrupted.
An Over Limit trigger on the profile alone does not extend the combo.

When copying a profile, include each finisher's output, trigger arte,
required-use artes and victory reward in the new character's learning
list. Each needs a playable action, even when a story flag hides the
finisher. Remove unused rules from `finishers` or set it to `[]` to
remove them all.
