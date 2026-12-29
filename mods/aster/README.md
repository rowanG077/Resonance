# Aster

Aster replaces the field and battle menus. It keeps story unlocks, party order
and gameplay rules. The stock GameCube layout remains available without the mod.

From the repository root, use a [current Steam import](../../crates/steam-importer/README.md#rebuild-the-library).
For an existing library in the current format, refresh `menu-scripts`
for the file browser and `menu-art` for the translated prompts.

```sh
target/debug/resonance --assets local/steam-assets --no-default-mods --mod mods/aster
```

Add `--mod mods/journal` for **Synopsis → Sidequests**. Aster already provides
its own party and Artes screens. Leave Animated Party and Arte Bindings disabled.

## Party

Use Up and Down to choose a command. The shoulder buttons page between the
active four and reserves. Start switches between HP/TP and combat stats.
Choose Formation to move between characters. Confirm sets the leader. Press
Menu to pick up a character, move to a new position, then Confirm to swap.

## Save and Load

Use Up and Down to select a file and Left and Right to turn pages.
Save and Load remember the same selection. A gold diamond marks the newest
save. The stock header shows the selected slot, latest file number, play time,
Gald, encounters and maximum combo.
The [preview](scripts/menu/paint/file_browser.sym) shows the save date and
time, location, latest synopsis title and a screenshot when available.
Portraits appear in formation order with each character's level, HP and TP.
Press Back to leave the list.

## Artes

1. Choose the character whose controls you want to edit. The shoulder buttons
   change this **button owner** without leaving the editor.
2. Left and Right choose the **performer**. Leave it on the owner for a
   personal arte, or pick a teammate to issue a command.
3. Select a learned arte and press Confirm. Release Confirm first to leave it
   out of the combination. Hold the desired input or combination and release.
   Press and release Menu alone to cancel recording.
4. To change the input, record again. To clear it, press Start in the list.
   If a button already belongs to another arte on these controls, the editor
   shows both assignments and asks before moving it.

For example, set Lloyd as the owner and Colette as the performer, then
assign Ray Thrust. Colette can have a different arte on the same button
when you control her. Assignments follow the characters through formation
changes. To issue a command in battle, the owner must be under player
control and the teammate must be active, on Auto and able to act.

Pause on a learned arte for 0.4 seconds to start the preview on the right.
After 2.5 seconds on the same row
the panel expands to full screen over 0.4 seconds while the move keeps
playing. The small bar shows when the panel will expand. The full-screen
bar tracks the current performance through recovery.
Temporary Narikiri doll forms keep the character illustration because their
artes use a different battle model.

Offensive artes target a Living Doll. Enemy spells pull the camera
back to show the attack area. Melee and healing artes keep a closer view.
Spells show a short cast followed by the effect. The preview uses the
game's battle sound and voice settings. Summons include their cinematic
dissolve and flash. Previewing never spends TP, changes the save or
advances the encounter.

Move the selection to keep browsing. Press Back to watch the entire move
in the small panel without reopening the demo. Assignment, Clear and Use now also dismiss
the demo first, so they only take effect while the list is visible.

**Options** contains AI use, control mode, directional and assist slots,
and forgetting when available. **Use now** casts an eligible arte.
Choose a Unison arte on the separate Unison screen.
The longest matching combination wins. A recorded input takes priority over
a directional shortcut of the same length. Recordings remain in the save
and work even if you switch layouts.

## Modding

The [party panel](scripts/menu/party_panel.sym) stages the equipped 3D models.
The [Artes controller](scripts/menu/tech.sym) and [paint script](scripts/menu/paint/tech.sym)
share the [options and selection state](scripts/aster/artes.sym) in the field
and in battle. Other pages can use the same [style](scripts/aster/style.sym)
through [widgets](scripts/menu/widgets.sym) and [typography](scripts/menu/paint/typography.sym).

The menu atlas uses Noto Sans SemiBold 2.015 under the
[SIL Open Font License](fonts/menu/OFL.txt). Missing glyphs use the installed
language's original artwork. Aster's new prompts are in English.
