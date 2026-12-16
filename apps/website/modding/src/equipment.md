# Equipment and battle effects

A ring needs to appear in the right inventory category, be wearable by the
right characters, and do what its description promises. The
[Momentum Ring](https://github.com/rowanG077/Resonance/tree/main/mods/momentum-ring)
and [Echo Charm](https://github.com/rowanG077/Resonance/tree/main/mods/echo-charm)
examples separate those jobs.

## Trace a combo bonus

Run the following command and read the merged item.

```sh
./resonance --no-default-mods --mod mods/momentum-ring --check-mods items/momentum-ring/item.jsonc
```

Open `mods/momentum-ring/items/momentum-ring/item.jsonc`. Four parts of
the definition matter here.

| Property | Meaning |
| --- | --- |
| `"category": "ring"` | Treat this as a ring in the inventory and equipment system. |
| `"characters": "all"` | Allow all characters. For a restricted item, use a list such as `["characters/lloyd"]`. Omitting eligibility allows nobody to equip it. |
| `"combo_damage": {"per_hit": 1, "limit": 20}` inside `properties` | Add 1% for each prior hit in the target's current combo, up to 20%. |
| `properties.descriptions` | Look up Status captions in separate description entries. |

The shop contribution lives in `mods/momentum-ring/overlay.sym`. It borrows
the Attack Ring icon and adds the ring to **Fighting Spirit** in Luin
before the town's expansion.

Copy `mods/momentum-ring` to `workshop/quick-ring`. If Luin's expansion
has started in your save, the shop keeps its name but changes stock.
In the copy's `overlay.sym`, change both occurrences of
`shops/fighting-spirit` to `shops/fighting-spirit-2`.

```sh
./resonance --no-default-mods --mod workshop/quick-ring --save-directory local/modding-player
```

Buy the ring and equip it. On a fresh combo, the first hit gets 0%, the
second gets 1% and the twenty-first reaches the 20% cap. The engine takes
the strongest eligible bonus among equipped items. Unison Attacks get no
combo bonus.

## Make a faster version

Keep working in `workshop/quick-ring`. You're making a variant with the
same item key, so load just the variant for this exercise.

1. In `items/momentum-ring/item.jsonc`, change `per_hit` to 5 and `limit`
   to 15. Update `text.description` and `text.details` to match.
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

To ship both versions together, give the variant its own item and
description directories. Update the description key inside the item,
then both the item lookups and the stock insertion in the overlay.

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
