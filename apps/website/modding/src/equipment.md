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

Open `mods/martel-chamber/items/momentum-ring/item.jsonc`. Four parts of
the definition matter here.

| Property | Meaning |
| --- | --- |
| `"category": "ring"` | Treat this as a ring in the inventory and equipment system. |
| `"characters": "all"` | Allow all characters. For a restricted item, use a list such as `["characters/lloyd"]`. Omitting eligibility allows nobody to equip it. |
| `"combo_damage": {"per_hit": 0.3, "limit": 15}` inside `properties` | Add 0.3% for each prior hit in the target's current combo, up to 15%. |
| `properties.descriptions` | Look up Status captions in separate description entries. |

## Award the ring after a battle

Open `mods/martel-chamber/overlay.sym`. The first few lines borrow the
Attack Ring icon. Further down, the mod copies a Golem and changes the
first item in its drop table.

```text
golem.drops[0] = Some("items/momentum-ring");
golem.drop_chances[0] = 100;
```

The two zeroes select the same slot. A chance of 100 gives the party
the ring every time this boss falls. Keep the two assignments above
the line that inserts the Glass Golem into the library.

Copy `mods/martel-chamber` to `workshop/quick-ring` and play
[the Glass Choir](martel-chamber.md#play-the-finished-room) with a
copy of a save from before the boss.

```sh
./resonance --no-default-mods --mod workshop/quick-ring --save-directory local/modding-player
```

![The battle results show the Momentum Ring under Items Found.](images/momentum-ring.png)

Defeat the Glass Golem, check the results screen and equip the ring.
On a fresh combo, the first hit gets 0%, the second gets 0.3% and
hit 51 reaches 15%. The bonus is applied to the damage of each hit,
so a small bonus can round down to zero damage gained. The engine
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

Other supported properties include regeneration, resistances, immunities
and stat bonuses. Inspect a similar item and the
[item reference](https://github.com/rowanG077/Resonance/blob/main/docs/cooked-library.md#item-rules-captions-and-equipment-eligibility)
before combining effects. A new description key can explain an effect,
but only implemented properties participate in combat.
