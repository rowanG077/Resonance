# Menus, fonts and textures

The title screen is a useful place to learn how artwork and layout
interact. You can compare two runs without loading a save.

The title document exposes individual positions and images. The in-game
menu code still decides which windows exist, which controls have focus and
how to draw each screen. You can change the art used by an existing window.
Adding a window or embedding a 3D character viewer requires engine work.

## Move the title logo

Open `ui/title/title.jsonc`. The first entry in `artwork` selects
`ui/title/logo.ktx2`, a 512 × 208 drawing area and a top edge of 24.
Run `./resonance mod init workshop/layout`, then create
`workshop/layout/ui/title/title.patch.sym`.

```text
script assets;
use assets::TitleScreen;

pub fn patch(original: TitleScreen) -> TitleScreen {
    let mut title = original;
    title.artwork[0].top = 48.0;
    return title;
}
```

```sh
./resonance --no-default-mods --mod workshop/layout --check-mods ui/title/title.jsonc
./resonance --no-default-mods --mod workshop/layout --save-directory local/modding-player --skip-intro
```

The logo moves down 24 units on the 640 × 480 UI canvas. Choices keep
their own positions. Change the highlighted New Game art by following
`selected_image` on the `new_game` entry. Look at both the idle and
selected states. If another mod reorders the list, check which entry now
occupies index zero before applying the patch.

Title artwork draws in list order, centered horizontally. The same file
selects the day and night fields, music, menu cues and optional
[second opening](movies.md#supply-an-opening-movie).

## Replace pixels while keeping the layout

Resonance accepts KTX2 textures in BC7 or RGBA8 format. For a new title
logo, keep the original aspect ratio and preserve the alpha channel for
transparent areas. Steam's 1024 × 416 image draws at 512 × 208.

The download includes [`resonance-texture`](https://github.com/rowanG077/Resonance/tree/main/tools/media)
beside the game. Run it from that folder. In Windows PowerShell, use
`.\resonance-texture.exe` in place of `./resonance-texture`.
To start with the imported artwork, decode the logo to PNG.

```sh
./resonance-texture decode local/steam-assets/ui/title/logo.ktx2 --output logo.png
```

Edit `logo.png` or draw your own. Save it as an 8-bit RGBA PNG, then
convert it straight into your mod.

```sh
./resonance mod init workshop/repaint
./resonance-texture convert logo.png --output workshop/repaint/ui/title/logo.ktx2 --transfer linear
```

The converter defaults to BC7 compression. Add `--format rgba8` for lossless
pixels. The `--transfer` option tells the renderer how to interpret the color
channels. Use `linear` to match this logo and the imported skit portraits.

Try the repaint alone first. Then combine it with the layout mod to see
the same artwork move down.

```sh
./resonance --no-default-mods --mod workshop/repaint --mod workshop/layout --check-mods ui/title/logo.ktx2
./resonance --no-default-mods --mod workshop/repaint --mod workshop/layout --save-directory local/modding-player --skip-intro
```

## Repaint one icon on a shared sheet

[Read](resources.md#read-a-definition) `items/apple-gel/item.jsonc` and inspect the icon object.

```json
{
  "image": "ui/menu/icons.ktx2",
  "rect": [819, 1, 64, 64],
  "size": [2048, 1474]
}
```

`size` gives the coordinate grid of the sheet. `rect` selects a 64 × 64
region at x 819, y 1. Steam's physical sheet is 4096 × 2948, twice the
resolution on each axis. Paint the 128 × 128 region starting at 1638, 2.
Keep the metadata unchanged if you increase the resolution again.

For one completely independent icon, use a small KTX2 with its own path.
In the item definition set the image to that path, the size to `[32,32]`
and the rectangle to `[0,0,32,32]`. If you adapt [Pear Gel](items.md),
also remove the icon-copying block in its overlay. That later step would
otherwise replace your new reference with the Pear icon again.

## Textures and palettes

The KTX2 carries the pixels, color space and mip levels. The converter
keeps supplied levels from DDS or KTX2. A PNG supplies only one.
BC7 supports partial blocks at the edges. The renderer expands the
pixels to RGBA8 when the device or dimensions prevent direct upload.
Repainting an image takes just a file at the same path. UI images and
effect atlases keep their own coordinate grids, while
[model materials](models.md#materials-and-draw-order) use normalized UVs.

For an example of a bank, follow `overlays` in
`fields/iselia-0332/scene.jsonc` to
`overlays/fields/iselia-0332/local-01/overlay.jsonc`. Keep the order
of entries and each entry's palette images, including repeated artwork
and unused `null` slots. A script can select them by position.

A bank slot can be a path or an object with `images`, optional `size`
and `sampler`. Banks can wrap the list in an object with a shared
`sampler` and `entries`. A slot's sampler replaces the whole shared
setting. Use `{}` to restore the bank defaults of clamp and linear
filtering. For example, this sampler mirrors horizontally and clamps
vertically.

```json
{"wrap":["mirror","clamp"],"min_filter":"linear_mipmap_linear","mag_filter":"nearest"}
```

`mag_filter` accepts `nearest` or `linear`. The minification filter can
also use mipmaps. Keep `lod` settings such as `bias`, `min`, `max` and
`edge` when changing the pixels alone.

## Change the default message speed

Steam's default speed is 0, which shows text immediately. Try making
the preview reveal one character every three updates. Run
`./resonance mod init workshop/slow-text`, then create
`workshop/slow-text/game/options.patch.sym`.

```text
script assets;
use assets::Options;

pub fn patch(original: Options) -> Options {
    let mut options = original;
    options.defaults.message_speed = 3;
    return options;
}
```

Test with a separate player data directory.

```sh
./resonance --no-default-mods --mod workshop/slow-text --save-directory local/text-test --skip-intro
```

Open **Customize** on the title screen. From **Message Speed**, press
**Up**, then **Right** to select **Default**. Confirm to apply all defaults
to this test profile. Press **Down** to preview the slower text.
Press the back button (**Escape** by default) to close Customize and save
the settings. Selecting **Cancel** on screen would discard the changes.

Opening Customize alone preserves saved preferences. Without `config.toml`,
gameplay, sound, controls and window themes start from the library's
defaults. Language and graphics keep their startup settings. Volumes
range from 0 to 127 and message speed from 0 to 9. Assign a unique
action to each of the seven original buttons in `controls`. Reset maps
them to keyboard and controller bindings.

`game/strategy.jsonc` defines choices, lanes and presets. Keep the mode
selectors stable for saves. Use character keys for eligibility and
per-character orders. Changing orders keeps the translated name in
Strategy and battle quick orders. Renaming saves the player's choice
until reset. Its keyboard has nine rows of ten characters.

## Menu text and synopsis

Open `game/menu/manual.jsonc`. The first topic has a `learned_flag` and
paragraphs made of text and controls. A passage can be a string or a
list. It starts white. Named colors use the menu palette and a control
like `{"button":"x_pressed"}` inserts the current prompt. Preserve
line breaks, trailing spaces and placeholders such as `%d` when
[translating menus and artwork](localization.md#translate-menus-and-artwork).

| Under `game/menu/` | What you can edit |
| --- | --- |
| `synopsis.jsonc` | Months, entries, headings, titles and ordered `text`. Use `""` for a blank line. An empty event update displays no lines. Remove that update to recover the default text. |
| `rename.jsonc` | Reset spellings, commands and an eight-row, thirteen-cell keyboard. Spaces are selectable on both keyboards. |
| `presentation.jsonc`, `world-map.jsonc` | Status and technique captions, map names and field locations. |
| `grade-shop.jsonc`, `crafting.jsonc` | Grade Shop order, prices, exclusions and benefits, plus crafting menu text. |
| `monster-book.jsonc`, `figurines.jsonc` | Book presentation. Look up individual entries under `monsters/` and `figurines/`. Follow a figurine's preview model to change its artwork. |

## Windows and prompts

`ui/menu.jsonc` holds named image roles, backgrounds, palettes and
sprite rectangles. Preserve role names and rectangle order. Number
colors accept a single RGBA value or a top and bottom pair. Steam uses
`sprites.item_category_size` to draw 64 × 64 category icons at 24 × 24.
The plain, ornate and gold window styles have seven-color themes in
`game/options.jsonc`. Explicit reset colors override the theme. Changing
styles resets the colors and selects the window fill.

Each window can override `cursor` and `cursor_trail_alpha` (default 128)
for the seven fading copies in menus and dialogue choices.
`flourish_outset` shifts the upper-left ornament outward and
`right_flourish_inset` shifts the lower-right ornament inward, in
horizontal and vertical units.

`ui/dialogue.jsonc` selects the font, symbols, shading, five patterns,
lined and plain fills, cursor and selection behavior. Its optional
`layout` adjusts horizontal and vertical `scale`, the `speaker_width`
multiplier and `head_clearance` between speaker and pointer. The defaults
are unit scales and 12 units of clearance. Steam supplies its own values.

Check `ui/battle/battle.jsonc` for character art, commands and HP/TP
colors. `ui/game-over/game-over.jsonc` sets the background size and
load/title captions. The [credits](movies.md#credits) have their own layout.

## Input icons

Edit `ui/controls/input-prompts.ktx2` and its `input-prompts.jsonc`
layout together. Match `size` to the image and map each name to
`[x,y,width,height]` rectangles in `icons` and `pressed`. Keep the
`button` fallback. Check both states in the manual, a field help prompt
and the post-battle Cook prompt. The active device and keymap determine
the icon. The historical `ui/controls/gamecube.jsonc` bank, when present,
keeps 32 script slots. Only slots 19–21 are panel artwork.

The source checkout includes the CC0 Kenney artwork in
`resources/input-prompts/`. Edit the normal and pressed SVGs under
`source/`, then run `python3 tools/build_input_prompts.py` from the
repository root with ImageMagick, librsvg and the Rust toolchain.
Copy `atlas.ktx2` and `atlas.json` into your mod under the two runtime
names above. To preview just the composed `atlas.svg`, add `--svg-only`.
Ordinary imports use the ready-made files.

## Bitmap fonts

`fonts/dialogue/font.jsonc` and `fonts/battle/font.jsonc` select
separate atlases. `width` and `height` define the coordinate grid.
`line_height`, `glyph_size` and `advance` set default spacing and size.
A glyph gives its `characters` and `position` and can override `size`
and `advance`. Here's the Steam dialogue entry for the exclamation mark.

```json
{"advance":8,"characters":"!","position":[27,1]}
```

For a spacing exercise, copy **`ui/dialogue.jsonc`** into a test mod.
Steam's `glyph_widths` sets `"!"` to 14. Change it to 24 and replay a
line with text after the exclamation mark. The next letter should move
farther away. These widths control both cropping and spacing in units
of 1/48 of a cell. Dialogue uses the font's `advance` when the character
has no width override.

Characters can share a bitmap. A list of strings concatenates without
spaces. To give one letter its own bitmap, remove it from its group,
paint the new glyph and add a single mapping. Test both fonts for
coverage and clipping. Give the dialogue font a replacement glyph
(`U+FFFD`). Both language selectors show the language ID if a label
uses a missing letter or one mapped to that rectangle.

Player-entered names keep their spelling in saves. For a missing letter,
the game displays the replacement glyph, `?` or a space, in that order.
Switching to a font with the letter restores it on screen.
