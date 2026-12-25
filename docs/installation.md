# Install and play Resonance

Use your installed Steam copy of *Tales of Symphonia*. The download includes
Resonance and its importer. Allow about 15 GiB for the imported files. You can
also add [GameCube visuals](#optional-gamecube-visuals) from one disc image.

## Choose a download

Extract the [release archive](https://github.com/rowanG077/Resonance/releases)
for your system into a writable folder outside the Steam installation.

| Platform | Archive ending | Graphics |
| --- | --- | --- |
| Windows 10 or 11 (x64) | `windows-x64.zip` | DirectX 12 or Vulkan |
| macOS 14 or newer (Apple Silicon) | `macos-arm64.tar.gz` | Metal |
| Linux (Ubuntu 24.04 or compatible) | `linux-x64.tar.gz` or `linux-arm64.tar.gz` | Vulkan |

On Ubuntu 24.04, install your GPU's Vulkan driver and the following libraries.

```sh
sudo apt-get update
sudo apt-get install libasound2t64 libdbus-1-3 libudev1 libvulkan1 \
  libx11-6 libxcursor1 libxi6 libxrandr2 libxkbcommon0 libxkbcommon-x11-0 \
  libwayland-client0 libwayland-cursor0 libwayland-egl1
```

On macOS, if Gatekeeper blocks a binary you trust, use **System Settings →
Privacy & Security → Open Anyway**. You may need to allow both executables.

## Import from Steam

Close Resonance. In Steam, choose **Manage → Browse local files** to find
the folder containing `TOS.exe` and `P12E`. Open a terminal in the extracted
Resonance folder. Replace the example path with your Steam game folder.

If upgrading from the old GameCube importer, move `local/mods/000100-ghost-wolf`
outside `local/mods` before importing. This preserves your edits and lets the
importer install the current example.

Run the first command once and the second whenever you want to play.

### Windows (PowerShell)

```powershell
.\resonance-import.exe steam "C:\Program Files (x86)\Steam\steamapps\common\Tales of Symphonia"
.\resonance.exe
```

### macOS and Linux

```sh
./resonance-import steam "/path/to/steamapps/common/Tales of Symphonia"
./resonance
```

A full import builds a new `local/steam-assets` library before replacing the
old one. Allow space for both copies. Keep imported game files private and
put your edits in separate mods under `local/mods`.

## Optional GameCube visuals

Use your own image of **either North American disc** (`GQSEAF` revision 0,
RVZ, ISO, GCM or GCZ). Both supply the same angel wings, sharper Sylvarant
terrain, world textures, scenery masks, heat haze, refraction and selected
battle effects. Steam supplies the gameplay, scripts, languages and audio.

- **During the Steam import**, append `--gamecube "/path/to/Disc1.rvz"` to
  the import command.
- **After importing Steam**, close Resonance and run one of these commands
  from the same folder to install or refresh just the mod.

### Windows (PowerShell)

```powershell
.\resonance-import.exe augment "C:\Games\Symphonia\Disc1.rvz"
```

### macOS and Linux

```sh
./resonance-import augment "/path/to/Disc1.rvz"
```

Resonance loads `local/mods/000001-gamecube-augmentation` automatically.
Move that folder outside `local/mods` and restart to disable it. Refreshing
the mod replaces its contents and leaves the Steam library and saves intact.

## Choose languages

In **Customize**, set **Text Language** for dialogue, menus and artwork
(English, French, Spanish, German or Italian). Set **Audio Language** for
voices and movies (English or Japanese). Close Customize to save your choices.

## Play

Move with WASD or the arrow keys, confirm with Enter and open the menu with
Tab. Hold Shift or L2 to walk. Gamepads are supported. Press F1 for fullscreen,
F3 for performance, F4 for a performance snapshot, F6 for double speed,
F7 to pause or resume and F8 to skip an event.

Use **Customize** for graphics and controls. The default locations for saves
and `config.toml` are

- **Windows** — `%LOCALAPPDATA%\Resonance`
- **macOS** — `~/Library/Application Support/Resonance`
- **Linux** — `$XDG_DATA_HOME/resonance` or `~/.local/share/resonance`

For a custom location, pass `--save-directory "/path/to/player-data"` to both
executables. Choose the parent directory of `saves/`.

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

## Logs and crash reports

After a crash, look for `logs/session-TIMESTAMP-PID/` in the launch folder
or under the default player directory. Review the folder before sharing a ZIP
of it. Native dumps can contain private process memory. Nothing is uploaded
automatically. Use `--no-crash-dumps` to keep only text reports.

## Verify downloads

The release includes `SHA256SUMS` with SHA-256 hashes for the four game archives
and four matching symbols archives.
On Linux run `sha256sum --ignore-missing -c SHA256SUMS`. On macOS run
`shasum -a 256 /path/to/archive.tar.gz` and compare its hash with the listed one.
On Windows run `Get-FileHash .\resonance-vX.X.X-windows-x64.zip -Algorithm SHA256`
in PowerShell and compare its hash with `SHA256SUMS`.

See `THIRD-PARTY-NOTICES.txt` in the archive for license details and
source download instructions for components covered by the MPL.
