# Learn SymphoniaScript

Let's give Lloyd a trail log. On his first visit to a stretch of Ossa
Trail, a notice will use the name the player gave him. The next two
visits will show a count. After that, the party can walk through in peace.

You'll write two short SymphoniaScript programs. One connects the log
to a field when the game builds the library. The other runs when the party
arrives. By the end you'll be able to read a script from its entry point,
choose what belongs in a save, and use the compiler to catch a mistake
before opening the game.

## Start with the first line

The word after `script` tells you what kind of program you're reading.
The part of the engine running it is called its **host**. The host supplies
the operations that program can call.

| First line | What the program does |
| --- | --- |
| `script assets;` | In a file like `item.patch.sym` or `overlay.sym`, a `patch` function takes the inherited value and returns an edited one. |
| `script field;` | A field starts a public task from a module under `scripts/`. Overworld rules also use this header with the [world host](world.md#change-travel-music). |
| `script menu;` | A [menu screen](language-reference.md#menu-screens) starts `pub task run()` to handle input. It can draw directly or request a [paint script](interface.md#edit-a-paint-script) on redraw. |
| `script library;` | Other modules import its public names. A helper that calls game operations needs a host that supplies them. |
| `script model;` | A model's behavior script can look up a node by name and change its appearance. |
| `script scenario;` | In imported scenes, an `events` table connects events to tasks that call `native::` operations. |

To write the trail log yourself, [start a new mod](first-mod.md#start-a-mod).

```sh
./resonance mod init workshop/trail-log
```

Add the two scripts below alongside the generated files. You can also
save the scripts from the links above their code blocks.

```text
workshop/trail-log/
├── mod.jsonc
├── README.md
├── scripts/trail_log/journal.sym
└── fields/ossa-trail-0350/field.patch.sym
```

The outer folder `trail-log` is the mod's directory. The inner
`trail_log` is part of a script name. Use ASCII letters, digits and
underscores for identifiers, starting with a letter or underscore.
Save source as UTF-8. A `//` comment runs to the end of its line.

**Working from source?** You can skip `mod init` and copy the
[complete example folder](https://github.com/rowanG077/Resonance/tree/main/apps/website/modding/src/examples/trail-log)
from `apps/website/modding/src/examples/trail-log` to `workshop/trail-log`.
It includes the optional helper for the milestone exercise. The journal
ignores that helper until you import it.

## Write the field task

Save [journal.sym](examples/trail-log/scripts/trail_log/journal.sym) as
`workshop/trail-log/scripts/trail_log/journal.sym`.

```text
{{#include examples/trail-log/scripts/trail_log/journal.sym}}
```

### Read from the entry point

Start at `pub task arrive()` near the bottom. **Declaring a task doesn't
start it.** The field will ask for `arrive` by name. The `pub` makes it
visible outside this file. The empty parentheses mean it takes no arguments.

Walk through the first arrival with `visits` equal to zero.

1. `visits >= Goal` is false, so the early `return` doesn't run.
2. `let next = visits + 1;` creates a local integer with value 1.
3. `page(1)` chooses a message. The `==` in `n == 1` compares values.
4. `await field::notice(...)` opens the notice. This task pauses here
   while the game continues to draw the scene and handle the dialogue.
5. The player closes the notice. The task resumes with `next` still equal
   to 1. The single `=` in `visits = next;` stores that value.

On the second arrival `page(2)` skips its first return and reaches
`progress(2, Goal)`. On the fourth arrival the early return stops the
task before it creates a message.

### Decide where each value lives

| Declaration | Where the value comes from |
| --- | --- |
| `const Goal` | The source fixes the goal at 3 until you change the program. |
| `let next` | The task calculates this local from an expression. Its value lasts until the scope ends, including time spent waiting. |
| `state visits` | The game remembers the count across field changes and save loads. It uses 0 when no value has been saved. |
| `asset Lloyd` | The game resolves the [resource key](resources.md#three-names-for-an-item) when preparing the program. |

A local declared with `let` is read-only. Use `let mut` if you want to
reassign it or edit a field on it, as we'll do in the patch. Braces
delimit a scope. A name declared inside an `if` block isn't available
after the closing brace.

The save key is `trail_log::journal::visits`. Renaming the mod directory
leaves it alone. Renaming the module or the variable gives the counter a
different key. Changing the default to 1 leaves an existing saved value
alone too. To repeat a first visit, load a save from before the experiment.

You can store `i32` integers, `f32` numbers with a fractional part, `bool`
values, `Ticks` durations, enums without payloads and typed asset references
in `state`. For example, a separate quest could remember which item the
player chose as a prize. These declarations give it a default of Apple Gel.

```text
use game::items::Item;
asset AppleGel: Item = "items/apple-gel";
state prize: Item = AppleGel;
```

If the quest assigns another item to `prize`, the save records that item's
key. If that item is unavailable, the script sees its default value.
The saved key can return when the item does, unless the script has
stored another value in the meantime.
Keep messages, arrays and live actor handles out of saved variables.
For example, remember whether a chest was opened and look up its actor
again when the field loads.

### Follow the types through a message

`fn page(n: i32) -> Message` takes one integer and returns a message.
A function finishes without suspending. A `task` can wait for dialogue,
movement or a timer. That is why `page` chooses the words and `arrive`
shows them.

The `use` lines import modules and types. `use game::text;` lets you
write `text::character`. The more specific import
`use game::characters::Character;` lets you write the type `Character`
on the asset declaration. Follow the first message from the inside out.

1. `Lloyd` refers to the character resource identified by `characters/lloyd`.
2. `text::character(Lloyd)` turns that resource into a name reference.
3. `first(...)` binds the reference to `{who}` and returns a `Message`.
4. `field::notice` looks up the name when displaying the message.
   If the player renamed Lloyd to Rin, they see “Rin started a trail log.”

A plain `string` can hold a name such as a model node. Use a `message`
template for displayed text with substitutions. The names inside braces
match the parameters. The second template takes two integers. It can show
a new goal without changing the wording. For an item name, use
`text::item` as in the [quest example](story.md#write-both-tasks-in-one-module).

## Connect the task to Ossa Trail

Save [field.patch.sym](examples/trail-log/fields/ossa-trail-0350/field.patch.sym)
as `workshop/trail-log/fields/ossa-trail-0350/field.patch.sym`.

```text
{{#include examples/trail-log/fields/ossa-trail-0350/field.patch.sym}}
```

Read the signature aloud. The patch takes a `Field` called `original`
and returns a `Field`. The loader passes in the version built by all
[earlier layers](layers.md#inside-one-layer). The mutable local `field`
starts as a copy. `return field;` hands the edits back. Returning
`original` would quietly discard them.

The entry is optional. `Some(...)` supplies a value and `None` would
clear it. Inside `Some`, the braces after `Field::EntryTask` construct
a record with named fields.

- To name the **task**, drop the `scripts/` prefix and `.sym` extension
  from the path, replace each slash with `::` and append the public task
  name. This gives `trail_log::journal::arrive`.
- The **arguments** match the task's empty parameter list with `arguments: []`.
- The **on** field controls when the task runs. With `Field::EntryWhen::Arrival`, arriving
  from another field runs the task once control becomes available.
  `Field::EntryWhen::Entry` also runs it after restoring a save.

A field has one optional entry. This patch leaves the field's original
scenario intact. If another mod sets the same entry, the later assignment
wins. Try the trail log by itself before combining it with the
[Ossa Trail quest](story.md).

## Check and play

Run these commands from the game directory using the
[first lesson's launch conventions](first-mod.md#start-with-a-working-installation).

```sh
./resonance --no-default-mods --mod workshop/trail-log --check-mods fields/ossa-trail-0350/field.jsonc
./resonance --no-default-mods --mod workshop/trail-log --save-directory local/modding-player
```

The first command runs the asset patch. Look for
`"task":"trail_log::journal::arrive"` in the resulting entry. The second starts the game
with separate player data. You can [use an existing save](first-mod.md#use-an-existing-save)
to reach Ossa Trail. Start at the save circle in field `0349`.
Make a test save there before walking into `0350`, the area where
the party fights Sheena. There's no save circle in `0350`, so walk back to
`0349` to save your progress.

| Action | Expected notice | Stored count |
| --- | --- | ---: |
| Enter `0350` and close the notice | Lloyd started a trail log. | 1 |
| Return to `0349`, save in a second slot and reload that slot | No new notice | 1 |
| Enter `0350` again | Trail log: visit 2 of 3. | 2 |
| Walk back to `0349` and return to `0350` | Trail log: visit 3 of 3. | 3 |
| Repeat the trip | No new notice | 3 |

When testing a change to an existing `journal.sym`, save the file, leave
and return. The field loader compiles the selected program and its imports
again. Edits to the entry patch or the addition of a new file need a restart.
[When does an edit take effect?](scripts.md#when-does-an-edit-take-effect)
covers other file types.

## Read a compiler error

If you have the source checkout, run the following from the repository
root. This checks the gameplay module and its imports without starting
a scene. Point the checker at the directory **containing** `trail_log/`.

```sh
cargo run -p resonance-script -- check --assets local/steam-assets workshop/trail-log/scripts trail_log::journal
```

Try deleting only `await` from the notice line and run the check again.
With the file above you'll see a diagnostic like this.

```text
trail_log::journal:23:5: suspendable operation requires await
```

The last two numbers are the line and column. The operation can wait for
player input, so restore `await`. Moving it into `fn page` would still fail
because only a task can suspend.

For a second experiment, change `first(text::character(Lloyd))` to
`first(Lloyd)`. The error mentions an expected `TextReference` and an
actual `Asset`. Both refer to characters. Only the first can fill a name
in a message. Restore the conversion and check again.

`--assets` supplies the standard script modules. The checker doesn't run
your metadata patch or enter a field. The game resolves the actual asset
keys and prepares the glyphs needed for dialogue when loading the scene.

To check the layout of your source, use the formatter. This command reports
files it would change. Omit `--check` to rewrite them. Keep the root scoped
to your own mod.

```sh
cargo run -p resonance-script -- fmt --check workshop/trail-log/scripts
```

## Show only milestone visits

Suppose you want notices on visits 1, 3 and 5. Visits 2 and 4 should
advance the counter silently. A small library lets multiple scripts use
the same list.

Save [milestones.sym](examples/trail-log/scripts/trail_log/milestones.sym)
as `workshop/trail-log/scripts/trail_log/milestones.sym`.

```text
{{#include examples/trail-log/scripts/trail_log/milestones.sym}}
```

`stops` is a fixed array of three integers. The `for` loop binds `stop`
to each element in order. A match returns `true` immediately. Reaching
the end of the loop means none matched. The function is public so the
journal can call it.

In `journal.sym`, add `use trail_log::milestones;` with the imports,
set `Goal` to 5 and replace the whole `arrive` task with this version.

```text
pub task arrive() {
    if visits >= Goal {
        return;
    }
    let next = visits + 1;
    if milestones::listed(next) {
        await field::notice(page(next));
    }
    visits = next;
}
```

**Why is the assignment outside the second `if`?** If the task updated
`visits` only when showing a notice, visit 2 would leave the counter at
1. Every subsequent arrival would try visit 2 again.

Check `trail_log::journal` again so the compiler follows its new import.
Restart to discover the new file. If your save already recorded visit 3,
expect a silent arrival, then “Trail log: visit 5 of 5.” Start from
earlier progress to see all three notices.

## Read a larger program

Open `local/steam-assets/scripts/field/treasure.sym`. Find `pub task open`
and follow the calls in order.

1. `treasure::actor(chest)` gets a handle to the actor in this scene.
   `actors::animate` starts its animation.
2. `await finish_animation(actor)` calls another task. Its `while` loop
   waits for `field::next_update()` each time the animation is unfinished.
   Without a wait, the scene would have no opportunity to advance between
   checks. To wait for a fixed duration, use
   `await field::wait_ticks(20ticks);`.
3. `give_reward` uses `match` on a `Reward` enum. The
   `Reward::Item(item)` arm receives an item key, while
   `Reward::Gald(amount)` receives an integer. The compiler checks that
   the arms cover every variant.
4. `if await give_reward(...)` uses the task's Boolean return value.
   A successful reward marks the chest opened. A full inventory lets it
   close again so the player can retry.

Now open `local/steam-assets/fields/iselia-0332/scenario.sym`. Its
`script scenario;` header signals different rules. Find
`spawned_1010` in the event table and follow it to the task. The door
uses `native::configure_dialogue` and an explicit
`native::yield_command` to wait for the dialogue to close. The text is
a label in a message table. You can change that label's body in the
[next lesson](scripts.md). That lesson also shows how to
[split a scenario across files](scripts.md#split-a-field-into-puzzles-and-cutscenes)
with `include`.

In imported scenarios, keep `result =` on calls that consume a returned
value. It records the current VM calculation. Dropping the assignment
can leave a value on the operand stack. Keep the existing named selectors,
waits and `u"Hello.\0"` message conventions when editing this code.

## Find the next operation

From a checkout, ask the engine which calls a host provides.

```sh
cargo run -p resonance-script -- api field
cargo run -p resonance-script -- api world
cargo run -p resonance-script -- api menu
cargo run -p resonance-script -- api paint
cargo run -p resonance-script -- api model
```

Look for `await` at the start of a declaration, the types inside the
parentheses and the return type after `->`. For example,
`game::party::give_item` takes an item asset and an integer quantity
and returns a Boolean. Check that result before recording a reward as
collected. The [quest lesson](story.md) puts this into practice.

For an example where the host matters, check the installed world rules.
The header is `script field;`, so tell the checker to use the overworld
operations explicitly.

```sh
cargo run -p resonance-script -- check --host world --assets local/steam-assets local/steam-assets/scripts world::rules
```

The [language reference](language-reference.md)
covers child tasks, cleanup with `defer`, persistent enums, model behavior
and the native operations in original scenarios.
