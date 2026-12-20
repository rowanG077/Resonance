# Story events, quests and dialogue

Build a short errand across two Ossa Trail fields. The party hears about
a supply cache in `0350` and collects a Pear Gel on the side path in `0351`.
Returning won't grant a second reward, and a full inventory lets them try
again. This example combines [Pear Gel](items.md), a new gameplay script
and two small metadata patches.

If you're new to `task`, `state` or `await`, try the
[SymphoniaScript trail log](symphonia-script.md) first. Leave that mod
disabled here. Both projects set the same field's entry task.

## Choose a place in the story

A quest here is a sequence of events and remembered decisions. For a
change inside a particular cutscene, [patch the original scenario](scripts.md).
For this example we want a task that runs when the player gains control
after arriving. Both fields already have scenarios we can leave intact.

Start the quest in its own mod.

```sh
./resonance mod init workshop/cache
```

This mod **depends on** `workshop/orchard`
for the item key. To try it independently, use `"items/apple-gel"` in
the asset declaration instead and leave Orchard out of the launch commands.

## Write both tasks in one module

Save this as `workshop/cache/scripts/orchard/delivery.sym`.

```text
script field;
use game::field;
use game::party;
use game::text;
use game::items::Item;

asset Prize: Item = "items/orchard/pear-gel";
state started: bool = false;
state collected: bool = false;

message hint = "Look for supplies on the next stretch of trail.";
message found(item: text::Item) = "Found a {item}!";
message full = "Your pack is full. Come back later.";

pub task start() {
    if !started {
        await field::notice(hint);
        started = true;
    }
}

pub task finish() {
    if started && !collected {
        if party::give_item(Prize, 1) {
            collected = true;
            await field::notice(found(text::item(Prize)));
        } else {
            await field::notice(full);
        }
    }
}
```

`asset` declares the resource and its expected type. `party::give_item`
reports success. The success branch alone changes `collected`. The message
uses `text::item` so the item name comes from the current library. `await`
lets the task wait for a notice to close.

The two `state` variables start with defaults when no value has been saved.
Their qualified declaration names identify them across scene changes and
save loads. Keep those names and the module path stable when updating the
mod. A local `let` variable would disappear when the task finished. Avoid
borrowing an arbitrary original story flag for your quest. Another event
could read it.

Writing a `script scenario;` instead? Give a one-time event or chest
its own [named flag](martel-chamber.md#put-a-chest-in-the-east-gallery).
Use a different path for every decision you want the save to remember.

## Attach each task to a field

Save this file as `workshop/cache/fields/ossa-trail-0350/field.patch.sym`.

```text
script assets;
use assets::Field;

pub fn patch(original: Field) -> Field {
    let mut field = original;
    field.entry = Some(Field::EntryTask {
        task: "orchard::delivery::start",
        arguments: [],
        on: Field::EntryWhen::Arrival,
    });
    return field;
}
```

Copy it to `workshop/cache/fields/ossa-trail-0351/field.patch.sym`. In
that copy change `orchard::delivery::start` to `orchard::delivery::finish`. Notice how
`scripts/orchard/delivery.sym` becomes `orchard::delivery` relative to the
script root. Both bindings point at the same module.

`Arrival` runs on entry from another field. `Entry` also runs after
restoring a save. The task waits for the first player-controlled update
once the field is ready. Saving is unavailable while it is queued or
active. A field has one optional `entry` binding. If a second mod sets
the same binding, the later assignment replaces it. To keep both tasks,
write a shared entry that calls the two tasks in the desired order.

## Test the branches

```sh
./resonance --no-default-mods --mod workshop/orchard --mod workshop/cache --check-mods fields/ossa-trail-0351/field.jsonc
./resonance --no-default-mods --mod workshop/orchard --mod workshop/cache --save-directory local/modding-player
```

First verify that `entry` points to `finish`. If you have the source
checkout, you can also compile the gameplay module from the repository root.

```sh
cargo run -p resonance-script -- check --assets local/steam-assets workshop/cache/scripts orchard::delivery
```

This command checks the module's types and imports. The game checks the
actual item reference and font coverage when preparing the scene. The
`--assets` option supplies standard modules to the compiler. Asset patches
need `--check-mods` with their inherited library instead.

Start at the [Ossa Trail save circle](symphonia-script.md#check-and-play)
in `0349`. Keep a save there from before the quest so you can test both
inventory outcomes.

| Test | Expected outcome |
| --- | --- |
| Enter `0350` and wait for control | A hint appears once. |
| Take the side path to `0351` with room for a gel | The notice names the item and inventory increases by one. |
| Return to `0349`, save in another slot, reload and revisit `0351` | No second payout. |
| Try a fresh run with a full stack | A warning appears. Use one gel and re-enter to claim the reward. |

A full stack is normally 20. For the last test, buy Pear Gels at Marble's
in Palmacosta and return to Ossa Trail with the quest still unclaimed.
On your first trip through the trail, use the [Apple Gel substitution](#choose-a-place-in-the-story)
and stock up before entering. If you changed the stack limit or carried
the 30-item benefit into New Game Plus, use that limit instead.

Editing the message in an existing module and re-entering the field reloads
the code. It won't erase saved state.

## Translate an existing scene

Imported scenarios keep text in a `messages32` table in each language’s
`scenario.messages` file.
The [door exercise](scripts.md) changes one body. Keep its label and
`\0` terminator. Leave table order alone when calls use numeric slots.
If two names share one body, find every caller before changing the line.

`u"..."` encodes UTF-8. Use `\n` for a line break and `\f` for a page.
Keep expressions such as `message_control(...)` in place when translating
the surrounding words. They can supply a player's renamed character,
a pause, color, a voice cue or input behavior. The compiler adjusts later
byte offsets as the text grows. A longer line still needs to fit the box
and use [available glyphs](interface.md).

The same approach applies to imported battle events, world scenarios and
[skits](skits.md). Follow each entry's script reference. A field cutscene
reloads with its field. A synopsis in `game/menu/synopsis.jsonc` is a
separate menu text and won't change event progression.

To share the same quest across languages, [translate the task's messages](scripts.md#translate-a-task-you-wrote).
You can also [add a language](localization.md) for dialogue, artwork and menus.
