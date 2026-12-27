# Character Manager

Open **Characters** after **Status** in the field or overworld menu. In battle,
press **Down** from the command strip and choose **Characters**. Both links
open the same character sheet, with current stats beside Equipment, Tech
and Strategy.

Use a [current Steam import](../../crates/steam-importer/README.md#rebuild-the-library)
and launch from the repository root.

```sh
resonance --assets local/steam-assets --no-default-mods --mod mods/character-manager
```

## Controls

| Action | Default keyboard | Effect |
| --- | --- | --- |
| Previous / Next | Q / E | Cycle through party members. In a picker, turn the page. |
| Left / Right | A / D | Switch sections. In a picker, turn the page. |
| Up / Down | W / S | Select a row. The list wraps at either end. |
| Confirm | Enter or Space | Open a picker, apply its selection or toggle an arte. |
| Alternate | X | Remove the selected piece of equipment. Weapons must stay equipped. |
| Cancel | Escape | Discard a preview or return to the parent menu. |
| Menu | Tab | Leave the sheet from either view. |

The arrow keys also move the cursor. On a controller, use the shoulder
buttons for Previous and Next. The same actions follow your custom keymap.

**Equipment** lists compatible items from your inventory. Confirm a slot,
then move through the list to compare the current stats with the preview.
Green values increase and red values decrease. Confirm again to equip.
In the field a transferable doll can also appear in this list.

**Tech** shows whether the AI may use each learned arte. Confirm to switch
that permission on or off. This leaves your own shortcuts intact.

**Strategy** edits this member's current orders. Choose Action, Skills/Magic
or Position, then confirm an option. Saved presets stay unchanged.

In battle the roster and available edits follow the encounter. An unavailable
section is marked on the sheet. **Draft** shows the effect of confirmed
equipment changes until you close the sheet and apply them to combat.
Tech and Strategy changes take effect when you confirm them.

## How it works

The [screen document](menus/character-manager/screen.jsonc) contributes
two links. You can combine it with [Animated Party](../animated-party)
and [Sidequests](../journal) in any order. The
[controller](scripts/character_manager/manager.sym) keeps the selected
member, section, row and open list in a local `State` across
`await ui::next_tick()`. Each visit starts with a fresh selection.
`page::begin()` separates the input pass from drawing. Only the input
pass can commit an edit.

To translate the sheet, mirror the [English message table](localization/english/scripts/character_manager/manager.messages)
under your language. Character, item, arte and order names come from the game.
Check the controller together with the installed `menu::pixels` library.

```sh
resonance --assets local/steam-assets --no-default-mods --mod mods/character-manager --check-mods
```
