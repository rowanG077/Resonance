# Moddable menus in Resonance

Resonance loads all 24 player screens and five scene menus from
[screen documents](../menus) and [SymphoniaScript](../scripts/menu).
In a source checkout, open a screen's `screen.jsonc`. For example,
[Main](../menus/main/screen.jsonc) names two programs.

```json
{
  "access": "scene",
  "module": "menu::main",
  "paint": "menu::paint::main"
}
```

- [The controller](../scripts/menu/main.sym) handles input and keeps state
  across ticks. Its `run()` task starts when the screen opens.
- [The paint script](../scripts/menu/paint/main.sym) draws the command grid,
  party and System popup. Its `run()` task starts fresh on each redraw.
  Change this file to move labels, restyle windows or adjust cursor positions.

A screen can also draw directly from its controller with `game::paint` and
omit `paint`. The [Notes example](../apps/website/modding/src/examples/notes)
adds a command with its own input, windows, text and texture. The
[battle example](../apps/website/modding/src/examples/battle-menu)
draws a custom command strip and selects the installed paint program for
other pages. The [steady title example](../apps/website/modding/src/examples/steady-title)
changes the highlight by replacing just the drawing program.

[Aster](../mods/aster) replaces the field and battle menus. Its
[widgets](../mods/aster/scripts/menu/widgets.sym) and
[typography](../mods/aster/scripts/menu/paint/typography.sym) restyle shared
controls without copying each screen's navigation logic. Its
[Artes screen](../mods/aster/scripts/menu/tech.sym) edits the same saved
assignments from either context. It also shows how to expand a
[3D performance](../apps/website/modding/src/interface.md#drawing-calls)
to full screen during playback. The script sets the delay, selects
the opponent and handles dismissal. The battle simulator runs the move
on a separate clock with no access to the live encounter or save.

## Inspect and edit the installed menu

Use the [Steam importer](../crates/importer/README.md#rebuild-the-library)
from the same build. Run a full import when the library format or Steam
script definitions change. In a complete, compatible library,
[`--category menu-scripts`](../crates/importer/README.md#update-individual-categories)
refreshes the screen documents and menu scripts together.

The importer groups the stock screen documents in
[`menus.collection.jsonc`](asset-catalogues.md) and keeps scripts under
`scripts/menu/`. Inspect each screen by its document path. To change only
Main's drawing program, export that script to a new mod.

```sh
resonance --no-default-mods --check-mods menus/main/screen.jsonc
resonance mod init workshop/main-layout
resonance --no-default-mods assets export scripts/menu/paint/main.sym --to workshop/main-layout
```

Keep the [manifest and README](../mods/README.md#start-a-mod) in
`workshop/main-layout` and edit `scripts/menu/paint/main.sym` under that
directory. A mod can also supply one screen as `menus/<key>/screen.jsonc`.
Every named module must resolve in the active library and its mods.
A later full replacement at the same path wins. Distinct screens can
contribute commands to the same parent. The stock menus sort them by
`order`, then by screen key.

## Try two menu mods together

[Sidequests](../mods/journal) uses the existing **Synopsis** slot on Main.
Choose **Synopsis → Sidequests** to see Sword Dancer victories, Luin
restoration progress and any progress recorded by The Glass Choir.
Press Start on a quest to open its [pin prompt](#typed-submenus).

[Animated Party](../mods/animated-party) replaces the shared party panel.
The Status paintings fade behind the four camera-facing characters. Page
to the reserves with a shoulder button or the wheel. Use Left and Right
when picking a character or arranging the formation.
The two mods work independently and in either order.

Check both mods together, then launch them from the repository root.

```sh
resonance --assets local/steam-assets --no-default-mods --mod mods/journal --mod mods/animated-party --check-mods
resonance --assets local/steam-assets --no-default-mods --mod mods/journal --mod mods/animated-party
```

Without an asset path, `--check-mods` checks the installed menu programs
and their links after applying the selected layers. Add `--all-languages`
to check all installed text and voice combinations.

## Try a combined editor

[Character Manager](../mods/character-manager) adds **Characters** to
Main and the battle strip. Both links use the same controller. Cycle
members with the shoulder buttons and switch between Equipment, Tech
and Strategy with Left and Right.

```sh
resonance --assets local/steam-assets --no-default-mods --mod mods/character-manager
```

The [script](../mods/character-manager/scripts/character_manager/manager.sym)
checks the `equip`, `tech` and `strategy` fields of `ui::capabilities()` against
the live scene. In battle an equipment preview includes pending changes.
Leaving normally applies them. Accepted AI and strategy edits survive
a later drawing failure. The simulation validates each transaction.

## Where to make changes

Controllers live under [`scripts/menu/`](../scripts/menu). Drawing programs
live under [`scripts/menu/paint/`](../scripts/menu/paint). The table gives
filenames relative to those two directories. Several controllers can share
one drawing program.

| Screens | Controller | Paint |
| --- | --- | --- |
| Main, party selection and System | `main.sym`, `party.sym`, `character.sym`, `system.sym` | `main.sym` |
| Equipment, artes, tactics and EX gems | `equip.sym`, `tech.sym`, `unison.sym`, `strategy.sym`, `ex_skill.sym` | Same filenames |
| Status, title selection and renaming | `status.sym`, `titles.sym`, `rename.sym` | Same filenames |
| Inventory | `items.sym` | `inventory.sym` |
| Cooking, books and maps | `cooking.sym`, `collection.sym`, `monsters.sym`, `figurines.sym`, `world_map.sym`, `manual.sym`, `synopsis.sym` | Same filenames |
| Options and Grade Shop | `customize.sym`, `grade_shop.sym` | Same filenames |
| Save slots | `save.sym`, `load.sym` | `file_browser.sym` |
| Title, field services and battle commands | `title.sym`, `shop.sym`, `crafting.sym`, `casino.sym`, `battle.sym` | Same filenames |

Shared libraries keep navigation and drawing in step. The [grid](../scripts/menu/main_layout.sym)
sets the command column count and order of System choices.
[Main](../scripts/menu/main.sym) and its painter read
`ui::context().root_links` for the grid size. The controller checks
`ui::link(index).pick_character` on Confirm. Set `"pick_character": true` on the
`menus/main` entry in your screen document to ask the player to pick a
party member first. The controller reads the chosen formation index
with `ui::context().character`. See the [Gear example](../apps/website/modding/src/interface.md#change-main-and-the-party-panel).
[The roster](../scripts/menu/roster.sym) scrolls through the party and
animates the command bar. Its `ready` function advances the slide and
decides when to accept input. Its `present` function sets the opening
pose, reports the fades with `page::motion` and shares the first visible
formation index in `main_state::first`. Change `SlideStep` to adjust the speed.
[Party](../scripts/menu/party.sym) keeps the marked formation index in
`main_state::swap`. On confirmation it calls
`party::exchange(origin, ui::context().character)`.

[The panel](../scripts/menu/party_panel.sym) can provide a custom
display list. When `view::frame().panel` is true the renderer draws it
automatically on plane 1 with the foreground fade. Otherwise Main draws
the [standard rows](../scripts/menu/paint/roster.sym).
The coordinates passed to `paint::begin_panel(x, y)` move its drawings and
3D viewport together. Finish the list with `paint::end_panel()`.
The [animated party](../mods/animated-party/scripts/menu/party_panel.sym)
uses `main_state::fade` to slide the panel in from the left.

The [skin](../scripts/menu/skin.sym) supplies `skin::background()` for
player screens. It draws the backdrop on plane 0 and selects plane 1 for
the screen's content. The [prompt controller](../scripts/menu/prompt.sym)
handles notice input and advances the popup fade. Its
[paint helper](../scripts/menu/paint/popup.sym) draws notices and
save and load prompts last. Keep a visible prompt whenever
the controller waits for a decision.

## How a frame works

Both modules declare `script menu;`. Painters and plain controllers
export `pub task run()`. [Stock editors](#calling-a-stock-editor) and
[typed submenus](#typed-submenus) declare their request and reply on
the controller's `run` task. The
[catalogue](../crates/game/src/menu/script/catalog.rs) compiles each
against its own host. List the controller calls with
`resonance-script api menu` and the painter calls with
`resonance-script api paint`. Both lists include the [runtime standard library](../scripts/std/README.md),
[read-only gameplay bindings](../crates/game/src/menu/script/paint/read.rs)
and [shared drawing primitives](../crates/game/src/menu/script/painting.rs).
Each host checks which data the current scene provides. Gameplay edits
invalidate cached reads before the next query.

Use the same gameplay modules in both programs. For example, the
[party panel](../mods/animated-party/scripts/menu/party_panel.sym) and
[roster painter](../scripts/menu/paint/roster.sym) both read
`party::member(Actor::Formation(index))` for HP and TP. Import
`game::party::Actor` and choose the [actor](../apps/website/modding/src/language-reference.md#follow-the-party-cursor)
that matches the index. The [Tech layout](../scripts/menu/tech_layout.sym)
uses `party::stats(Actor::BattleActor(slot))` in battle because the encounter
can order its actors differently from the formation.

The controller owns focus, selection, scrolling, prompts and animation.
Rust samples input, answers gameplay queries and validates transactions.
For example, [Equip](../scripts/menu/equip.sym) stores the selected row
with `equip_state::row = row;`. The controller and painter import
the same [state declarations](../scripts/menu/equip_state.sym) and
[slot order](../scripts/menu/loadout.sym).
Both programs import `game::equip` and use the same
[read-only queries](../crates/game/src/menu/script/equip/queries.rs).
Read `equip::wearer(Target::Current)` for the wearer's position and slot
count. Each `equip::item(position, slot, by_parameter, row)` returns
`count`, `id` and `quantity`. Row zero reports the length even when the
list is empty. Check `count` before using the item.
On Confirm, the controller calls
`equip::apply(ui::context().character, slot(), Operation::Wear(id))`. The
[equipment host](../crates/game/src/menu/script/equip.rs) checks the
wearer, slot and item. Moving the cursor alone has no effect on the
party's equipment.

Keep list order and filtering in script. For example, `ex_skill::gems()`
returns the item, quantity and skill count for each of the five gem levels.
[`ex_state::inventory`](../scripts/menu/ex_state.sym) filters those records
for both programs. The [controller](../scripts/menu/ex_skill.sym) remembers
the chosen level across confirmation so a change to inventory order cannot
spend a different gem.

All 24 player screens use `await prompt::begin()` to distinguish layout
from input updates. This helper calls `page::begin()` once per pass.
If a notice is open, it consumes the input so the Confirm that dismisses
the notice cannot also activate a command underneath it.

1. **Layout** runs before the first update and again after updates.
   The helper returns false here. Call `page::paint()` once to select
   the paint program. A controller can also submit `paint::` drawing
   commands for an overlay.
2. **Update** runs when the helper returns true, even on idle ticks.
   Move focus, advance animations, request changes and play cues here.
   End both layout and update passes with `await ui::next_tick()`.
3. **Redraw** starts a fresh task on the [paint host](../crates/game/src/menu/script/paint.rs).
   It reads a fixed frame and draws without suspending.
   [Equip's paint program](../scripts/menu/paint/equip.sym) reads the
   cursor from `equip_state::row`. Compare the `slash` field of
   `equip::stats(position, Projection::Current)` with that of
   `equip::stats(position, Projection::Preview(slot, Operation::Wear(id)))`
   to see how the item changes attack. In battle, `equip::slot(position, slot)`
   returns both the `.committed` item and the draft's `.equipped` item.
   The preview includes the other draft edits.

A prediction clones the controller VM together with the view. Redrawing
leaves the [controller](../crates/game/src/menu/script/runtime.rs) at
the same instruction. Each VM owns its text handles. A controller can keep
plain text in a local across a suspension. A paint pass starts fresh on
each draw. The [Equip example](../apps/website/modding/src/interface.md#edit-a-paint-script)
shows how to read a name and fit it into a highlight.

### Choosing paint calls

Both controllers and paint programs use `game::paint`. A controller
records commands for replay. A painter submits them to the live canvas.
For a new field screen, start with these shared operations.

| Task | Calls in `game::paint` |
| --- | --- |
| Measure and draw a label | `measure`, `text` |
| Draw a shape, an atlas cell or a skinned window | `quad`, `sprite`, `frame` |
| Keep drawing inside a rectangle | `clip`, `end_clip` |
| Place a cursor or a fading character illustration | `cursor`, `status_portrait` |
| Get the logical canvas size | `bounds` |

This example draws a translucent rectangle as wide as its
label, with six units of padding at each end.

```text
use game::paint;
use std::text;
use std::format;

fn score(points: i32) {
    let line = text::concat(text::literal("Score "), format::decimal(points));
    let width = paint::measure(line, 18.0);
    let box = paint::Area::Rect(32.0, 48.0, width + 12.0, 26.0);
    paint::quad(box, paint::Brush::Solid(0.0, 0.0, 0.0, 0.6), 0.0);
    paint::text(line, 38.0, 52.0, 18.0, 18.0, 9);
}
```

For localized text, resolve a message once with `game::text::resolve`
and use the same `std::text::Text` value for measurement and drawing.
Check optional names with `std::text::is_present` as the
[EX board](../scripts/menu/paint/ex_skill.sym) does for
`ex_skill::gems().form_name`.

For styled spans and inline buttons, draw a `game::paint::RichText`
value with `layout::rich` during the same paint pass. The
[inventory](../scripts/menu/paint/inventory_layout.sym) gets the group
prompt with `view::rich_text(view::RichSource::GroupPrompt)`.
[Manual](../scripts/menu/paint/manual.sym) and
[Synopsis](../scripts/menu/paint/synopsis.sym) use the same call with
`view::RichSource::Manual(chapter, topic, paragraph)` and
`view::RichSource::Synopsis(row, line)`.

- [`menu::pixels`](../scripts/menu/pixels.sym) supplies integer coordinates
  for windows, messages, rectangles and gauges.
- [`menu::widgets`](../scripts/menu/widgets.sym) composes the active skin's
  colors and textures into gauges, highlights, arrows and overlays.
- [`menu::layout`](../scripts/menu/layout.sym) fits, wraps and positions
  text and sprites in a paint pass. Read an icon with `items::info(id).icon`.
  The painter can ask the [scene](../crates/game/src/menu/script/paint/query.rs)
  for its dimensions with `view::sprite_size(Sprite::Items, icon)`.

In either program, import [`menu::captions`](../scripts/menu/captions.sym)
for stock labels such as `view::label(captions::Save)`. Import
`game::paint::Caption` to define a label. `Caption::Key("save")` checks
the artwork first. A `data.` prefix selects the presentation catalogue
directly. `Caption::Artwork("hp", "HP")` supplies fallback text. For an
indexed label, pass `Caption::InventoryTab(index)` or
`Caption::StrategyGroup(group)` to `view::label`.

For an example of sharing a caption between programs, see
[`inventory_window::notice_caption`](../scripts/menu/inventory_window.sym).
The controller passes a `Caption::Key` with a `data.` prefix to
`items::check_notice` to validate the label and optional item name
before a transaction.
The painter passes the same caption to `view::label`. The two rich text
prompts use `items::check_prompt` with `Prompt::Group` or `Prompt::BottleCount`.

| Where the code runs | Available operations |
| --- | --- |
| [Player screens and services](../crates/presentation/src/field_ui_menu/canvas.rs) | Windows, text, textures, models and queries for the current page. The four battle editors and screens linked from the strip use this renderer too. A painter shared by Main and battle can check `view::frame().battle` and read the battle equipment draft when Equip is enabled. |
| [Battle command strip](../crates/presentation/src/battle_ui/command_strip.rs) | The [battle painter](../scripts/menu/paint/battle.sym) checks `view::frame().inventory_layer` first because inventory uses the player menu renderer. Use `paint::texture` with `Texture::Atlas` or `Texture::RotatedAtlas`, `paint::quad` with `Brush::Gradient`, and `paint::glyphs` for strip text. The controller draws incoming links with [battle_links](../scripts/menu/battle_links.sym) on the player menu layer. The strip reads command state and formation timing from `view::battle_commands()`, labels and motion settings from `view::battle_art()`, and texture regions from `view::battle_atlas()`. The item picker reads `view::battle_actor(slot)` and the pending item uses `view::battle_item()`. |
| [Title](../crates/presentation/src/saves/title/artwork.rs) | The [title painter](../scripts/menu/paint/title.sym) selects the artwork and sets its position, opacity and glow together with `paint::texture(Texture::Layer(slot, image, opacity, glow), x, y, w, h)`. |

After checking a mod, open each screen and exercise each branch that
draws different content. At draw time the renderer checks whether it
supports each resource and whether the requested image index exists.

### Sharing script state

Keep values local to `run` when only the current task needs them.
For other values, import the same declaration in each program that
needs it. Choose the shortest useful lifetime.

| Lifetime | Declaration | Example |
| --- | --- | --- |
| One screen instance | `pub instance` | [Manual](../scripts/menu/manual_state.sym) and [Collection](../scripts/menu/collection_state.sym) own their cursor and slide records. |
| One menu visit | `pub visit` | Main, Party and Character share the roster window in `main_state::first`. |
| This battle | `pub encounter` | The strip remembers `battle_state::selected` between openings. |
| Later visits in this session | `pub session` | Inventory, Equip and shops share `item_state::statistics`. |

The VM stack owns each screen's private state. A child opening the
same screen gets fresh defaults. Returning resumes the original task with
its locals and instance values intact. A painter sees the last published
snapshot, even if a prediction has already advanced the controller.
See [typed menu state](../apps/website/modding/src/language-reference.md#menu-state).

The [compiler](../crates/symphonia-script/src/compiler/compile/declarations.rs)
gives each field and array element a module-qualified name so independently
compiled programs agree on the same value. It rejects writes in painters.
The [menu runtime](../crates/game/src/menu/script/ui.rs) keeps these values
out of game saves.
If an update or its layout fails, the host discards that tick's writes,
including changes to retained preferences.

Read the selected character asset with
`party::formation_at(ui::context().character)`. In a stock editor, use
`ui::select_character(slot)` to change the selection. The host checks
that the slot exists. The script decides which slot to use and whether
to remember it. For example, [Tech](../scripts/menu/tech_editor.sym)
checks `battle_state::character` against the current roster on entry. If that
member is in reserve, the controller starts on the first combatant.

The [shared animation helpers](../scripts/menu/common.sym) calculate
slide and description fades. Equip keeps the previous item ID and chooses
when to start a new blend. During layout,
`page::motion(foreground, background, settled)` reports the two screen
fades and whether motion is complete. For smooth scrolling, use
`paint::prediction(true)` to read the adjacent tick's script state,
restore the current tick with `paint::prediction(false)` and pass both
samples to `skin::scroll`. Open a scrolling region with
`paint::scroll(top, bottom, visible_rows.shift)`. The matching
`paint::end_clip()` restores the previous vertical origin. See the [scrolling example](../apps/website/modding/src/interface.md#animate-a-scrolling-list).

The paint script chooses the cursor position and effect. Call
`paint::cursor(x, y, paint::Cursor::Fixed(alpha))` for a plain cursor or
use `paint::Cursor::Trail(alpha)`
for the skin's bob and afterimages. The renderer keeps the previous draw
sample for the effect. Moving that image leaves the selection unchanged.

### Scene menus

The field, battle and other scene menus use the same [menu runtime](../crates/game/src/menu/script/runtime.rs).
Each scene supplies its input and gameplay data for the current tick. A mod
can check `ui::context().battle` when a command should behave differently in combat.

- [Battle controls](../scripts/menu/battle_controls.sym) choose command
  movement, target priority and inventory scrolling, then submit an order.
  Change `first_picker()` from `Request::User` to `Request::Inventory` to
  choose the item first. The same script handles backtracking. The battle
  rechecks the completed selection, including targets and cooldowns.
  Tech, Strategy, Equip and Unison run the same screen tasks and layouts
  in the field and during combat. The battle strip supplies
  `menu::editor::Request::Current` when it opens one of these editors.
  Battle links cannot push them directly. A mod that moves Equip's inventory
  panel changes it in both places. Battle still checks the opening player,
  available commands and live targets before committing an action.
  The command script and the active editor share `visit` values and keep
  separate `instance` values. The root can translate
  the action with `battle::submit(battle::Order::Submenu(action))`, while the editor can still read
  held buttons. A failed editor tick discards its draft and returns to
  the strip. Earlier committed gameplay changes survive.
- [Battle inventory](../scripts/menu/paint/battle.sym) and
  [field Items](../scripts/menu/paint/inventory.sym) both call
  [the inventory layout](../scripts/menu/paint/inventory_layout.sym).
  Controllers and painters use `items_state::entry(row)` to read the same
  `game::items::Entry`. In battle, `supported` tells you whether the item
  has a battle effect and `quantity` gives the number held.
  An inline field screen can omit its painter without affecting battle.
- [Shops, crafting and casino tables](../apps/website/modding/src/interface.md#shops-crafting-and-casino-tables)
  accept one order per tick. Use `shop::line(row).limit` for the maximum
  quantity the player can trade. The price and basket total preserve
  all 32 unsigned bits in an `i32`. Display them with
  `std::format::unsigned_decimal(shop::line(row).price)` and
  `std::format::unsigned_decimal(shop::basket().total)`. Crafting checks the
  recipe again when the player confirms. At a casino, send `Command::Wait`
  to advance a deal or spin.
- The [title selector](../scripts/menu/title.sym) animates the highlight
  and requests a destination with `title::launch`. Returning from `run` or
  holding Menu and Cancel for 120 ticks restarts the installed selector
  with fresh locals and neutral input. The title clock continues.

### Opening and closing screens

A new screen can call `page::begin()` to separate updates from layout,
or it can handle input and drawing in one pass. In a two-pass controller,
change the party and submit orders only in the update. The host can run
layout more than once, including while input is blocked. Both styles
receive one repeat sample per tick. Field controllers can use party
services in either style. In combat, submit at most one gameplay edit
in the update pass so a failed layout can discard it.
Holding a direction fires once on
press and then every fourth tick after a 30-tick delay.
Use `ui::action()` for the prioritized action including repeats. For a
specific button, `ui::button(action).pressed` reports a new press and
`ui::button(action).held` reports whether it is down.

Each parent has `ui::context().links` commands. For each zero-based index,
`let link = ui::link(index);` gives you the screen asset, its localized
`label` and the `enabled`, `pick_character` and `overlay` flags. Compare `link.screen`
with a plain or typed screen asset using `==` or `!=`. For example,
`link.screen == menu::screens::Equip` identifies Equip regardless of
its position or translated caption. Use the typed asset for the call.
`ui::activate(index)` opens a child when the controller yields.
If the command is disabled or the selected wearer cannot equip items,
the caller stays open and the error cue plays.

To wait for a result, pass a screen asset to `ui::push`.
The caller keeps its locals while the child runs. When the child closes,
the caller's last complete frame stays visible until it resumes drawing.
For a plain child, `await ui::push(link.screen)` returns the integer set
by the child with `ui::set_result`, or zero by default. For a
[stock editor](#calling-a-stock-editor), import its typed screen asset
and pass a request to receive a typed result.

For example, the [journal chooser](../mods/journal/menus/journal/screen.jsonc)
occupies order 50 on Main. A [patch](../mods/journal/menus/synopsis/screen.patch.sym)
moves the stock Synopsis link to `menus/journal` at order 50, followed by
[Sidequests](../mods/journal/menus/journal/sidequests/screen.jsonc) at 55.
The [chooser controller](../mods/journal/scripts/journal/index.sym) draws
both captions by passing `ui::link(index).label` to `pixels::label`. It uses `ui::activate` for both the
typed Synopsis editor and the plain Sidequests screen. Closing either
returns to the same row in the chooser.

Main opens the character picker with `navigation::show(Character)`.
Both controllers use `navigation::request(index)` for Main's commands.
A rejected choice leaves the picker open. For an accepted choice,
check `ui::route().pending`. If true, call `navigation::enter()` when
the outgoing slide finishes. Otherwise the child opens on yield.
The [System entry](../menus/system/screen.jsonc) sets `"overlay": true`,
so Main enters it immediately. The System controller uses
`navigation::open_system(screen)` to request Save, Load or Customize.
Commands that share the same controller or gameplay access keep separate
positions in the grid.

The screen document's `access` field controls how child calls work.

- Omit it or use `"script"` to compose the gameplay operations available
  in this scene. A custom battle link can use the permitted editors'
  services, but only the strip can submit a command.
- Set `"equip"`, `"tech"`, `"unison"`, `"strategy"`, `"status"`,
  `"ex_skills"`, `"cooking"`, `"items"`, `"synopsis"` or `"system"` to
  request that field entry's setup and checks. All screens using this
  access require the [editor contract](#calling-a-stock-editor). A battle link cannot
  acquire field access. When a subview closes, the calling VM resumes.
  For example, closing Titles restores the exact Status controller that
  opened it, including a replacement under a different key.
- `"scene"` reserves entry for the owning scene or a validated operation.
  In the field, open System to reach Save, Load and Customize. Entering
  Save still checks the save point. Pushing those keys directly fails
  before their controllers start.

Call `page::leave()` in a plain controller's update to return to the caller.
A directly opened editor closes when it has no caller. A subview opened
with `navigation::show` can use `navigation::back(Return::Resume)` to
resume its caller or `Return::Reopen` to replay the opening slide.
[Titles](../scripts/menu/titles.sym) uses `Return::ForwardInput` to let
Status handle the current tick's input.
`ui::route().entering` marks the opening layout. Main uses
`ui::route().return_index` to restore the command when the index is
nonnegative.

Hold Menu and Cancel together for 120 menu ticks to leave an unresponsive
script once pending work has finished. The host checks stack depth, instruction
count, geometry and text budgets. A failed VM update restores the party and
gameplay RNG from before that update.

Gameplay operations are scoped to the owning scene. A field menu can inspect
a checkpoint, preview and change equipment, use items and reorder formation.
For example, [Items](../scripts/menu/items.sym) calls
`items::apply(item.id, slot)` with a formation index and receives a cue.
Shops, crafting, casino and battle expose views and accept scoped requests.
Battle editors borrow the roster of present actors for each tick. Equipment
changes stay in a draft until the editor closes. Tech and Unison submit
their edits to combat only after the script yields a valid frame. A mod
can use the same two-dimensional draw commands in either scene. Party
panels and custom 3D viewports belong to the field menu.

The [battle strip](../scripts/menu/battle.sym) lists incoming links to
`menus/battle` below the six stock commands. Press Down to enter the list.
Up from the first row or Cancel returns to the strip. The battle root can
open a child screen when `battle::sample().page == MenuPage::Strip`.
Editors can open their own script children. Only the root task submits
combat commands. See [adding a battle command](../apps/website/modding/src/interface.md#add-a-battle-command).

Save and Load open the same [file browser](../scripts/menu/file_browser.sym).
The controller and [painter](../scripts/menu/paint/file_browser.sym) share
the selected row (`slots_state::row`) and first visible row
(`slots_state::first`). Both are zero-based. Use `file_list::number(row)` for
the displayed slot number and `file_list::rows()` for the page size.
Declare the visible range with `slots::preview(first, rows)` during layout.
Rows with `Status::Loading` are occupied. Their previews load in the
background while the controller continues accepting navigation.
See [Draw a save preview](../apps/website/modding/src/interface.md#draw-a-save-preview)
for the screenshot, location, synopsis title and saved party.

When Yes is selected, the script calls `slots::prepare(row)`. A later
Confirm can call `slots::submit(row)` for that same file. Selecting No or
cancelling calls `slots::withdraw()`. Editing the prompt or remembered
cursor cannot authorize a save. While a directory read, save or load is
pending, the browser must yield with `await ui::next_tick()`. Returning
or navigating away during that operation fails the controller.

Field and overworld landmark tasks can read a choice from a plain screen
with script access using `await ui::open(screen)`. They can also pass a
request to a typed screen or public editor. Saving stays disabled during
the event. A fault or forced close retires the waiting task tree without
returning a choice, even with tolerant diagnostics.
Menus opened by an imported scenario selector return zero and obey its
save restrictions.

### Calling a stock editor

[The screen library](../scripts/menu/screens.sym) exports `Tech`, `Unison`,
`Strategy`, `Items`, `Status`, `Cooking`, `ExSkills`, `Equip`, `Synopsis` and
`System` as `ui::Screen<Request, Result>` assets. All ten use
[the same enums](../scripts/menu/editor.sym). A menu can open Equip
for one member and update its own cursor from the reply.

```text
use game::ui;
use menu::editor::Request;
use menu::editor::Result;
use menu::screens::Equip;

task edit_gear(position: i32) -> i32 {
    let reply = await ui::push(Equip, Request::Member(position));
    match reply {
        Result::Closed(last) => { return last; },
        Result::Unavailable => { return position; },
    }
}
```

In a field event or overworld landmark task, use
`await ui::open(Equip, Request::Member(position))`. The position is a
zero-based slot in the current formation. An invalid position, a reserve
slot for Unison or a failed service check returns `Result::Unavailable`.
On normal close, the game restores the calling menu's selected character.
`Result::Closed(last)` reports the editor's final position, so the caller
can decide whether to follow it. See the [complete picker](../apps/website/modding/src/interface.md#open-a-stock-editor-from-a-picker).

Use `Request::Current` for the editor's ordinary starting selection.
Automatic links, including Main's character picker, supply this request
for you. Keep `pub task run(request: Request) -> Result` and the
[matching access](../apps/website/modding/src/language-reference.md#stock-editor-requests)
when replacing a stock editor. A second command can use the same
controller and access under a different key.

`game::cooking::selected()` returns the saved chef's formation slot, the
selected recipe row and the recipe count. A chef outside the formation or
a missing recipe has index `-1`. Reading the selection leaves the party
unchanged. The stock Cooking screen selects the first member on its first
update if the saved chef is absent.

A replacement battle strip can await Tech, Strategy, Equip or Unison
with the same call. The slot is relative to that editor's battle roster.
Only the strip can open a battle editor. A disabled command, missing
member or nested editor request returns `Unavailable`. A cast that moves
combat to target selection or a failed editor can interrupt a pending
call. In that case the strip restarts with fresh instance state and
receives no reply. A normal close resumes the suspended strip.

### Typed submenus

The [Sidequests controller](../mods/journal/scripts/journal/sidequests.sym)
asks the [pin screen](../mods/journal/scripts/journal/pin.sym) to confirm
a change for one quest. Both import `PinRequest` and `PinResult` from the
[same library](../mods/journal/scripts/journal/quests.sym). The screen's
public interface is its entry task, `pub task run(request: PinRequest) -> PinResult`.
Its [screen document](../mods/journal/menus/journal/pin/screen.jsonc)
names the module and omits `entries`. Typed screens with script access
need an explicit caller to supply the request.

The shared library exports the screen with its request and reply types.

```text
pub asset Pin: ui::Screen<PinRequest, PinResult> = "menus/journal/pin";
```

In a menu, `let result = await ui::push(Pin, request);` suspends the
parent with its cursor and local variables intact. In an event task use
`let result = await ui::open(Pin, request);`. The controller returns
`PinResult::Changed(value)` on Confirm and `PinResult::Cancelled` on
Cancel. Both are ordinary `return` values. Only the caller changes
the session's pins. A replacement screen can change how it asks the
question while preserving this interface.

Use numbers, booleans, ticks, records, enums, options and fixed arrays
for data that crosses the call. Keep messages, strings, assets and handles
local to each program. The pin screen receives a `QuestId` and looks up
its own translated title. See [calling a typed submenu](../apps/website/modding/src/interface.md#call-a-typed-submenu)
for a walkthrough.

## Tech shortcuts

[Tech](../scripts/menu/tech.sym) uses the GameCube shortcut editor. Manual
and Semi-Auto characters have a neutral slot, up, down, a shared horizontal
slot, and two assists. Confirm a slot and then confirm the desired arte.
For an assist, select the caster first. Use Alternate to clear a slot.
For Auto characters, the two-column list supports AI toggles and casts.
[The paint script](../scripts/menu/paint/tech.sym) positions the character,
shortcuts, arte rows and description. Both editors use
[`tech_layout.sym`](../scripts/menu/tech_layout.sym) for targeting and
confirmation prompts.

To change navigation, edit [the shared editor](../scripts/menu/tech_editor.sym).
`tech_editor::position(row, first)` moves the selection and window together.
The controller sets `tech_state::columns` from the caster's control mode in
`tech::roster(caster).mode`. To start on an assigned arte, look up
`tech::assignment(owner, slot).row`. A value of `-1` means there is no
matching row, so Tech starts at row zero. On Confirm, the controller gets the
arte from `tech::arte(caster, row)` and requests the assignment with
`tech::shortcut(owner, slot, caster, arte.id)`.

`tech::roster(owner).shortcut_count` reports how many slots can be edited.
Manual and Semi-Auto owners have six. Auto owners without a connected
controller have four directional slots. Other owners have none.
Unison selection is independent and uses `unison::assign`.

These rows edit entries in the same `arte_bindings` list as recorded
combos. The first four use Tech alone or with a movement direction. The
last two use Camera Up and Camera Down and carry the caster's character
key. These controls follow the player's keymap. Each player can use the
same six controls independently.

The [Arte Bindings mod](../mods/arte-bindings) replaces the
[controller](../mods/arte-bindings/scripts/menu/tech.sym) and
[paint script](../mods/arte-bindings/scripts/menu/paint/tech.sym)
named by the stock [Tech screen](../menus/tech/screen.jsonc) to enable
the combo recorder. Both kinds of chord work in battle with either editor.
In the recorder's field list, hold Camera Left and press Confirm to open
the forget prompt. The longest matching chord wins a conflict. For equal
lengths, an explicit recording takes priority over a standard control.

For a custom recorder, choose two positions in the current Tech roster.
`owner` is the character whose controls you edit and `caster` is the
character who performs the arte. Pass the same position for a personal
binding. Different owners can reuse the same button. A player-controlled
owner can command an active Auto teammate. Releasing Menu alone cancels
a recording without changing the saved chord.

- Use `tech::arte(caster, row).id` for the arte handle. Query
  `tech::binding(owner, caster, id)` for `Empty`, `Valid` or `Conflict`.
  Draw an existing chord with `paint::BindingSource::Arte(owner, caster, id)`.
- Start capture with `tech::edit(caster, id, tech::Operation::Record(owner))`.
  `paint::BindingSource::ArteCapture` shows the current inputs during
  capture and the proposed chord during replacement.
- Match `tech::recording()` on `Recording::Idle`, `Capturing`, `Recorded`,
  `Rejected(reason)` or `Conflict(member, arte)`. Show the rejection text
  or the previous caster and arte for a conflict. Call `tech::finish_binding(true)`
  only after confirmation.
  Use `tech::finish_binding(false)` to decline or dismiss the result.
- Clear only this command with
  `tech::edit(caster, id, tech::Operation::ClearBinding(owner))`.

Save version 33 groups each character's artes, bindings, use counts and EX
skills under `training`. Dolls keep a separate training record that travels
with the item. Each record and inactive loadout requires an `arte_bindings`
list, even with the standard editor. Unison keeps its own choice.

## Regression checks

Set `RESONANCE_TEST_ASSETS` to an unmodified Steam import from the same
build. The [replay tests](../crates/game/tests/menus/menu_equivalence.rs) compare
cues, intermediate state and changes to saved progress against per-screen
digests. The [snapshot](../crates/game/tests/menus/menu_equivalence/state.rs)
captures script memory, published layout defaults, returned child screens,
gameplay selections and editor drafts directly. Both the synthetic and
installed replays matched the original Rust controller digests on the same
ticks used for these captures. Save and Load use a new layout
and input sequence, so their tests compare the bundled and installed
scripts directly. The [file browser tests](../crates/game/src/menu/script/slots.rs)
check paging, shared selection and confirmation separately.

The [presentation replay](../crates/presentation/src/field_ui_menu/script_equivalence.rs)
compares preview requests and CPU draw batches outside the new file browser against
[recorded frames](../crates/presentation/src/field_ui_menu/fixtures/menu-native-draw.sha256).
The [save probe](../crates/presentation/src/saves/menu_probe.rs) writes a
numbered file, checks its screenshot and reloads the scene.
The [battle replay](../crates/game/src/battle/results/menu_trace_tests.rs)
checks each tick against a visit recorded before the command strip and
editors shared an instance. It opens all four editors, changes Tech and
Strategy settings, selects an item user and targets an enemy. It then
checks when the battle resumes and consumes the item. The
[recovery tests](../crates/game/src/battle/results/menu_failure_tests.rs)
also exercise broken and immediately returning editors. Both suites run
without imported assets.

```sh
cargo test -p resonance-game --test menus -- --include-ignored menu_equivalence::
cargo test -p resonance-game --test menus -- --include-ignored shops::
cargo test -p resonance-game --lib menu::script
cargo test -p resonance-game --lib stock_battle_menu_replay
cargo test -p resonance-game --lib menu_failure_tests
cargo test -p resonance-presentation --lib stock_menu_scripts_match_native_draw_batches -- --ignored
cargo test -p resonance-presentation --lib title_menu_scripts_drive_load_and_customize -- --ignored
cargo test -p resonance-presentation --lib stock_services_keep_their_draws_and_can_be_overlaid_or_replaced -- --ignored
cargo test -p resonance-presentation --lib scripted_customize_positions_cursors_for_editors_and_popups -- --ignored
cargo test -p resonance-presentation --lib stock_battle_command_paint_draws_all_emblems -- --ignored
cargo test -p resonance-presentation --lib battle_inventory_matches_stock_when_field_items_has_no_paint_task -- --ignored
cargo test -p resonance-presentation --lib battle_menu_script_replaces_the_strip_and_reports_errors_once -- --ignored
```

Run the two-mod integration tests against the same library. The second
command requires a GPU. Set `RESONANCE_MENU_CAPTURE_DIR` to retain the
offscreen renders.

```sh
cargo test -p resonance-game --test menus -- --include-ignored menu_mods::
cargo test -p resonance-presentation --lib animated_party_and_event_journal_share_a_live_field_menu -- --ignored --test-threads=1
```

To record a 15-second demonstration of the active party, reserves and
formation controls at 1920 × 1080, choose a new output file. The raw
capture needs about 7.5 GB. Each frame advances one menu tick.

```sh
RESONANCE_MENU_VIDEO=party.bgra cargo test -p resonance-presentation --lib animated_party_1080p60 -- --ignored --test-threads=1
ffmpeg -f rawvideo -pixel_format bgra -video_size 1920x1080 -framerate 60 -i party.bgra \
  -an -c:v libx264 -crf 16 -pix_fmt yuv420p -movflags +faststart party.mp4
```
