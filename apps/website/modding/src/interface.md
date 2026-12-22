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
Create `workshop/layout/ui/title/title.patch.sym`.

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

## Replace pixels while keeping the layout

Resonance accepts KTX2 textures in BC7 or RGBA8 format. For a new title
logo, keep the original aspect ratio and preserve the alpha channel for
transparent areas. Even a 1024 × 416 replacement draws at the original size.

If you have the source checkout, save your artwork as an 8-bit RGBA PNG
named `logo.png` in the repository root. From there, run the
[texture converter](https://github.com/rowanG077/Resonance/tree/main/tools/media).

```sh
cargo run -p resonance-media-tools -- convert logo.png --output workshop/repaint/ui/title/logo.ktx2 --transfer linear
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

Open `items/apple-gel/item.jsonc` and inspect the icon object.

```json
{
  "image": "ui/menu/icons.ktx2",
  "rect": [679, 249, 32, 32],
  "size": [1024, 1024]
}
```

`size` gives the coordinate grid of the sheet. `rect` selects a 32 × 32
region at x 679, y 249. A sheet with twice the pixel resolution would
use a 64 × 64 physical region starting at 1358, 498. Keep the metadata
unchanged when doubling the sheet resolution.

For one completely independent icon, use a small KTX2 with its own path.
In the item definition set the image to that path, the size to `[32,32]`
and the rectangle to `[0,0,32,32]`. If you adapt [Pear Gel](items.md),
also remove the icon-copying block in its overlay. That later step would
otherwise replace your new reference with the Pear icon again.

## Make dialogue appear immediately

Create `workshop/fast-text/game/options.patch.sym`.

```text
script assets;
use assets::Options;

pub fn patch(original: Options) -> Options {
    let mut options = original;
    options.defaults.message_speed = 0;
    return options;
}
```

Test with a separate player data directory.

```sh
./resonance --no-default-mods --mod workshop/fast-text --save-directory local/text-test --skip-intro
```

Open **Customize** on the title screen. From **Message Speed**, press
**Up**, then **Right** to select **Default**. Confirm to apply all defaults
to this test profile. Press **Down** to preview the message speed. Text
should appear immediately instead of taking three updates per character.
Press the back button (**Escape** by default) to close Customize and save
the settings. Selecting **Cancel** on screen would discard the changes.

Opening Customize alone preserves saved preferences.
`game/strategy.jsonc` defines strategy choices and presets. Editing orders
leaves preset names in the selected language. A name already stored in a
save takes precedence until the player resets that preset.

## Find text and glyphs

- `game/menu/synopsis.jsonc` contains ordered story text. An empty string
  reserves a blank line. A story-specific update can replace the lines.
  Keep format placeholders such as `%d` intact in menu passages.
- `ui/dialogue.jsonc` selects the dialogue font, cursor, selection color
  and pattern images. `ui/menu.jsonc` owns menu art and palettes.
  `ui/battle/battle.jsonc` owns battle UI colors and command roles.
- `ui/controls/input-prompts.jsonc` holds normal and pressed glyph
  rectangles. Prompt selection follows the current input device and keymap.

For a spacing exercise, copy `fonts/dialogue/font.jsonc` to the same path
under a test mod. Find the exclamation mark with `position: [27,1]` and
change its `advance` from 6 to 12. Replay a line with an exclamation mark
followed by more text. The bitmap stays where it is in the atlas. The
next character starts farther away.

To add a glyph, draw it in the referenced atlas, give it a unique character
mapping, position and metrics, and test the resulting line for clipping.
Characters sharing a bitmap can be grouped, but a character can appear
only once. Imported dialogue also has [encoding constraints](story.md).
Check battle text separately because `fonts/battle/font.jsonc` uses its
own atlas.
