# Install and use Resonance

Resonance is a Rust reimplementation of Tales of Symphonia.
Download a prebuilt archive from
[GitHub Releases](https://github.com/rowanG077/Resonance/releases).
Each archive includes the game, the asset importer, this README and the license.
Rust, Nix and external media conversion tools are not required.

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

You need your own images of **both North American GameCube discs, GQSEAF
revision 0**. RVZ, ISO and GCM are supported. Game assets and disc images are
not included in these downloads.

### Windows (PowerShell)

Use **Extract All** on the ZIP, open PowerShell in the extracted folder, then:

```powershell
.\resonance-import.exe "C:\Games\Symphonia\Disc1.rvz" "C:\Games\Symphonia\Disc2.rvz"
.\resonance.exe
```

### macOS and Linux

Extract your downloaded archive, then enter its folder:

```sh
tar -xzf resonance-vX.X.X-PLATFORM.tar.gz
cd resonance-vX.X.X-PLATFORM
./resonance-import "/path/to/Disc1.rvz" "/path/to/Disc2.rvz"
./resonance
```

Replace the example version, platform and disc paths with your actual filenames.
The importer reads both discs and creates `local/all-assets`. Importing can take
some time and requires free disk space for temporary extraction and cooked assets.
The game reads `local/all-assets` by default. A full import clears its output
directory, so keep your mods and original disc images elsewhere.

Libraries in format 143 or earlier need a full recook. The importer installs
the current Ghost Wolf example in `local/mods/000100-ghost-wolf`. If it finds
the earlier generated JSON version there, it moves the entire old directory
to `local/mods/.before-ghost-wolf-*/000100-ghost-wolf` first. The game skips
these hidden backups. You can copy your edits from the backup into the new
format. The importer leaves other nonempty mod directories alone.

These builds are unsigned. On macOS, if Gatekeeper blocks a binary you trust,
allow it in **System Settings → Privacy & Security → Open Anyway**. You may need
to allow both executables separately.

For assets in another directory:

```sh
./resonance-import "/path/to/Disc1.rvz" "/path/to/Disc2.rvz" --output "/path/to/assets"
./resonance --assets "/path/to/assets"
```

In PowerShell use `.\resonance-import.exe` and `.\resonance.exe` instead.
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
executables. Choose the parent directory of `saves/`.

Close the game before importing. Once the assets are ready, the importer
upgrades version 10 and 30 saves to version 31. It keeps the original files
under `backups/before-save-v31-*/` in your player data directory. It reports
any saves it cannot convert and leaves those files in place. Use
`--skip-save-migration` to import assets only.

If you already imported the assets, run `resonance-import migrate-saves`
from the game directory. See [save migration](cooking.md#saves-after-format-changes)
for custom paths and old quicksaves.

### Upgrade your preferences

Full imports and `resonance-import migrate-saves` also upgrade older
`config.toml` files containing `button_map`. This works even if you have no
saves. The importer backs up the original under `backups/before-save-v31-*/`,
applies the old button order to your physical key bindings and keeps your
other preferences. For older builds it sets a missing experimental high FPS
option to off and replaces the retired OpenGL backend with Automatic.

If conversion fails, the importer leaves the original preferences in place.
Check the reported setting, then run `resonance-import migrate-saves` again.
To start with defaults, move `config.toml` out of the player data directory
and restore your choices in **Customize**.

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

An unsupported cooked layout requires a fresh import from the discs.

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
