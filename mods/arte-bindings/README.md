# Arte Bindings

This optional mod restores Resonance's combo recorder in the field and battle
Tech menus. Without it, Tech uses the GameCube directional and assist shortcuts.

Run from the repository root with a
[current Steam import](../../crates/steam-importer/README.md#rebuild-the-library).

```sh
target/debug/resonance --assets local/steam-assets --no-default-mods --mod mods/arte-bindings
```

Open Tech and choose a learned arte. Press Confirm, hold the desired buttons
and release them together. Press and release Menu alone to cancel recording.
Each character can use the same button independently.
Using a button already assigned on this character's controls asks you to
confirm the change. A direction can be part of a combo. For a button-only
combo, release the stick before pressing the buttons.

In the field list, press Details to clear a recording, Alternate to toggle
AI use, or Menu to select a target for a field arte. To forget an arte,
hold Camera Left and press Confirm. Choose Yes and confirm again to proceed.

The [Tech controller](scripts/menu/tech.sym) handles recording and the
[paint script](scripts/menu/paint/tech.sym) draws the recorder. Both replace
modules named by the stock [Tech screen](../../menus/tech/screen.jsonc).
Keep the two scripts together. Another mod that replaces either file later
in the load order can leave the controls and display out of sync.

The controller uses the [shared editor](../../scripts/menu/tech_editor.sym)
to move through the arte list. On Confirm, `tech_editor::bind()` calls
`tech::edit(caster, id, tech::Operation::Record(owner))`. This example uses
the selected character as both owner and caster. See the
[Tech scripting guide](../../docs/moddable-menus.md#tech-shortcuts) for
assigning a teammate's arte and displaying its buttons.

To return to the directional editor, omit the mod when launching the game.
Shortcuts and recorded combos share one `arte_bindings` list and remain
usable with either editor. The save requires this list even when the mod
is disabled. Older saves with only shortcut arrays cannot be loaded.

Longer combos win conflicts. At equal length a recorded combo wins. To
remove an override, clear the combo in this editor and save.
