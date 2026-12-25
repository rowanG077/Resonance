# Combine layers and resolve conflicts

When you load a mod, Resonance builds a view of the library in memory. Each
directory is one **layer**. A layer can use the result of all layers before it.
No step writes the merged version back to your imported files.

## Predict a price

Keep [the first mod](first-mod.md), which sets Apple Gel's price to 200.
Start a second mod alongside it.

```sh
./resonance mod init workshop/gel-fee
```

Save the following as
`workshop/gel-fee/items/apple-gel/item.patch.sym`.

```text
script assets;
use assets::Item;

pub fn patch(original: Item) -> Item {
    let mut item = original;
    item.price = original.price + 10;
    return item;
}
```

What value does `original.price` have? Run both commands and find
`"price"` in each result.

```sh
./resonance --no-default-mods --mod workshop/gel-price --mod workshop/gel-fee --check-mods items/apple-gel/item.jsonc
./resonance --no-default-mods --mod workshop/gel-fee --mod workshop/gel-price --check-mods items/apple-gel/item.jsonc
```

| Order | Base | After first mod | After second mod |
| --- | ---: | ---: | ---: |
| Set price, add fee | 50 | 200 | **210** |
| Add fee, set price | 50 | 60 | **200** |

In the first run, `original` in `gel-fee` already contains 200. In the
second, the fixed-price edit discards the fee. Neither run raises an error.
Both patches are valid. Only the player can decide which result makes sense.

Read the report above the JSON. The line saying the base supplied the
document identifies the physical file. The arrows show the layers that
contributed. Find `$["price"]` to see which patch last changed that property.
The output may include defaults omitted in the original file.

## Try a full replacement

Start a third mod. [Export the original item](resources.md#export-an-edited-definition)
with all other mods disabled.

```sh
./resonance mod init workshop/gel-label
./resonance --no-default-mods assets export items/apple-gel/item.jsonc --to workshop/gel-label
```

Open `workshop/gel-label/items/apple-gel/item.jsonc`. Change the name
in `text` to `Orchard Gel`. Leave the price at 50. Put this mod last.

```sh
./resonance --no-default-mods --mod workshop/gel-price --mod workshop/gel-label --check-mods items/apple-gel/item.jsonc
```

You get Orchard Gel for a stored price of **50**. Even though you only
edited the name in your copy, supplying a complete file took ownership of
every field. Put `gel-label` first and `gel-price` second to get Orchard Gel
at 200. A translation that copies every item this way will have the same
interaction with every balance mod.

<fieldset id="gel-layers" hidden>
  <legend>Try a different load order</legend>
  <label>Price patches
    <select id="gel-patches">
      <option value="price">Set price, then add fee</option>
      <option value="fee">Add fee, then set price</option>
    </select>
  </label>
  <label>Full replacement
    <select id="gel-replacement">
      <option value="">Leave out gel-label</option>
      <option value="0">Before both patches</option>
      <option value="1">Between the patches</option>
      <option value="2">After both patches</option>
    </select>
  </label>
  <table>
    <thead><tr><th>Layer</th><th>Name</th><th>Stored price</th></tr></thead>
    <tbody></tbody>
  </table>
  <output for="gel-patches gel-replacement"></output>
  <pre><code class="language-text"></code></pre>
</fieldset>

To practice editing separate properties, set `item.field_usable = false;`
in place of the price assignment in `gel-fee`. Load it in either order with
`gel-price`. Both changes now survive. Restore the fee afterwards.

## Work out the order

Resonance starts with `local/steam-assets` or the library supplied to `--assets`.
It then loads two groups of mods. Both require a
[manifest and README](first-mod.md#start-a-mod) in each mod root.

1. **Automatic mods** come from `local/mods/`. Resonance skips files
   (including ZIP downloads), folders starting with `.` and folders
   without `mod.jsonc`. A warning for a nonempty numbered folder often
   means the ZIP unpacked into an extra folder. Move the mod contents
   up so the manifest is directly inside the numbered folder.
   Each mod folder needs six digits, a hyphen and a name. Mods sort by the
   whole directory name. For example, `000100-a` comes before `000100-b`,
   then `000200-fee`. To override the optional
   `000001-gamecube-augmentation`, give your mod a higher number.
2. **Explicit mods** follow in the order you pass `--mod`. These directories
   can have ordinary names. If an explicit mod has the same manifest `name`
   as an automatic mod, the explicit copy takes its place and loads at its
   command-line position. Other duplicate names are rejected.

Use `--mods-directory` to pick a different automatic directory, or
`--no-default-mods` to skip automatic loading. The importer's corrections
are part of the base library in either case. A full import can install
`local/mods/000100-ghost-wolf`. To test your own copy with the other
automatic mods still enabled, run `./resonance --mod mods/ghost-wolf`.
Both copies have the name `ghost-wolf`, so only your explicit copy loads.

Keep `local/steam-assets` and `local/mods/000001-gamecube-augmentation`
private. They contain files built from your game. When
[packaging a mod](sharing.md#package-the-files), list any required
layers so each player can install them.

For a separate play set, copy the complete `gel-price` and `gel-fee` folders to
`play-set/000100-gel-price` and `play-set/000200-gel-fee`. Verify that
this command produces 210 again.

```sh
./resonance --mods-directory play-set --check-mods items/apple-gel/item.jsonc
```

## Inside one layer

1. **Select files and definitions.** Each [collection entry](resources.md#group-definitions-in-a-collection)
   supplies one definition or [named media member](resources.md#replace-one-media-member).
   A later collection replaces only the entries it supplies, even if the
   collection filenames match. Select recordings by
   [audio language](localization.md#add-a-dub).
2. **Apply adjacent patches.** Use `item.patch.jsonc` to set specific
   fields, or `item.patch.sym` for a calculation such as adding 10 to the
   current price. Choose one per document in a given layer.

3. **Run the root `overlay.sym`.** One program receives the current
   library. For example, [Martel Chamber](martel-chamber.md) copies a
   Golem, changes its drops and adds the new monster to the library.
4. **Apply document translations.** The same rule covers inherited entries,
   files in this mod and entries created by its overlay. A
   [localized patch](localization.md#patch-a-translation) works on the
   current version of its target. The next mod sees the translated values.

Resonance repeats those steps for the next layer. An overlay sees the full
documents **and** adjacent edits in its own layer. It can't fetch a value from a future layer. Typed links are checked against the final library, so a
document can still *reference* a key supplied later.

Gameplay script edits follow the same directory order. A `.sym.patch` is a
text diff against the script selected so far. A later complete `.sym` replaces
the source, including earlier diffs. The [script lesson](scripts.md) shows
how to make edits that can share a file.

## Change only the fields you need

A JSONC patch follows the same structure as the document it edits. For
example, save this in `items/apple-gel/item.patch.jsonc` to restore 40% of
maximum HP both in the field and during battle.

```json
{
  "field_use": { "hp": 40 },
  "battle_use": { "hp": 40 },
  "text": { "description": "Restores 40% of Max HP." }
}
```

The two actions keep their targeting, TP recovery and usage flags. Another
mod can still change the name or price in either order. If both mods set
the same number, the later mod wins.

| Value in a patch | Effect |
| --- | --- |
| Object | Update only the keys you supply, including nested keys. |
| Number, string or boolean | Set that value. Zero and `false` are ordinary values. |
| Array | Replace the whole list. Use a [script](#predict-a-price) to calculate an edit based on the earlier list. |
| `null` | Remove an existing key. Optional fields regain their default. Removing a required or missing key fails. |

Use an adjacent patch for an inherited object. A new item needs a complete
`item.jsonc`. To inspect the patch, ask `--check-mods` for the resulting
`item.jsonc` and look for the path of each changed field in the report.

## Decide how to handle a collision

- **Two mods editing one bank.** Distinct named members coexist, even
  when the originals share a file. A later replacement for the same name
  wins in full. For example, replacing `motions#idle` leaves `motions#run`
  intact. Keep the original media kind when replacing a member.
- **A recording and a dub.** A later `media/` replacement overrides earlier
  takes in every language. Within a layer, a take under
  `localization/<language>/media/` wins for that language only.
- **Two standalone media files at the same path.** The later file supplies all bytes.
  To give only one consumer a different image, add a new file under a unique
  path and change that consumer's reference.
- **Two edits to one document.** Narrow each to the properties you mean to
  own. If you need both mods unchanged, put a small compatibility patch last
  that works from the combined value.
- **Two contributions to a map.** Different keys can coexist. Inserting the
  same key twice updates that entry. A display-order tie leaves both entries
  in place. The [shop lesson](items.md) demonstrates why.
- **Two changes to the same script lines.** A diff can fail when its expected
  text disappears. Recreate it against the earlier mod's result, or combine
  the edits in one patch.
- **An entry goes away.** A root overlay can remove a key from a map. Remove
  or redirect references to it too, including shop stock and bindings.
  Saved inventory follows the rules below.

Within a **single layer**, declare each document or named member once
per language. Two collections, or a collection and a loose file, cannot
supply the same entry. A full definition and its adjacent patch also
conflict, as do a full script and
its diff. A patch needs an inherited target. To add something entirely
new, supply a complete definition or construct an entry in an overlay.

## Disable a mod and keep playing

Resonance looks up saved keys in the active layers every time you load.
For example, try teaching Lloyd Ghost Wolf and assigning a shortcut.
Disable the mod, reload, and save in a second slot. Ghost Wolf is absent
from the artes menu and the shortcut is free. Enable the mod and load
the second slot. Lloyd knows Ghost Wolf again. If you assigned another
arte to that shortcut, your new assignment wins.

The same principle applies to items, equipment, characters, recipes,
titles and skills. Missing equipment comes off. If you fill its slot,
the returning item goes into inventory when there is room. A missing
character leaves the active party. An available party member takes over
as leader if needed. Story flags, opened chests and use counts survive.

If the saved room disappears or the saved position is no longer walkable,
the party returns to its last world-map position, or outside Iselia
before the first world visit. The original
slot stays untouched until you save over it. Keep a copy to revisit the
exact position or replay a one-time event. Disabling a script leaves
changes it already made to shared story progress in place.

Another enabled mod may still *require* files from the one you turned off.
If the library cannot open, disable the dependent mod too or update its
references. This dependency is in the installed files.
