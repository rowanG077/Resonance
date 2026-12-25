# Stock a shop with a new item

Let's make **Pear Gel**, a consumable that restores 40% of one character's
maximum HP. We'll sell it at Marble's in Palmacosta and use the same key
in a later [quest](story.md). [Start a new mod](first-mod.md#start-a-mod).

```sh
./resonance mod init workshop/orchard
```

Add the item and a shop patch alongside the two generated files.

```text
workshop/orchard/
├── mod.jsonc
├── README.md
├── items/
│   └── orchard/
│       └── pear-gel/
│           └── item.jsonc
└── shops/
    └── marble-s/
        └── shop.patch.jsonc
```

The outer `orchard` names your installation folder. The inner `orchard`
groups your items under a stable key. Renaming the installation folder to
`000300-orchard` leaves both the manifest name and the item key unchanged.

## Define the item

Save this as `workshop/orchard/items/orchard/pear-gel/item.jsonc`.

```json
{
  "category": "gel",
  "price": 85,
  "icon": "items/pear",
  "text": {
    "name": "Pear Gel",
    "description": "A gel made with ripe pears.\n",
    "details": "Restores 40% of Max HP."
  },
  "field_usable": true,
  "field_use": { "kind": "recover", "hp": 40 },
  "battle_usable": true,
  "battle_use": {
    "kind": "recover",
    "hp": 40,
    "tp": 0,
    "party": false,
    "records_gel_use": true
  }
}
```

The field menu and battle inventory each have a flag and an action. For
example, you can make a battle-only item by leaving out the two field
properties. The battle action here targets one member and counts as gel
use. The caption is ordinary text. If you rebalance the percentages,
remember to edit the caption as well.

Keep `text.name` a string. Both `text.description` and `text.details`
also accept [menu text](interface.md) such as
`["Press ", {"button":"x_pressed"}, "\nto activate it."]`. The button
follows the player's configuration. For a larger stack, set `stack_limit`.
The default is one for key items and twenty for other items.

The `icon` field uses the Pear item's icon. If another mod changes the Pear
icon, Pear Gel follows it. Use a key that leads to an item with an image.
A missing image or a loop of references fails the check.

## Connect it to Marble's

Nobody sells the new gel yet. Save this as
`workshop/orchard/shops/marble-s/shop.patch.jsonc`.

```json
{ "stock": { "items/orchard/pear-gel": 5000 } }
```

The patch adds a single offer. All the other offers stay in the shop.

## Check both ends

```sh
./resonance --no-default-mods --mod workshop/orchard --check-mods items/orchard/pear-gel/item.jsonc
./resonance --no-default-mods --mod workshop/orchard --check-mods shops/marble-s/shop.jsonc
```

Look for the icon in the first result and `"items/orchard/pear-gel":5000`
in the second. The number sets display order. Lower values appear first.
Two items can both use 5000. The game breaks the tie by full path. Inserting
one path twice changes its order. It won't create extra stock.

The `price` of 85 is the base sale value. The shop applies multipliers
and rounds each unit separately. Launch the game with the mod, buy a
Pear Gel for **170 Gald** without a discount and try it on an injured
character. Check both the field and battle menus. Use a character missing
at least 40% of maximum HP so that the HP cap doesn't hide the difference
from Apple Gel.

## Equipment and field actions

To give the Wooden Blade 85 slash and a penalty of 3 accuracy, create
`items/wooden-blade/item.patch.jsonc` in your mod.

```json
{
  "stats": { "slash": 85, "accuracy": -3 }
}
```

The original 60 thrust stays in place. These are signed bonuses in stat
points. In a new item, omitted bonuses are zero. In a patch, omitted
bonuses keep their earlier values. Set a bonus to zero to cancel it.

Use `slash`, `thrust`, `defense`, `intelligence`, `accuracy`, `evasion` and
`luck`. You can list the available names even before importing the game.

```sh
./resonance assets describe items/wooden-blade/item.jsonc stats
```

For a relative change, use `item.patch.sym` in place of the JSONC patch.
This adds 15 slash to the current value, including any earlier mod's changes.

```text
script assets;
use assets::Item;

pub fn patch(original: Item) -> Item {
    let mut item = original;
    item.stats.slash = original.stats.slash + 15;
    return item;
}
```

When two items have the same sort key, the game uses the first matching
item binding. Unbound items follow in catalogue order. Set `native_order`
to supply a tie breaker.

Equipment uses the same condition names as battle profiles. Inside
`properties`, list passive benefits in `intrinsic`, forced effects in
`ailments`, and blocked effects in `immunities`. For example,
`"intrinsic": ["casting_speed", "kill_tp_recovery"]` grants two benefits.
Use `"immunities": ["poison_mild", "poison_severe"]` to block both
strengths of poison. Equipping the item leaves existing poison in place.

An herb's `field_use.amount` is measured in stat points, or a percentage
when `percent` is true. A flat 1.5 strength bonus adds fifteen tenths.
HP and TP use whole points. Set `field_usable` to true to enable the
action in the field. The independent `battle_usable` flag controls battle use.

## Try a different battle action

To grant a temporary boost, set `battle_use` to
`{"kind":"grant","buff":"flare"}`. For an elemental weapon boost, use
`{"kind":"grant","buff":{"quartz":"ice"}}`. To remove conditions, use
`{"kind":"cure","scope":"physical"}` for a Panacea Bottle effect,
`anti_magic` for a Remedy Bottle, or `all` for a Miracle Bottle.

In a patch, changing `kind` keeps the other fields. Remove fields that
only belonged to the old action. For example, this
`items/apple-gel/item.patch.jsonc` switches from healing to Flare while
keeping the gel-use counter.

```json
{
  "battle_use": {
    "kind": "grant", "buff": "flare",
    "hp": null, "tp": null, "party": null
  }
}
```

Use `null` only for fields present in the earlier document. Check the
resolved item first if other mods also change this action.

The [repository examples](https://github.com/rowanG077/Resonance/tree/main/mods)
use this pattern with other supported actions. Open each project's
`items/<name>/item.jsonc` and `shops/<shop>/shop.patch.jsonc` to follow it from the definition
to the shop.

| What to buy | How to test `battle_use.kind` |
| --- | --- |
| [Unison Force](https://github.com/rowanG077/Resonance/tree/main/mods/unison-force) at Marble's | Use `unison_gauge` after the story unlocks Unison Attacks. Earlier use consumes the item without filling the gauge. |
| [Unlock Limit](https://github.com/rowanG077/Resonance/tree/main/mods/unlock-limit) at Belteon | Choose one ally. With `over_limit`, that ally enters Over Limit. |
| [All-Multiply](https://github.com/rowanG077/Resonance/tree/main/mods/all-multiply) at Halo | Watch contact damage double for both sides with `all_multiply`. |

Load Unison Force with Pear Gel and check the same shop again.

```sh
./resonance --no-default-mods --mod workshop/orchard --mod mods/unison-force --check-mods shops/marble-s/shop.jsonc
```

Both mods insert at 5000. You should find both paths alongside the existing
offers. In a release, a unique item key and an insertion like this let
other authors extend the shop without coordinating numbers with you.

Any inventory category can supply a battle item if you provide both
`battle_usable` and `battle_use`. Each category lists the original items
first in their imported order, then new items in key order. The same
ordering breaks ties between equipment upgrades of equal strength.

To count a potion toward Potion King, set `records_potion_use` inside
`battle_use`. A committed party use credits the recipient, including
each ally reached by party recovery. Scans, enemy uses and battle-wide
effects give no credit. For a [Haste](artes.md#compare-haste) item use
`{"kind":"haste","percent":20,"duration":1800}`. Items call the lifetime
`duration` where the spell benefit calls it `updates`.
