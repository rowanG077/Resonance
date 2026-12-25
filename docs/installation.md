# Install and use Resonance

Resonance is a Rust reimplementation of Tales of Symphonia.
Download a prebuilt archive from
[GitHub Releases](https://github.com/rowanG077/Resonance/releases).
Each game archive includes the game, the asset importer and this README.
Game and debugging archives both include `LICENSE`, `LICENSE-plmpeg`,
`LICENSE-PL_MPEG` and `THIRD-PARTY-NOTICES.txt`. The notices include
source download instructions for components covered by the MPL.
Bring your installed Steam copy of Tales of Symphonia. The importer handles
movies directly. Game files and disc images are excluded from the download.
Importing and playing require no Python installation.

## Choose a download

| Platform | Archive ending | Requirements |
| --- | --- | --- |
| Windows | `windows-x64.zip` | 64-bit Windows 10/11; DirectX 12 or Vulkan graphics drivers |
| macOS | `macos-arm64.tar.gz` | Apple Silicon, macOS 14 or newer; Metal |
| Linux | `linux-x64.tar.gz` | x86-64, Ubuntu 24.04 or compatible; Vulkan graphics drivers |
| Linux | `linux-arm64.tar.gz` | ARM64, Ubuntu 24.04 or compatible; Vulkan graphics drivers |

The macOS build runs natively on Apple Silicon. Intel Macs are not included.
Linux binaries use system audio, windowing and Vulkan libraries. On Ubuntu 24.04:

```sh
sudo apt-get update
sudo apt-get install libasound2t64 libdbus-1-3 libudev1 libvulkan1 \
  libx11-6 libxcursor1 libxi6 libxrandr2 libxkbcommon0 libxkbcommon-x11-0 \
  libwayland-client0 libwayland-cursor0 libwayland-egl1
```

Install the Vulkan driver appropriate for your GPU as well (for example,
`mesa-vulkan-drivers` for supported Intel/AMD GPUs).

## Extract and run

Extract the whole archive into a writable folder. Keep both executables together.
Open a terminal in the extracted `resonance-vX.X.X-PLATFORM` folder and run the
commands below there. Relative paths use the current directory.

## Import from Steam

Close Resonance before importing. In Steam, open the game's **Manage → Browse
local files** menu to locate the folder containing `TOS.exe` and `P12E`.
Substitute that folder for the example path. If you also own a GameCube
disc image, you can [add its visual enhancements](#optional-gamecube-visuals)
during this import or at any time afterward.

### Windows (PowerShell)

Use **Extract All** on the ZIP, open PowerShell in the extracted folder, then:

```powershell
.\resonance-import.exe steam "C:\Program Files (x86)\Steam\steamapps\common\Tales of Symphonia"
.\resonance.exe
```

### macOS and Linux

Extract your downloaded archive, then enter its folder:

```sh
tar -xzf resonance-vX.X.X-PLATFORM.tar.gz
cd resonance-vX.X.X-PLATFORM
./resonance-import steam "/path/to/steamapps/common/Tales of Symphonia"
./resonance
```

The importer builds `local/steam-assets`, which the game loads by default.
A new full import replaces the entire previous library after conversion.
Allow enough space for both copies and keep mods outside the library.
Keep the library private because it contains game assets.

The importer writes script, dialogue, sound and visual fixes directly
into the library. They stay active with `--no-default-mods`. Keep personal
edits in a separate mod.

Run a full import to update an older library. If you have the former
`local/mods/000000-patches` folder, move it outside `local/mods` first
to avoid applying the same fixes twice.

Full imports install the Ghost Wolf example in `local/mods/000100-ghost-wolf`.
The importer leaves existing copies untouched. If your copy predates
format 149, move it outside `local/mods` before importing to get the updated
sound events. Keep your edits and reapply them to the new copy.

## Optional GameCube visuals

Use your own image of **either** North American GameCube disc (GQSEAF
revision 0, RVZ, ISO, GCM or GCZ). Either image supplies the same
wing models, terrain artwork and effects. The Steam installation supplies
the game, including its scripts, translations, voices and movies.

To install the mod during the Steam import, add `--gamecube`.

```sh
./resonance-import steam "/path/to/steamapps/common/Tales of Symphonia" --gamecube "/path/to/Disc1.rvz"
```

If you already imported Steam, use `augment` to install or refresh just the
visual mod. It leaves the base library, preferences and saves untouched.

```sh
./resonance-import augment "/path/to/Disc2.iso"
```

In PowerShell use `.\resonance-import.exe` in place of `./resonance-import`.
Both commands generate `local/mods/000001-gamecube-augmentation` from your
disc. The game loads it automatically. Move that folder outside `local/mods` and
restart to disable just this mod. Keep edits in a separate, higher-numbered
mod so refreshing the generated files preserves your changes. The generated
folder contains game artwork. Keep it private.

## Choose languages

One full import includes all five text languages and both voice tracks.
At the title screen or in the field, open **Customize** and use Left or
Right on each setting.

- **Text Language** selects English, French, Spanish, German or Italian for
  dialogue, subtitles, menus and localized artwork.
- **Audio Language** selects English or Japanese for voices and voiced movies.

Close Customize to apply and save both choices. For an undub, choose your
preferred text language and Japanese audio.

The [Steam importer guide](https://github.com/rowanG077/Resonance/blob/main/crates/steam-importer/README.md) lists supported
languages, known limitations and instructions for updating individual categories.

## Launching downloaded builds

These builds are unsigned. On macOS, if Gatekeeper blocks a binary you trust,
allow it in **System Settings → Privacy & Security → Open Anyway**. You may need
to allow both executables separately.

Run `resonance-import steam` and `resonance-import augment` from the same
folder. The importer always uses `local/steam-assets` and `local/mods` inside
that folder.
In PowerShell use `.\resonance-import.exe` and `.\resonance.exe`.
Use `--help` with either executable to see all command-line options.

## Play

Move with WASD or the arrow keys, confirm with Enter, and open the field menu
with Tab. Gamepads are supported. Movement runs by default; hold Shift or L2,
or tilt the movement stick halfway or less, to walk.
With default controls, press F1 to enter or leave fullscreen. It returns to the
last fullscreen mode used this session (Borderless by default), keeping the
selected resolution.
The Controls keymap can reassign or clear Fullscreen, Performance Overlay (F3),
Save Performance Snapshot (F4), Double Speed (F6), Pause / Resume (F7), and Skip Event (F8).
Pause displays a visible panel and resumes with the same configured control.

Use **Customize** in the game to change display mode, resolution, graphics
backend, anti-aliasing and controls. Saves and `config.toml` normally live in:

- Windows: `%LOCALAPPDATA%\Resonance`
- macOS: `~/Library/Application Support/Resonance`
- Linux: `$XDG_DATA_HOME/resonance`, or `~/.local/share/resonance` by default

For a custom location, pass `--save-directory "/path/to/player-data"` to both
executables. Choose the parent directory of `saves/`. The importer checks
for overlapping paths and leaves player data untouched.

**Learn Elemental Artes** and **Both T/S Arte Paths** apply to every save.
If you used either option, enable it in **Customize** on the title screen
before saving a new configuration or loading other slots. A saved setting
of Off can make party members forget those artes and clear their shortcuts
on load, including when you use `--load`.

You can load and save with mods disabled. Unavailable items, characters
and artes stay in the save and return when you enable the same content.
If a saved field is missing, the party returns to the last world-map
position or, before the first world visit, outside Iselia. Keep the
original slot to return to the exact spot in the modded room.

For more details, see the
[cooking guide](https://github.com/rowanG077/Resonance/blob/main/docs/cooking.md),
[editing guide](https://github.com/rowanG077/Resonance/blob/main/docs/editable-content.md)
and [project README](https://github.com/rowanG077/Resonance#readme).

## Logs and crash reports

After a crash, ZIP and send the entire matching `logs/session-TIMESTAMP-PID/` folder in your launch directory.
If that directory is unwritable, look under `logs` in the default per-user save location listed above (regardless of `--save-directory`).
The folder contains logs, build identification, recent game context, text reports and any native crash dump; older sessions are pruned automatically.
Nothing is uploaded automatically; review reports before sharing, since dumps may contain private process memory.
Use `--no-crash-dumps` to disable native dumps while keeping text reports. Maintainers: see [crash debugging](https://github.com/rowanG077/Resonance/blob/main/docs/crash-debugging.md).

## Verify downloads

The release includes `SHA256SUMS` with SHA-256 hashes for the four game archives
and four matching symbols archives.
On Linux run `sha256sum --ignore-missing -c SHA256SUMS`. On macOS run
`shasum -a 256 /path/to/archive.tar.gz` and compare its hash with the listed one.
On Windows run `Get-FileHash .\resonance-vX.X.X-windows-x64.zip -Algorithm SHA256`
in PowerShell and compare its hash with `SHA256SUMS`.
