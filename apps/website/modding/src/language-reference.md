# SymphoniaScript reference

Check the header to find the program's entry point. For a first playable
example, follow the [trail log](symphonia-script.md).

| Header | Entry point | Where to look |
| --- | --- | --- |
| `script field;` | A named task, or a hook selected by the overworld | [Field entries](#running-authored-field-entries) and [world rules](world.md#change-travel-music) |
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

Field and model modules can import their own kind and libraries. Libraries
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

## Running authored field entries

To show the hint above, adapt the [trail log's entry patch](symphonia-script.md#connect-the-task-to-ossa-trail).
Replace the `field.entry` assignment with this one.

```text
field.entry = Some(Field::EntryTask {
    module: "errand::hint",
    task: "show",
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
  "module": "errand::hint",
  "task": "show",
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

## Model behavior

[Inspect](resources.md#read-a-definition) `models/previews/monsters/sword-dancer-0191/model.jsonc`.
Follow `behavior.module` to `scripts/preview/sword_dancer.sym`. Its `apply` function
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

- `api field`, `api world` and `api model` list the host's available calls.
  `nodes` prints a reference module for the GLB's joint labels.
- `check` follows imports and scenario includes. Without `--assets` the
  checker generates `std` from the checkout. Use
  [`--messages-root`](scripts.md#translate-a-task-you-wrote) for split text.
- `fmt --check ROOT` reports formatting differences. Omit `--check`
  to rewrite files. Limit the root to your own scripts.
- Use [`--check-mods`](scripts.md#choose-a-script-tool) for patches and
  overlays. Load the field to verify keys, arguments and
  [font coverage](interface.md#bitmap-fonts). Even text on branches
  you haven't played must have glyphs. See [when to restart](scripts.md#when-does-an-edit-take-effect).
