# Find a resource and choose an edit

Start with something you can identify in the game. Suppose you want to
change Apple Gel's icon. Search for `Apple Gel` in the imported library's
`.jsonc` files, then open the item that owns the name. Follow its `icon.image`
field to the artwork. Run `./resonance --check-mods ui/menu/icons.ktx2`
to see which other definitions use that sheet before repainting it.

## Three names for an item

| Form | Where to use it |
| --- | --- |
| Resource key | Use `items/apple-gel` for shop stock, ingredient lists and script arguments expecting an item. |
| Document path | Pass `items/apple-gel/item.jsonc` to `--check-mods` to read the definition, or put a replacement at that path. |
| Media path | Reference the image at `ui/menu/icons.ktx2` or replace it with a file at that path. |

All begin at the library root. Use forward slashes even on Windows, match
case exactly, and leave out `local/steam-assets/` and the name of your mod
folder. A file named `items/Apple-Gel/item.jsonc` can collide with the
lowercase path even on a case-sensitive filesystem.

One resource key may have several independent documents. For example,
`battle/artes/ghost-wolf/arte.jsonc` describes how Lloyd learns the arte,
while `action.jsonc` describes when he hits. You can replace one and leave
the other inherited. A character's `character.jsonc` and `learning.jsonc`
work the same way.

## Find an editable asset

`assets list` shows public files, collection members, translations and
effect programs. Supply a prefix to narrow the results. For example, you
can find French translations while playing in English.

```sh
./resonance assets list localization/french/items
./resonance --no-default-mods --mod mods/haste --check-mods "battle/effects/haste#main"
```

The second command shows the program's bank, its definition and the
resources that use the program. To change one program, patch
[`battle/effects/haste/effect.jsonc`](effects.md#move-hastes-clock).
To copy the entire bank, pass that document path to `assets export`.

Each `bank#member` name identifies one asset. If your effect and sprite
are both named `main`, put the artwork in its own bank. For example, use
`battle/effects/haste#main` for the program and
`battle/effects/haste/sprites#main` for the image.

## Export an edited definition

`assets export` needs an existing [mod root](first-mod.md#start-a-mod)
as its `--to` destination. For a new mod, run `mod init` first. Point
`--to` at the directory containing `mod.jsonc` and `README.md`. Export
creates the subdirectories for the asset inside that mod.

Try exporting Apple Gel with [the 10 Gald fee](layers.md#predict-a-price)
enabled.

```sh
./resonance mod init workshop/apple
./resonance --no-default-mods --mod workshop/gel-fee assets export items/apple-gel/item.jsonc --to workshop/apple
./resonance --no-default-mods --mod workshop/gel-fee --mod workshop/apple --check-mods items/apple-gel/item.jsonc
```

Look for a price of **60**. Export writes the resolved values as indented
JSONC and omits defaults when the result loads identically. Load your copy
**after** the mods whose edits it includes. Otherwise the fee would apply
twice. A full export includes English translations too. Moving those
values earlier can change what an overlay reads when it edits another
item. When the destination is already enabled, export checks its position
and rejects an order that would change those inputs, repeat an edit or let
a later replacement hide your work. Export also checks for later translation diffs in any
language. Replacing the whole item can remove the lines that a French
patch needs, even when you export in English. The error names the
layer that needs to load first.

A full replacement can hide translations from earlier layers. To change
just the price and keep other mods' text, [patch the item](layers.md#predict-a-price).
To edit one translation, export its language path, such as
`localization/french/items/apple-gel/item.jsonc`. This writes only the
differences for that language. A translation that changes just the name
can load before the price patch.

## Replace one media member

In a media reference like `bank#member`, the bank groups related assets
and the member names one of them. A bank can span multiple files.
Prism Cross and Ghost Wolf use the sprite `battle/effects/techniques/sprites#glint`.
Search for that complete name in the imported JSONC or inspect it
from the game directory.

```sh
./resonance --no-default-mods assets list battle/effects/techniques/sprites
./resonance --no-default-mods --check-mods "battle/effects/techniques/sprites#glint"
./resonance mod init workshop/brighter-glint
./resonance --no-default-mods assets export "battle/effects/techniques/sprites#glint" --to workshop/brighter-glint
```

The last command extracts just the glint into a mod. Repaint it at
`workshop/brighter-glint/media/battle/effects/techniques/sprites/glint.ktx2`.
Keep the alpha channel when [converting the image](interface.md#replace-pixels-while-keeping-the-layout).
Load the mod alongside either arte to see your edit. Export checks the
destination even when that mod is disabled. If a loose file, collection
or patch there already supplies the same asset, edit the reported file
or export a fresh reference to another initialized mod.

The same rule applies to new media and replacements. Save one file at
**`media/<bank>/<member>.<extension>`** in your mod. The file itself
publishes that name. You can start with your own artwork or recording
and skip the export.

| What the consumer references | File to put in the mod |
| --- | --- |
| `battle/party/lloyd/default/motions#idle` | `media/battle/party/lloyd/default/motions/idle.glb` |
| `orchard/sprites#star` | `media/orchard/sprites/star.ktx2` |
| `orchard/sounds#chime` | `media/orchard/sounds/chime.flac` |

Replacing a member affects every reference to that name. To repaint the
glint for [just one effect](effects.md#reuse-imported-artwork), give your
sprite a new name and patch the effect to use it. When a reference gives
a direct filename such as `ui/menu/icons.ktx2`, keep its path exactly
as written, including the extension.

## Where to start looking

The paths below are relative to the library. Replace `<key>` with the
resource's name, including any subdirectories. Follow the links inside
that document to find the media it actually uses.

| What you want to edit | Where to start |
| --- | --- |
| [Items](items.md), shop stock | `items/<key>/item.jsonc`, `shops/<key>/shop.jsonc` |
| [Characters](characters.md), learning, titles | `characters/<key>/character.jsonc`, its sibling `learning.jsonc`, `titles/<key>/title.jsonc` |
| [Artes](artes.md) and stored spells | `battle/artes/<key>/arte.jsonc`, its sibling `action.jsonc`, `battle/scenes/<key>/scene.jsonc` |
| [Enemies and drops](enemies.md) | `battle/enemies/<key>/enemy.jsonc`, `monsters/<key>/monster.jsonc`, `battle/formations/<key>/formation.jsonc` |
| [Field scenery and collision](fields.md) | `fields/<key>/field.jsonc` and the files it references |
| [Field effects](effects.md) and overlays | `effects/<key>/particle.jsonc`, `overlays/<key>/overlay.jsonc` |
| [Models](models.md) and [animations](animation.md) | `models/field/<key>/model.jsonc`, `animations/<key>/animation.jsonc` or the clip reference in the model |
| [Cameras and travel](world.md) | `cameras/<key>/camera.jsonc`, `world/movement.jsonc`, `world/locations/<key>/location.jsonc` |
| [Skits and faces](skits.md) | `skits/<key>/skit.jsonc`, `portraits/<key>/portrait.jsonc` |
| [Music and voices](audio.md) | `audio/music/<key>/music.jsonc`, `audio/sounds/<key>/sound.jsonc` |
| [Menus and fonts](interface.md) | `menus/<key>/screen.jsonc`, `scripts/menu/<module>.sym`, `scripts/menu/paint/<module>.sym`, `game/options.jsonc`, `ui/menu.jsonc`, `fonts/<key>/font.jsonc` |
| [Translations](localization.md) | `localization/<language>/` followed by the same relative path |

## Follow an original number

Open `bindings/items.jsonc`. The entry `"1": "items/apple-gel"` translates
an original numeric request into a key. Original scripts may also spell a
selector with a named constant. A number only means something in its own
table. A costume selector can depend on the character, and the same number
can mean different things for a voice and a sound cue.

Use these tables when tracing an existing request. New items can go straight
into places that expect an item key, such as a shop's `stock`. Choose a stable
path like `items/orchard/pear-gel` and put `item.jsonc` there. You don't need
a new native number. Keep actual counts, animation slots, trigger numbers
and coordinates in the forms their operations expect. Only arguments that
accept a resource can take a resource path.

**Keep published keys stable.** A mod can change an item's `text.name` and
retain the same save identity. Changing its key changes that identity.
An item with a missing key [stays in the save](layers.md#disable-a-mod-and-keep-playing)
until its key returns. Giving a new item the same display name won't
restore the old one.

## Choose a file format

| Goal | File to put in the mod | What to write |
| --- | --- | --- |
| Change a field on an existing item | `items/apple-gel/item.patch.sym` | A typed program taking and returning an `Item` |
| Supply a new item | `items/orchard/pear-gel/item.jsonc` | A complete item definition |
| Group related definitions | [`smith.collection.jsonc`](#group-definitions-in-a-collection) | A complete definition for each entry |
| Edit several resources together | `overlay.sym` at the root | A program taking and returning a `Library` |
| Translate an item name | `localization/french/items/apple-gel/item.jsonc` | [Only the translated properties](localization.md#add-a-language) |
| Change a line of English dialogue | `localization/english/fields/iselia-0332/scenario.messages.patch` | A unified diff |
| Write a new scenario | `fields/moonlit-pass/scenario.sym` | A complete program with an entry point |
| Replace named media | [`media/<bank>/<member>.<extension>`](#replace-one-media-member) | One GLB clip, KTX2 or FLAC |
| Replace a file referenced directly | The referenced file path | The actual file in the expected format |

Watch the last two extensions. **`.patch.sym` runs code to change JSONC.
`.sym.patch` edits the text of code.** Asset patches and overlays run when
the library opens. They can read typed values and build new ones. They have
no player, frame clock or filesystem access. To give a reward during play,
use a [gameplay event](story.md).

## Read a definition

Use the document path even when several definitions share a file.

```sh
./resonance --no-default-mods --check-mods items/apple-gel/item.jsonc
```

The report names the source file and prints the resolved item. For a full
replacement, copy just the JSON value into your mod at the document path.
This includes defaults and any edits from enabled layers. To change only
the price, use a [typed patch](first-mod.md) instead.

JSONC allows comments and trailing commas. The document path determines
the expected fields. Duplicated object keys, unknown typed fields
and metadata saved as `.json` can prevent loading. A complete replacement
gets the schema's defaults for omitted optional fields. It doesn't inherit
missing fields from the earlier document.

To start a typed patch, ask Resonance for a template.

```sh
./resonance --no-default-mods assets patch items/apple-gel/item.jsonc
```

The command prints the script to standard output and the suggested path
`items/apple-gel/item.patch.sym` to standard error. It leaves your files
untouched. Copy the script into your mod at that path. It already imports
the type shown by `--check-mods`, in this case `assets::Item`. Add
`edited.price = 200;` before `return edited;` to change just the price.
Use the original document path even for a member of a collection.
The `.jsonc.patch` suffix is reserved for [translation diffs](localization.md)
inside `localization/<language>/`.

## Group definitions in a collection

To group definitions in a `.collection.jsonc` file, use each document's
full path from the mod root as its key and the document as its value. For
example, run `./resonance mod init workshop/foundry`, then put a recipe
and its vendor in `workshop/foundry/smith.collection.jsonc`.

```json
{
  "crafting/recipes/foundry/brass-ring/recipe.jsonc": {
    "result": "items/attack-ring",
    "ingredients": {"items/brass": 2, "items/rune-bottle": 1}
  },
  "crafting/vendors/foundry/vendor.jsonc": {
    "name": "The Smithy",
    "recipes": {"crafting/recipes/foundry/brass-ring": 1}
  }
}
```

You can move or rename the collection without changing either resource.
Inspect the recipe by its document path.

```sh
./resonance --no-default-mods --mod workshop/foundry --check-mods crafting/recipes/foundry/brass-ring/recipe.jsonc
```

A later mod can replace just the recipe in a collection or a loose file,
or edit it with `crafting/recipes/foundry/brass-ring/recipe.patch.sym`.
The vendor stays unchanged. [Declare each document once per layer](layers.md#inside-one-layer).

Include `localization/<language>/` in [translation keys](localization.md#add-a-language).
Keep scripts, `language.jsonc` and the mod manifest separate.

## Publish a shared sheet or GLB

If you're already working with a sprite sheet or several motions in
one GLB, you can publish the members in a collection. Put the source
files under `_packed/` at your mod root and add entries like these to
`orchard.collection.jsonc`.

```json
{
  "orchard/sprites#star": {
    "source": "_packed/orchard/lights.ktx2",
    "region": [2, 2, 32, 32]
  },
  "orchard/gestures#wave": {
    "source": "_packed/orchard/greetings.glb",
    "clip": "Wave"
  },
  "orchard/gestures#bow": {
    "source": "_packed/orchard/greetings.glb",
    "clip": "Bow"
  }
}
```

Use the full name for each key. Leave dots out of the bank name. Use
1–128 ASCII letters, digits, underscores or hyphens for the member name.
Avoid Windows device names such as `con`. Use the same capitalization for
the bank in every entry. For example, `sparks#blue` and `sparks#red` share
the directory `media/sparks/` when exported.

`source` points to a file in this mod.
`clip` selects the exact animation name inside a GLB. For a sprite sheet
use RGBA8 KTX2 with one mip level. `region` gives the left edge, top edge,
width and height in stored pixels. For a whole image or FLAC, supply
`source` alone. Model materials need the whole texture. Battle sprites,
including weapon trails and enemy HUD icons, can use either a region or
a whole texture. Keep the effect image's `size` unchanged when replacing
it at a higher resolution. Trail coordinates use that grid and clamp at
the edges of a region. Use a whole texture for a repeating trail. The
enemy roster shows the top-left 32 × 32 units of the grid, while action
notices show the entire selected image. Run `--check-mods` with your mod
enabled to catch a misspelled member, a missing direct file or the wrong
media type. Add a specific media name to check its contents. For a whole
KTX2 texture this checks every mip level.

For a GLB with many named clips, [generate the entries with `assets index-glb`](animation.md#publish-several-animations-from-one-glb).

Other mods can reference `orchard/sprites#star` or replace it with a
loose KTX2. You can move the star on the sheet by updating just the
collection. Keep the public name stable so the other mods continue to work.

## Patch maps and lists

A map such as shop stock looks up contributions by key. A sequence such as
an animation timeline depends on position and order. Preserve repeated
entries in a sequence. They might represent two ingredients, two chances
in a weighted choice or two hits.

In a `script assets;` patch, add `use std;` and assign the result of each
edit. For example, inside the [Pear Gel overlay](items.md), put the edited
shop back into the library before returning it.

```text
let mut shop = library.shops["shops/marble-s"];
shop.stock = std::map::insert(shop.stock, "items/orchard/pear-gel", 5000);
library.shops["shops/marble-s"] = shop;
```

| Goal | Operation |
| --- | --- |
| Count entries | `std::len(collection)` |
| Inspect a map | `std::map::keys(map)`, `std::map::values(map)`, `std::map::contains(map, key)` |
| Create a map where the type is known | `std::map::new()` |
| Add or replace an entry, or drop it | `std::map::insert(map, key, value)`, `std::map::remove(map, key)` |
| Search a list | `std::list::contains(list, value)` |
| Append or insert | `std::list::push(list, value)`, `std::list::insert(list, index, value)` |
| Remove one occurrence | `std::list::remove(list, index)` |

Fixed arrays and tuples keep their length. For shop stock, vendor recipes
and character learning, the map value sets display order. Lower numbers
come first and the full key breaks ties. After removing a resource, check
for [other entries that still refer to it](sharing.md).
