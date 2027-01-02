# Install and play Resonance

Use your installed Steam copy of *Tales of Symphonia*. The download includes
Resonance, its importer and `resonance-texture`, an optional tool for editing
artwork. Allow about 15 GiB for the imported files. You can also add
[GameCube music and visuals](#optional-gamecube-augmentation) from one disc image.

## Choose a download

Extract the [release archive](https://github.com/rowanG077/Resonance/releases)
for your system into an empty, writable folder outside the Steam installation.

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
Privacy & Security → Open Anyway**. You may need to allow each executable
you use separately.

## Import from Steam

Close Resonance. In Steam, choose **Manage → Browse local files** to find
the folder containing `TOS.exe` and `P12E`. Open a terminal in the extracted
Resonance folder. Replace the example path with your Steam game folder.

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

A full import builds and checks a new `local/steam-assets` library before
replacing the old one. If you include `--gamecube`, the importer prepares
both the library and the enhancement mod before installing either. Allow
space for both the old and new copies. Keep imported game files private
and put your edits in separate mods under `local/mods`.

## Upgrade an existing installation

**This release loads save format 33 only.** If your saves predate format
33, keep a backup and start a new game. Older slots such as
`slot-a-001.json` stay on disk but do not appear in Continue. Renaming a
file cannot convert it. To keep installations separate, use a different
[`--save-directory`](#play) for each one.

If you imported an earlier asset format, run a full Steam import for
format 165. A focused import leaves old definitions in place.
The importer preserves an existing `local/mods/000100-ghost-wolf` folder.
Move it outside `local/mods` before importing to get the current example
and keep any edits. If you use the optional GameCube enhancements, include
[`--gamecube`](#optional-gamecube-augmentation) in the full import to refresh
that mod too. Without that option, the importer checks the existing GameCube
mod against the updated library and rejects an incompatible update. Check
any other mods against the new definitions before playing.

## Install a mod

Extract the mod into its own numbered folder such as
`local/mods/000300-orchard/`. Open the folder and check that `mod.jsonc`
and `README.md` are directly inside. The README explains how to try the
mod and may include screenshots. The manifest declares its name, version
and compatible Resonance versions. If Resonance warns that the
numbered folder has no manifest, check for an extra folder created by
the ZIP extractor. Move its contents up into the numbered folder.

Run `./resonance --check-mods` (`.\resonance.exe --check-mods` in
PowerShell) to see the enabled mods in load order. Move a mod out of
`local/mods` to disable it.

## Optional GameCube augmentation

Use your own image of **either North American disc** (`GQSEAF` revision 0,
RVZ, ISO, GCM or GCZ). Both supply the same music, angel wings, sharper
Sylvarant terrain, world textures, scenery masks, heat haze, refraction and
selected battle effects.

The importer renders 103 music tracks from the disc's instruments and
arrangements. Allow several minutes and about 3 GiB for the mod, plus up to
7 GiB on the same drive for temporary files during import.
Steam still supplies gameplay, scripts, languages, voices, sound effects,
movie audio and music that has no GameCube equivalent.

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
voices and movies (English or Japanese). Close Customize to apply and save
your choices. No restart is required.

If voices are missing, check **Battle Voiceover** for combat and **Event
Voiceover** for story scenes. Each switch can mute its channel even at full
volume. Changing the audio language preserves both switches.

## Play

Move with WASD, the arrow keys or the left stick. Press Enter to confirm and
Tab to open the menu. Hold Shift or LT/L2 to walk outside battle.
Press F1 for fullscreen, F3 for performance, F4 for a performance snapshot,
F6 for double speed, F7 to pause or resume and F8 to skip an event.

In Manual or Semi-Auto battles, hold **Shift** or **LT/L2** to use **Free Run**.
Steer with the left stick or movement keys. Up moves away from the camera
and Down moves toward it. Release the button to move along the line to your
target again. Attacking, using an arte or guarding ends the run.

Free Run tops out at 75% of normal running speed. You can sidestep a narrow
attack, but you can still get hit and Semi-Auto won't block for you while
you free-run.

To change the shared button, open **Customize → Keymap** and scroll to
**Walk / Free Run**. If you previously bound an arte to Walk alone,
reassign it to another button or a button combination.

Use **Customize** for graphics and controls. The default locations for saves
and `config.toml` are

- **Windows** — `%LOCALAPPDATA%\Resonance`
- **macOS** — `~/Library/Application Support/Resonance`
- **Linux** — `$XDG_DATA_HOME/resonance` or `~/.local/share/resonance`

For a custom location, pass `--save-directory "/path/to/player-data"` to the
game and importer. Choose the parent directory of `saves/`.

Enhanced lighting defaults to on. For the original lighting and shadows,
change `enhanced_lighting = true` to `enhanced_lighting = false` in the
generated `config.toml` before starting the game. For a single launch,
pass `--classic-lighting`.

In **Save** and **Load**, press Up or Down to select a slot and Left or
Right to change pages. Keep scrolling for more slots. The number in
**Slot** matches the selected file in `saves/`, starting at `slot-001.json`
and continuing past `slot-999.json` to `slot-1000.json` and beyond.
Empty slots take no disk space. Each save includes a screenshot when
available. You can scroll while the browser loads the visible previews
and prepares the previous and next pages.

Press **X** on the default keyboard layout to jump to **Latest**.
The browser uses the file's modification time until it
reads its recorded save time. Dates use the computer's local time zone
when available.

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
