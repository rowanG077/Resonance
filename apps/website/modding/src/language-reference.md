# SymphoniaScript reference

Check the header to find the program's entry point. For a first playable
example, follow the [trail log](symphonia-script.md).

| Header | Entry point | Where to look |
| --- | --- | --- |
| `script field;` | A named task, or a hook selected by the overworld | [Field entries](#running-authored-field-entries) and [world rules](world.md#change-travel-music) |
| `script menu;` | `pub task run()` for painters and plain controllers, `pub task run(request: Request) -> Reply` for typed controllers | [Menu screens](#menu-screens) |
| `script library;` | Public declarations imported by another module | [Modules](#modules-and-imports) |
| `script model;` | A function selected by the model's `behavior` | [Model behavior](#model-behavior) |
| `script assets;` | A `patch` function taking and returning a document or `Library` | [Typed patches](resources.md#patch-maps-and-lists) |
| `script scenario;` | An `events` table selects tasks that call `native::` operations | [Original scenarios](#editing-original-scenarios) |

## Modules and imports

Save UTF-8 text. Names start with an ASCII letter or underscore and may
also contain digits. Use `//` for a line comment or `/* ... */` for a block.
The header is the first declaration. End simple statements with `;`.

Under `scripts/`, the file `trail_log/milestones.sym` defines the module
`trail_log::milestones`. Write `use trail_log::milestones;` and call
`milestones::listed(visit)`, or import `use trail_log::milestones::listed;`
and call `listed(visit)`. Only `pub` declarations are visible to importers.
The compiler follows imports and rejects cycles.

Field, menu and model modules can import their own kind and libraries. Libraries
can import other libraries. A helper that uses game operations needs an
entry whose host provides them. Look in the installed `scripts/std/` for
named IDs such as `std::items::ItemId::MemoryGem`. A named ID still goes
through the [original bindings](resources.md#follow-an-original-number).

A [document patch](first-mod.md) runs when the library opens. Copy its
input into a `let mut` local, edit it and return the copy. An `overlay.sym`
does this for the whole library. Use a gameplay task for player input.

## Values and control flow

These rules apply to authored gameplay modules. Imported scenarios have
[their own control flow](#calculations-and-branches).

| Write | Meaning |
| --- | --- |
| `const Goal: i32 = 3;` | A fixed value shared by callers |
| `let count = 1;` | An immutable local with an inferred type |
| `let mut count: i32 = 1;` | A writable local. Use `=`, `+=`, `-=`, `*=` or `/=` |
| `let delay: Ticks = 20ticks;` | A nonnegative duration. Convert with `ticks(count)` or `i32(delay)` |
| `let speed: f32 = 0.5;` | A floating-point value. Use `f32(count)` or `i32(speed)` to change numeric type |
| `let stops: [i32; 3] = [1, 3, 5];` | A fixed array. `stops[0]` is 1 |
| `let prize: Option<i32> = None;` | An optional value. `Some(3)` carries an integer |
| `let label: string = "Bone_sippo01";` | Immutable text such as a node name. For dialogue use a [Message](#message-templates) |

Arithmetic uses `+`, `-`, `*`, `/` and `%`. Integer overflow, division by zero
and negative durations stop execution. Compare with `==`, `!=`, `<`, `<=`,
`>` and `>=`. On `bool`, `!` negates and `&&` and `||` skip the right side
when the left decides the result. On integers `!` and `~` flip bits.
Use `&`, `|`, `^`, `<<` and `>>` for bit operations.

Compare asset references of the same type with `==` or `!=`. For example,
`party::formation_at(index) == Lloyd` compares the member's character
key with a declared `Character` asset, even if the player renamed Lloyd.

Use `if` and `else` with a Boolean condition. Loop with `while`,
`for i in 0..3` (0, 1, 2) or `for stop in stops`. Use `continue` to skip
ahead and `break` to exit. If a host supplies a read-only collection,
`for` reads its count once and fetches each element in host order.
The host can reject a stale handle after a wait.

### Records, enums and options

```text
script library;
struct Stop { visit: i32, reward: i32 }
pub enum Gift { Gald(i32), Missed }

fn lookup(visit: i32) -> Option<Stop> {
    let stops = [Stop { visit: 3, reward: 50 }, Stop { visit: 5, reward: 100 }];
    for stop in stops {
        if stop.visit == visit { return Some(stop); }
    }
    return None;
}

pub fn gift(visit: i32) -> Gift {
    match lookup(visit) {
        Some(stop) => { return Gift::Gald(stop.reward); },
        None => { return Gift::Missed; },
    }
}
```

A `match` statement must cover every case. Bind payloads with patterns
such as `Gift::Gald(amount)`. Use a final `_ => { ... }` arm to catch the
rest, including unlisted values in an `i32` match.

Assignment and function calls copy records and arrays. To edit `rows[i][j]`
with two variable indices, copy `rows[i]` into a mutable local, edit element
`j` and assign the row back. Gameplay modules lack growable lists, string
concatenation, closures and recursion.

## Menu state

Declare menu state in a library imported by the controller and its painter.
For example, save this as `scripts/guide/cursor.sym`.

```text
script library;
pub struct Cursor { row: i32, first: i32 }
pub instance view: Cursor = Cursor { row: 0, first: 0 };
pub visit filter: i32 = 0;
pub session show_details: bool = false;
pub encounter target: i32 = - 1;
```

Add `use guide::cursor;` to each program. The controller can assign
`cursor::view.row = 2;`. The painter reads `cursor::view.row` from the
last completed layout. Assigning to menu state in a painter is a compile
error. Each declaration gives the value a type, a default and a lifetime.

| Declaration | Lifetime |
| --- | --- |
| `instance` | Each copy of the screen starts with its own cursor. Pushing a child suspends the parent's cursor along with its task. |
| `visit` | Screens sharing the declaration see the same filter until the menu closes. |
| `session` | The details preference survives closing and reopening the menu within the current session. |
| `encounter` | The target survives reopening the battle menu until combat ends. Only a battle menu can write it. |

Menu state supports numbers, booleans, ticks, enums without payloads,
records and fixed arrays. The four lifetimes share a limit of 1,024
scalar slots per program. Across all screens in a visit, the menu can
store up to 1,024 shared slots, including up to 128 retained by
`session` and `encounter` combined. None of these values go into save files.
See [how the stock screens share state](interface.md#share-values-with-a-paint-script).

## Saved state

```text
script library;
pub enum Stage { Waiting = 0, Found = 10, Delivered = 20 }
state stage: Stage = Stage::Waiting;

pub fn collect() {
    if stage == Stage::Waiting { stage = Stage::Found; }
}
```

A `state` needs a type and default. In `scripts/errand/progress.sym` the
save key is `errand::progress::stage` for every field importing this
helper. Keep the module, name, type and enum numbers stable across releases.

Enum numbers are unique signed 32-bit integers. Implicit numbering starts
at zero and continues one above the previous number. An enum without
payloads converts to a number with `i32(stage)`. The reverse conversion
is unavailable. Equal numbers in different enum types remain distinct.

Save `i32`, `f32`, `bool`, `Ticks`, enums without payloads or
[typed asset references](symphonia-script.md#decide-where-each-value-lives).
An unavailable asset reads as the default. Its saved family and key survive
until the script assigns a replacement. Keep strings, messages, handles
and compound values in locals. On the overworld, presentation refresh
can read state. Entry hooks commit writes only when the hook succeeds.

## Tasks and cleanup

A `fn` finishes synchronously. A `task` can `await` another task or a
suspendable operation. Locals survive the wait. In a loop that checks
animation progress, call `await field::next_update();` so time can advance.

To run two activities together, start a child with `spawn`. This is how
[the station](https://github.com/rowanG077/Resonance/blob/main/scripts/field/station.sym)
plays an effect during an interaction.

```text
script field;
use game::actors;
use game::effects;

pub task interact(station: actors::Actor) {
    let player = actors::controlled();
    let dialogue: Task = spawn interaction(station);
    await effects::station_transfer(station, player);
    await dialogue;
}

task interaction(station: actors::Actor) {
    await actors::interact(station);
}
```

Only tasks can spawn and join. `Task` carries no result. For a child
returning an integer, the handle has type `Task<i32>` and `let n = await child;`
retrieves its result. Keep handles in locals of the parent task. Only the
parent can join, once per child. A finished child joins immediately.
Returning or cancelling the parent cancels any unfinished children.

Use `defer { actors::stop_animation(actor); }` inside a block to clean up
on normal exit, `return`, `break` or `continue`. Cleanup runs in reverse
order, innermost scope first. It sees names available at declaration and
their values at exit. A return value is computed before cleanup.
Cleanup may loop internally. It cannot suspend, spawn, return or jump out
of an enclosing loop. Cancellation and faults skip deferred script code.

## Message templates

For a field hint, put this module in `scripts/errand/hint.sym`.

```text
script field;
use game::characters::Character;
use game::field;
use game::items::Item;
use game::text;

asset Lloyd: Character = "characters/lloyd";
message request(who: text::Character, item: text::Item, count: i32) =
    "Bring {count} of {item} to {who}.";

pub task show(item: Item, count: i32) {
    let line = request(text::character(Lloyd), text::item(item), count);
    await field::notice(line);
}
```

The two conversions produce distinct name references. The notice uses
the player's current name for Lloyd and the selected item text. Integer
arguments display as signed decimal numbers without grouping or padding.

- A template has up to eight parameters. Use the exact parameter names
  between braces. Translators can reorder or repeat placeholders.
- In a template, `{{` and `}}` print single braces. This includes an explicit
  zero-argument template such as `message label() = "{{OK}}";`.
- In `message label = "{OK}";` and plain literals passed where a
  `Message` is expected, braces are ordinary characters.
- A `Message` can cross waits and be passed to or returned from a function.
  Use [separate translations](scripts.md#translate-a-task-you-wrote) for
  different languages.

### Work with plain text and numbers

Field and overworld tasks, model behaviors, menu controllers and painters
share `std::text`, `std::format` and `std::math`. Use `std::text::literal`
to turn a `string` into `std::text::Text`. Join it to a number formatted
with `std::format::decimal(count)` using `std::text::concat`. For unsigned
32-bit values use `std::format::unsigned_decimal(bits)`. Use
`std::format::padded(value, width)` to right-align a decimal in spaces
or `std::format::ratio(current, total)` for a counter like `3/12`.

`std::math::min`, `max` and `clamp` work on integers. For a floating-point
minimum use `std::math::min_f32`. Both
`std::math::sin` and `std::math::cos` take `f32` angles in radians.

A menu controller or painter can resolve a `Message` with
`game::text::resolve(line)` to [measure and draw](interface.md#drawing-calls)
the translated text. Check `std::text::is_present` before using an
optional label such as `game::ex_skill::gems().form_name`. An empty
string still counts as present. `==` and `!=` compare the contents of
`Text` values. Two absent labels compare equal. Use `std::text::length`
to count Unicode scalar values.

Keep `Text` in locals. A value survives a wait in the same task.
Build it again in a spawned task, another screen or a fresh paint pass.

## Running authored field entries

To show the hint above, adapt the [trail log's entry patch](symphonia-script.md#connect-the-task-to-ossa-trail).
Replace the `field.entry` assignment with this one.

```text
field.entry = Some(Field::EntryTask {
    task: "errand::hint::show",
    arguments: [
        Field::ScriptValue::Asset(Field::AssetReference {
            family: "item", key: "items/apple-gel",
        }),
        Field::ScriptValue::Scalar(3),
    ],
    on: Field::EntryWhen::Arrival,
});
```

In a complete `field.jsonc`, the equivalent `entry` value looks like this.

```json
{
  "task": "errand::hint::show",
  "arguments": [{"family": "item", "key": "items/apple-gel"}, 3],
  "on": "arrival"
}
```

Supply the arguments in parameter order. The first selects Apple Gel,
the second sets the count. Pass integers directly, booleans as 0 or 1
and ticks as nonnegative integers. Use `[]` for a parameterless task.
The public entry task returns no value.

The default `arrival` runs after arriving from another field. Use `entry`
to run on save restoration too. The field's single optional task starts
on the first player-controlled update once the field is ready. Saving
is disabled while the task is queued or running.

## Menu screens

Add a Notes command to the main menu. The screen has two pages of travel
advice and borrows the Apple Gel icon from the player's installation.
Start with a [working installation](first-mod.md#start-with-a-working-installation).
Keep the menu scripts in sync with your game build. Run a full Steam
import when the library format or script definitions change. For a
complete, compatible library, the importer's
[`--category menu-scripts`](https://github.com/rowanG077/Resonance/blob/main/crates/importer/README.md#update-individual-categories)
refreshes the stock screen documents and scripts. The game resolves
each program from the library and its mods. A missing program is an error.

Copy the [complete example folder](https://github.com/rowanG077/Resonance/tree/main/apps/website/modding/src/examples/notes)
to `workshop/notes`, including `mod.jsonc` and `README.md`. To start from
scratch, run `./resonance mod init workshop/notes` to create those
[two required files](first-mod.md#start-a-mod), then add the screen and
controller below.

### Register the command

Save [screen.jsonc](examples/notes/menus/guide/notes/screen.jsonc) as
`workshop/notes/menus/guide/notes/screen.jsonc`. The directory gives
the screen its key, `menus/guide/notes`. Each entry names a parent
screen. Commands sort by `order`, then by screen key for ties.

```json
{{#include examples/notes/menus/guide/notes/screen.jsonc}}
```

The name `gel` selects a [rectangle on a shared sheet](interface.md#repaint-one-icon-on-a-shared-sheet).
You can replace it with a KTX2 file of your own. Keep the name and update
the image path, size and rectangle.

`module` names the controller. Notes reads input with `game::ui`, draws
with [`game::paint`](interface.md#drawing-calls) and resolves the localized
messages in its `line` helper.
A screen can also supply a [paint script](interface.md#edit-a-paint-script)
in the optional `paint` field. Both are `script menu;` modules. A controller
requests its paint script for a frame with `page::paint()`. Each redraw
runs that script to completion. The painter can query the frame with
`view::frame()` and use the same drawing calls for windows and messages.
The [controller decides which values to share](interface.md#share-values-with-a-paint-script)
with the paint script and other screens.

### Handle input and draw the screen

Save [notes.sym](examples/notes/scripts/guide/notes.sym) as
`workshop/notes/scripts/guide/notes.sym`.

```text
{{#include examples/notes/scripts/guide/notes.sym}}
```

Each iteration handles input and draws the screen. The window starts at
x 24, y 128 and measures 592 × 192. The image call scales the 64 × 64
icon to 48 × 48. `await ui::next_tick()` publishes those drawing commands
and waits for fresh input. The local `page` survives the wait because
it's declared outside the loop. The controller can read saved `state`. The
compiler rejects writes to it and `spawn` in the screen and its imports.

### Try the menu

Inspect the Notes definition, check the enabled mods together and launch
the game.

```sh
./resonance --no-default-mods --mod workshop/notes --check-mods menus/guide/notes/screen.jsonc
./resonance --no-default-mods --mod workshop/notes --check-mods
./resonance --no-default-mods --mod workshop/notes --save-directory local/modding-player
```

In the field, open the main menu and choose **Notes**. Press Right to
see the reminder about the shop and Left to return to the first page.
Confirm or Cancel closes the screen by returning from `run`.

From a source checkout, check the script and list the available menu calls.

```sh
cargo run -p resonance-script -- check --assets local/steam-assets workshop/notes/scripts guide::notes
cargo run -p resonance-script -- api menu
```

### Return a choice to another screen or a field

A [typed submenu](interface.md#call-a-typed-submenu) declares
`pub task run(request: Request) -> Reply`. Define the types in a library
that both programs import. A caller declares a screen asset with
`ui::Screen<Request, Reply>`. Pass one request to `await ui::push(screen, request)`
from a menu or `await ui::open(screen, request)` from a field or overworld
landmark task. Both expressions return a `Reply`. Give cancellation an
explicit result, such as an enum variant. The installed controller must
match both types, including their module names. A typed screen with
script access must omit `entries`. Its caller supplies the request.

For a screen with submenus, `ui::context().links` counts the ordered entries.
Read `let link = ui::link(index);` to get the translated `link.label`
as [plain text](#work-with-plain-text-and-numbers). Check `link.enabled`
and use `ui::activate(index)` to open an entry without collecting a result.
For a plain child, use `let answer = await ui::push(link.screen);`.
The caller keeps its locals while waiting and receives the integer the
child passed to `ui::set_result`. The default is zero. A link's `screen` has type
`ui::Screen`. You can compare it with another `ui::Screen` using `==`
or `!=`. To pass a request, import the typed screen asset instead.

A [field task](#running-authored-field-entries) or an overworld landmark
task can open Notes directly by key. The optional
[caller.sym](examples/notes/scripts/guide/caller.sym) goes in
`workshop/notes/scripts/guide/`. Notes uses script access. Saving stays
disabled during the event. A fault or an emergency close cancels the
waiting task and its callers. Only a normal return can deliver a choice,
including the default zero.

```text
{{#include examples/notes/scripts/guide/caller.sym}}
```

In this example, `choice` is the current page number on Confirm and 0 on Cancel.

### Stock editor requests

Import a public asset from `menu::screens` to call a stock editor directly.
Each has type `ui::Screen<Request, Result>` with both enums from
`menu::editor`. For example, this event opens Tech for the first member.

```text
script field;
use game::field;
use game::ui;
use menu::editor::Request;
use menu::editor::Result;
use menu::screens::Tech;

pub task show_tech() {
    let reply = await ui::open(Tech, Request::Member(0));
    match reply {
        Result::Closed(last) => { return; },
        Result::Unavailable => { await field::notice("Tech is unavailable."); },
    }
}
```

In a menu use `await ui::push(Tech, Request::Member(0))`. The caller's
`ui::context().character` is restored when the editor closes. See the
[wearer picker](interface.md#open-a-stock-editor-from-a-picker) for an
example of using the reply to move the caller's cursor.

| Value | Meaning |
| --- | --- |
| `Request::Current` | Use the editor's normal starting selection, including any remembered row. |
| `Request::Member(position)` | Use a zero-based position in the editor's roster. Field Unison accepts only the first four formation slots. Battle Tech and Unison require an actor present in the encounter. All unlock and eligibility checks still apply. |
| `Result::Closed(position)` | The editor closed normally with this formation position selected. |
| `Result::Unavailable` | The game rejected the request before opening the editor. |

| Asset in `menu::screens` | Screen key | Required `access` |
| --- | --- | --- |
| `Tech` | `menus/tech` | `tech` |
| `Unison` | `menus/unison` | `unison` |
| `Strategy` | `menus/strategy` | `strategy` |
| `Items` | `menus/items` | `items` |
| `Status` | `menus/status` | `status` |
| `Cooking` | `menus/cooking` | `cooking` |
| `ExSkills` | `menus/ex-skill` | `ex_skills` |
| `Equip` | `menus/equip` | `equip` |
| `Synopsis` | `menus/synopsis` | `synopsis` |
| `System` | `menus/system` | `system` |

Keep the listed access on replacement controllers. Every screen using
one of these access values must implement `pub task run(request: Request) -> Result`,
including aliases under another key. Automatic entries such as Main supply
`Request::Current`. The stock battle strip supplies `Request::Current` to
Tech, Strategy, Equip and Unison. A replacement strip can await these
four editors directly. Combat checks the enabled commands, phase, story
and the selected editor's filtered roster before entry. A nested battle
screen receives `Unavailable` if it tries to open another editor.
The other stock controllers and all painters take no
arguments. Screens with `"access": "scene"` require their owning scene
or a validated operation. Go through System for Save, Load and
Customize in the field. Event calls do not enable saving.

### Follow the party cursor

When replacing `scripts/menu/party_panel.sym`, import `game::ui`,
`game::party` and `menu::main_state`. Read `main_state::first` for the zero-based
formation index at the start of the four-member window. Add the visible
slot number before calling `party::formation_at(index)` for a character
asset. Stop at `party::summary().members`. In the field, indices below
`party::summary().active` are active members. Later slots hold reserves.
This count is the formation size capped at four. In battle, Unison can
show a reserve on the fourth row when only three actors are present.
The cursor can clear that reserve's assignment, but opening Unison with
`Request::Member(3)` returns `Result::Unavailable` in that encounter.
To find a character's slot, call `party::position(who)`. It returns −1
when the character is outside the formation.

Both controllers and painters pass a `party::Actor` to `party::member`
and `party::stats`. Choose the variant that matches your index.

| Actor | When to use it |
|---|---|
| `party::Actor::Formation(index)` | Follow the current formation, as in the [party rows](interface.md#change-main-and-the-party-panel). |
| `party::Actor::Member(index)` | Follow a particular member by the full roster index returned in `party::member(actor).index`. A Tech shortcut can name someone outside the formation. |
| `party::Actor::BattleActor(slot)` | Read a battle roster slot. In combat, `scripts/menu/tech_layout.sym` uses this variant for stats from the encounter's equipment. |

Return page actions unchanged from `party_panel::navigation` to keep
the scrolling rules in `scripts/menu/roster.sym`.
The shoulder buttons and mouse wheel move up to four slots at once, keeping
the cursor in the same position on screen. Moving past an edge one member
at a time scrolls by one slot. The following layout pass sees the new window.
`ui::context().character` gives the selected formation index and
`party::formation_at(ui::context().character)` identifies that member.
Read `main_state::swap` for the index marked for exchange, even when
it scrolls out of view. A value of −1 means no swap is pending.

In a field menu, pass a formation index to `items::apply(item_id, slot)`
to use an item during an update. For an item asset, convert it to an
ID with `items::id(item)`. Pass the result of `items::apply` to `ui::cue`
for success or error feedback.

### Draw a party member

The `mods/animated-party` example uses the same window and
selection preferences as the rest of the menu. Import `game::paint`,
`menu::widgets` and `menu::pixels` for these calls in the controller.

| Call | Effect |
|---|---|
| `paint::frame(x, y, w, h, false, false, paint::WindowStyle::Dim)` | Draw a darker reserve window at `f32` coordinates. |
| `widgets::arrow(down, x, y)` | Show a blinking down arrow when `down` is true or an up arrow otherwise. Use `f32` coordinates. |
| `pixels::gauge(x, y, digit_width, height, tp, value, max)` | Draw a TP or HP gauge with numbers. Allow eleven digit widths. |
| `paint::status_portrait(who, x, y, w, h, start, end, alpha)` | Scale the character's Status artwork to the rectangle. Hold opacity `alpha` (0–255) until `start` units below the top, then fade to zero at `end`. Use `0 <= start < end <= h`. Characters without Status artwork skip this draw. |
| `paint::member(who, x, y, z, pose, paint::Facing::Camera)` | Place the actor's feet relative to the viewport. The average direction of the equipped costume's idle head motion faces the camera. Models without a head bone keep their original orientation. |
| `paint::preload_member(who)` | Keep a formation member ready for scrolling without displaying them or reserving space. |

Draw the portrait before the scene so it appears behind the animated model.
Wrap the portrait in `paint::clip(x, y, w, h)` and `paint::end_clip()` to crop it.
Place the two member calls inside `paint::begin_scene(name, x, y, width, height)`
and `paint::end_scene()`. Only one unclipped scene is available per frame.

### Replace the opening title menu

The title selector runs `menus/title` before a save has been loaded. Override
`scripts/menu/title.sym` to change it. The stock script reads
`title::sample()` for the title clock, save availability, launch options and
input. Buttons are neutral during the opening layout. Up, Down and Confirm
use the title's repeat timing. Custom selectors also receive Left, Right,
Cancel, Menu, Alternate and tab presses.

The script owns the reveal, selection and highlight animation. Both programs
import `menu::title_state` to share values such as `title_state::selected`.
If you replace only the controller, keep updating `selected`, `opacity`,
`pulse` and `growth` for the stock painter. The four entries in `growth`
measure each command's expansion in tenths of a pixel.

After the opening layout, call `title::launch` once per update at most.
Pass `Destination::NewGame`, `Destination::Load` or `Destination::Customize`.
The action starts when the update succeeds. Load and Customize run
`menus/load` and `menus/customize` without a party checkpoint.

To open Load and start the selector again with fresh locals, use
`title::launch(Destination::Load); return;`. To resume with the same locals
when the submenu closes, use `await ui::next_tick();` after launching.
Changing language, returning from `run` or holding Menu and Cancel together
for 120 ticks restarts the selector with neutral input and fresh locals.
The title clock continues and the selector keeps its `visit` and `session`
values. Load, Customize and gameplay menus share `session` values with the selector.

`scripts/menu/paint/title.sym` imports `game::view` to place the artwork
on redraw. It reads the completed opacity from `title_state::opacity` and
reads the same field again after `let alpha = paint::prediction(true).alpha;`.
This switches typed state reads to the adjacent tick when available.
Call `paint::prediction(false)` to return to the completed frame.
The title uses `alpha` to blend these samples. For menus that draw
both endpoints, see [scrolling lists](interface.md#animate-a-scrolling-list).
Loop over `0 .. view::title_slot(0).count` and read each slot with
`let art = view::title_slot(slot);`. Its `row` gives the choice index
or −1 for decorative art. Read
`art.images[variant]` and `art.sizes[variant]` with the same variant
(0 for normal, 1 for selected). The script sets the tint and draws the image
with `paint::texture(Texture::Layer(slot, image, opacity, glow), 320.0, y, w, h)`.
Edit the horizontal center of 320 to shift the whole group. To move just the logo,
[change its top edge](interface.md#move-the-title-logo). For a complete
paint script, try the [steady glow example](interface.md#give-the-selected-title-command-a-steady-glow).

## Model behavior

[Inspect](resources.md#read-a-definition) `models/previews/monsters/sword-dancer-0191/model.jsonc`.
The `behavior` value `preview::sword_dancer::apply` points to the
`apply` function in `scripts/preview/sword_dancer.sym`. The function
takes no arguments and returns no value. This excerpt hides the tail until
the second victory.

```text
script model;
use model;
use game::story;
use std::story::StoryFlag;
use std::model_nodes;

pub fn apply() {
    if !story::flag(i32(StoryFlag::SecondSwordDancerDefeated)) {
        model::set_scale(model::node(model_nodes::SwordDancerTail), 0.0, 0.0, 0.0);
    }
}
```

The preview recalculates overrides for this instance each menu tick.
Use `model::elevation()` to read its height and `model::set_translation(x, y, z)`
to position it. The model host has no waits or progress writes.

`model::node` takes a string label on the body or outline. Attachments
are excluded. For duplicate labels select `"bone#0"`, `"bone#1"` and so on.
Escape a literal `#` as `##`. Missing or ambiguous targets produce an error.
Reopen the preview to pick up edits to its existing script.

## Editing original scenarios

Open the `.sym` named by the field, skit, battle event or world document.
In `events`, follow the event kind and key to the task. If several records
match, the first wins. Use `call pause;` to run a task that ends with
`return;`. Use `end;` to finish the event. For example, a short wait in
a scenario with `use std::scenario;` looks like this.

```text
pub task pause() {
    native::yield_command(scenario::WaitCondition::Ticks, 30);
    return;
}
```

Scenarios import generated `std` modules. To share tasks within a scenario,
[split it with include](scripts.md#split-a-field-into-puzzles-and-cutscenes).
All parts share names, labels, memory and a message table. Different events
can read and write the same `memory` addresses. For progress that must
survive leaving the field use a [named flag](martel-chamber.md#put-a-chest-in-the-east-gallery).

### Calculations and branches

- Keep `result =` on a call that consumes its return value. A bare call
  leaves any returned value on the operand stack. Reuse the current
  calculation with `if (result)` or `argument result;`. To use it in
  arithmetic, store the calculation in memory first.
- Each running event also has six independent result registers. For a
  position query, slots 0 through 2 give X, Y and Z.
  `native::read_result_register(scenario::ResultRegister::Slot1)`
  reads the second slot. Read it before another query overwrites it.
- Both sides of a scenario `&&` run. In a `switch`, use
  `case (condition) when (guard) { ... }` to run the guard only after
  the condition succeeds. Cases fall through to the next body unless
  you exit explicitly.

```text
switch {
    case (memory::i32[0x0808] == 4) {
        call pause;
        break;
    }
    case (memory::i32[0x0808] >= 1) when (memory::i32[0x0808] <= 2) {
        call pause;
        call pause;
        break;
    }
}
```

Here the address must already hold the value to test. `break;` exits the
nearest loop, switch or `block`. Use `break 2;` for two levels. A `block`
runs once. Keep the existing loop form and any trailing `;` in
`if (condition) { ... };` when matching imported jumps. That semicolon
preserves a jump over an empty else branch.

### Editing dialogue

Follow `primary_message: u16(speaker)` and `secondary_message: u16(greeting)`
in a `native::configure_dialogue` call to the corresponding table.

```text
auxiliary:
messages32 {
    speaker = u"Lloyd\0";
    greeting = u"Wait" + message_control(scenario::MessageControl::Delay, 5) + u"!\nReady?\0";
}
```

Imported scenarios usually end in `// localized messages`. Edit the
matching [language table](scripts.md#change-a-single-line) to change one
translation. Preserve the existing `auxiliary:` label location, table width
(`messages16` or `messages32`) and trailing padding such as `zeros(10)`.

| In a scenario table | Meaning |
| --- | --- |
| `u"..."` or `j"..."` | UTF-8 or Shift-JIS. Keep one prefix throughout the table |
| `\0`, `\n`, `\f`, `\xHH` | Explicit terminator, line break, page break, byte in hexadecimal |
| `first = second = u"Hello!\0";` | Two consecutive slots share one body |
| `+` | Join literal fragments and inline controls in a scenario message |

Slots start at zero in declaration order. Changing text length adjusts
later byte offsets. Reordering lines changes numeric references, including
some node and door names. Rename a label and its callers together across
all languages. Keep any raw `data` with `hex("...")` intact.

### Resource arguments in scenarios

A resource argument accepts a [directory key](resources.md#three-names-for-an-item)
directly or through a typed `asset` declaration. This example uses the
formation supplied by [Moonlit Pass](fields.md).

```text
script scenario;
use std::battle;
asset Sentry: Formation = "battle/formations/moonlit-pass/sentry";

events { entry challenge; }

pub task challenge() {
    native::audio_command("audio/music/rovers");
    result = native::start_battle_simple(
        Sentry, "battle/arenas/ossa-trail-1", battle::BattleDefeatPolicy::GameOver);
    end;
}
```

| Argument | Type | Example key |
| --- | --- | --- |
| `change_field` destination | `Field` | `fields/moonlit-pass` |
| `start_battle` music | `Music` | `audio/music/ossa-duel/quickstep` |
| `create_particle` sprite | `Particle` | `effects/moonlit-pass/beacon` |
| `configure_actor_animation` bank | `Animation` | `animations/traveller/greeting` |
| `set_character_costume` owner | `Character` | `characters/lloyd` |
| `set_character_costume` outfit | `Costume` | `costumes/lloyd/traveller` |
| `spawn_actor` fixed appearance | `FieldModel` | `models/field/characters/lloyd` |
| `change_item_count` item | `Item` | `items/apple-gel` |
| `learn_technique` technique | `Arte` | `battle/artes/ghost-wolf` |

A new key needs an entry of the right family in the enabled library.
Existing numeric resources still resolve through their bindings. Keep
commands, coordinates, live actor slots and temporary handles in their
original form.

- For `spawn_actor`, pass a character key to follow costume changes or
  a model key to [lock an appearance](models.md#bind-a-greeting).
- For `change_item_count`, a positive amount adds items and a negative
  amount removes them. The count stays between zero and the stack limit.
- For `configure_scenery_animation`, bind the bank's `scenery` section
  to `main`, `second`, `third` or `fourth` as present in the field.
  For example, `{"scenery":{"main":{"motion":"animations/water/ripples.glb"}}}`
  sets the main layer's motion.
- For [field sprites](effects.md#spin-the-moonlit-pass-beacon), set
  `scenario::EffectProperty::Orientation` with `native::set_effect_property`.
  Use 1 to face the camera. For floor rotation, mode 0 uses `RotationZ`
  or `SpinZ`, while mode 2 uses `RotationY` or `SpinY`. All three modes
  use field coordinates for position.

### Original native operations

Look up argument order and names in the
[scenario declarations](https://github.com/rowanG077/Resonance/blob/main/crates/symphonia-script/src/native.rs).
Check the [implemented operations](https://github.com/rowanG077/Resonance/blob/main/crates/resonance-events/src/native/bindings.rs)
before using an unfamiliar call. Look up named selectors in the installed
`scripts/std/`.

| Goal | Scenario call and details |
| --- | --- |
| Define a line trigger | `create_automatic_line_trigger` and `create_touch_line_trigger` take a key, two XYZ points and a height. `create_confirmed_line_trigger` adds three metadata values. |
| Run a background event | Keep the handle returned by `spawn_event(event_key)` for `release_event(event_handle)`. |
| Change party vitals | `adjust_party_vitals(mode)` takes a `scenario::PartyVitalsMode` for recovery, damage, TP drain or revival. |
| Update the synopsis | `set_synopsis_record(record_id, status, extra)` records level and time. Status 0 hides the entry. Values 1–3 choose text, falling back to the base version. Read with `get_synopsis_status(record_id)`. |
| Prepare the next camera | `select_camera(scenario::CameraSelector::NextFieldEntry)` targets the next arrival. Set angles and distance with `set_camera_orbit`. |
| Follow an actor | Use `set_camera_target_actor(actor_id)` and `set_camera_target_offset(x, y, z)` together. |
| Aim along a camera path | `camera_path_command` with `ReadAnglesToActor` takes the actor and XYZ offsets. Read angles from slots 0–2 and apply them with a separate `Rotate` command. |
| Mark a book complete | `field_system` commands 9–11 store the low bit of the argument. Resonance returns the previous flag. The original game leaves the result unspecified. |
| Set fog | `configure_camera_fog(mode, start, end, red, green, blue)` uses mode 1 for exponential-squared fog. Other modes disable it. |
| Show or hide a node | `set_actor_node_visibility(actor_id, node_index, visible)` skips index −1. |

## Authoring tools

From a source checkout, use the directory **containing** your modules
as the checker root. These examples use the installed standard modules.

```sh
cargo run -p resonance-script -- check --assets local/steam-assets scripts field::station preview::sword_dancer
cargo run -p resonance-script -- check --assets local/steam-assets --host world scripts world::rules
cargo run -p resonance-script -- check --assets local/steam-assets mods/moonlit-pass/fields/moonlit-pass scenario
cargo run -p resonance-script -- nodes local/steam-assets/meshes/monsters/sword-dancer-0191/meshes/body.glb
```

- `api field`, `api world`, `api menu`, `api paint` and `api model` list the host's available calls.
  `nodes` prints a reference module for the GLB's joint labels.
- `check` follows imports and scenario includes. Without `--assets` the
  checker generates `std` from the checkout. Use
  [`--messages-root`](scripts.md#translate-a-task-you-wrote) for split text.
  It recognizes `menu::paint::` entry modules as paint scripts. Pass
  `--host paint` for a paint program in another namespace. When checking
  a library on its own, pass `--host` to check its calls and state access
  against the host that will import it.
- `fmt --check ROOT` reports formatting differences. Omit `--check`
  to rewrite files. Limit the root to your own scripts.
- Use [`--check-mods`](scripts.md#choose-a-script-tool) for patches and
  overlays. Load the field to verify keys, arguments and
  [font coverage](interface.md#bitmap-fonts). Even text on branches
  you haven't played must have glyphs. See [when to restart](scripts.md#when-does-an-edit-take-effect).
