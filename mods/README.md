# Mods

The Steam library includes the [import corrections](../crates/steam-importer/src/corrections/README.md).
The CLI installs Ghost Wolf in `local/mods/000100-ghost-wolf` if missing.
The [optional GameCube mod](../docs/installation.md#optional-gamecube-visuals) loads
before it at priority `000001`.

## Example mods

Pass a directory with `--mod mods/<name>`, or copy it into a numbered regular
folder under `local/mods`. Enable several by passing several `--mod` arguments.
Each example adds resources under its own paths or edits inherited content.
Loading a save does not give the player new items or techniques.

| Example | Acquisition | Behaviour |
| --- | --- | --- |
| [Ossa Duel](ossa-duel) | First Sheena battle | Selects a new track for this encounter only. |
| [Moonlit Pass](moonlit-pass) | Take the Ossa Trail side path from the Sheena battle area (`0350`) toward `0351` | Adds a field, a textured beacon and a Moon Wolf encounter. |
| [The Glass Choir](martel-chamber) | Use the altar teleporter in Martel Temple after opening the ring door | Transfer four bands of light and defeat the Glass Golem for the Momentum Ring. It adds 0.3% damage per prior combo hit, capped at 15%. |
| [Prism Cross](prism-cross) | Lloyd, level 4 | New Blender animation, two particle effects and a single contact. |
| [Traveller](traveller) | Head east from the Ossa Trail save point into the next field | Gives Lloyd a new costume key, field model and greeting animation. |
| [Ghost Wolf](ghost-wolf) | Lloyd, level 6 | Authored motion, two contacts and traversal. |
| [Haste](haste) | Raine, level 12 | Ally action speed, named audio and a clock effect. |
| [Echo Charm](echo-charm) | Snow White | A settled arte has a 20% chance to make its successor free. |
| [All-Multiply](all-multiply) | Halo | Doubles contact damage for both sides. |
| [Unison Force](unison-force) | Marble's | Fills the Unison gauge. |
| [Unlock Limit](unlock-limit) | Belteon | Activates one ally's Over Limit. |

The three Ossa Trail examples work independently. Their unified diffs edit
different parts of the same installed script. Try them together with

```sh
resonance --assets local/steam-assets --mod mods/ossa-duel --mod mods/moonlit-pass --mod mods/traveller
```

You can disable a mod, play and save again. Items and learned artes return
when you re-enable the same keys. Save in a separate slot if you want to
replay an event or return to an exact position in a modded field.

## Running the integration tests

With a current imported library, these tests run without a display or audio
device. The first exercises the three Ossa Trail examples together with Ghost
Wolf and the Glass Choir. The second covers seven mods individually and
together through acquisition, battle and saving, including the Glass
Golem's victory reward.

```sh
export RESONANCE_TEST_ASSETS="$PWD/local/steam-assets"
cargo test -p resonance-presentation --lib scenario_path_mods -- --ignored
cargo test -p resonance-game --features test-support --test example_mods -- --ignored
```
