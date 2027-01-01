# Mods

The Steam library includes the [import corrections](../crates/importer/src/corrections/README.md).
The importer installs Ghost Wolf in `local/mods/000100-ghost-wolf` if the
directory is missing or empty. It leaves existing files alone. To refresh
an older example, move the folder outside `local/mods` before importing.
The [optional GameCube mod](../docs/installation.md#optional-gamecube-augmentation) loads
before it at priority `000001`.

## Enable a mod

Pass `--mod mods/haste` to try Haste for one run. For automatic loading,
copy the whole mod into a regular directory such as `local/mods/000200-haste`.
Start the directory name with a six-digit priority and a hyphen. Resonance
loads automatic mods in directory name order, then explicit mods in the
order you pass `--mod`. Use `--no-default-mods` to skip automatic mods.

Only one copy of each manifest `name` can be active. For example,
`--mod mods/ghost-wolf` replaces the automatic copy for that run and keeps
other automatic mods enabled.

## Start a mod

Run `resonance mod init workshop/my-mod` to create `mod.jsonc` and `README.md`
at the root of your mod. See [Ghost Wolf's manifest](ghost-wolf/mod.jsonc)
for an example. Keep `name` stable across releases. Set `version` to your
mod's version and `resonance` to the compatible Resonance release series.
Give players a `title` and a short `description`. Explain how to find
and use the new content in the required `README.md` next to `mod.jsonc`.
You can include screenshots in `screenshots/` and link them from the README
with relative Markdown paths such as `![The new outfit](screenshots/outfit.png)`.

## Example mods

Each example adds resources under its own paths or edits inherited content.
Loading a save does not give the player new items or techniques.

| Example | Acquisition | Behaviour |
| --- | --- | --- |
| [Aster](aster) | Open Party or enter a battle | Replaces the menu layout and adds personal arte buttons and teammate commands. |
| [Arte Bindings](arte-bindings) | Open Tech in the field or battle | Restore the combo recorder and use physical button combinations for artes. |
| [Character Manager](character-manager) | Choose Characters after Status in the field or press Down on the battle command strip | Change equipment, toggle AI artes and edit strategy on one sheet. |
| [Sidequests](journal) | Choose Synopsis → Sidequests in the field or overworld menu | Reads saved Sword Dancer, Luin and Glass Choir event progress. |
| [Animated Party](animated-party) | Open the player menu and page to the reserves | Four animated members appear in front of their Status portraits with current costumes and weapons. |
| [Trans-dimensional Challengers](trans-dimensional-challengers) | Talk to the Katz Exploration Team with an eligible opponent pack loaded | Choose a solo fighter, win a Narikiri Doll and return for rematches. |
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

The [menu mods](../docs/moddable-menus.md) work separately or together.
Use the importer from your game build. [Run a full import](../crates/importer/README.md#rebuild-the-library)
when the library format or Steam script definitions change. In a complete,
compatible library, [refresh the screens and scripts](../crates/importer/README.md#update-individual-categories)
with `--category menu-scripts`. To try Sidequests with Animated Party,
check both mods together and launch them in the same order.

```sh
resonance --assets local/steam-assets --no-default-mods --mod mods/journal --mod mods/animated-party --check-mods
resonance --assets local/steam-assets --no-default-mods --mod mods/journal --mod mods/animated-party
```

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
Golem's victory reward. The third checks menu commands, screen replacements
and calls to the stock editors.

```sh
export RESONANCE_TEST_ASSETS="$PWD/local/steam-assets"
cargo test -p resonance-presentation --lib scenario_path_mods -- --ignored
cargo test -p resonance-game --features test-support --test exploration -- --ignored example_mods::
cargo test -p resonance-game --test menus -- --include-ignored menu_mods::
```
