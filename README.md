<p align="center"><img src="resources/logo.svg" alt="Resonance" width="640"></p>

Resonance is a Rust reimplementation of Tales of Symphonia, built with Bevy.
Its goals are:

- Faithful gameplay, visuals and audio on modern platforms.
- Human-readable, editable assets for modding.
- Support for creating new fields, events, skits and other content.

## Download and install

Download executables for Windows, macOS (Apple Silicon) and Linux from
[GitHub Releases](https://github.com/rowanG077/Resonance/releases).
See the [installation and usage guide](docs/installation.md) to choose an archive,
import your Steam installation and start playing. Every download includes
the game, the asset importer and a README with these instructions.

Maintainers can [publish a release](docs/releasing.md) by consolidating the
changelog locally and pushing a `release/vX.X.X` branch; CI builds all platforms,
creates tag `vX.X.X` and publishes the tested archives automatically.

## Community website

[apps/website](apps/website/README.md) is a Rust server with HTML/CSS pages,
SQLite accounts, mod uploads, and a catalogue for a future in-game mod browser.
To run it locally:

```sh
nix develop --command cargo run --locked --manifest-path apps/website/Cargo.toml
```

Open <http://127.0.0.1:3000>. See the sub-project README for server settings,
deployment and administration.

## Clone and build

With Git and Nix installed:

```sh
git clone https://github.com/rowanG077/Resonance.git resonance
cd resonance
nix develop
cargo build --release -p resonance -p resonance-import-cli
```

For optimized local iteration, use:

```sh
cargo run --profile release-fast --bin resonance
```

`release-fast` keeps level-3 optimization, enables incremental compilation and
disables link-time optimization. Its first build creates a separate cache in
`target/release-fast`; later edits reuse it. Use `--release` for distribution and
performance comparisons, where whole-program optimization can improve runtime
performance. The Nix development shell uses the parallel mold linker on Linux.

## Import assets and play

Install Tales of Symphonia through Steam. From the repository root, run

```sh
target/release/resonance-import steam "/path/to/steamapps/common/Tales of Symphonia"
target/release/resonance
```

The game loads `local/steam-assets` by default. The importer writes
[corrections](crates/steam-importer/src/corrections/README.md) directly into
that library, so they also apply when you run `resonance --no-default-mods`.
If you imported with an older build, follow the [upgrade instructions](docs/cooking.md#updating-an-older-library).
Choose text and audio languages independently in **Customize**.

For optional GameCube visuals, add `--gamecube "/path/to/Disc1.rvz"` to the
import command or run this after importing Steam assets.

```sh
target/release/resonance-import augment "/path/to/Disc1.rvz"
```

Either North American disc (GQSEAF revision 0, RVZ, ISO, GCM or GCZ) supplies
the same enhancements. The importer installs them as a local mod in
`local/mods/000001-gamecube-augmentation`. Keep the library and this mod
private because they contain game assets. Put your edits in separate
`local/mods/NNNNNN-modname` directories. Higher six-digit numbers take priority.
See the [modding guide](docs/editable-content.md#checking-an-edit) for explicit
mod options.

Move with WASD or the arrow keys, confirm with Enter, and open the field menu
with Tab. Gamepads are also supported. Movement runs by default; hold Walk
(Shift or L2 by default), or tilt the movement stick halfway or less, to walk.

See the [cooking guide](docs/cooking.md) for import options. To make a mod,
start with the [modding tutorial](apps/website/modding/src/index.md) or
browse the [chapters](apps/website/modding/src/SUMMARY.md). The
[editing guide](docs/editable-content.md) is a shorter reference.

To see the code examples inline and try the interactive load order exercise,
[set up mdBook](apps/website/README.md#development), run
`mdbook serve apps/website/modding` from the repository root and open the
address it prints.

Customize → **Enable experimental high FPS** smooths motion above 60 FPS and
saves the choice between sessions. `--speculative` forces smoothing on for a
run, overriding the menu preference. It predicts one normal simulation
update using current input, then interpolates toward its visual state. Frames
reuse that endpoint while the committed state, inputs and service completion
tokens are unchanged. The real simulation stays at 60000/1001 Hz. Predictions never
publish audio, saves, rumble, scene handoffs or gameplay results.

Smoothing covers field roots, skeletal animation, secondary physics, attached
models, effects and UI, plus the title, startup fades, menus and model previews,
skits, battle models/cameras/particles, overworld travel and game-rendered cinematics.
Pre-rendered movies retain their native frame cadence. Billboard births/deaths
cross-fade; changed text, atlas frames, scene cuts and loading handoffs stay discrete.
Capture, replay and paused test modes retain
exact tick sampling. Turn the option Off and omit the flag to compare with
ordinary rendering.

Press **F10** to cycle game speed **1× → ½× → ⅕× → ⅒× → 1×** while inspecting
interpolation. This works at the title and during play, with or without smoothing.
The performance overlay opens and shows the selected speed; **F3** hides it.
Rendering follows the selected VSync mode, and the simulation timestep stays fixed: at ⅒×, ticks
arrive about six times per real second while smoothing fills the frames between
them. Audio follows the selected speed (including pitch); movie frames remain
unblended. **F7** pauses/resumes without losing the selected speed. **F6** selects
2×, then restores 1× on the next press. Slow motion is disabled in captures/replays.

Two fixed 64 MiB arenas are reserved at startup and reused for isolated prediction
work. Normal predictions make no system allocator calls. An oversized branch
uses emergency storage only to finish safely, then discards its result and disables
smoothing. Ordinary rendering and GPU uploads retain their allocation behavior.
See [the smoothing notes](docs/performance.md#speculative-smoothing) for validation
and profiling commands.

Customize → Display Mode selects Windowed, Borderless or Fullscreen. Resolution
sets the render size and windowed size; borderless fills the desktop, and
fullscreen uses a matching monitor mode when available. Resolution choices include
the current monitor's physical desktop size (marked Native), its advertised video
modes and common presets. Enter opens the Resolution dropdown; Up/Down highlights
a size and Enter applies it. Left/Right changes Display Mode. Choose Keep within
15 seconds after a display change to accept;
Revert, Escape or the timeout restores the previous display settings. Confirmed
choices save in `config.toml` when you exit Customize.
Cancel at the top restores the settings from when you opened the menu; Default
restores the library's defaults. `--resolution WIDTHxHEIGHT` overrides the saved
resolution at startup.
Fullscreen waits until the window's monitor is known. On Wayland it uses desktop
fullscreen, since exclusive video-mode switching is unavailable.

Customize → Graphics Backend lists the native backends detected on the current
GPU. Automatic prefers DirectX 12 on Windows,
Metal on macOS and Vulkan on Linux. Enter opens the list;
Up/Down highlights a backend and Enter selects it. Changes save when you exit
Customize and take effect after restarting the game. The menu shows the backend
currently running.
`WGPU_BACKEND` takes precedence over the saved setting for troubleshooting.

Customize → Anti-Aliasing offers one selector: Off, SMAA Low/Medium/High/Ultra,
supported 2×/4×/8× MSAA, and SMAA S2x (requires 2× MSAA support).
The default is 4× MSAA. S2x reconstructs the two spatial samples separately,
then averages them within the same frame. SMAA processes the 3D scene before
menus, dialogue and text are composited. Unsupported GPU choices are hidden.
All modes are spatial: no temporal accumulation, reprojection or camera jitter.
Enter opens the Anti-Aliasing dropdown; Up/Down highlights a mode and Enter
applies it. Cancel closes either dropdown without changing the setting.
Resolution and AA ignore Left/Right. Accepted AA choices apply immediately;
settings save when you exit Customize.

Customize → Keymap assigns keyboard keys, controller buttons, D-pad and stick
motions to standard actions. Select an action, confirm, release the opener,
then press and release the new input. The editor uses default menu controls so
remapping navigation cannot strand its cursor.

Controllers claim battle ports in order of first button press or deliberate stick
movement, then keep their ports until disconnected. Idle HID devices exposed as
gamepads do not reserve a port. Keyboard input shares the first battle port.

In battle, open the command menu with Tab (Y on GameCube), then press Z
(Unison / Taunt) to cycle player one's character through the Auto slots.
Other players stay put; the new party order persists after battle, with control modes tied to slots.

The Artes page lists each character's artes with one combo per arte. Confirm
records inputs held together and then released; recording again replaces that
arte's combo. Stick directions include moderate tilts and can be combined with
standard keymap inputs. If a combo belongs to another arte or character, a popup
names its owner and asks whether to transfer it. Cancel or No preserves both
assignments. Details clears a combo, Guard toggles AI use, and Menu executes an
arte. Auto characters use controller one's assignments. Single inputs used by
normal combat (Attack, Guard, movement, targeting, orders, etc.) are protected.
Cancel and field/menu-only inputs can be assigned on their own. A rejected
assignment opens a popup explaining the conflict or unsupported combo. Combos
can include combat inputs: the complete combo consumes its action buttons until
release while preserving movement modifiers and unrelated controls. More specific
overlapping combos take priority, including across characters. Menus, target
selection, and Unison confirmation retain their contextual controls. Existing
singles that conflict after a keymap edit are marked and inactive until corrected.

With Steam assets, hold Attack + Cancel + Guard to trigger Lloyd's or Kratos's
finisher when eligible. If a matching arte combo consumes one of these inputs,
assign that arte a different combo.

Left and right share one horizontal arte slot for keyboard movement, the D-pad,
and each stick. These input sources, up, and down keep separate bindings. Button-only artes require neutral
directions: an unassigned direction does nothing rather than firing the neutral
arte. Returning to neutral while holding the button does not fire it either;
release and press the button again.
Each input source supplies one direction. Sticks use their stronger axis;
vertical wins ties, including simultaneous keyboard or D-pad presses. Combined
directions and duplicate arte assignments make a save invalid.

Configured prompts show the keyboard or controller assignment for the last
configured device input used. Unassigned inputs, held buttons, stick jitter and
stick release do not change the displayed device. Before the first valid keyboard
input, controller icons are preferred; actions assigned on only one device use
that assignment. If both devices register input in the same frame, the current
icons are retained. Cooking exports the high-resolution input atlas and layout;
the viewer requires these editable assets. Defaults are bundled only with the
importer; see [input icons](docs/cooking.md#input-icons).

The Unison menu selects one learned, Unison-eligible arte for each character.
This loadout is saved separately from regular arte combos and key mappings.
Timed character confirmation uses that character's selected Unison arte;
stick directions do not change it.

Status has separate title and costume rows. Owned costume titles unlock outfits
in the costume selector; changing a title keeps the selected outfit. Default
restores the character's story outfit. The title selector compares the current
and highlighted titles' bonuses per level as numbers, including fractional stat
points, with colors indicating better, worse or equal growth.

[Ghost Wolf](mods/ghost-wolf/README.md) is a modding example that adds a new
Lloyd arte through editable action, animation, effect, learning and menu assets.
The importer installs it as an ordinary mod in `local/mods/000100-ghost-wolf`.
The source repository includes the Blender file for animation editing.

Mods can add [Narikiri Dolls](docs/editable-content.md#narikiri-dolls-and-battle-forms)
that change a character's battle model, artes and EX skills. The doll keeps its
progress when another party member equips it.
