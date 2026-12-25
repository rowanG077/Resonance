# Steam importer

This importer reads an installed Steam copy and writes an editable asset
library. The renderer targets the GameCube presentation. See
[remaining work and limits](#remaining-work-and-limits) for differences
that still need playtesting.

## Cook an installation

```sh
cargo run -p resonance-import-cli -- steam "/path/to/steamapps/common/Tales of Symphonia"
```

The input is `TOS.exe` and the installed TOFHDB/TLDAT archives. The CLI
always uses `local/steam-assets` for the library and `local/mods` for mods,
relative to the current directory. The importer writes
[corrections](src/corrections/README.md) directly into the library and
leaves player preferences and saves untouched. A full import also installs
the Ghost Wolf example if missing.

To add selected GameCube visuals, pass `--gamecube "/path/to/Disc1.rvz"`
on a full import or run `resonance-import augment "/path/to/Disc1.rvz"`
afterward from the same directory. Both commands generate the
[GameCube mod](../../docs/cooking.md#optional-gamecube-mod) in
`local/mods/000001-gamecube-augmentation`.

One import installs English, French, Spanish, German and Italian text and
artwork, plus English and Japanese audio.
Open **Customize** at the title screen or in the field. Use Left or Right
on **Text Language** and **Audio Language** independently. Closing the menu
saves both choices in `config.toml`. Each defaults to English. For example,
choose French text and Japanese audio for French subtitles, signs and menus
with Japanese dialogue, skits, battle voices and voiced movies.

The importer copies each USM movie’s MPEG-1 video into a `.m1v` file
without re-encoding it. It decodes ADX soundtracks to separate 48 kHz
FLAC files. The Rust player uses `plmpeg` with support for the extra
precision in Steam’s video. The editable credits use the same video
and audio formats. See the [movie reference](../../docs/cooked-library.md#movies).

Run the importer outside the Steam installation. If `local/steam-assets`
already exists, it must be empty or contain a cooked library.
Use regular files and directories for the Steam installation, optional disc
image and output paths. The importer rejects symbolic links.
Full imports need space for a second library on the same filesystem. The importer
writes named resources to a sibling directory and opens the result with the
runtime reader before replacing the old library. Keep authored modifications
in separate mod directories.

Run a full import to [upgrade an older library](../../docs/cooking.md#updating-an-older-library).
A category update cannot upgrade a library.

A category update stages only the selected outputs. It requires a complete
Steam library with separate bindings for native and shared battle voices.
The `tables` and `field-scripts` categories also require matching Steam script
definitions so existing scenarios keep their native selectors.
The `martial-attacks` category leaves the profile rules unchanged.

Category updates apply the same corrections as a full import to the
selected owners and refresh all five translations.
For example, these commands update enemy effects or the martial attacks,
including translated arte names and notices.

```sh
resonance-import steam "/path/to/Tales of Symphonia" \
  --category enemy-effects --id 23 --id 245
resonance-import steam "/path/to/Tales of Symphonia" \
  --category martial-attacks
```

Categories are `tables`, `menu-art`, `battle-ui`, `field-scripts`, `field-settings`, `party-models`, `martial-attacks`,
`enemy-models`, `enemy-effects`, `enemy-rules` and `resident-effects`. Dependencies
must already be cooked in the current library format. Enemy categories accept
repeated `--id`. The `field-scripts` category accepts one `--id`.

Use `--category resident-effects` to refresh the common battle effects,
resident projectile templates and spell settings together.

Use `--category battle-ui` to refresh the battle artwork, font and captions.
The `captions.voice_subtitles` map in `ui/battle/battle.jsonc` pairs each
recording with the text for the entire exchange. The sound keys stay the
same when switching audio languages.

If your library predates casino support, run a full import so Altamira also
prepares the card and reel sounds. Subsequent `--category menu-art` updates
refresh `ui/menu.jsonc`, the dialogue artwork and glyph widths in `ui/dialogue.jsonc`,
and the five sets of captions and instructions. The dealer and party portraits, cards,
reels and payout signs are shared. Each language supplies a separate
`ui/menu/casino-labels.ktx2` with result lettering and machine buttons.

Scenery, actor bindings and audio require a full cook. Their final documents
combine several passes, including shared model aliases, event motions, service
actors, voice catalogues and field media selections.
Omit IDs to visit every owner in the category. Keep modifications in separate
mod directories, since selected owners are overwritten.
After updating callback presentation, recook `martial-attacks` to publish party
actions, technique bindings and the finishers' artwork and localized notices.
Recook `enemy-rules` to update the corresponding boss schedules.

## Architecture

- `lib.rs` lists category writers in dependency order. The writers use
  typed resource keys and publish each JSONC entry directly. Native selector
  bindings map original numeric IDs to these keys.
- Steam converters read native tables and action tracks directly. Party and
  enemy attacks share contact decoding. The Steam importer and GameCube mod
  share the effect compiler, with each supplying its own decoded sections.
- Full imports and category updates both start with an empty staging directory.
  Writers emit the files they own. The publication step handles replacement
  and retirement of files in the installed library.
- Preserve native gameplay rules and action timing. GameCube fidelity guides
  rendering while Steam scripts and tracks control timing.
- Scripts normalize input, sound and native identifiers while preserving branch,
  event and message references. Each scenario has one editable `scenario.sym`.
  Its [text tables](../../docs/cooked-library.md#dialogue-text-and-controls)
  live under `localization/<language>/`, including English. Fields 380 and 477
  use the English control flow in every language. The latter keeps the extra
  initial debug line so the translated message indices match the script.
  The compiler preserves Steam UTF-8 and GameCube Shift-JIS literal encodings.
- Models and clips become standard GLBs, textures become KTX2 and recordings
  become FLAC. TOANMB timing converts from 60 source units to the shared 30 Hz game clock.
  Stepped draw visibility lives in the animation node's
  `extras.resonance_visibility` channel. Its keys use seconds and binary values.
  Retained GameCube motion streams reuse the existing converter.
- Equipment outlines share their primary indexed rig and pose. Owner-linked
  weapon clips include actual weapon channels, rather than unrelated body clips.
- The shared readers, VM, battle engine and renderer consume the result. Cooked
  documents carry semantic game identities, without runtime edition flags.

See [editable content](../../docs/editable-content.md) and the
[cooked library guide](../../docs/cooked-library.md) for the authoring contracts.
Actual gameplay differences still determine cross-library mod/save compatibility.
The [GC-to-PS2 Changes Guide](https://gamefaqs.gamespot.com/ps2/920235-tales-of-symphonia/faqs/32765)
is a useful overview of user-visible edition differences. Installed executable
and archive data remain authoritative for Steam identities and behavior.

## Implemented owners

These categories are wired into the production cook. Coverage within an owner
can still contain explicitly unavailable actions or source resources.

| Area | Published content |
| --- | --- |
| Core rules | Descriptor, common scripts, formations and encounter pools, recoil, items, techniques, EX skills, progression, recipes and titles |
| Fields | Directory, scripts/messages, collision, scenery, cameras, actors, shared and retained animation resources, overlays, service models and audio selections |
| Party media | Field and battle models, seven native costume slots, named selections, skeletal clips, attachment targets, outlines and wing bindings |
| Menus | Dialogue font/windows, item icons, menu artwork/captions, manual, name editor, options, strategy, Grade Shop, crafting, journal and world-map menu |
| Altamira casino | Blackjack, 1-, 10- and 100-chip slots, sound cues, dealer and party portraits, localized artwork and instructions |
| Collections | Monster Book and figurine records with shared model previews |
| Startup and ending | Boot/title/defeat artwork, subtitles, movies, ending artwork, credits and ending audio |
| Skits and audio | Scenarios, availability rules, portraits, timed media, music, speech, effects, mix settings and battle/field cue mappings |
| Battle rules | Normal and martial attacks, profiles, projectiles, resident spells, Defense System, Unison, victory tracks and battle event scripts/actors |
| Battle media | Enemy rules/models/speech/effects, resident effects, stored scenes and skill artwork, equipment/trails/UV controls, arenas and local effects |
| Battle UI | GC layout/colors/motion, normalized HUD pages, bitmap font, nine portraits and localized command/status captions |
| World | Terrain, travel models/motions, movement and encounter rules, landmarks, guideposts and cinematics |

Callback actions, including Final Fury and Sword Rain: Tempest, publish ordinary
authored actions. Boss versions of Final Fury, Holy Binds and Falcon's Crest
use the same projectiles with their own animation timing, voices and artwork.
Stored scenes share identical cut-in images while retaining independent schedules.
Fairy Circle uses sampled scene paths and shared recovery commands.
Inspect Magic uses the existing scan result flow. Secondary motion uses
the roots and parameters in Steam's models. The importer enables and
tunes chains where the port omitted parameters. Costume-owned weapon
props use optional visual metadata without changing equipped items or
combat attributes.

Source-specific color ranges, material layers and native IDs are normalized
during import. Particle colors advance once per GameCube update using the rates
in the Steam effect records, including rates set when a particle spawns.

## Playing in Altamira

Buy chips from the cashier. Speak to the blackjack dealer or interact with
a slot machine to start a game. Both use the balance shown at the prize
counter. When you leave a table, the field script resumes with your updated
balance.

At blackjack, choose Play and set your wager with the direction buttons.
Use Confirm to deal. The dealer offers insurance and splitting when
applicable. After a win you can collect your chips or risk them in the next
round. The rules menu explains special cards and seven-card wins.

At a slot machine, use Confirm to add a line or Menu to bet the maximum.
Use the ring button to spin. Cancel removes a line or opens the exit prompt
when no chips are on the machine. The skit button toggles the instructions.
Blackjack results and slot machine buttons follow the text language.

## Remaining work and limits

- Some actions and stored-scene participant commands remain explicitly
  unsupported. Diagnostics identify the owner and reason; successful publication
  does not establish correct choreography or effects.
- Some learned prototype slots have null phase handlers in the original games.
  The visual catalogue retains those bindings with primary-source evidence;
  they are neither missing executable effects nor visual passes.
- Some field resources are absent from the shipped installation or still lack a
  conversion. The cook reports those references instead of inventing replacements.
  The 229 minigame tiles retain their meshes, textures and both motion slots.
  Their referenced floor and solid collision files are absent from Steam.
- Casino draws and spins use the game's deterministic random stream. The
  same inputs can give different results from the Steam executable. The
  slot machine uses projected artwork for the cabinet and reels. Its 3D
  presentation still differs from Steam.
- Material/visibility controllers and specialized presentation still need
  fidelity work. The arte-title backing remains a source-media gap. Steam
  fonts/menu artwork cannot reproduce every GameCube asset exactly.
- These checks do not establish whole-game progression or full GameCube visual
  fidelity. The current visual pass covers executable party bindings, canonical
  Unison families and distinct enemy arte/effect families; minor texture
  differences are allowed. Exhaustive enemy-row checks, repeated basic attacks,
  full-game walkthroughs and mechanical equivalence sweeps are deferred.

Visual capture/review tooling is maintained separately from the importer.
Generated inventories, captures and review decisions live under `local/`,
outside the cooked library.

## Targeted validation

Run parser/conversion unit tests without installed assets:

```sh
cargo test -p resonance-steam-importer --offline
```

The optional integration tests below cover source conversion in all five text
languages, then gameplay/save admission, representative fields, battle models,
stored scenes, world content and audio through the shared readers. Source
conversion writes only to temporary output; cooked-library checks are read-only.

```sh
export RESONANCE_TEST_STEAM="/path/to/Tales of Symphonia"
export RESONANCE_TEST_LIBRARY="$PWD/local/steam-assets"

# Private source conversion, including authored martial actions.
cargo test -p resonance-steam-importer --offline installed_gameplay_menu_tables -- --ignored

# Validate the completed library without recooking it.
cargo test -p resonance-steam-importer --offline cooked_ -- --ignored
```

Runtime action regressions remain in `resonance-battle` and `resonance-game`.
In the repository's Nix environment, prefix Cargo commands with
`nix develop --offline -c`. These CPU checks do not establish visual fidelity or
whole-game progression.
