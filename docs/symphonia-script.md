# SymphoniaScript

SymphoniaScript runs original event bytecode and readable authored scripts against
ordinary Rust game services. Authored source compiles to an immutable program;
both execution profiles use the existing VM suspension/completion mechanism.
Scene setup supplies asset mappings; presentation consumes the resulting state.

## Crate boundaries

| Crate | Owns |
|---|---|
| `symphonia-script` | Decoding, assembly/disassembly, immutable `Program`, `NativeCall` IDs, inspection metadata |
| `symphonia-script-compiler` | Readable source, imports, static types, lowering, diagnostics and formatting |
| `symphonia-script-vm` | Checked stacks and memory, expressions, control flow, native registration, suspension |
| `symphonia-script-tools` | Source discovery and authoring commands |
| `resonance-events` | Native service implementations, verified signatures, event scheduling, actor/camera/dialogue/effect state |

The VM does not depend on game objects, scene IDs, Bevy or the native metadata
catalog. Shims operate on high-level state, without CPU, native-pointer or GX
emulation. The presentation adapter applies that state to meshes, animations,
cameras, dialogue, audio and effects.

## Readable source

Authored `.sym` files use UTF-8 text, ASCII identifiers and conventional braces and
semicolons. Comments, strings and message literals may contain Unicode; that does not imply
that every character has a glyph or that arbitrary text shaping is implemented.
Text lives in the compiled module's immutable literal/template tables. A message
value contains its resource index and bounded substitution arguments, not a
mutable string heap.

```rust
script field;
use game::field;
use game::story;

message greeting = "Welcome back, Lloyd.";

pub task start() {
    if !story::flag(500) {
        await field::notice(greeting);
        story::set_flag(500, true);
    }
    await field::wait_ticks(20ticks);
}
```

Module names follow logical paths: `field::start` is `field/start.sym` under the
source root. `use` imports modules or public declarations. Imports are checked
transitively; cycles, unknown names and access to private declarations fail.

Every file starts with `script field;`, `script model;`, or `script library;`
(comments may precede it). The checker selects the native API from this declaration,
and preparation rejects an entry for the wrong host. Field and model scripts may
import their own kind or libraries. Libraries may import other libraries and use
the importing entry's native API. Check a library requiring host services through
its field/model entry. Headers are required; there is no command-line mode override.

Implemented language constructs:

- Typed `fn` and suspendable `task`, arguments, return values and private locals.
- Owned child tasks through `spawn`, with typed `Task<T>` handles and explicit joins.
- Non-suspending `defer { ... }` blocks for orderly lexical-scope cleanup.
- `let`, `let mut`, assignment, arithmetic, bitwise and Boolean expressions.
- `if`/`else`, `while`, `for` over integer ranges, fixed arrays or host collections,
  `break`, `continue`.
- Fixed-layout structs, enums with optional integer discriminants and tuple payloads,
  fixed arrays and `Option<T>`.
- Exhaustive statement `match`, including payload bindings and wildcard arms.
- `i32`, `f32`, `bool`, `string`, `Ticks`, `Message`, and native-declared handles/assets.
- Explicit `i32(...)`, `f32(...)` and `ticks(...)` conversions. `20ticks` is a
  duration literal. Integer overflow and invalid arithmetic are runtime faults.
- Literal/array constants, named messages and typed logical asset declarations.
- Typed message templates with named number, character-name and item-name substitutions.

Enums declare numeric identities directly: `enum Model { Portal = 1, Caravan = 11 }`.
Omitted discriminants start at zero or increment the previous value. Discriminants
must be unique signed 32-bit integers. A fieldless enum converts explicitly with
`i32(value)`; integers cannot be cast into enums. Different enum types remain
incompatible even when their discriminants coincide.

Records and arrays have value semantics and compile to fixed local slots. They can
be passed to and returned from functions. Fields and array elements can be mutated
only through mutable locals. General dynamic lists, string manipulation,
closures and recursion are not supported.
Nested dynamic indexing currently requires an intermediate local.

Persistent variables are declared in source with an explicit type and default:

```rust
enum Stop { Triet = 54, Hima = 55 }
state stop: Stop = Stop::Triet;

pub fn move_caravan() {
    stop = Stop::Hima;
}
```

`state` supports `i32`, `f32`, `bool`, `Ticks`, fieldless enums and typed asset
references. For example, a field module can use an item as the default prize.

```rust
use game::items::Item;
asset AppleGel: Item = "items/apple-gel";
state prize: Item = AppleGel;
```

An assignment to `prize` stores the item's resource family and full key.
If the key is unavailable at load time, the script reads its declared
default. Saving again preserves the original reference. It returns with
the item unless the script has since assigned another value to `prize`.

Reads and assignments use the declared type, including across imported library
functions. They validate scalar domains, enum discriminants and asset types.
A state's qualified declaration name is its save key, independent of the
caller's compiled program or VM instance. Keep names and enum discriminants
stable across versions. Save compatibility is not guaranteed during pre-alpha.
Strings, messages, runtime handles and aggregate values cannot be persisted
this way. State is private unless exported with `pub`. It cannot initialize
a constant.

Game hosts preserve these values through field/world transitions and save/load.
The VM delegates storage through `Host::load_state` and `Host::store_state`, without
knowing game-specific variables. Hosts without persistent storage reject state
access; the overworld's presentation refresh exposes it read-only. World entry
hooks commit their state changes only after the complete hook succeeds.

Resource names are ordinary constants, scoped by their module:

```rust
pub const Tail: string = "Bone_sippo01";
pub const TailVisible: i32 = 147;
pub const WingsVisible: i32 = 148;
```

These have exactly the same types as their literal values. Scripts may define and
import more constants without extending an enum or changing native declarations.
Native services validate requested resources when used; the standard library is
a collection of useful names, not a closed set of permitted values.

Quoted literals produce immutable `string` values unless the expected type is
`Message`. Strings are interned once per compiled module and do not allocate during
execution. They are separate from dialogue messages and do not require glyph
preparation. Existing payload enums keep their tagged, fixed-layout representation.

`!` performs Boolean negation or integer bitwise complement, according to its
operand type.

Duration conversions and arithmetic reject negative results immediately, before
the value can reach a comparison, return or native call. Integer overflow and
division by zero remain explicit faults.

Entry arguments supplied by Rust or field metadata are checked before activation,
including scalar domains inside records, arrays and selected enum/option payloads.
Booleans must be `0` or `1`, ticks cannot be negative, and float bit patterns must
be finite. Invalid tags, message resources and nonzero inactive payload padding
are rejected as well. Host services still own handle lifetime and asset identity.

`await` checks that the called task or native is suspendable and that its caller
is a task. It lowers to ordinary calls: the VM already retains its continuation
while a native waits. An authored `fn` cannot call a task without `await`, and
cannot itself use `await`. No Rust futures or generated asynchronous state machine
is involved.

`spawn` starts an authored child task through the host's existing event scheduler:

```rust
pub task start() {
    let child: Task<i32> = spawn work(7);
    let value = await child;
}

task work(value: i32) -> i32 { return value * 2; }
```

Only tasks may spawn or join. `Task` denotes a child with no return value;
`Task<T>` carries the child's fixed-layout result. Handles stay in local variables:
they cannot cross function parameters/results or enter records, arrays or options.
The scheduler checks parent ownership and permits one successful join per handle.
A completed child joins immediately; a pending child suspends through the same VM
continuation mechanism used by native waits. Returning or cancelling the parent
cancels its unfinished children and their owned operations. There is no detached
task mode or additional asynchronous executor.

`defer { ... }` runs at orderly block exit, including `return`, `break` and
`continue`. Defers run in reverse registration order, with inner scopes first.
Names bind where the defer is declared; the cleanup reads their values at exit.
A return expression is evaluated before cleanup. Cleanup cannot await, spawn,
return, or break/continue an enclosing loop; loops inside cleanup work normally.
The compiler emits ordinary synchronous instructions, without adding VM callbacks.
Cancellation and faults do not run arbitrary deferred script code: engine-owned
operation scopes remain responsible for releasing resources on those paths.

Read-only collections let host services expose rosters without creating a script
heap. A host may provide an actor view that supports `for actor in scene::actors(view)`;
collection types and operations come from its native declarations.

The host declares `Type::Collection { name, element, count, get }`, naming ordinary
non-suspending natives with signatures `count(collection) -> i32` and
`get(collection, i32) -> element`. Elements occupy one scalar slot; nested
collections and message values are not collection elements. The compiler checks
these signatures and evaluates the collection expression and count once at loop
entry. Each iteration obtains its element through `get`, preserving host order.
The host owns the view and validates lifetime, nonnegative counts and indices;
stale views and out-of-range accesses fault rather than skipping elements. A view
can remain in locals across waits when its host permits that lifetime. This adds
no VM collection allocation, indexing or mutation API. Explicit count/get calls
remain useful when a script needs original roster slot indices or a fresh roster
on each update.

### Message templates

Templates declare their arguments and use named placeholders:

```rust
use game::characters::Character;
use game::field;
use game::items::Item;
use game::text;

asset Lloyd: Character = "characters/lloyd";
asset AppleGel: Item = "items/apple-gel";

message found(who: text::Character, item: text::Item, count: i32) =
    "{who} found {count} × {item}.";

pub task start() {
    let line = found(text::character(Lloyd), text::item(AppleGel), 3);
    await field::notice(line);
}
```

`text::character` and `text::item` validate the asset references and return distinct
reference types. Passing an item where a character is expected is a compile error.
Rust dialogue services resolve character references using current party names and
item references using the item database when the notice opens. Numbers are signed
`i32` values formatted in base ten without grouping, padding or locale rules.

Within a parameterized template, `{{` and `}}` produce literal braces. Unknown
placeholders, unmatched braces, duplicate parameter names, unsupported argument
types and incorrect calls are errors. Quoted literals in a `Message` context and
declarations such as `message greeting = "Hello.";` remain literal dialogue text;
their braces are not parsed.
An explicit zero-argument template, `message greeting() = "{{Hello}}";`, uses the
template escaping rules.

`MAX_MESSAGE_ARGUMENTS` is eight. Every message occupies nine slots: its immutable
resource ID and eight argument slots, with unused slots zeroed. Messages have value
semantics, can be retained across waits, passed to functions and returned from
functions. Imported public templates use the same rules. Rust native inputs are
flattened according to these widths and checked before dispatch. Constructing a
message remains a source-language operation; native returns cannot contain messages.

No format expressions, arbitrary string concatenation or string allocation is
available in the VM. Preparation checks template literal chunks and all required
substitution glyph banks before activation, including decimal digits and the
supported character-rename alphabet.

### Native declarations and compilation

An authored `NativeDeclaration` supplies the symbolic name, opcode, argument and
result types, and whether the operation may suspend. The same declaration feeds
the compiler and `NativeBindings::register_typed`. `Host::AUTHORED_NATIVES` keeps
this ABI separate from the scenario `Host::NATIVES`. Fully qualified native types,
such as `game::text::Character`, resolve through ordinary imports.

Native settings and tables can use fixed layouts: `Type::Record { name, fields }`
declares named `NativeField { name, ty }` members, and
`Type::Array { element, len }` declares a fixed array. `Type::Enum { name, variants }`
uses `NativeVariant { name, tag, payload }` to expose an ADT directly. These types
may nest. Enum values contain the declared tag, the selected payload, then zero
padding to the widest payload. Invalid tags, payload types and padding fail at
both host and script boundaries.
Scripts use their ordinary value syntax, such as `settings.rows[index].age`,
and can copy, edit and pass these values to source functions or native calls.
Every boundary validates flattened slot counts and the nested scalar domains;
there is no mutable host object or script heap behind a returned record.

Handlers return these immediate values as `NativeResult::Values(Vec<i32>)` in
field/element order. `Continue(Option<i32>)` handles scalar and scenario results.
Aggregate native results cannot suspend. Native value layouts occupy 1–1024
slots, argument lists remain bounded to 64 slots, and malformed/recursive
layouts or mismatched returned values fail explicitly. Collection views remain
opaque host handles; they are distinct from these copied fixed arrays.

The compiler's `compile(entry_module, resolver, declarations)` returns a checked
`Program`, its kind and static asset references. It has no game-engine or
filesystem dependency. Each scene preparation compiles the selected sources
again. A running task owns its program until it finishes. Compilation errors
fail the new preparation without replacing the active program.

Assets declared in source are dependencies, not files generated by compiling.
For example, a host declaring `scene::Texture` can accept:

```rust
asset portrait: scene::Texture = "characters/portrait.ktx2";
```

Event implementations remain checked-in source. Editing them does not require
recooking geometry, textures, parameters or other unchanged assets.

### Translating authored scripts

For a field module or a library it imports, keep the logic, asset keys and
imports in one `.sym` file. For example, save this as `my-mod/scripts/field/find.sym`.
End the marker line with a newline.

```rust
script field;
use game::field;
use game::items;
use game::text;

asset reward: items::Item = "items/apple-gel";

pub task start() {
    await field::notice(greeting);
    await field::notice(found(text::item(reward), 3));
}

// localized messages
```

Mirror the module's path under each language and replace the extension.
Save these declarations in `my-mod/localization/english/scripts/field/find.messages`.

```rust
message greeting = "Look here!";
message found(item: text::Item, count: i32) = "Found {count} × {item}.";
```

In `my-mod/localization/french/scripts/field/find.messages`, the same
item can come before its count. The item name comes from the selected
item database when the notice opens.

```rust
message greeting = "Regarde !";
message found(item: text::Item, count: i32) = "Objet trouvé : {item} × {count}.";
```

Keep names, visibility and parameter types in sync. The translation accepts
literal `message` declarations and templates, including `pub message` for
imports. The loader uses English when the selected file is absent.
Use a sibling `.messages.patch` to change individual lines in an inherited
translation. A mod can register another language with a file such as
`my-mod/localization/dutch/language.jsonc` containing `{"label":"Nederlands"}`.

The same script can play a [separately selected dub](cooked-library.md#add-a-dub-in-a-mod).
Use one sound key in the script and put a translated recording at the same
path under `localization/<audio-language>/audio/`. Text and images follow
the player's text setting even when the audio setting differs.

Check each translation against the shared script with the game host.

```sh
cargo run -p resonance-script -- check --messages-root my-mod/localization/english/scripts my-mod/scripts field::find
cargo run -p resonance-script -- check --messages-root my-mod/localization/french/scripts my-mod/scripts field::find
```

The checker reads only the selected modules, their imports and included
scenario parts. Each of those files that ends with `// localized messages`
needs a complete table in the requested directory. Other translations can
be unfinished. The checker reads the directory directly, so use the game
to test mod layering, English fallback and resource availability.
Pass a specific `.messages` path to the game's `--check-mods` option to
apply the enabled patches and validate the resulting table.
For a split scenario, pass the same `--messages-root DIR` option to `fmt`
to resolve message labels. Formatting writes only the shared `.sym` files.

### Authoring tools

```sh
cargo run -p resonance-script -- check scripts preview::sword_dancer
cargo run -p resonance-script -- api model
cargo run -p resonance-script -- fmt --check scripts
```

The game command selects the native API from the script's mode. Use
`check --host world scripts world::rules` for overworld rules, which have a
separate runtime API. `api field`, `api world`, and `api model` print each host's declarations.
The engine-independent `symphonia-script-tools` binary can also check pure modules
with an empty native API. Formatting validates syntax first, preserves comments
and UTF-8 text, and is idempotent. Diagnostics include module, line and column;
authored runtime errors can resolve their script call stack back to source.

`resonance_game::authored::PreparedEvent` joins compilation, required-resource
validation and starting an event in the existing scheduler. Its explicit entry
includes the module, task and arguments.

### Running authored field entries

Field entries use ordinary content mod layers. Put the script above at
`my-mod/scripts/field/start.sym` and add an `entry` binding to the selected field's
`field.jsonc`, or preserve its other settings with an adjacent `field.patch.sym`:

```rust
script assets;
use assets::Field;

pub fn patch(original: Field) -> Field {
    let mut field = original;
    field.entry = Some(Field::EntryTask {
        module: "field::start",
        task: "start",
        arguments: [],
        on: Field::EntryWhen::Arrival,
    });
    return field;
}
```

Enable the directory with `--mod my-mod`. `arrival` (the default) runs once
after arriving from another field; `entry` also runs after restoring a save.
Both wait for the first player-controlled update after presentation is ready.
The event owns foreground control while it runs, and saves are unavailable
while it is queued or active. Omit `entry` to leave that field without an
optional entry task.

On field entry, workers compile the scenario, field services and optional
entry task alongside graphics and audio preparation. The workers share the
same source bytes for each path during that load. Save edits to an existing
script or import in the selected directory and re-enter the field to try them.
The field binding itself is metadata and changes at startup.
Compilation, argument-type and missing-glyph errors fail preparation.
Message literals and typed substitutions are checked against the field's prepared
font, including item/character labels, the rename alphabet, signed integer digits
and branches not reached during the current playthrough. Declared resource
arguments validate against the final namespace. Static assets are prepared before
activation; tasks read no loose files or compile code during playback.

## Model behavior

Maintained model scripts are embedded into the cooker with `include_str!` and
published verbatim under `<assets>/scripts`. Model documents select named resources
and entry functions; they supply no function arguments. Preparation resolves named
nodes and validates entry signatures without executing behavior. The preview
worker reads and compiles the selected scripts, including mod overrides,
before the renderer activates the preview. Edit the existing file in a
directory mod and reopen the preview to run the change.

The numeric standard definitions are generated from the shared
[`symphonia-constants`](../crates/symphonia-constants/README.md) Rust enums during
cooking. They cover story flags, characters, fields, music, items, monsters,
figurines, world landmarks and travel. The generated `.sym` enums retain the
explicit discriminants; there is no separately maintained script catalogue.
For example, `i32(std::story::StoryFlag::SecondSwordDancerDefeated)` is 147,
`i32(std::characters::CharacterId::Lloyd)` is 1, and
`i32(std::items::ItemId::MemoryGem)` is 491. Script services still accept raw
numbers, so mods can introduce identities without changing the Rust enums.

Model nodes are string labels, not numeric IDs. `resonance-script nodes MODEL.glb`
generates an optional reference module from a published GLB skeleton. Cooking
generates only the small set of semantic aliases used by shipped behaviors in
`std::model_nodes`. No checked-in skeleton catalogue or hash registry is needed.
`model::node(name: string)` accepts
constants or literals and returns a node handle. Preparation resolves the
program's interned names into body/outline targets, excluding attachments; calls
use those prepared indices. Requesting an unknown or ambiguous name fails with a
script location. Duplicate names use zero-based occurrence suffixes (`bone#0`,
`bone#1`); a literal `#` in a source name is escaped as `##`.
The host also provides `model::elevation() -> f32`,
`model::set_translation(f32, f32, f32)` and
`model::set_scale(model::Node, f32, f32, f32)`. Entries are parameterless synchronous
functions without a return value. For example:

```rust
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

Operations affect only the current
instance. Preview evaluation produces fresh overrides once per menu tick, with
a bounded instruction budget; it cannot suspend or mutate game progress.

Use `resonance-script check scripts preview::sword_dancer` to check against the
standard library generated from Rust, and `resonance-script api model` to inspect the native API.
Adding `--assets ASSETS` checks against cooked `std` exclusively, ignoring local
standard-library files. Both field and model runtime preparation resolve `std`
from the current captured content. Library modules declare `script library;` and
can be imported by either script kind.
Edit the installed `scripts/` files directly or provide those paths in a mod
directory. Each new preparation reads the selected gameplay scripts and
imports. Restart to add or remove paths, change mod order, or
apply metadata, `.patch.sym` or `overlay.sym` edits. A helper shared with a
metadata patch can affect gameplay on re-entry, while the metadata keeps the
result computed at startup. Missing or invalid required modules fail preparation.
Field-entry bindings and shared/model script overrides use the same ordinary
content mod layers.

## Scenario native registration

`NativeCall` is a `#[repr(u8)]` enum covering the 233 catalogued native calls.
Discriminants are their bytecode IDs. `TryFrom<u8>` checks conversion;
`NativeCall::ALL` lists them. Interpreter control flow has separate `Op` variants.
The [retail declarations](../crates/symphonia-script/src/native.rs) generate both the enum
and the inspection registry. Each argument pairs its name with its audited script type.
An underscore leaves its word type unspecified. Calls with unresolved semantics retain
`UnknownXX` names instead of guessed behavior. An enum variant does not grant a script access to a handler.

The supported ABI is declared once in
[`native/bindings.rs`](../crates/resonance-events/src/native/bindings.rs):

```rust
SetActorPosition(4) -> () = dispatch;
ChangeItemCount(2) -> i32 = party;
ChangeField(5) -> () = field;
```

Each row supplies the typed ID, argument count, return type and service handler.
Service handlers match named variants; there is no fallback chain of numeric
signature lookups.

The declaration builds `Host::NATIVES`, a `NativeBindings<Self>` constant. The
VM's generic `register` API accepts a bytecode ID, argument count, return flag
and function pointer. The game-specific declaration converts enum IDs to bytes
at this boundary. Registration needs no allocation or runtime initialization;
duplicate IDs and signatures larger than the argument stack fail at compile
time. Host state can borrow the active world, resources and instance registers.
An empty host table is used to evaluate dialogue expressions without native
capabilities.

When a native instruction executes, the VM looks up its binding before touching
the argument stack. It passes only that signature's argument tail to the handler,
preserving outer arguments during nested calls. Unregistered calls fail with the
instruction address and bytecode ID. Handler errors additionally include the
semantic call name and arguments.

To implement another service:

1. Use its existing `NativeCall` variant, giving an unresolved ID a semantic name
   once its behavior is understood. Keep the discriminant unchanged.
2. Implement the shim using game state and add its verified signature/handler to
   `native/bindings.rs`. Inspection metadata (`NativeProcedure`) does not supply
   default runtime implementations or return values.
3. Test the resulting state and completion behavior. Validate original events
   with the local assets and oracle fixtures that exercise the service.

## Scenario execution and shared completion

The VM checks the 64-value, 64-argument and 16-call limits, memory ranges, access
widths and instruction targets. Arithmetic preserves the bytecode's 32-bit
integer and shift semantics. Invalid operations, unsupported calls and exhausted
instruction budgets are errors. Halt and failure are terminal.

Handlers return `NativeResult::Continue(value)` or `NativeResult::Suspend`.
Immediate and deferred return values must match the registered signature.
A suspended call must be completed exactly once before execution resumes.
The scheduler supplies the corresponding wait condition: time, movement,
animation, dialogue, choice, movie, voice or field handoff.

The scheduler uses stable slot order, a 32-instance limit, 8,192 instructions
per resume and 32,768 per update. Instances share script memory. Each instance has
its own VM stacks and six native result registers. Resource/event handles are Rust
IDs. Scene readiness gates script execution while dependencies are prepared.

`native::read_result_register(scenario::ResultRegister::Slot1)` reads the second
result from the last call that wrote that slot. For example, an EX gem query
stores the level and skill in slots 0 and 1. A ring query uses the same slots for
mode and variant. A position query writes X, Y and Z to slots 0 through 2.

## Editing original scenarios

Installed original scenarios use readable `scenario.sym` source with
`script scenario;`. Preparation compiles the selected script, its dialogue
and the captured standard modules. Edit a directory mod and replay the skit
or re-enter the field. For a cutscene inside a field program, reload the
field itself.

### Split a scenario across files

Keep the `script scenario;` header and event table in the entry file named
by `field.jsonc`. Put `include` between top-level declarations. For example,
the following `scenario.sym` calls a task in another file.

```rust
script scenario;
use std::scenario;
events { entry entry; }

pub task entry() {
    call pause_for_arrival;
    end;
}

include "cutscenes/arrival.sym";
```

Create `cutscenes/arrival.sym` relative to `scenario.sym` and add the task.
Only the entry file needs a script header.

```rust
pub task pause_for_arrival() {
    native::yield_command(scenario::WaitCondition::Ticks, 30);
    return;
}
```

Each path is relative to the file containing the directive. Use a sibling
or a subdirectory, forward slashes and the `.sym` extension. Parts can
include other parts. Include each file once. For the module checker and
formatter, use identifier names such as `gate_switches.sym`.

The compiler reads declarations in place. Tasks and event targets can refer
forward across files. Declare imports and assets before use. All parts share
task names, labels, VM memory and one message table. You can move the entire
`auxiliary:` section into a final `include "dialogue.sym";`. To preserve
the binary when splitting an imported scenario, keep the same declaration
order and replace each moved block with its include at that exact position.
If you move `// localized messages` into `dialogue.sym`, rename each
language's table to `dialogue.messages` at the matching relative path.
With `scenario compile`, the `--messages FILE` option supplies the table
wherever the marker occurs.

### Reading calculations and branches

`result = expression;` stores the value of the current VM calculation.
An ordinary assignment or increment can stand alone. A call written as a
statement leaves any returned value on the operand stack. Keep the explicit
`result =` when editing a call that consumes its return value. A branch or
argument can reuse the previous calculation directly with `if (result)` or
`argument result;`. The VM cannot use that value as an operand in arithmetic.
The six native result registers described above are independent.

The exporter reconstructs branches where their original instructions can be
reproduced exactly. A trailing semicolon in `if (condition) { ... };` preserves a
jump over an empty else arm. `while (condition)` has a direct exit. `loop`,
`loop while (condition)`, `for`, `switch` and `block` have a shared exit.
A `block` runs once. `break;` exits the nearest loop, switch or block and
`break 2;` exits two levels. Other jumps retain explicit labels.

Each `case` tests a condition. A `when` guard runs only if that test succeeds.
This matters because the VM evaluates both sides of `&&`. Cases fall through
into the next body unless they exit. In this example the first iteration
skips the update and the two cases each have an explicit exit.

```rust
for (memory::i32[0x0808] = 4; memory::i32[0x0808] > 0; memory::i32[0x0808]--) {
    switch {
        case (memory::i32[0x0808] == 4) {
            native::discard_value(1);
            break;
        }
        case (memory::i32[0x0808] >= 1) when (memory::i32[0x0808] <= 2) {
            native::discard_value(2);
            break;
        }
    }
}
```

### Editing dialogue

The named table at the end of the scenario supplies the dialogue for
fields, skits, battle events and world scripts. Each running program retains
its own text until the next preparation.

Imported scenarios with dialogue share one `scenario.sym` across all five
text languages. Its last line is `// localized messages`. The loader appends the selected
`scenario.messages` file there before applying any
[unified script diffs](cooked-library.md#dialogue-text-and-controls).
For example, the German table for `fields/iselia-0332/scenario.sym` is
`localization/german/fields/iselia-0332/scenario.messages`.

To change one language, add a unified diff at the table's path with
`.patch` appended, or provide a complete replacement table at the same
path under your mod. Keep every line name and its position. The file
contains one message table and optional zero padding. Put tasks, imports
and event declarations in the shared script. A diff that changes a line
of English dialogue requires that English text to be present when applied.

For example, a call to `native::configure_dialogue` can use
`primary_message: u16(speaker)` and `secondary_message: u16(greeting)` with
these definitions.

```rust
auxiliary:
messages32 {
    speaker = u"Lloyd\0";
    greeting = u"Hello!\nHow are you?\0";
}
```

Each name gets a zero-based slot in declaration order. Rename a generated
name such as `line_0001` and its references together. Changing the text length
automatically moves later byte offsets. Preserve the order when code indexes
the table numerically. `first = second = u"Hello!\0";` reserves two slots
that point to one body. Keep the original table width (`messages16` or
`messages32`) and any trailing padding such as `zeros(10)` for byte equivalence.
Node and door names can also refer to entries in this table.

Scripts can use `j"…"` to preserve Shift-JIS bytes. The Steam importer
converts Shift-JIS and Windows-1252 text to UTF-8 and writes `u"…"`
literals in a `messages32` table. It preserves aliases, message indices and
executable addresses when the text expands. The compiler uses the literal prefix to decode identifiers
and dialogue when it links the program. Use one prefix throughout a table.

Keep the explicit `\0` terminator. Use `\n` for line
breaks, `\f` for pages and `\xHH` for a literal byte. Join text and inline
expressions with `+`, for example `u"Wait" + message_control(scenario::MessageControl::Delay, 5) + u"!\0"`.
Use `hex("…")` in raw `data` blocks for binary payloads such as skit trailers.

To verify an imported library and export its readable scenarios, choose a
fresh output directory. This checks byte equivalence and refuses to overwrite
existing files. The export combines each Steam script with its English
table, so a mod using that export always displays English dialogue. Load
the directory before any mods that patch these scripts.

```sh
cargo run -p symphonia-script-tools --example verify_cooked_sources -- \
    local/steam-assets --write-sources local/readable-scenarios
resonance --assets local/steam-assets --mod local/readable-scenarios --mod mods/ossa-duel
```

### Resource arguments in scenarios

A resource argument accepts the library-relative directory of its entry
document. Give new resources distinct paths under your mod's name. No numeric
slot or edit to a shared bindings file is needed. A path can appear directly
in a call, or you can name a typed resource once at module scope.

```rust
script scenario;
use std::battle;

asset Sentry: Formation = "battle/formations/moonlit-pass/sentry";

events { entry entry; }
pub task entry() {
    native::audio_command("audio/music/rovers");
    result = native::start_battle_simple(Sentry, "battle/arenas/ossa-trail-1",
                                         battle::BattleDefeatPolicy::GameOver);
    end;
}
```

In an installed script, a [unified diff](cooked-library.md#editing-a-script-with-a-unified-diff)
can change just `music_id: music::MusicId::Fatalize,` to
`music_id: "audio/music/ossa-duel/quickstep",`. Other uses of Fatalize still
resolve through the original music bindings. The entry
`audio/music/ossa-duel/quickstep/music.jsonc` selects the recording.

| Example call or argument | Directory key | Declared type |
| --- | --- | --- |
| `change_field` destination | `fields/moonlit-pass` | `Field` |
| `create_particle` sprite | `effects/moonlit-pass/beacon` | `Particle` |
| `configure_actor_animation` bank | `animations/traveller/greeting` | `Animation` |
| `set_character_costume` owner | `characters/lloyd` | `Character` |
| `set_character_costume` outfit | `costumes/lloyd/traveller` | `Costume` |
| `change_item_count` item | `items/momentum-ring` | `Item` |
| `learn_technique` technique | `battle/artes/ghost-wolf` | `Arte` |

For `spawn_actor`, the `resource_id` argument controls the outfit. Pass
`"characters/lloyd"` to use Lloyd’s current costume, or
`"models/field/characters/lloyd"` to show his original outfit even if he wears
Traveller. An explicit model path also keeps that appearance on scene and
interaction actors when the party changes costumes.

For `native::set_effect_property`, `scenario::EffectProperty::Orientation`
selects how a sprite turns. Use `1` to face the camera. For a sprite on the
floor, use `0` with `RotationZ` or `SpinZ` in field coordinates. Steam
imports use `2` for explicitly world-oriented sprites, so `RotationY` and
`SpinY` turn them on the floor. All three modes use field coordinates
for position.

`native::change_item_count` takes a signed `i32` amount. Positive amounts add
items and negative amounts remove them. The count stays between zero and
the item's stack limit.

For additional field artwork use `overlays/<mod>/<name>/overlay.jsonc` with
a texture catalogue and image sizes. Camera tracks use
`cameras/<mod>/<name>/camera.jsonc` with a `motion` path. Animation banks
use `animation.jsonc` with model, part and motion bindings. See
[Traveller](../mods/traveller) and [Moonlit Pass](../mods/moonlit-pass).

For `configure_scenery_animation`, target the scene section in `animation.jsonc`.
For example, `{"scenery":{"main":{"motion":"animations/water/ripples.glb"}}}`
binds a motion to the main layer. Other keys are `second`, `third` and
`fourth`. The motion can include a `joints`
map just like an actor binding. Fields use the sections they have.

Preparation checks each declared path against the effective library and its
expected resource family. The VM keeps the family and path together. Saves
retain those identities across changes to load order. Original numeric resource
arguments still use their bindings. Commands, flags, coordinates, live actor
slots and temporary handles retain their existing meanings. The original
`.ssb` binary format has no encoding for named assets, so exporting a script
that uses them reports an error.

### Original native operations

Each Rust `NativeCall` variant takes its name from the corresponding script function.

| Opcode | Scenario call | Effect |
|---|---|---|
| `0x30`, `0x32`, `0x3b` | `create_automatic_line_trigger`, `create_touch_line_trigger`, `create_confirmed_line_trigger` | Define a line by two XYZ points and a height. Confirmed triggers also take three metadata values. |
| `0x34` | `adjust_party_vitals(mode)` | `scenario::PartyVitalsMode` selects recovery, damage, TP drain or revival. |
| `0x39`, `0x3a` | `spawn_event(event_key)`, `release_event(event_handle)` | Start a background event and release its instance using the returned handle. |
| `0x72`, `0x8e` | `set_synopsis_record(record_id, status, extra)`, `get_synopsis_status(record_id)` | Status 0 hides the entry. Values 1 through 3 select its text, using the base text when an update is absent. A write also records the level and timestamp. |
| `0x92` | `field_system(command, argument)` | Book completion setters 9 through 11 store the low bit of the argument. Resonance returns the previous flag for all three. The original executable leaves the result unspecified. |
| `0xa0` | `select_camera(scenario::CameraSelector::NextFieldEntry)` | Prepare the next field's entry camera. The selected template index stays unchanged. |
| `0xa4` | `set_camera_orbit(x_degrees, y_degrees, z_degrees, distance)` | Set the orbit angles and distance. |
| `0xa6`, `0xa7` | `set_camera_target_actor(actor_id)`, `set_camera_target_offset(x, y, z)` | Follow an actor and aim at its position plus the specified offset. |
| `0xac` | `configure_camera_fog(mode, start_distance, end_distance, red, green, blue)` | Mode 1 enables exponential-squared perspective fog. Other modes disable it. |
| `0xbd` | `read_result_register(register)` | Read one of the current event's six result slots. |
| `0xc5` | `set_actor_node_visibility(actor_id, node_index, visible)` | Show or hide a model node. Index -1 skips the request. |
| `0xd7` | `camera_path_command(operation, x_or_value, y_or_value, z_or_value, timing_or_offset_z, auxiliary)` | `CameraPathCommand::ReadAnglesToActor` takes an actor followed by X, Y and Z offsets. It writes angles into result slots 0 through 2. A separate `Rotate` command applies them. |

The existing native-data tools also support readable binary round trips:

```sh
cargo run -p symphonia-script-tools -- scenario decompile scenario.ssb scenario.sym --assets local/steam-assets
cargo run -p symphonia-script-tools -- scenario compile scenario.sym edited.ssb --assets local/steam-assets
```

`--assets` selects the cooked `scripts/` definitions for named native operands.
For a localized script inside that library, it also selects the English
message table. Use `--messages` to compile another language or a standalone
copy of the shared script.

```sh
cargo run -p symphonia-script-tools -- scenario compile \
    local/steam-assets/fields/iselia-0332/scenario.sym iselia.ssb \
    --assets local/steam-assets \
    --messages local/steam-assets/localization/french/fields/iselia-0332/scenario.messages
```

The binary format carries no text encoding tag. When decompiling a binary
exported from a `u"…"` table, pass `--utf8` to recover those literals.
The default is Shift-JIS.
An unchanged decompile/compile preserves the binary's widths, registry order and
auxiliary data. Keep `.ssb` inputs/exports outside the installed library; current
entry documents select source, not these working binaries.

For instruction-level binary inspection, the lossless assembler/disassembler
remain available:

```sh
cargo run -p symphonia-script-tools -- scenario disassemble scenario.ssb scenario.ssasm
cargo run -p symphonia-script-tools -- scenario assemble scenario.ssasm edited.ssb
```

The output assembly uses `.scenario`, `.code_base`, labels, instruction mnemonics,
and `.word`/`.byte` directives. Semicolon comments show original offsets, encoded
words, and event registry entries. Known instructions include `push.s8`,
`push.s16`, `push.s32`, `load.s32`, `arg`, `proc`, `calc`, `jump`, `call`,
`branch_false`, `ret` and `end`. Integer operands accept the shown hexadecimal or
decimal notation. `proc` addresses the original native procedure table; it does
not call an authored `.sym` function.

Disassembly checks that reassembly preserves every input byte before writing the
listing. Unknown or noncanonical words and unused data remain explicit raw
directives. Diagnostics accompany the output; disassembly is also useful for
inspecting data that is not an executable VM program. Assembly checks the result
using the runtime `Program` admission rules before replacing the destination.
Malformed assembly or invalid reachable instructions leave an existing output
untouched. Writes use a temporary file in the destination directory and an atomic
replacement. Inputs are bounded to 4 MiB of bytecode or 64 MiB of assembly.

Branch labels are absolute word PCs relative to `code_base`. They adjust when
instructions move. The serialized header and registry overlay remain raw words:
their entry PCs, counts, code base and auxiliary offset do not automatically
follow labels. Auxiliary tables may also contain layout-dependent values. Keep
those values consistent when adding or removing instructions. This preserves
overlapping native layouts instead of inventing a high-level reconstruction.
The assembly is a lossless editing tool, not a promise that every layout change
preserves game behavior.

Keep working `.ssasm` files and binary exports outside the cooked library.
Assembly is a raw native editing tool, not an alternate runtime content format.
Publish the corresponding readable `.sym` at the path selected by the
resource document. Restored games prepare the current source. Saved
resource keys and normal save-admission rules still apply.

## Verification

```sh
cargo test -p symphonia-script -p symphonia-script-compiler -p symphonia-script-vm -p symphonia-script-tools -p resonance-events
cargo test -p resonance-game --test classroom_script --test new_game_setup -- --ignored
```

The second command needs locally cooked assets; `RESONANCE_TEST_ASSETS` selects
another cooked directory. These tests open no audio or graphics devices. Tests
cover enum/catalog agreement, registered signatures, duplicate registration,
borrowed host state, nested arguments, immediate/deferred results, unsupported
calls, stack/memory limits and the original classroom/setup events. Bytecode
`.ssb` files retain the original VM instruction encoding. Preparation reads the
current selected bytes and checks the program structure; there is no comparison
against a mandatory cooker-recorded hash. Derived identities track gameplay for
save admission.
