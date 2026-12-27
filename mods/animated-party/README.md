# Animated Party

Open the field or world menu to see the four active slots from left to right.
Use the shoulder buttons or mouse wheel to page to the reserves and back.
Moving the cursor past either edge scrolls the roster one slot at a time.
Reserves use the same darker windows as the original menu.

Each member's Status portrait fades into a camera-facing idle animation.
The artwork matches the Status screen. The 3D model shows the equipped
weapon and current battle costume. The selected character steps forward.
The footer shows their level, weapon and the visible slot range.

```sh
resonance --assets local/steam-assets --mod mods/animated-party
```

Choose **Equip** or **Status**, then press **Left** or **Right** to pick
a character. Change a weapon or costume and return to see the updated
lineup. To reorder the party, press **Down** from the last row of menu
commands. Press **Menu** to mark a character, move to their
destination and press **Confirm**. Outside a swap, **Confirm** sets the
field leader when the story allows it.

Try adding `--mod mods/traveller` to the launch command. After the
[Traveller event](../traveller) on Ossa Trail, Lloyd wears the outfit's
Nobleman battle model in the lineup.

## Editing the layout

This mod replaces one shared script,
[menu::party_panel](scripts/menu/party_panel.sym). Main, character selection,
party management and System call it through
[menu::roster](../../scripts/menu/roster.sym). The panel's `draw` function
reads the first visible slot from `main_state::first` and moves the
panel with `main_state::fade`. It records the current formation
between `paint::begin_panel(x, y)` and `paint::end_panel()`.
The panel draws automatically on plane 1. The shared
[paint script](../../scripts/menu/paint/main.sym) keeps the command grid
and System popup.

- `navigation` adapts horizontal input for the existing party controls.
- `portrait_top` aligns the hairline of each Status painting. Adjust the
  crop, opacity and fade in `backdrop`. Members without Status art still
  get a model and a window.
- `stage` places models relative to one transparent viewport and keeps
  offscreen members loaded for scrolling. `paint::Facing::Camera` measures the
  average head direction of the costume's idle animation. Use
  `paint::Facing::Yaw(degrees)` to set a specific angle instead.
- `roster` reads the character asset with `party::formation_at(index)`
  and HP and TP with `party::member(Actor::Formation(index))`. The footer
  in `details` uses `party::position(who)` to find the selected character's
  slot. The swap marker follows `main_state::swap`. The
  [Party controller](../../scripts/menu/party.sym) handles the exchange.

The script has no saved state. To restore the stock panel, remove the
launch argument. When combining mods that replace `menu::party_panel`,
the last loaded version of that script wins.
