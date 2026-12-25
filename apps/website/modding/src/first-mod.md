# Change the price of Apple Gel

You can test your first mod without starting a game. Change one item’s
price everywhere it is sold, check which file supplied it, then turn the mod
off. The same technique works for other items, enemies and shop inventories.

## Start with a working installation

You need Resonance, a text editor and a library imported from your
Steam installation. If you haven't imported yet, follow the
[installation guide](https://github.com/rowanG077/Resonance/blob/main/docs/installation.md).
Use the importer that came with your game build. Check `local/steam-assets/content.jsonc`
for the version. An older library needs a fresh import. Changing the version
number by hand leaves the old layout in place.

Run commands from the folder containing the game executable. This book uses
`./resonance` on macOS and Linux. In Windows PowerShell use
`.\resonance.exe` in its place. If you built from source, run from the
repository root and substitute `cargo run --release -p resonance --`.
The default library is `local/steam-assets`. For another location, add
`--assets "/path/to/library"` to each invocation.

## Read the original

Open `local/steam-assets/items/apple-gel/item.jsonc`. Look for `"price": 50`,
the name under `text`, and the two uses in the field and in battle. Close it
without saving. A full import replaces this directory, so keep your work
alongside it.

You can also ask the loader to show the entry with all optional mods disabled.

```sh
./resonance --no-default-mods --check-mods items/apple-gel/item.jsonc
```

## Write one file

Create an empty folder called `workshop` alongside `local`. Inside it create
`gel-price`, your mod's root, then the nested folders and file below. Save as
plain UTF-8 text. Check that the editor hasn't appended `.txt`.

```text
workshop/
└── gel-price/
    └── items/
        └── apple-gel/
            └── item.patch.sym
```

Put this entire program in `workshop/gel-price/items/apple-gel/item.patch.sym`.

```text
script assets;
use assets::Item;

pub fn patch(original: Item) -> Item {
    let mut item = original;
    item.price = 200;
    return item;
}
```

The filename tells Resonance to edit the inherited `item.jsonc` at this
location. The program uses SymphoniaScript. `Item` gives it the fields the
loader understands. `original` is the item's value up to this point in load
order. You make an editable copy, change its price and return the copy.
The icon, text and healing behavior survive the edit.

That's the whole mod. Leave `content.jsonc` and the original `item.jsonc`
in the base library. Use regular files and directories throughout your mod.
Resonance rejects symbolic links.

## Check the result

Pass the directory **above** `items` to `--mod`. Ask about the **resulting
document** with `--check-mods`.

```sh
./resonance --no-default-mods --mod workshop/gel-price --check-mods items/apple-gel/item.jsonc
```

The report lists your mod and attributes the changed `price` property to
your patch. Find `"price":200` in the merged JSON. The original name and
healing values should still be there. If the price is still 50, compare
the folder tree character by character, starting immediately below `gel-price`.

## Try it in a shop

Launch with the same mod. Use a separate player data directory for experiments
so that you can create test saves apart from your regular progress.

```sh
./resonance --no-default-mods --mod workshop/gel-price --save-directory local/modding-player
```

Visit **Halo** in Iselia and select **Buy**. Look for Apple Gel.
With no shop discount active, you should see **400 Gald**. The stored price
is the normal value when you sell one. To buy one you pay twice that value.

| Configuration | Stored price | You buy for | You sell for |
| --- | ---: | ---: | ---: |
| Original | 50 | 100 | 50 |
| With `gel-price` | 200 | 400 | 200 |

Close the game and repeat the original check without `--mod`. You should see
50 again. Keep the mod directory for the [load order experiment](layers.md).

## Use an existing save

The test directory starts empty. For a chapter that takes place later in
the story, you can bring over a save from just before the event.

1. Close the game. Find your [usual player directory](https://github.com/rowanG077/Resonance/blob/main/docs/installation.md#play)
   and open its `saves/` folder. For example, the first slot in bank A
   is `slot-a-001.json`.
2. Copy the file into `local/modding-player/saves/` under your game
   directory. Create the folders if needed. Keep the filename and use a
   fresh test directory if that slot is taken.
3. Launch with `--save-directory local/modding-player`. The flag takes
   the **parent** of `saves/`. Test preferences live in
   `local/modding-player/config.toml` too.
4. If you used **Learn Elemental Artes** or **Both T/S Arte Paths**, enable
   the same options in **Customize** on the title screen. A saved **Off**
   setting can remove those artes and clear their shortcuts on load.
5. Choose **Continue** and load the copied slot.

You can [disable a mod and keep playing](layers.md#disable-a-mod-and-keep-playing).
For example, `--no-default-mods` skips the automatically installed Ghost
Wolf. Lloyd's learned arte returns when you enable it again. Keep an
untouched copy of the slot to repeat a one-time event.
