# Combine layers and resolve conflicts

When you load a mod, Resonance builds a view of the library in memory. Each
directory is one **layer**. A layer can use the result of all layers before it.
No step writes the merged version back to your imported files.

## Predict a price

Keep [the first mod](first-mod.md), which sets Apple Gel's price to 200.
Create a second folder alongside it. Save the following as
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
Both programs are valid. Only the player can decide which result makes sense.

Read the report above the JSON. The line saying the base supplied the
document identifies the physical file. The arrows show the layers that
contributed. Find `$["price"]` to see which patch last changed that property.
The output may include defaults omitted in the original file.

## Try a full replacement

1. Make a third directory, `workshop/gel-label/items/apple-gel/`.
2. Copy the complete base `item.jsonc` into it. Change the name in `text`
   to `Orchard Gel`. Leave the base price of 50 in the copy.
3. Put this mod last.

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
It then loads two groups of directories.

1. **Automatic mods** come from `local/mods/`. Each visible directory
   needs six digits, a hyphen and a name. Mods sort by the whole directory
   name. For example, `000100-a` comes before `000100-b`, then `000200-fee`.
   An invalid visible directory name stops discovery. Files, including ZIP
   downloads, are ignored. To override the optional
   `000001-gamecube-augmentation`, give your mod a higher number.
2. **Explicit mods** follow in the order you pass `--mod`. These directories
   can have ordinary names. If you also name an automatic directory explicitly,
   the game gives it its command-line position.

Use `--mods-directory` to pick a different automatic directory, or
`--no-default-mods` to skip automatic loading. The importer's corrections
are part of the base library in either case. A full import can install
`local/mods/000100-ghost-wolf`. When editing a separate source copy of Ghost
Wolf, skip automatic mods to avoid loading two copies.

Keep `local/steam-assets` and `local/mods/000001-gamecube-augmentation`
private. They contain files built from your game. When
[packaging a mod](sharing.md#package-the-files), list any required
layers so each player can install them.

For a separate play set, copy your two complete folders to
`play-set/000100-gel-price` and `play-set/000200-gel-fee`. Verify that
this command produces 210 again.

```sh
./resonance --mods-directory play-set --check-mods items/apple-gel/item.jsonc
```

## Inside one layer

1. **Select files.** Add new files such as `items/unison-force/item.jsonc`
   and replace entire files at matching paths. Apply translations supplied
   alongside those new or replacement documents.
2. **Run adjacent metadata patches.** Pass each inherited document to its
   typed patch. For example, `items/apple-gel/item.patch.sym` changes
   just the price.
3. **Run the root `overlay.sym`.** One program receives the current
   library. It can borrow an icon for Unison Force and add it to Marble's
   stock in the same pass.
4. **Translate inherited and newly created entries.** This includes entries
   the overlay added. A [localized patch](localization.md#patch-a-translation)
   works on the current version of its target.
5. **Resolve voices.** Pair the available recordings for the
   [selected dub](localization.md#add-a-dub).

Resonance repeats those steps for the next layer. An overlay sees the full
documents **and** adjacent edits in its own layer. This makes the
[two-file shop example](items.md) work. An overlay can't fetch a value from a
future layer. Typed links are checked against the final library, so a
document can still *reference* a key supplied later.

Gameplay script edits follow the same directory order. A `.sym.patch` is a
text diff against the script selected so far. A later complete `.sym` replaces
the source, including earlier diffs. The [script lesson](scripts.md) shows
how to make edits that can share a file.

## Decide how to handle a collision

- **Two media files at the same path.** The later file supplies all bytes.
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

Within a **single** directory, a complete document and its adjacent patch
for the same target are an error. The same applies to a full script and its
diff. A patch also needs an inherited target. To add something entirely new,
start with a full file or construct an entry in an overlay.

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
