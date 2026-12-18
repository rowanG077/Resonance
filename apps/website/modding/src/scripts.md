# Patch and reload a script

Changing a door message gives us a small, visible way to practice editing a
large scenario. The goal is to preserve every other line, including changes
made by another mod.

To write your own gameplay task from scratch, start with
[Learn SymphoniaScript](symphonia-script.md). Here we'll edit an existing
`script scenario;` program.

## Locate the branch first

Open `local/all-assets/fields/iselia-0332/field.jsonc` and follow `script`
to `fields/iselia-0332/scenario.sym`. Search for `It's locked.`. The entry
`line_0016` lives in a message table near the end. Search for `line_0016`
again to find the caller, `spawned_1010`.

Trigger 1010 is at the mayor's door, near `(100, 1100)` in this field.
Before `RaineTempleLaughHeard`, the task shows the message and waits
for the dialogue to close. From that stage on, the door takes you into
the mayor's house (`fields/iselia-0339`). To test the message, save at
the circle in this part of Iselia before your first trip to Martel Temple.

## Change a single line

Create `workshop/door/fields/iselia-0332/scenario.sym.patch`. Keep the
prefix characters in column one and include a final newline.

```diff
--- a/fields/iselia-0332/scenario.sym
+++ b/fields/iselia-0332/scenario.sym
@@ -2251 +2251 @@
-    line_0016 = j"It's locked.\0";
+    line_0016 = j"The door is locked.\0";
```

The filename selects the script. The first two lines identify the before
and after files for readers. The `@@` line identifies the range. In this
one-line change, the loader looks for the line beginning after the minus
sign and replaces it with the one after the plus sign. More on the string
format in [story and dialogue](story.md).

```sh
./resonance --no-default-mods --mod workshop/door --check-mods fields/iselia-0332/scenario.sym
./resonance --no-default-mods --mod workshop/door --save-directory local/modding-player
```

The first command reports the override. The real test comes when the game
prepares the field. Load that early save and try the mayor's door in Iselia.
In the added line, replace `The door is locked.` with `Still locked.`.
Save the diff, leave the field and return. You should now see the second wording.

## Make your own diff

For longer changes use a text editor with unified diff export or the
following shell workflow on macOS and Linux. Run it in a fresh workspace.
Keep both working files **outside** the mod.

```sh
mkdir -p workshop/translation/fields/iselia-0332
cp local/all-assets/fields/iselia-0332/scenario.sym workshop/before.sym
cp workshop/before.sym workshop/after.sym
```

Edit `workshop/after.sym`, then run this command.

```sh
diff -u workshop/before.sym workshop/after.sym > workshop/translation/fields/iselia-0332/scenario.sym.patch
```

A status of 1 from `diff` means differences were found. Inspect the result.
A leading space marks an unchanged context line. Include enough context to
distinguish repeated calls. A change to line endings across the whole file
can make an otherwise tiny edit collide with dozens of others.

Use one diff per target, with as many change blocks as needed. A shifted
line number can still work if the expected text matches. If an earlier
layer rewrites a context line, recreate the diff against the inherited
version. To take ownership of an entire scenario, put the edited file at
`fields/iselia-0332/scenario.sym` instead and leave out the diff. This
discards earlier changes to that script.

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

```rust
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
file that contains it. You can nest includes. Give tasks unique names
across the field and coordinate writes to `memory` because all parts run
as one program.

From a checkout, check the example through its entry point.

```sh
cargo run -p resonance-script -- check --assets local/all-assets mods/martel-chamber/fields/martel-chamber scenario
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
| An existing selected gameplay `.sym`, an import it uses, or an existing scenario diff | Re-enter the field or replay the skit. For a field cutscene, reload the field itself. |
| A `.jsonc`, a `.patch.sym`, a library used by an asset patch, or `overlay.sym` | Restart the game to rebuild the library. |
| A new, removed or renamed file, or the order of mods | Restart so the loader discovers the new set. |
| A texture, recording or model | Restart and visit the place that uses it to check the selected media. |

A running scene keeps its program. Editing the text underneath it won't
change a conversation already in progress. You cannot apply a
`.sym.patch` to a metadata patch or to `overlay.sym`.

## Choose a script tool

Use `--check-mods` for asset patches, overlays and links. The
[story chapter](story.md) shows how to compile a new `script field;` module
with the repository's `resonance-script` tool. It can also list operations
available on each host. From a source checkout, try these commands.

```sh
cargo run -p resonance-script -- api field
cargo run -p resonance-script -- api world
cargo run -p resonance-script -- api model
```

An imported `script scenario;` calls `native::` operations. A new
`script field;` task uses modules such as `game::party`. Keep calls in the
language and host used by the surrounding program. See the
[SymphoniaScript guide](https://github.com/rowanG077/Resonance/blob/main/docs/symphonia-script.md)
for the syntax and the original scenario operations.
