# Crafting, cooking and ingredients

Crafting turns counted materials into an item at a vendor. Cooking consumes
an ordered list of ingredients and applies a meal's effects. Both use item
keys, but their lists express different rules.

## Offer a second way to make an Attack Ring

Inspect `crafting/recipes/attack-ring/recipe.jsonc` in your library. Altessa's
Shop already offers this recipe. Leave it in place and add a cheaper
alternative using two pieces of brass and one Rune Bottle.

Run `./resonance mod init workshop/smith`, then create
`workshop/smith/crafting/recipes/smith/brass-ring/recipe.jsonc`.

```json
{
  "result": "items/attack-ring",
  "ingredients": {
    "items/brass": 2,
    "items/rune-bottle": 1
  }
}
```

Each number in `ingredients` is a positive quantity. The number in a
vendor's `recipes` map has a different purpose. It sets where the offer
appears. Save this patch as
`workshop/smith/crafting/vendors/altessa-s-shop/vendor.patch.sym`.

```text
script assets;
use assets::CraftingVendor;
use std;

pub fn patch(original: CraftingVendor) -> CraftingVendor {
    let mut vendor = original;
    vendor.recipes = std::map::insert(
        vendor.recipes, "crafting/recipes/smith/brass-ring", 5000);
    return vendor;
}
```

```sh
./resonance --no-default-mods --mod workshop/smith --check-mods crafting/vendors/altessa-s-shop/vendor.jsonc
```

Find both `crafting/recipes/attack-ring` and
`crafting/recipes/smith/brass-ring` in the result. Visit Altessa's Shop
with the materials and check both entries' requirements before confirming.
A single result can have several recipes because the vendor lists **recipe
keys**. A shop would list the resulting **item key** directly.
Equal display orders sort by recipe path. Shared crafting labels live
in `game/menu/crafting.jsonc`.

## Give Lloyd a different sandwich

The party already knows Sandwich at the start of a new game. Export its
recipe into a separate mod.

```sh
./resonance mod init workshop/lunch
./resonance --no-default-mods assets export cooking/recipes/sandwich/recipe.jsonc --to workshop/lunch
```

Open `workshop/lunch/cooking/recipes/sandwich/recipe.jsonc`.
Under `cooks`, replace only the value of `"characters/lloyd"` with this
object. Keep the surrounding comma if another cook follows.

```json
{
  "stars": 4,
  "grades": [
    { "recovery": 6, "extras": [{ "item": "items/cheese" }] },
    { "recovery": 8, "extras": [{ "item": "items/cheese" }, { "item": "items/pear" }] },
    {
      "recovery": 10,
      "extras": [
        { "item": "items/cheese" },
        { "item": "items/pear" },
        { "any": "cooking/groups/greens" }
      ]
    }
  ]
}
```

The shared `required` list still asks for one ingredient from
`cooking/groups/bread`. Find the allowed choices in that group's
`group.jsonc`. The same key appearing twice in a required list means two
ingredients. Preserve the order, including repeated entries.

| Lloyd's mastery | Recovery value | Eligible extras |
| --- | ---: | --- |
| 0–2 | 6 | Cheese |
| 3–5 | 8 | Cheese and pear |
| 6–8 | 10 | Cheese, pear and a choice of greens |

List all three grades in order. Each grade supplies its own recovery
value and an ordered list of extras. Omit `extras` for an empty list.
Use `{"item":"items/cheese"}` for a specific item or
`{"any":"cooking/groups/greens"}` for a choice. Both forms also work
in `required`. To swap cheese for pear at mastery 3, remove cheese from
the second and third lists. Other characters keep their own tables.

```sh
./resonance --no-default-mods --mod workshop/lunch --check-mods cooking/recipes/sandwich/recipe.jsonc
```

Choose Lloyd as chef and compare the recipe to another cook's. Check the
available ingredients as his mastery rises. Existing saves preserve mastery,
chef and fullness. Starting mastery belongs to the character's initial state.
This exercise uses a full replacement, so put it before another mod's
targeted sandwich patch if you want to keep both.

For changes shared across meals, open `game/cooking.jsonc`. It sets the
labels, effect names, likes and dislikes, bonus EX skill and whose
affinity changes. A group's `group.jsonc` sets its own name, icon and
ordered item choices.

## Change where food comes from

Open `game/foraging.jsonc`. Find `fields/fooji-mountains-0417`, which
selects `["fruit"]`. To add variety, copy the file to the same path under
`workshop/lunch`. Try `["vegetables"]` alone first so you can tell the
change worked.

Put Presea in the active formation and equip her level 2 **Personal** EX
skill. Leave room in your inventory for the vegetables in the pool. Walk
or run in that field. The skill finds food periodically as you move.
Listen for the treasure sound and check which item you received. Then
change the field to `["fruit", "vegetables"]` and restart to try both pools.

The game first chooses a pool, then an item from that pool. With one pool
it skips the first draw. Duplicating a pool increases its weight relative
to the other pools. Duplicating a food within one pool only changes the
second draw. This distinction matters if you want more fruit in general
or specifically more pears.
Keep each field in at most one foraging area. Omitting a field leaves
it without foraging food.
