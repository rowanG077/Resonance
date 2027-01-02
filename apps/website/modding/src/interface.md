# Menus, fonts and textures

Use a menu script to change controls or draw a screen. To try an artwork
change without loading a save, [move the title logo](#move-the-title-logo).

To find a screen, list the installed definitions and inspect one by its
document path. For example, try Main.

```sh
./resonance --no-default-mods assets list menus/
./resonance --no-default-mods --check-mods menus/main/screen.jsonc
```

The Steam importer groups these definitions in
[`menus.collection.jsonc`](resources.md#group-definitions-in-a-collection).
Follow `module` to `scripts/menu/main.sym` for controls and `paint` to
`scripts/menu/paint/main.sym` for [layout](#edit-a-paint-script).
The scripts are separate files. To add a command without replacing Main,
try the [two-page Notes screen](language-reference.md#menu-screens).
It handles input and draws windows, text and an image in a single script.

## Open a stock editor from a picker

The `menu::screens` library exports `Equip`, `Tech`, `Unison`, `Strategy`,
`Items`, `Status`, `Cooking`, `ExSkills`, `Synopsis` and `System`. Each takes
a `menu::editor::Request` and returns a `menu::editor::Result`. You can
call any of them from a menu, a field event or an overworld landmark
task. The game checks availability each time.

Try a picker that remembers the last wearer you viewed in Equip. Run
`./resonance mod init workshop/wearer` to create the required
[manifest and README](first-mod.md#start-a-mod). Save this document
as `workshop/wearer/menus/wearer/screen.jsonc`.

```json
{
  "module": "wearer",
  "entries": {
    "menus/main": { "label": "Wearer", "order": 75 }
  }
}
```

Save the controller as `workshop/wearer/scripts/wearer.sym`.

```text
script menu;
use game::party;
use game::text;
use game::ui;
use game::ui::Action;
use menu::common;
use menu::editor::Request;
use menu::editor::Result;
use menu::pixels;
use menu::screens::Equip;

message wearer(who: text::Character) = "Equip {who}";

pub task run() {
    let mut position = ui::context().character;
    while true {
        let count = party::summary().members;
        if count == 0 { return; }
        let action = ui::action();
        if action == Action::Cancel { return; }
        position = common::wrap(position, count, common::delta(action));
        if action == Action::Confirm {
            let reply = await ui::push(Equip, Request::Member(position));
            match reply {
                Result::Closed(last) => { position = last; },
                Result::Unavailable => { ui::cue(4); },
            }
        }
        let who = party::formation_at(position);
        pixels::frame(80, 160, 480, 112);
        pixels::message(wearer(text::character(who)), 104, 180, 24, 9);
        pixels::message("Up/Down to pick, Confirm to open", 104, 220, 24, 9);
        await ui::next_tick();
    }
}
```

Check the installed scripts together and try the picker.

```sh
./resonance --no-default-mods --mod workshop/wearer --check-mods
./resonance --no-default-mods --mod workshop/wearer --save-directory local/modding-player
```

Choose **Wearer** on Main. Press Up or Down to change members, then
Confirm. Switch wearers inside Equip and close it. The game restores the
caller's `ui::context().character`, so the picker uses `Result::Closed(last)` to
follow the final selection. If Equip rejects a wearer, the error cue
plays and the picker stays on that row.

`Request::Member(position)` takes a zero-based slot in the current
formation. Missing slots, reserve slots for Unison and other failed
entry checks return `Result::Unavailable`. Use `Request::Current` for the
editor's usual starting selection. From a field or landmark task use
`await ui::open(Equip, Request::Current)` with the same imports for
`ui`, `Equip` and `Request`. See the [editor reference](language-reference.md#stock-editor-requests)
for the rules on automatic entries and replacements.

## Group commands under one menu entry

The [Sidequests mod](https://github.com/rowanG077/Resonance/tree/main/mods/journal)
keeps **Synopsis** in its usual place on Main. The command now opens a
chooser with **Synopsis** and **Sidequests**. The chooser starts on the
first enabled row, so players can open Sidequests even before they have
a synopsis record.

The plain screen at `menus/journal/screen.jsonc` takes order 50 on Main.
`menus/synopsis/screen.patch.sym` moves the stock Synopsis entry from
`menus/main` to `menus/journal`, keeping its order and translated caption.
Sidequests names the same parent with order 55. The `journal::index`
controller passes `ui::link(index).label` to `pixels::label` to draw
each row and calls `ui::activate(index)` to open it. This works for both
the stock typed editor and the plain Sidequests screen. The chooser
keeps its selection while either is open.

## Call a typed submenu

Pressing Start on a quest in **Sidequests** opens a confirmation screen.
The parent passes the quest ID and its current pin setting. The child
returns the player's decision. Only the parent stores the change.

Put the types in a library that both screens import. These are the
declarations in `scripts/journal/quests.sym`.

```text
script library;
use game::ui;
pub enum QuestId { SwordDancer, Luin, GlassChoir }
pub struct PinRequest { quest: QuestId, pinned: bool }
pub enum PinResult { Cancelled, Changed(bool) }
pub asset Pin: ui::Screen<PinRequest, PinResult> = "menus/journal/pin";
```

The screen document at `menus/journal/pin/screen.jsonc` selects the controller
and the same background painter as the quest list.

```json
{ "module": "journal::pin", "paint": "journal::paint::background" }
```

Omit `entries` on a typed screen with
script access. A regular command such as **Sidequests** receives no arguments
and can build the request from the player's selection.

The child declares its public interface on `run`. Here is a shorter
version of `scripts/journal/pin.sym`. The full mod uses `request.quest`
to display the localized quest title too.

```text
script menu;
use game::page;
use game::ui;
use game::ui::Action;
use journal::quests::PinRequest;
use journal::quests::PinResult;
use menu::pixels;

pub task run(request: PinRequest) -> PinResult {
    while true {
        let action = ui::action();
        if action == Action::Cancel { break; }
        if action == Action::Confirm {
            return PinResult::Changed(!request.pinned);
        }
        page::paint();
        pixels::frame(100, 160, 440, 104);
        if request.pinned {
            pixels::message("Remove this pin?", 128, 196, 24, 9);
        } else {
            pixels::message("Pin this quest?", 128, 196, 24, 9);
        }
        await ui::next_tick();
    }
    return PinResult::Cancelled;
}
```

Import the public `Pin` asset in the calling menu. Its declaration ties the
screen key to its request and reply types, so callers across mods can use
the same contract without repeating the path. This task keeps the previous
value if the player cancels.

```text
use game::ui;
use journal::quests::QuestId;
use journal::quests::PinRequest;
use journal::quests::PinResult;
use journal::quests::Pin;

task ask_to_pin(id: QuestId, pinned: bool) -> bool {
    let request = PinRequest { quest: id, pinned: pinned };
    let answer = await ui::push(Pin, request);
    match answer {
        PinResult::Changed(value) => { return value; },
        PinResult::Cancelled => { return pinned; },
    }
}
```

An awaiting parent keeps its locals and resumes on the next tick after the
child returns. Until the parent finishes drawing again, the renderer shows
its last completed frame.
From a [field task](language-reference.md#running-authored-field-entries)
or an overworld landmark task, use `await ui::open(Pin, request)` with the
same asset and types. For a custom request such as `PinRequest`, omit
`access` on the screen document or set it to `"script"`.

A typed screen must return a value on every normal exit, including when
the player presses Cancel. A script fault or an emergency close cancels the
waiting event task without delivering a choice.
`ui::set_result` belongs to [plain screens with integer results](language-reference.md#return-a-choice-to-another-screen-or-a-field).

Use `bool`, `i32`, `f32`, `Ticks`, records, enums with or without payloads,
fixed arrays or `Option` values built from these types. Strings, messages,
asset references and handles stay in their own program. An enum such as
`QuestId` lets the receiving screen choose its own text and artwork.
Import the same public types across mods. Two records with matching
fields but different qualified names are different types.

A request can occupy 1 to 63 scalar slots and a reply can occupy 1 to
1,024. Add the field widths for a record. An enum uses one slot for its
tag plus enough space for its largest payload. In this example both
`PinRequest` and `PinResult` take two slots.

Use `resonance-script check --host menu` when the script root contains
all the imports. Use `resonance --check-mods` with both mods enabled to
check the caller against the installed scripts and screen replacements.

## Add a battle command

A mod can add its own screen below the six stock commands. Run
`./resonance mod init workshop/hints` and save this document as
`workshop/hints/menus/hints/screen.jsonc`.

```json
{
  "module": "hints",
  "entries": {
    "menus/battle": { "label": "Hints", "order": 10 }
  }
}
```

Save the controller as `workshop/hints/scripts/hints.sym`.

```text
script menu;
use game::page;
use game::ui;
use game::ui::Action;
use menu::pixels;

pub task run() {
    while true {
        if page::begin() {
            if ui::action() == Action::Cancel {
                page::leave();
            }
        } else {
            pixels::frame(90, 150, 460, 92);
            pixels::message("Use Tech to change shortcuts.", 110, 178, 24, 9);
        }
        await ui::next_tick();
    }
}
```

Start the game with Hints as the only enabled mod.

```sh
./resonance --no-default-mods --mod workshop/hints --save-directory local/modding-player
```

Open the battle menu, press Down, then Confirm to open Hints. Cancel
returns to the list. Up from the first row or Cancel returns to the strip.
The list appears only when there are entries. The controller orders them
by `order` and breaks ties by screen key. Children may read battle data.
The root controller owns combat decisions.

The stock strip opens Tech, Strategy, Equip and Unison with
`menu::editor::Request::Current`. A replacement strip can instead await
`ui::push(Equip, Request::Member(1))` using the [picker imports](#open-a-stock-editor-from-a-picker).
The requested slot belongs to the editor's battle roster. Tech accepts
only actors present in the encounter, even when a shortcut names a
reserve member. A disabled command or missing slot returns
`Result::Unavailable`. An accepted call
gives the editor control of drawing and input until it closes. A linked
child cannot start another battle editor while it holds the battle roster.

To share a screen with the field, add an entry for `menus/main` in the
same document. A linked screen can use one paint script in both places.
In battle the controller and painter read the same roster. Check
`ui::capabilities()` in the controller and share the available choices
with the painter. When Tech is enabled, both programs can use
`tech::roster(0)` and `party::equipment(party::Actor::BattleActor(0))`.
For example, `paint::frame` draws a window in either scene and
`view::frame().battle` reports whether combat is active. The command strip's
own artwork and queries stay on its dedicated painter.

## Replace the battle command strip

Run `./resonance mod init workshop/commands`, then save
[battle.sym](examples/battle-menu/scripts/menu/battle.sym) as
`workshop/commands/scripts/menu/battle.sym`. The built-in
`menus/battle/screen.jsonc` already points to that module. This example
shows the selected command in a small window. Choosing Strategy or Items
still opens the usual page.

```text
{{#include examples/battle-menu/scripts/menu/battle.sym}}
```

```sh
./resonance --no-default-mods --mod workshop/commands --check-mods
./resonance --no-default-mods --mod workshop/commands --save-directory local/modding-player
```

This short replacement shows only the six stock commands. To keep links
such as **Hints**, keep the list handling in `scripts/menu/battle.sym`.
It reads `ui::context().links` for the count, checks `ui::link(row).enabled`
and calls `ui::activate(row)` on Confirm. To restyle this list while
keeping its controls, replace `scripts/menu/battle_links.sym` alone.

The first frame has neutral input. `battle_controls::open()` initializes
the cursor trail and inventory slide. The controller chooses the command
with `battle_controls::command()`. The battle supplies the active page
and the enabled command mask in `battle::sample().page` and
`battle::sample().enabled`. Each bit represents a command in strip order.

The example draws its own window on the strip. On other pages,
`page::paint()` selects the usual drawing program named by the battle
screen. In `scripts/menu/paint/battle.sym`, `view::battle_commands()`
provides the active `MenuPage`, an `enabled` bit mask in command order
and formation timing. The formation banner can remain visible after
the menu closes. A negative `formation_age` means there is no banner.

The painter reads `view::battle_art()` once for the command names,
colors and motion settings. It reads sprite rectangles from `view::battle_atlas()`
and draws them with `paint::texture(Texture::Atlas(cell, color), x, y, w, h)`.
Each cell contains the source left, top, width and height in pixels. The script uses `art.names[battle_state::selected]` for the caption. When
`escape_requested` is true, the Escape caption becomes `art.cancel_escape`.
After each `await ui::next_tick()`,
`battle_controls::update(ui::action())` reads the opening player's controls,
including simultaneous button presses and stick repeats.

The battle painter also draws the inventory. It checks
`view::frame().inventory_layer` and calls `inventory_layout::draw()` on
that layer. Both field and battle use the same layout by default. You
can replace the field Items screen without changing battle inventory.

On the inventory page, both the controller and painter can call
`items::entry(0, false, row)` to read the same list. Battle ignores the
field category and transformation arguments. The stock helper
`items_state::entry(row)` works in both menus. Use `entry.quantity` for
the number held, `entry.count` for the number of rows and
`items::info(entry.id).name` for the name of a valid item. Item handles
start at `1`. A missing row, empty equipment slot or absent replacement
has ID `0`. Check `id > 0` before calling `items::info(id)`.

To change the controls, open `scripts/menu/battle_controls.sym`. It can
submit one decision per update. Battle checks the request when the script
yields. Skip the decision to handle a tick of animation. Returning from
the root task closes the battle menu.

| Page | What the controller sends |
| --- | --- |
| Command strip | Call `battle::submit(battle::Order::Strip(command, request, cancel, change_character, control_mode, formation))`. Use `Request::Stay` while browsing and `Request::Open` to confirm a command other than Items. For Items, request `User` or `Inventory` first. |
| User | Send a party slot with `battle::submit(battle::Order::Items(Request::Inventory, slot))` to browse items next. Use `Request::Target` if you already chose an item. |
| Inventory | Check `items_state::entry(row).supported`, keep the item's `id` through the closing slide, then call `battle::submit(battle::Order::Items(Request::Target, id))` if you already chose a user. Otherwise send `Request::User`. |
| Ally or Lens target | Send `battle::submit(battle::Order::Items(Request::Stay, target))` to move or `battle::submit(battle::Order::Items(Request::Commit, target))` to confirm. Use a party slot for an ally and an enemy ID for Lens. |
| Tech target | Call `battle::submit(battle::Order::Target(id, confirm, cancel))` with an eligible enemy ID. |
| Tech, Strategy, Equipment or Unison | Forward the action to the shared editor with `battle::submit(battle::Order::Submenu(action))`. |

Slots and rows start at 0 and end at `battle::sample().count - 1`.
For enemies, `battle::sample().target` gives the current ID.
`battle::enemy(row)` lists eligible IDs in screen order for Tech and
actor order for Lens. Send −1 when the enemy list is empty.

### Choose an item before its user

In `scripts/menu/battle_controls.sym`, change `first_picker()` to
return `Request::Inventory`. The same controller now opens the inventory
first. Its `after_picker` function requests the other choice, then calls
for a target. Combat opens the ally or enemy picker when needed and
queues party-wide effects immediately. A request missing either choice
cannot queue an item. Combat checks stock, cooldown, user and target
again before queuing. The item leaves inventory on release.

Use `battle::submit(battle::Order::Items(Request::Strip, -1))` to abandon the selection.
From the target picker, pass −1 with `Request::Inventory` to change the
item or `Request::User` to change its user. The other choice stays
selected.

## Shops, crafting and casino tables

Override `scripts/menu/shop.sym`, `scripts/menu/crafting.sym` or
`scripts/menu/casino.sym` to change the corresponding field service.
Each controller handles its own selection, prompts, cues and animation.
Use a [shared declaration](#share-values-with-a-paint-script) to show
the selected row in the paint script.

The service owns the basket, inventory or wager. The root screen and its
children share a limit of one order per tick. You can send an order
before `ui::push` or before returning from a child. The service validates
and applies the order when the tick succeeds. It ignores orders on the
root screen's opening frame and on the tick that closes the root.
The paint script sees the result on redraw and the controller can read it
on its next tick.

| Service | Read the current state | Submit one order |
| --- | --- | --- |
| Shop | `shop::line(row)` gives the item ID, quantity, limit and price. `shop::basket()` gives the current trade and totals. | `shop::browse(selling, category)`, `shop::set_quantity(row, quantity)`, `shop::checkout(category)` or `shop::equipment()` |
| Crafting | `crafting::recipe(row)` gives the result item ID, ingredient count and exchange `status`. | `crafting::craft(row)` checks again and queues the exchange if ready. |
| Casino | `casino::view()` | `casino::submit(command, value)` |

The shop and crafting scripts advance their slides with `common::slide`.
Crafting uses the result of each check to choose a prompt. The possible
results are `Ready`, `MissingMaterials` and `InventoryFull`. At a casino, send
`Command::Wait` to advance a deal or spin without making a choice.
Skip the order to pause the table while your script handles a prompt.

To highlight the basket total, copy `scripts/menu/paint/shop.sym` into
your mod at the same path. In `money`, add this line inside the
`if show_total` block just before the label and price.

```text
layout::highlight(210, 298, 200, 24, 127);
```

The highlight moves with the price panel during the slide. To highlight
only a nonempty basket, wrap the call in `if !basket.empty` with braces.

`shop::line(i).price` and `shop::basket().total` carry all 32 bits of an
unsigned value in an `i32`. Values above 2,147,483,647 look negative in
signed arithmetic. Import `std::format` and use
`format::unsigned_decimal(basket.total)` and
`format::unsigned_decimal(line.price)` to display the exact amounts.
Clamp the quantity to `0` through `line.limit`, which accounts for affordability.

| Call | What the script can read |
| --- | --- |
| `service::summary()` | The `kind` is `Shop`, `Crafting`, `Blackjack` or `Slots`. Shops and crafting also supply the vendor's `name` and row `count`. Check the row against the count first. |
| `service::directions()` | The controller reads direction and page inputs with service repeat timing, plus the Skit button press. |
| `shop::line(i)` | Read `item`, `quantity`, `limit` and the discounted unit `price`. |
| `game::items::info(id)` | Read the localized `name` and `icon`. Use `shop::line(i).item` or `crafting::recipe(i).result` for the ID. |
| `shop::basket()` | Read `selling`, `empty`, party size (`members`), basket `total` and available `gald`. |
| `casino::view()` | Read `chips`, `bet` and `payout` in chips. For slots, `stake` counts active lines. |
| `casino::blackjack()` | `hands[0]`, `hands[1]` and `hands[2]` hold the player, split and dealer hands. The `round` field has the active hand, deal timing and outcome. Each hand has a `score` and up to seven cards. Read `hand.cards[i]` for `0 <= i < hand.count`. |
| `casino::slots()` | Each of the three `reels` has an `offset` and four `symbols` starting with the symbol entering from above. Each of the five `paylines` has a `win` in chips and one row per reel in `rows`. The `active` line is −1 when no line is paying out. |

Closing a service releases the field event with zero. Leaving
a shop discards an unconfirmed basket. Leaving the casino returns a bet
that hasn't been played. If a script returns during a hand or spin,
the same casino program restarts with neutral input and the wager still
in play. Read `casino::view().phase` so the player can finish the round.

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

The [title paint script](language-reference.md#replace-the-opening-title-menu)
draws the artwork in list order, centered horizontally. The title document
also selects the day and night fields, music, menu cues and optional
[second opening](movies.md#supply-an-opening-movie).

## Give the selected title command a steady glow

Run `./resonance mod init workshop/steady`, then save
[title.sym](examples/steady-title/scripts/menu/paint/title.sym) as
`workshop/steady/scripts/menu/paint/title.sym`. The installed
`menus/title/screen.jsonc` already names this program in `paint`.
Leave the controller in place to keep the reveal timing and controls.

```text
{{#include examples/steady-title/scripts/menu/paint/title.sym}}
```

Each slot uses variant 0 for normal artwork and 1 for the selected command.
Use the same index in `art.images` and `art.sizes` to get the matching dimensions.
The glow follows the screen opacity during the fade. After that it
stays at 0.4. The title image call takes the center
of the rectangle, so the script adds half the image height to its top.

```sh
./resonance --no-default-mods --mod workshop/steady --check-mods
./resonance --no-default-mods --mod workshop/steady --save-directory local/modding-player --skip-intro
```

Move between New Game and Load. The selected row should stay at its
original size and brightness until you move again.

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
For [Pear Gel](items.md), replace the value `"items/pear"` in the `icon`
field with this object. Use the actual path and dimensions of your image.

```json
{ "image": "ui/orchard/pear.ktx2", "size": [32,32], "rect": [0,0,32,32] }
```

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

A populated bank slot is an object with an `images` list, optional `size`
and optional `sampler`. For example, `{"images":["ui/title.ktx2"]}` uses
clamp and linear filtering. A supplied sampler defaults to repeat wrapping
on both axes and linear filtering. For example, this sampler mirrors horizontally and clamps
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
`workshop/slow-text/game/options.patch.jsonc`.

```json
{ "defaults": { "message_speed": 3 } }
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

To change how Left and Right adjust an option, edit `adjust` in
`scripts/menu/customize.sym`. It reads `let draft = customize::draft();`
and maps the row with `customize_state::option(row, draft.text_languages)`.
Copy `draft.settings` into a mutable local, change the relevant field
and pass the whole record to `customize::edit`. The stock script stops
sliders at each end, wraps choices and selects a side directly for switches.

The draft also includes switches with no stock row. A Customize controller
can change lighting without changing any other setting.

```sym
use game::customize;

fn set_lighting(on: bool) {
    let mut settings = customize::draft().settings;
    settings.switches.enhanced_lighting = on;
    customize::edit(settings);
}
```

In the painter, read `customize::draft().settings.switches.enhanced_lighting`
to highlight the selected side. **Speculative Smoothing** keeps the field
name `switches.experimental_high_fps`. Both values preview during editing.
The stock controller saves on Back and restores the opening draft on
**Cancel**. Use `customize::binding` for physical controls.

Give extra rows their own captions in the painter. The stock option IDs
are fixed, including 23 and 24 for the two language selectors. Map your
visible row to a separate ID in `scripts/menu/customize_state.sym` so it
works with any combination of language selectors.

`game/strategy.jsonc` uses the same three selectors for presets, saved
orders and companion AI. The `groups` arrays are action, skill/magic and
position in that order. Keep the choice order when changing the displayed
`text.name`, the one or two `text.description` lines or the eligible
`characters`. Omit `characters` for all party members.

| Group | Choice indices starting at zero |
| --- | --- |
| Action | Attack freely, attack close, attack far, attack same, scatter, aim high, block magic, reduce, protect friend |
| Skill/magic | Use skills freely, at once, keep reserve, retain, save, do not use, moderation, heal, support |
| Position | Move freely, frontlines, don't pursue, hold position, long-range skills, long-range magic, skills and magic |

For example, set a preset's `default` to `[1, 1, 0]` for Attack Close, At Once
and the character's own starting position. A character override of
`[null, 2, null]` selects Keep Reserve and inherits the other two choices.
Keys in `characters` and `default_positions` are character paths.
`positions` sets the six fixed lanes, each `front`, `middle` or `rear`.
Changing orders keeps the translated name in Strategy and battle quick
orders. The player's custom name survives until reset.

The `keyboard` string contains nine rows of ten characters. The nine `keys`
are the three mode captions, move right, move left, delete, confirm, cancel
and restore. Use a single space for a blank mode caption.

## Change an existing menu screen

Run `./resonance --no-default-mods --check-mods menus/equip/screen.jsonc`.
The two module names point to separate SymphoniaScript programs.
Both start with `script menu;`. The controller
exports `pub task run(request: Request) -> Result` using the types from
`menu::editor`. The painter exports `pub task run()`.

| Field | File under `scripts/` | What it controls |
| --- | --- | --- |
| `"module": "menu::equip"` | `menu/equip.sym` | Input, focus, equipment changes and transition timing |
| `"paint": "menu::paint::equip"` | `menu/paint/equip.sym` | Panel positions, labels, gauges, comparisons and cursors |

Copy only the files you want to change into your mod at the same paths.
A [source patch](scripts.md#make-your-own-diff) can edit just a few lines.
The field and battle share Equip, Tech, Strategy and Unison. Test a change
to any of these in both places.

### Edit a paint script

Make the wearer's name gold and fit it inside the highlight.
[Export](resources.md#export-an-edited-definition) the stock paint script
into a new mod.

```sh
./resonance mod init workshop/gold
./resonance --no-default-mods assets export scripts/menu/paint/equip.sym --to workshop/gold
```

Open `workshop/gold/scripts/menu/paint/equip.sym`. In `wearer`, replace the
`layout::text` line that draws the member's name with these two lines.

```text
let name = game::party::member(Actor::Formation(position)).name;
layout::fitted(name, x + 16, y, 20, 20, 112, Gold);
```

The stock script imports `game::party::Actor`. Here `position` is the
wearer's formation slot. The highlight starts at `x + 8` and spans
120 units. The name starts eight units inside it, leaving 112.
The paint script already defines `Gold` as palette index 8. Try a long
name to see the lettering narrow.

```sh
./resonance --no-default-mods --mod workshop/gold --check-mods
./resonance --no-default-mods --mod workshop/gold --save-directory local/modding-player
```

The controller calls `page::paint()` once in the layout pass to select
the screen's `paint` program for that frame. Each redraw starts a fresh
`run()` with read-only access to the view. Import `game::paint` and
return after drawing. Keep input, persistent locals, gameplay changes
and `await` in the controller. A redraw can happen more than once per tick.

- Import `menu::equip_state` to read the controller's cursor row from
  `equip_state::row`. Its [declaration](#share-values-with-a-paint-script)
  supplies the initial value.
- Both programs can read gameplay data. Equip imports `game::equip` and
  its types `Target`, `Projection` and `Operation`. Read the selected wearer
  with `equip::wearer(Target::Current)`. Its `position` identifies the
  formation slot and `slots` counts equipment slots.
- Start with `equip::item(position, slot, by_parameter, 0)`. Its `count`
  gives the list length, even for an empty list. If `count > 0`, this row
  also gives the first item's `id` and `quantity`. Pass `true` for parameter
  order or `false` for alphabetical order. Draw the item sprite only if
  `game::items::info(id).icon` is nonnegative.
- Compare `equip::stats(position, Projection::Current)` with
  `equip::stats(position, Projection::Preview(slot, Operation::Wear(id)))`.
  Use `Operation::Remove` to preview an empty slot. Only the controller
  can apply an edit.
- In battle, `Current` and `party::equipment(Actor::BattleActor(i))` use the
  committed loadout until the editor closes. When `wearer.changed` is true,
  `equip::stats(position, Projection::Draft)` shows the pending loadout.
  `Preview` applies one more change to that draft. Field edits take effect
  immediately, so `Draft` and `Current` agree.
- In the painter, import `game::view` for scene data. For example,
  `view::frame()` gives the tick, opacity, fades and viewport edges.
- Both programs can import `menu::captions` and `game::view` to resolve
  stock labels with `view::label(captions::Save)`. The caption in
  `view::label(captions::Hp)` supplies “HP” as a fallback.

The stock painters use `menu::layout` for text fitting, windows and
control hints on an integer grid. For example,
`layout::hint(Button::Confirm, label, x, y, right, false)` shows the
player's binding beside a label. Import `game::paint::Button` and pass
`true` for the default binding. To preserve colors and button icons in
a `game::paint::RichText` value, use
`layout::rich(view::item_text(id).details, x, y)` during the same redraw.
Other painters select their text with `view::rich_text`. For example,
`scripts/menu/paint/manual.sym` draws a paragraph like this.

```text
let source = view::RichSource::Manual(chapter, topic, current);
layout::rich(view::rich_text(source), 32, bottom + 8);
```

For custom [drawing](#drawing-calls), start with the primitives in
`game::paint`. A painter can move a whole panel with `paint::offset(dx, dy)`
and restore the origin with `paint::offset(0.0, 0.0)`. See `wearer` for
a panel that slides and `inventory` for a [scrolling list](#animate-a-scrolling-list).

From a source checkout, list the two APIs and check the original programs.
The checker root must contain the imported script libraries. Use
`--check-mods` above to check a mod together with the installed scripts.
The compiler checks query names, argument counts and types. Open the
screen in game to verify that its renderer supports each query and that
the indices exist for the current party and inventory.

```sh
cargo run -p resonance-script -- api menu
cargo run -p resonance-script -- api paint
cargo run -p resonance-script -- check --host menu scripts menu::equip
cargo run -p resonance-script -- check --host paint scripts menu::paint::equip
```

### Edit a stock controller

In `scripts/menu/loadout.sym`, change the `Visible` constant
from 9 to 5. Equip's controller uses this value for page jumps and its
paint script uses it for the clipping region and arrows. Open a slot with
more than five possible items and page down. The selection should advance
five rows, or stop at the last item.

In `scripts/menu/equip.sym`, `open(request)` initializes the selection and
animation once per screen visit. In the field Equip starts on the
member at `ui::context().character`. In battle the controller checks the last
wearer's index against the active roster.

The stock player screens import `menu::prompt` and use
`await prompt::begin()` to distinguish two kinds of pass. End either
pass with `await ui::next_tick()`.

- **Layout** runs when the helper returns false, including before
  the first update. Equip reports motion and scroll position,
  then calls `page::paint()`. Repeating a layout
  should leave the animation at the same tick.
- **Update** runs when the helper returns true, including on idle
  ticks. Move the cursor, advance animations, request equipment changes
  and play cues here. On Confirm, `choose_item` converts the row to an
  equipment slot with `loadout::slot`, looks up the item with `equip::item`
  and calls `equip::apply(ui::context().character, slot(), Operation::Wear(id))`.
  The game checks the wearer, slot and item. Only on success does the
  controller return to the slot list.

Keep the call to `await prompt::begin()` when patching a controller.
In `scripts/menu/prompt.sym`, this helper calls `page::begin()` once
per pass and handles notices before handing input to the screen.
For example, dismissing an inventory limit notice with Confirm consumes
that press. The paint script calls `popup::draw()` last to show the
notice over the menu.

Equip advances the slide with `common::slide(equip_state::fade, closing)`. Its
fade runs from 255 to 0 on entry from Main and back to 255 on exit.
When closing finishes, the controller returns
`Result::Closed(ui::context().character)` in the update. A caller waiting for
Equip can use this position to move its own cursor.

For a single prioritized action including repeats, use `ui::action()`.
Inspect button edges with `ui::button(action).pressed` and holds with
`ui::button(action).held`. The [title selector](language-reference.md#replace-the-opening-title-menu),
[battle commands](#replace-the-battle-command-strip) and
[field services](#shops-crafting-and-casino-tables) run on separate scene
clocks. Copy the corresponding script to keep its timing and operations.

### Share values with a paint script

Keep a value local if only the current task needs it. To share the
selection with a painter, declare it in a library. For example,
`scripts/menu/equip_state.sym` declares the selected item row.

```text
pub instance row: i32 = 0;
```

Add `use menu::equip_state;` to both programs. When the selection moves,
the controller assigns `equip_state::row = row;`. It reads that value to
choose the item for preview and confirmation. The painter highlights
`equip_state::row` from the last completed layout.

Choose a [lifetime](language-reference.md#menu-state) for each declaration.

| Declaration | Stock example |
| --- | --- |
| `pub instance` | Each copy of Equip has its own `equip_state::row`. Pushing a child preserves the caller's row. |
| `pub visit` | Main, Party and Character share `main_state::first` while the menu stays open. |
| `pub encounter` | `battle_state::selected` remembers the command when the player reopens the menu in the same battle. |
| `pub session` | Inventory, Equip and shops share `item_state::statistics` across menu visits. |

These values stay out of save files. Changing the cursor alone never
equips an item. The controller must call `equip::apply` to request that change.

### Animate a scrolling list

Equip stores the first visible item and the signed scroll phase in
`equip_state`. During layout it calls
`page::motion(0, 0, open && scroll == 0 && equip_state::blend == 255)`
and `page::paint()`. The two zeros leave the screen fades off. Equip
slides individual panels and reports that motion has finished once the
row scroll, slide and description crossfade have all stopped.

The painter can read the same fields from the adjacent simulation tick.
Here is the list calculation from `scripts/menu/paint/equip.sym`.

```text
let first = equip_state::first;
let time = paint::prediction(true);
let other = skin::sample(time, equip_state::first, equip_state::scroll);
paint::prediction(false);
let visible_rows = skin::scroll(first, equip_state::scroll, other, visible, 1, ItemHeight, loadout::ScrollTicks);
```

`paint::prediction(true)` switches script state reads to the other tick.
Call `paint::prediction(false)` to return to the current tick. If there
is only one sample, both reads give the current values. Repeat this for
as many independent lists as your screen needs.

The last four arguments to `skin::scroll` are the visible item count,
column count, row height and duration in ticks. The result gives you
`first`, `count`, the integer pixel `offset` and the fractional `shift`.
Call `paint::scroll(f32(top), f32(bottom), visible_rows.shift)` before
drawing the rows. It clips them to the vertical range and adds the
fractional shift. Subtract `visible_rows.offset` from each row's Y
coordinate. Finish with `paint::end_clip()` to restore the previous Y
offset before drawing the arrows.

For custom motion, `time.alpha` is the fraction from the earlier tick to
the later one. When `time.reverse` is true the painter is already drawing
the later tick, so the adjacent sample is the earlier one. See
`palette_center` in `scripts/menu/paint/customize.sym` for a color picker
that wraps from its last group to its first.

### Change Main and the party panel

Change `Columns` in `scripts/menu/main_layout.sym` to change both the
number of commands per row and how Up and Down move between rows.
Edit `system_choice` in that file to reorder Save, Load and Customize
together with their labels and cursor stops.

To keep commands from other mods in a replacement Main, read the current
parent's entries in order. `ui::context().links` gives the count. At each
zero-based index, `let link = ui::link(index);` gives the destination
`screen`, whether it's `enabled` and the `pick_character` and `overlay`
flags. The controller can measure the translated `link.label` with
`paint::measure(link.label, 24.0)` and draw it with
`pixels::label(link.label, x, y, 24, color)`. Main shares the selected
index through `main_state::selected`.

On a custom parent, use `ui::activate(index)` to open an entry. For a
plain child, `let answer = await ui::push(link.screen);` receives its
integer result. To receive a [stock editor's reply](#open-a-stock-editor-from-a-picker),
import its typed asset and pass a request. Only Main offers the built-in
character picker.

Any controller can call `page::begin()`. Submit gameplay changes during
an update, since layout can run again while input is blocked. A new
screen normally omits `access`. In `mods/character-manager`, the same
script uses the `equip`, `tech` and `strategy` fields of `ui::capabilities()`
to offer the available operations in the field and during combat. To
request the field equipment editor's entry checks and setup, use
`"access": "equip"`. Save can only open through its validated operation.

To ask the player to choose a party member, set `pick_character` on
the `menus/main` entry in your own `screen.jsonc`. For example, a second
command can open Equip with the same picker as the original.

```json
{
  "module": "menu::equip",
  "paint": "menu::paint::equip",
  "access": "equip",
  "entries": {
    "menus/main": { "label": "Gear", "order": 75, "pick_character": true }
  }
}
```

Save this as `menus/gear/screen.jsonc`. Both commands stay in the grid.
Main supplies `Request::Current` to the editor after the player picks a
member. Closing Equip returns to the command you selected. A custom controller
can read the chosen formation index with `ui::context().character`. Omit
`pick_character` to open directly. Either way, Equip still checks
whether the selected member can change equipment.

When `link.enabled && link.pick_character`, Main calls
`navigation::show(Character)` with the asset declared as
`asset Character: ui::Screen = "menus/character";`. Main and the picker
both use `navigation::request(index)` to open the selected command.
Custom links open directly. For a stock destination, `ui::route().pending`
tells the controller to finish its slide and call `navigation::enter()`.
System sets `"overlay": true` on its Main entry so Main sees
`link.overlay` and enters immediately. The default is `false`.

In `scripts/menu/roster.sym`, `present` checks `ui::route().entering` to
start the opening slide, restores the command from `return_index` when
available and reports fades with `page::motion`. A plain submenu opened
with `navigation::show` can resume its caller with
`navigation::back(Return::Resume)`. System uses
`navigation::open_system` for Save, Load and Customize. Finish child
dialogs before `navigation::request` or `navigation::open_system` commits a destination.

Main, Party, Character and System share `scripts/menu/paint/main.sym`.
It reads `ui::context().root_links` for the number of Main commands,
even when another screen has focus. Controllers and painters can use
`ui::root_link(index)` and `ui::link(index)` to read the same `ui::Link`
record for Main or the current screen. Use `link.enabled` to choose
the command color. If the label matches a key in the active menu
artwork, `link.translated` is true and `link.label` holds the localized
caption. Other labels display as written. A painter sees the link order
and availability captured when the controller calls `page::paint()`,
including on the battle strip and in shops.

The standard party rows and summary live in `scripts/menu/paint/roster.sym`.
Import `game::party` in either program. For each visible formation slot,
read the member's name, level, leader marker and current HP and TP from
`person`. Read attributes such as `stats.slash` and `stats.defense` from
the same [actor](language-reference.md#follow-the-party-cursor).

```text
let actor = party::Actor::Formation(slot);
let person = party::member(actor);
let stats = party::stats(actor);
```

Draw the portrait with `paint::portrait(Portrait::Party(slot), x, y)`.
Status uses `Portrait::Member(person.index)` for the full roster.
Both add the equipped [Narikiri Doll](equipment.md#narikiri-dolls-and-battle-forms)
badge automatically. Use `Portrait::Doll(slot)` with a formation slot to draw
just the 64×64 form portrait or its fallback item icon. If neither image
is available, this draws nothing.

To supply a custom panel, copy `scripts/menu/party_panel.sym`. In `draw`,
put the replacement drawing between `paint::begin_panel(x, y)` and
`paint::end_panel()`.
The controller owns panel visibility. Omit the panel to hide its drawings,
models and audio together. The renderer draws the entire panel on plane 1
with the foreground fade. The painter can check `view::frame().panel`
before drawing fallback content. This is how [Animated Party](language-reference.md#draw-a-party-member)
inserts a 3D viewport. Party and Character call `party_panel::navigation` to map
the action before `roster.sym` moves the cursor.

### Draw a save preview

Save and Load share `scripts/menu/paint/file_browser.sym`. The painter
imports `game::slots`, `game::slots::Status`, `menu::slots_state` and
`menu::file_list`. In the controller's layout pass, request the visible
rows before calling `page::paint()`. The stock controller does this for
both layouts.

```text
if slots::directory().ready {
    let first = file_list::first(slots_state::first, slots_state::row);
    slots::preview(first, file_list::rows());
}
```

The range starts at a zero-based row and spans 1 to 32 slots. Visible
rows load first, followed by one page on either side. Read the selected
row with `slots::entry(slots_state::row)`. For `Status::Loading`, show a
placeholder and keep navigation available. The file cannot be loaded
or overwritten until its preview is ready.

An empty directory is ready as soon as the scan succeeds. Missing rows
then read as `Status::Empty`. Visiting a high row allocates no intervening
slots. Use `file_list::number(row)` to display its one-based number with
at least three digits. Keep that number within the positive `i32` range
and reserve enough room for the whole page when computing its first row.
`occupied` counts all files except those already found damaged. The
directory's `latest` field gives the newest dated row, or `-1` if none
has a timestamp. Both hints are directory-wide. File modification times
stand in for recorded save times until the corresponding files are read.

Check `entry.status == Status::Saved` before drawing the preview. The
entry includes `location`, `time`, `gald`, `battles` and `combo`. The
`synopsis` field holds the latest unlocked synopsis title.
Use `file_list::timestamp(entry.saved_at)` to show the local save date and
time, or format the `year`, `month`, `day`, `hour` and `minute` fields of
`game::slots::DateTime` yourself. A zero year means the time is unknown. Import
`game::paint::Texture` to draw the saved image when available. Previews load
on demand. A frame can draw a screenshot for every slot on a full page
(up to 32 distinct slots).

```text
if entry.screenshot {
    paint::texture(Texture::Screenshot(row), x, y, width, height);
}
```

For each index in `0 .. entry.members`, `slots::saved_member(row, index)`
returns a `party::Member` from the save. Draw the portrait with
`paint::portrait(Portrait::Saved(row, index), x, y)`. The preview also
works on the title screen without a live party.

### Drawing calls

Controllers and painters share the drawing primitives in `game::paint`.
The [Notes screen](language-reference.md#menu-screens) draws directly
from its controller, so it omits `paint` from its screen document. You
can also call `page::paint()` and draw an overlay in the controller.

`paint::bounds()` reports the logical canvas, 640 × 448. Coordinates count
right and down from the upper left. Draw the background first. To center
the title in Notes on a translucent strip, replace the
`line(title(page), 48.0, 148.0)` call with these lines.

```text
let label = game::text::resolve(title(page));
let width = paint::measure(label, 24.0);
let left = 320.0 - width / 2.0;
let strip = paint::Area::Rect(left - 8.0, 144.0, width + 16.0, 32.0);
let fill = paint::Brush::Solid(0.0, 0.0, 0.0, 0.5);
paint::quad(strip, fill, 0.0);
paint::text(label, left, 148.0, 24.0, 24.0, 8);
```

Resolve the [message](language-reference.md#message-templates) once and
use the same `std::text::Text` and cell width for measurement and drawing.
The second size in `paint::text` is the cell height. The last argument
selects a menu palette index from 0 to 10. Gold is 8 and white is 9.
In a painter, `view::palette(index)` returns the channels `r`, `g`, `b`
and `a` from 0.0 to 1.0.

`paint::quad` takes an area, a brush and a horizontal skew.
`Area::Rect(x, y, w, h)` takes a position and size. Use `Area::Edges`
for left, top, right and bottom or `Area::Screen` for the whole viewport.
`Brush::Solid` takes RGBA channels from 0.0 to 1.0. `Brush::Gradient`
takes four packed RGBA colors in top left, top right, bottom left,
bottom right order.

For atlas art, import `game::paint::Sprite` and `game::paint::SpriteStyle`.
In `paint::sprite(Sprite::Items, icon, bounds, style)`, `bounds` gives
the four `f32` destination edges in `[left, top, right, bottom]` order.
`SpriteStyle::Whole([1.0, 1.0, 1.0, 1.0])` preserves the colors.
`SpriteStyle::Region(crop, upper, lower)` takes edges relative to the
cell and two RGBA tints. Use `SpriteStyle::Ellipse(crop)` for an oval
cutout. In a painter, `layout::sprite(Sprite::Items, icon, x, y)`
uses the [configured display size](#windows-and-prompts).

For stock controls, import the helpers under `scripts/menu/`.
`menu::widgets` draws frames, cursors, gauges, arrows and highlights.
Replace `menu::paint::typography` to change headings and shadows.
`menu::pixels` offers integer coordinates for both programs.
Use `pixels::message` for a `Message` and `pixels::label` for resolved
text. `pixels::right` aligns a message to its right edge and
`pixels::fit` shrinks it down to a chosen minimum size.
`pixels::rect` takes RGBA channels from 0 to 255.
Place a cursor with `paint::cursor(x, y, paint::Cursor::Animated)`.
Painters can also use [`menu::layout`](#edit-a-paint-script) to fit
labels and draw control hints.

Use `paint::clip(x, y, w, h)` with `f32` coordinates to crop subsequent
2D draws. Close the clip with `paint::end_clip()`. For a moving list,
a painter can [clip and shift rows together](#animate-a-scrolling-list).

On widescreen displays, the field extends past the logical canvas.
Use `menu::skin::background()` in a painter to draw the selected backdrop
across the whole viewport. To darken the underlying menu for a popup,
use `widgets::dim(128, false)` on a higher plane, as in the
[Synopsis chooser](https://github.com/rowanG077/Resonance/blob/main/mods/journal/scripts/journal/paint/index.sym).

In the controller, use `paint::image(name, x, y, w, h, tint)` to draw a named
region from the screen's `images`. Pass `paint::Tint::Original` to preserve its
colors or `paint::Tint::Rgba(r, g, b, a)` to tint it. The controller also
owns the [party panel](#change-main-and-the-party-panel) and 3D scene.

A field, overworld or battle editor controller can open one unclipped viewport per
frame with `paint::begin_scene(name, x, y, w, h)`. Add members of the
current formation with `paint::member(who, x, y, z, pose, facing)` once per character.
The point `(x, y)` locates their feet relative to the upper left of the
viewport. Positive Z moves toward the camera. Use `paint::Pose::Idle` or
`paint::Pose::WeakIdle` for looping stances. Use `paint::Facing::Camera` to face
the camera or `paint::Facing::Yaw(degrees)` for a fixed rotation.
The engine resolves costumes, weapons and shields from the active party.
Call `paint::end_scene()` to return to 2D drawing.

For an action preview, pass `paint::Pose::Arte(id, tick)`. Get the arte
handle from `tech::arte(caster, row).id` and reset the local tick to zero
when the selection changes. The engine plays an isolated performance with
a short cast, battle effects, summon transitions and voiced cues. The
game's battle audio settings apply. Removing the preview stops its audio.
Place the performer to one side
to leave room for the spell. For example, inside a controller with a
selected roster position, learned arte and elapsed tick counter, use

```sym
let who = party::formation_at(tech::roster(caster).formation);
paint::begin_scene("preview", 386, 8, 236, 195);
paint::member(who, 73, 146, 0, paint::Pose::Arte(id, tick), paint::Facing::Yaw(56));
paint::end_scene();
```

To show a target, declare a typed enemy asset in the controller and use
`paint::Pose::Against(id, tick, dummy)` in place of `paint::Pose::Arte(id, tick)`.

```sym
asset dummy: game::battle::Enemy = "battle/enemies/living-doll-0062";
```

The enemy can react to hits but has no AI. Self and ally effects play on
the performer. Enemy spells widen the shot according to the spell's camera
distance and projectile spread. The performer still starts at the anchor
you pass to `paint::member`. Use `tech::arte(caster, row).target` to frame the scene.
It reports `tech::Target::Enemy`, `Ally`, `SelfTarget` or `Unavailable`
independently of the current TP cost and whether the field allows casting.
The same models can stay loaded when a scene changes size.
For a full-screen demo, grow the scene to `(-107, 0, 854, 448)` and keep
advancing the same tick counter. Keep important details within the center
640 units for 4:3 displays. Aster's `menu::tech` controls the delay and dismissal.

In the painter, read `view::scene_actor(formation)` for a viewport drawn
directly by the controller or inside a party panel. Check `present` before
using `x` and `y`, the actor's anchor in menu coordinates including any
panel offset. Its `tick` is the supplied arte tick. Its `period` is the length of one
performance in ticks, including recovery. When `period > 0`, use
`tick % period` for the position in the current loop. The period is zero
while the model loads or when there is no playable action.

Finish every clip, scene and panel before waiting or returning.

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
| `rename.jsonc` | Reset spellings, commands (confirm, restore, cancel) and a 104-character keyboard string in eight rows of thirteen cells. Spaces are selectable on both keyboards. |
| `presentation.jsonc`, `world-map.jsonc` | Status and technique captions, map names (Sylvarant then Tethe’alla) and field locations. |
| `grade-shop.jsonc`, `crafting.jsonc` | Grade Shop order, prices, exclusions and benefits, plus crafting menu text. |
| `monster-book.jsonc`, `figurines.jsonc` | Book presentation. Look up individual entries under `monsters/` and `figurines/`. Follow a figurine's preview model to change its artwork. |

## Windows and prompts

`ui/menu.jsonc` holds named image roles, backgrounds, palettes and
sprite rectangles. Preserve role names and rectangle order. Number
colors accept a single RGBA value or a top and bottom pair. Steam uses
`sprites.item_category_size` to draw 64 × 64 category icons at 24 × 24.
For these icons, `view::sprite_size(Sprite::Items, icon)` reports the
atlas dimensions in `width` and `height` and the size used by
`layout::sprite` in `display_width` and `display_height`.
The plain, ornate and gold window styles have seven-color themes in
`game/options.jsonc`. Explicit reset colors override the theme. Changing
styles resets the colors and selects the window fill.

For a framed window, `frame` lists eleven pieces in this order. Start
with the top, bottom, left and right edges. Add the top left, top right,
bottom left and bottom right corners. Finish with the bottom right, top
left and bottom left ornaments. Omit `frame` for a plain bevel.

Each window can override `cursor` and `cursor_trail_alpha` (default 128)
for the seven fading copies in menus and dialogue choices.
`flourish_outset` shifts the upper-left ornament outward and
`right_flourish_inset` shifts the lower-right ornament inward, in
horizontal and vertical units.

`ui/dialogue.jsonc` selects the font, cursor and selection behavior.
Its nine `textures` are symbols, shading, the five patterns, lined fill
and plain fill, in that order. In `selection`, `mode` is 0 for plain,
1 for ornate or 2 for gold. Set `bob_step` in radians per tick.
Its optional
`layout` adjusts horizontal and vertical `scale`, the `speaker_width`
multiplier and `head_clearance` between speaker and pointer. The defaults
are unit scales and 12 units of clearance. Steam supplies its own values.

### Sprite slots

Each group in `sprites.rects` is an array of `[x, y, width, height]`
rectangles. Indices start at zero and match the menu script's sprite
index. Keep the slots in order when replacing artwork. A party row always
runs Lloyd, Colette, Genis, Raine, Sheena, Zelos, Presea, Regal, Kratos.

| Group | Slot order |
| --- | --- |
| `portraits`, `petrified_portraits`, `strategy_characters` | Party order |
| `elements` | Water, wind, fire, earth, lightning, ice, light, darkness |
| `item_tabs` | All, consumables, weapons, body, head, arms, accessories, ingredients, key items |
| `items` | Category IDs 1–48 including reserved cells, then greens. Individual items and recipes supply their own icon rectangles in their catalogues. |
| `tech_ranks`, `cooking_stars` | Intermediate then advanced, earned then available |
| `condition_icons` | Four poison frames, four reserved, paralysis left/right twice, curse, glow |
| `equipment_markers` | Three improvement frames, three reduction frames, unchanged, equipped |
| `technique` | Center, right active, left inactive, right inactive, left active, then low/medium/high/empty for the right and then the left |
| `world_hud` | Map frame, compass center, direction, north, east, west, south |
| `numbers`, `leader` | One rectangle each |
| `buttons` | Stick neutral/up/down/right/left, paired rest/pressed frames for A, B, X, Y, L, R and Start, left/middle/right panel, Z pair, C stick neutral/up/down, D-pad neutral/up/down/right/left |
| `blackjack` | Ace to king in spades, diamonds, clubs and hearts. Then back, Lloyd, Colette, table, felt, seal, four stars, eight border cells in reading order skipping the center, then thirteen rank labels. |
| `slots` | Bar, seven, swords, shield, armor, crest, gel, four jackpot frames, unlit/lit pairs for 25, 500, 100, 1, 5, 10 and 50, cabinet, coins, five unlit/lit line pairs on each side starting on the left, wood, trim, button side, filigree, button well |
| `casino_portraits` | Dealer then party order, with neutral/happy/surprised/sad expressions and rest/blink/talk for each expression. Two feather frames follow the last portrait. |
| `casino_labels` | Win, lose, draw, then enabled and disabled pairs for Spin, Max and Bet |

### Battle artwork

`ui/battle/battle.jsonc` uses the same party and element orders as the
menu. To change the Items caption, edit `commands.names[4]`. To hide
Lloyd's battle portrait, set `portraits[0]` to `null` and leave the
other eight entries in place. Gradients run from top to bottom. Four-corner
colors run top left, top right, bottom left, bottom right.

| Field | Slot order |
| --- | --- |
| `portraits`, `commands.faces`, `notices.faces` | Party order |
| `commands.icons`, `commands.names` | Techniques, Unison, Strategy, Equipment, Items, Escape |
| `commands.selector_labels`, `commands.selector_colors` | User, target |
| `meters.bars`, `meters.numbers`, `recovery_colors`, `feedback.scan_vitals` | HP, TP |
| `damage.colors`, `combo.anchors`, `combo.bar_colors` | Party, enemy |
| `damage.sizes` | Normal, guarded, critical |
| `result_colors` | Experience, statistics, notice |
| `targets` | Frame, players 1–4 |
| `stat_backdrops`, `stat_colors`, `combo.number_colors` | First line then second line for backdrops, top then bottom for colors |
| `stat_icons` | Attack, defense, up, magic attack, physical barrier, magical barrier, accuracy/curse, reduced item effect, Holy Song, down |
| `unison_buttons` | A/B, X/Y |
| `notices.icons`, `notices.icon_origins` | Arte, spell, item, outcome |
| `feedback.scan_icons` | Neutral, eight elements, headings |
| `feedback.escape`, `feedback.escape_positions` | Frame, needle and fill for the gauge, left then right for positions |

`ui/game-over/game-over.jsonc` sets the background size and lists the
load and return-to-title captions in `choices`, in that order. The
[credits](movies.md#credits) have their own layout.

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

Add `fonts/menu/font.jsonc` to supply optional glyph artwork for menu text.
The renderer keeps the active language's character advances and falls back
to its original glyphs for missing characters. This lets a mod change the
menu typeface without changing dialogue or shifting existing columns.

`fonts/dialogue/font.jsonc` and `fonts/battle/font.jsonc` select
separate atlases. `width` and `height` define the coordinate grid.
`line_height` sets the vertical spacing. Each entry in `glyphs` maps
all letters in `characters` to one `rect` (left, top, width, height)
and one horizontal `advance`. For example, the Steam dialogue entry
for the exclamation mark is

```json
{"characters":"!","rect":[27,1,24,24],"advance":8}
```

For a spacing exercise, copy **`ui/dialogue.jsonc`** into a test mod.
Steam's `glyph_widths` sets `"!"` to 14. Change it to 24 and replay a
line with text after the exclamation mark. The next letter should move
farther away. These widths control both cropping and spacing in units
of 1/48 of a cell. Dialogue uses the font's `advance` when the character
has no width override.

Each character must appear only once. To give a letter its own bitmap,
remove it from its group,
paint the new glyph and add a single mapping. Test both fonts for
coverage and clipping. Give the dialogue font a replacement glyph
(`U+FFFD`). Both language selectors show the language ID if a label
uses a missing letter or one mapped to that rectangle.

Player-entered names keep their spelling in saves. For a missing letter,
the game displays the replacement glyph, `?` or a space, in that order.
Switching to a font with the letter restores it on screen.
