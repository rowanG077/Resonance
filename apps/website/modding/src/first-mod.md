# Change the price of Apple Gel

You can test your first mod without starting a game. Change one item’s
price everywhere it is sold, check which file supplied it, then turn the mod
off. The same technique works for other items, enemies and shop inventories.

## Start with a working installation

You only need Resonance and a text editor to start a mod. You’ll need
your imported Steam library to check the price and try it in a shop.
Run commands from the folder containing the game executable. This book uses
`./resonance` on macOS and Linux. In Windows PowerShell use
`.\resonance.exe` in its place. If you built from source, run from the
repository root and substitute `cargo run --release -p resonance --`.

## Start a mod

Run this once to create your mod folder.

```sh
./resonance mod init workshop/gel-price
```

`mod init` works without an imported game. It creates two required files in
`workshop/gel-price`, the **mod root**. It leaves existing files untouched.
Open `mod.jsonc`, the mod’s **manifest**, and fill in the details. For
Resonance 0.7 you could use the following.

```json
{
  "name": "gel-price",
  "version": "1.0.0",
  "resonance": "0.7",
  "title": "Gel Prices",
  "description": "Sets the base price of Apple Gel to 200 Gald in every shop."
}
```

All five fields are required. The loader uses `name` to identify your mod.
Pick a unique name and keep it across releases. You can rename the folder or
edit the player-facing `title` and `description` without changing that
identity. The starter name comes from the folder, with any six-digit
priority prefix removed. For example, `000300-gel-price` gives `gel-price`.

`version` is your mod’s release number. `resonance` says which game
versions can load it. The generated range starts at the version of
Resonance that ran `mod init`. For example, `^0.7.0` and `0.7` both
accept 0.7.x. See [choosing versions](sharing.md#choose-versions) before
publishing.

Keep `README.md` beside `mod.jsonc`. Write a short note in it
so players know how to test the change. For example, “Visit Halo in
Iselia. Apple Gel costs 400 Gald before discounts.”

## Read the original

If you haven't imported yet, follow the
[installation guide](https://github.com/rowanG077/Resonance/blob/main/docs/installation.md).
Use the importer that came with your game build. Check `local/steam-assets/content.jsonc`
for the version. An older library needs a fresh import. For a library
elsewhere, add `--assets "/path/to/library"` after `./resonance`.

Ask the loader to show Apple Gel with all optional mods disabled.

```sh
./resonance --no-default-mods --check-mods items/apple-gel/item.jsonc
```

Look for `"price":50`, the name under `text`, and the two uses in the field
and in battle. This **document path** works whether the item has its own
file or shares a [collection](resources.md#group-definitions-in-a-collection)
with other items. A full import replaces the base library, so keep your
work alongside it.

## Write the price patch

Create the nested folders and patch file alongside the manifest. Save as
plain UTF-8 text. Check that the editor hasn't appended `.txt`.

```text
workshop/
└── gel-price/
    ├── mod.jsonc
    ├── README.md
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

That's the whole mod. Leave the base library unchanged.
Use regular files and directories throughout your mod.
Resonance rejects symbolic links.

## Check the result

Pass the directory **containing** `mod.jsonc` to `--mod`. Ask about the
**resulting document** with `--check-mods`.

```sh
./resonance --no-default-mods --mod workshop/gel-price --check-mods items/apple-gel/item.jsonc
```

Look for `Gel Prices 1.0.0 (gel-price)` in the report. It attributes the
changed `price` property to your patch. Find `"price":200` in the merged
JSON. The original name and healing values should still be there. If the
price is still 50, compare the folder tree character by character, starting
immediately below `gel-price`.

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
   and open its `saves/` folder. Match the three-digit number in the game
   to the filename. For example, slot 001 is `slot-001.json`.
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
