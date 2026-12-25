# Equipment and battle effects

A ring needs to appear in the right inventory category, be wearable by the
right characters, and do what its description promises. The
[Momentum Ring](https://github.com/rowanG077/Resonance/tree/main/mods/martel-chamber/items/momentum-ring)
and [Echo Charm](https://github.com/rowanG077/Resonance/tree/main/mods/echo-charm)
examples separate those jobs.

## Trace a combo bonus

Run the following command and read the merged item.

```sh
./resonance --no-default-mods --mod mods/martel-chamber --check-mods items/momentum-ring/item.jsonc
```

Open `mods/martel-chamber/items/momentum-ring/item.jsonc`. Five parts of
the definition matter here.

| Property | Meaning |
| --- | --- |
| `"category": "ring"` | Treat this as a ring in the inventory and equipment system. |
| `"icon": "items/attack-ring"` | Reuse the Attack Ring icon. |
| `"characters": "all"` | Allow all characters. For a restricted item, use a list such as `["characters/lloyd"]`. Omitting eligibility allows nobody to equip it. |
| `"combo_damage": {"per_hit": 0.3, "limit": 15}` inside `properties` | Add 0.3% for each prior hit in the target's current combo, up to 15%. |
| `properties.descriptions` | Look up Status captions in separate description entries. |

## Award the ring after a battle

Open `mods/martel-chamber/overlay.sym`. The mod copies a Golem and changes the
first item in its drop table. The `use assets::Monster;` line at the top
of the overlay brings the drop type into scope.

```text
golem.drops[0] = Some(Monster::ItemDrop { item: "items/momentum-ring", chance: 100 });
```

Slot zero is the first Monster Book drop. A chance of 100 gives the party
the ring every time this boss falls. Keep the assignment above
the line that inserts the Glass Golem into the library.

Copy `mods/martel-chamber` to `workshop/quick-ring` and play
[the Glass Choir](martel-chamber.md#play-the-finished-room) with a
copy of a save from before the boss.

```sh
./resonance --no-default-mods --mod workshop/quick-ring --save-directory local/modding-player
```

Defeat the Glass Golem and look for **Momentum Ring** under **Items
Found** on the results screen. Equip it and start another battle.
On a fresh combo, the first hit gets 0%, the second gets 0.3% and
hit 51 reaches 15%. The bonus is applied to the damage of each hit,
so a small bonus can round down to zero damage gained. The rate itself
rounds to the nearest hundredth of a percent. The engine
takes the strongest eligible bonus among equipped items. Unison
Attacks get no combo bonus.

## Make a faster version

Keep working in `workshop/quick-ring`. You're making a variant with the
same item key, so load just the variant for this exercise.

1. In `items/momentum-ring/item.jsonc`, change `per_hit` to 5. Keep `limit` at 15. Update `text.description` and `text.details` to match.
2. In `equipment-descriptions/momentum-combo-damage/description.jsonc`,
   set the entire file to the following JSON string.

```json
"Combo damage +5% per hit (max 15%)."
```

Restart with the same command and compare the inventory and Status
captions. Now the fourth hit reaches the cap. Try dropping the combo and
starting a new one. Test the rule in ordinary combat, allowing for damage
variation, guarding and the power of each hit. Editing a caption alone
never changes damage.

To offer both rings in one mod, give the variant its own item and
description directories. Update the description key inside the new
item, assign its icon and choose a separate way to earn it. For
example, you can [add it to a shop](items.md).

## Compare a chance-based effect

Echo Charm's `properties.free_arte_chance` is 20. Buy it at **Snow White**
in Flanoir and equip it on a character who can spend TP on artes.

```sh
./resonance --no-default-mods --mod mods/echo-charm --save-directory local/modding-player
```

A paid arte gets a 20% chance to make the next arte in this battle free.
The free arte consumes that benefit and gets no fresh roll. The highest
equipped chance applies. To test the sequence without waiting for luck,
copy the example to a separate directory and temporarily set the chance
to 100 there. Use two ordinary TP-consuming artes and compare the TP bar
after each. Restore your intended percentage before sharing.

For flat bonuses, put signed values such as `slash`, `defense` and `luck`
under `stats`. Use `properties` for regeneration, resistances, immunities
and other [equipment effects](https://github.com/rowanG077/Resonance/blob/main/crates/content/src/menu_data/status.rs).
If two effects make a Status caption redundant, a description's
`suppresses` list can hide that caption. Both effects still apply.

## Enemy Over Limit finishers

To require and spend active Over Limit on startup, set
`requirements.overlimit_finisher` on the enemy's attack row. For ordinary
opening choices, `priority` makes the AI consider the row before weighted
choices, and `once_per_battle` limits it to one use per battle.
The enemy profile's `initial_overlimit` and
`overlimit_gain` use a 1,000-point gauge.

## Martial Mystic Arte scenes

For a martial Mystic Arte, use the same timeline for the challenger and
the playable form. At tick zero, use `transition_protection` for the
attacker and `action_scene` to reserve the scene. The scene keeps a live
combo on the target together between hits. Its `party_protection` applies
only when a party member performs the attack.

## Narikiri Dolls and battle forms

A Narikiri Doll adds a separate slot to the field **Equip** menu. The
wearer keeps their field appearance, gear and stats. Each encounter uses
the form equipped at the start of the fight.

The upper-right corner of a wearer's menu portrait shows the neutral
64×64 tile from the form's battle portrait. When no usable portrait is
available, the menu uses the item icon if supplied. **EX Skills** uses
the same image at full size.

Slasher sets the base combo to six normals. With Slasher, a doll needs
Super Blast to link an arte past the third normal unless the profile
specifies a different `combat.arte_chain_limit`.

Create `items/<name>/item.jsonc` with `"category": "doll"`, `"stack_limit": 1`
and `characters` listing the allowed wearers. Build `properties.battle_form`
using full resource keys.

| Setting | What to provide |
| --- | --- |
| `model`, `profile` | A battle party model and a matching [combat profile](characters.md#adjust-a-battle-profile). Optional `weapon` selects the displayed equipment model. |
| `portrait` | Optional battle portrait, e.g. `{"image":"items/example/face.ktx2","size":[64,256]}`. Stack four 64×64 expressions vertically in neutral, attacking, hurt, and victory order. Keep the declared size even for higher-resolution art. |
| `normal_combo_limit` | A positive number of normal attacks. This overrides the profile’s baseline. |
| `cutins` | Optional portraits by arte key. Each form keeps its own portrait and timing even when two forms share an attack. |
| `artes`, `guard`, `shortcuts` | List each arte once. Include the guard and each starting shortcut as base artes. Provide four shortcut slots with `null` for empty slots. |
| `overlimit_links` | Optional hidden finishers. Each link names a `finisher` and one list of source artes, either `after` or `replace`. |
| `ex_skills` | Set a display `name`, a `board` and four `initial` skill keys, one from each gem level in ascending order. |
| `unison_artes` | List eligible [Unison](artes.md#put-ghost-wolf-in-unison) choices in menu order. The first is the default and must be a base arte. Use `unison` for this form's events by scene and `battle/unison.patch.jsonc` for new combinations. |

To enable a hidden command from the form’s [battle profile](characters.md#adjust-a-battle-profile),
include its output in `artes` along with its trigger, training requirements
and any victory reward. Leave the output out to skip that rule. The output
stays off the Tech menu. The doll keeps any earned reward when it changes
wearers. Choose starting shortcuts and a guard from the available base artes.

For each cut-in, set `portrait`, `at` and a positive `duration` in ticks.
The form portrait replaces the arte’s original cut-in and does not pause
combat. Count `at` from the start of the attack or spell release, including
the opening transition. Choose a tick before the end of every possible
track. For Rising Falcon, check both the grounded and airborne versions.
The attack clock keeps running through landing, but an early landing can
end the action before a late portrait appears.

For the board, take the four rows of choices from a character's `ex.levels`
and put them in `board.levels` as an array of four arrays. Use 16 distinct
skills. Start with `"compounds": {}` inside the board. To add a compound,
map its skill key to an object whose `required` list uses skills on the board.

For [elemental substitutions](artes.md), include both martial artes or
both spells in the form. An automatic substitution uses the base arte's TP cost.
Selecting a learned variant directly uses the variant's own TP cost.
On the variant, set `menu.elemental_base` to the base key and
`rules.element` to the triggering element. Set
`menu.elemental_uses` to 200 to match Steam or omit it to allow the first
use. The maximum is 999. The base link also controls permanent learning when enabled.

The field Tech menu uses the active form's learned spells. A healing
spell with `menu.field_use` works even if the wearer never learned it.
Physical Arte Boost affects only martial costs.

For a hidden Mystic Arte, include the output and all source keys in
`artes`. Give the output the `finisher` family and set `offensive` and
`requires_overlimit` to true. Use an enemy-targeted martial action.
The output stays hidden from the Artes list and cannot be a shortcut,
guard or Unison choice. Set `minimum_level` on the link to gate it by
wearer level.

- Use `after` for a follow-up when a listed arte connects. Each source
  needs a martial action with a chain window set by `chain_at`. Set
  `hold_attack` to true to require the player to hold Attack. Include
  eligible elemental variants by their own keys.
- Use `replace` for a substitution when the wearer selects a listed
  enemy-targeted command. The guard cannot trigger a replacement.
  If the requirements fail, the ordinary command still works.

Both kinds consume active Over Limit. The finisher charges its fixed
`tp_cost`. A follow-up costs extra TP on top of the original arte's
cost. A replacement charges only the finisher's cost.

To start a new game with one doll, adapt the
[party patch](characters.md#give-a-new-party-spending-money) in
`game/party.patch.jsonc`. Put your item's key under `initial.items`.
This example grants one doll and leaves the rest of the inventory alone.

```json
{ "initial": { "items": { "items/orchard/doll": 1 } } }
```

Test a battle, then unequip the doll, save, reload and give it to a second
wearer. Learned variants, use counts, shortcuts, Unison selection and EX
progress follow the doll. Keep the item, arte and skill keys stable.
