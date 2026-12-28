# Patch and reload a script

Changing a door message gives us a small, visible way to practice editing a
large scenario. The goal is to preserve every other line, including changes
made by another mod.

To write your own gameplay task from scratch, start with
[Learn SymphoniaScript](symphonia-script.md). Here we'll edit an existing
`script scenario;` program.

## Locate the branch first

Inspect the field definition.

```sh
./resonance --no-default-mods --check-mods fields/iselia-0332/field.jsonc
```

Follow `script` to `local/steam-assets/fields/iselia-0332/scenario.sym`.
Find the caller, `spawned_1010`, and follow its `secondary_message`
argument to the door message.

Find `line_0018` in the English table at
`localization/english/fields/iselia-0332/scenario.messages`.

Trigger 1010 is at the mayor's door, near `(100, 1100)` in this field.
Before `RaineTempleLaughHeard`, the task shows the message and waits
for the dialogue to close. From that stage on, the door takes you into
the mayor's house (`fields/iselia-0339`). To test the message, save at
the circle in this part of Iselia before your first trip to Martel Temple.

## Change a single line

Run `./resonance mod init workshop/door`, then create
`workshop/door/localization/english/fields/iselia-0332/scenario.messages.patch`
from this template. Replace the entire placeholder after `-` with the
`line_0018` declaration from your English table. Include its indentation
and semicolon. Keep both signs in column one and end the file with a newline.

```diff
--- a/localization/english/fields/iselia-0332/scenario.messages
+++ b/localization/english/fields/iselia-0332/scenario.messages
@@ -20 +20 @@
-<original line_0018 declaration>
+    line_0018 = u"The door is locked.\0";
```

The minus line tells the loader what to find. The plus line supplies
your replacement. Keep this exercise local because the diff contains
the original dialogue.

Test the door with English text selected. Switching
to French uses the table under `localization/french/` and keeps the
same `spawned_1010` logic.

The loader appends the selected table at the final
`// localized messages` line in the shared script before applying any
`.sym.patch` edits. Use a script diff to change the door logic across
all languages. A diff that expects English words can fail when the player
selects another language.

Check the English message table with the patch applied.

```sh
./resonance --no-default-mods --mod workshop/door --check-mods localization/english/fields/iselia-0332/scenario.messages
```

With a path, `--check-mods` applies patches for that file. For a
`.messages` file, it also checks that the result contains only message
declarations. To check a translation, use its language directory in the
path. Start the game to test the dialogue in the field.

```sh
./resonance --no-default-mods --mod workshop/door --save-directory local/modding-player
```

Load that early save and try the mayor's door in Iselia.
In the added line, replace `The door is locked.` with `Still locked.`.
Save the diff, leave the field and return. You should now see the second wording.

## Translate a task you wrote

Open the [trail log example](symphonia-script.md). Move the two `message`
declarations out of `scripts/trail_log/journal.sym` and into
`localization/english/scripts/trail_log/journal.messages` inside your mod.
Keep the asset for Lloyd, the visit counter and the task in `journal.sym`.
Add `// localized messages` on its own line at the very end of that
script and press Enter.

To [add Dutch](localization.md#add-a-language), create `localization/nl/language.jsonc` with
`{"label":"Nederlands"}`. Save the following as
`localization/nl/scripts/trail_log/journal.messages`.

```text
message first(who: text::Character) = "{who} begon een reisverslag.";
message progress(n: i32, total: i32) = "Reisverslag: bezoek {n} van {total}.";
```

Lloyd's name still comes from the player's save. Keep names, visibility
(`pub` for exports), parameter order and types the same in every file.
Inside a [message template](language-reference.md#message-templates)
you can move `{who}` to suit the translation. A library the task imports
can have a translation of its own. If a file is missing, the game uses
its English translation. Voice recordings follow the
[dub setting](localization.md#add-a-dub) independently.

From a checkout, check the Dutch text against your shared task.

```sh
cargo run -p resonance-script -- check --messages-root workshop/trail-log/localization/nl/scripts workshop/trail-log/scripts trail_log::journal
```

The checker needs a complete table for every selected module, import
or included part that ends with the marker. It reads only the language
directory you give it. Test fallback and layer order in the game.
For a split scenario, pass the same `--messages-root` to `fmt` to
resolve labels. Formatting writes only the shared `.sym` files.

## Make your own diff

For longer changes use a text editor with unified diff export or the
following shell workflow on macOS and Linux. Run it in a fresh workspace.
Keep both working files **outside** the mod.

```sh
./resonance mod init workshop/translation
mkdir -p workshop/translation/localization/english/fields/iselia-0332
cp local/steam-assets/localization/english/fields/iselia-0332/scenario.messages workshop/before.messages
cp workshop/before.messages workshop/after.messages
```

Edit `workshop/after.messages`, then run this command.

```sh
diff -u workshop/before.messages workshop/after.messages > workshop/translation/localization/english/fields/iselia-0332/scenario.messages.patch
```

A status of 1 from `diff` means differences were found. Inspect the result.
A leading space marks an unchanged context line. Include enough context to
distinguish repeated lines. A change to line endings across the whole file
can make an otherwise tiny edit collide with dozens of others.

Use one diff per target, with as many change blocks as needed. A shifted
line number can still work if the expected text matches. If an earlier
layer rewrites a context line, recreate the diff against the inherited
version. To replace the entire English table, put the edited file at
`localization/english/fields/iselia-0332/scenario.messages` and leave out the diff.
This discards earlier changes to that table.

## Try three edits to one file

```sh
./resonance --no-default-mods --mod mods/ossa-duel --mod mods/moonlit-pass --mod mods/traveller --check-mods fields/ossa-trail-0350/scenario.sym
```

All three projects patch `fields/ossa-trail-0350/scenario.sym`. Open the
`.sym.patch` files side by side. [Traveller](models.md) changes entry and
the handoff to the player. [Moonlit Pass](fields.md) redirects an exit.
[Ossa Duel](audio.md) changes music inside one battle call. Their changes
can coexist because each one still finds its original lines. To try the
combined route, replace `--check-mods` and its path with
`--save-directory local/modding-player`.

## Split a field into puzzles and cutscenes

Open `mods/martel-chamber/fields/martel-chamber/scenario.sym`. The
`script` path in `field.jsonc` still points to this one entry file. It
declares shared assets, maps events to tasks and sets up the room. Near
the bottom you'll find lines like these.

```text
include "puzzles/gate.sym";
include "puzzles/towers.sym";
include "cutscenes/inscription.sym";
```

Follow `Region(622) => west_seal` from the event table into
`puzzles/gate.sym`. The task lights the west seal and calls `press_seal`.
That task can call `exploration_camera` in `camera.sym` even though the
camera file comes later. The same rule lets `cutscenes/arrival.sym`
refer to messages in `dialogue.sym`.

To split your own field, move whole tasks into a new file and put an
`include` where they used to be. Keep the header, imports and shared
asset declarations in the entry file. Each include is relative to the
file that contains it. Use forward slashes and names such as
`gate_switches.sym` in the same directory or a subdirectory. You can
nest includes. Include each file once. All parts share task names,
labels, `memory` and one message table.

To keep the original layout, replace a moved block with its include in
the same place. You can move the whole `auxiliary:` section into a final
`include "dialogue.sym";`. If that moves the `// localized messages` marker,
move each language's table to the matching `dialogue.messages` path too.

From a checkout, check the example through its entry point.

```sh
cargo run -p resonance-script -- check --assets local/steam-assets mods/martel-chamber/fields/martel-chamber scenario
```

For a mod that changes only the gate, make a diff against
`puzzles/gate.sym` and save it under your own mod as
`fields/martel-chamber/puzzles/gate.sym.patch`. Load it after
`mods/martel-chamber`. The loader applies layers to each part separately.
You can also patch an imported `scenario.sym` to include a new file
supplied by your mod. Add the event or call that runs the new task.

## When does an edit take effect?

| What you edited | How to see it |
| --- | --- |
| An existing gameplay `.sym`, import, message table or script diff | Re-enter the field, replay the skit or reopen the model preview. A field cutscene reloads with its field. |
| A `.jsonc`, a `.patch.sym`, a library used by an asset patch, or `overlay.sym` | Restart the game to rebuild the library. |
| A new, removed or renamed file, or the order of mods | Restart so the loader discovers the new set. |
| A texture, recording or model | Restart and visit the place that uses it to check the selected media. |

A running scene keeps its program. Editing the text underneath it won't
change a conversation already in progress. You cannot apply a
`.sym.patch` to a metadata patch or to `overlay.sym`.

## Choose a script tool

Use `--check-mods` for asset patches, overlays and links. To check a
scenario with a complete translation from a source checkout, give
`resonance-script` the two matching directories. This checks the
installed French version of the Iselia scenario without mod patches.

```sh
cargo run -p resonance-script -- check --assets local/steam-assets \
    --messages-root local/steam-assets/localization/french/fields/iselia-0332 \
    local/steam-assets/fields/iselia-0332 scenario
```

An imported `script scenario;` calls
[`native::` operations](language-reference.md#original-native-operations).
A [new field task](story.md) uses modules such as `game::party`.
Use the [host API listing](symphonia-script.md#find-the-next-operation)
to find the calls available to a task.
