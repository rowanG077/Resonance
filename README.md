<p align="center"><img src="resources/logo.svg" alt="Resonance" width="640"></p>

Resonance is an open-source reimplementation of *Tales of Symphonia* built
with Rust and Bevy. It runs natively on Windows, Linux and macOS. The importer
turns game data into editable files. The [modding guide](apps/website/modding/src/SUMMARY.md)
shows how to change dialogue, build new areas and add battle moves.

## What you need to play

You need your own **Steam copy of Tales of Symphonia** and about **15 GiB**
of free space for the imported files. In Steam, choose **Manage → Browse local
files** to find the folder containing `TOS.exe` and `P12E`.

With the [optional GameCube augmentation](#optional-gamecube-augmentation),
Resonance plays the GameCube versions of 103 music tracks. Steam still
supplies gameplay, dialogue, sound effects, movie audio and the remaining
music. The mod also adds the original angel wing models, sharper Sylvarant
terrain, heat haze, refraction and selected battle effects.

| Platform | Graphics |
| --- | --- |
| Windows 10 or 11 (x64) | DirectX 12 or Vulkan |
| Linux (x64 or ARM64, Ubuntu 24.04 or compatible) | Vulkan |
| macOS 14 or newer (Apple Silicon) | Metal |

See the [installation guide](docs/installation.md) for this version.
If you [download a release](https://github.com/rowanG077/Resonance/releases),
follow its bundled README. Older versions require both GameCube discs.

## Development setup

Install Git and follow the steps for your platform.

### macOS

Run `xcode-select --install` for Git and the Xcode Command Line Tools.
Install [Nix](https://nixos.org/download/). If flakes are disabled, add
`extra-experimental-features = nix-command flakes` to `~/.config/nix/nix.conf`.

### Windows

For a native build, install [Visual Studio Build Tools](https://rust-lang.github.io/rustup/installation/windows-msvc.html)
with **Desktop development with C++** and the Windows SDK, then install [rustup](https://rustup.rs/).

For [WSL](https://learn.microsoft.com/en-us/windows/wsl/install), run
`wsl --install -d Ubuntu-24.04` in PowerShell as administrator. Follow the
Linux steps inside Ubuntu. WSL builds Linux executables and needs a graphical
session with Vulkan to run the game.

### Linux

Install your GPU's Vulkan driver. If you use Nix with flakes enabled, skip
to [Build and run](#build-and-run). Otherwise, install [rustup](https://rustup.rs/)
and the build dependencies. On Ubuntu 24.04, run

```sh
sudo apt update
sudo apt install git curl build-essential pkg-config libasound2-dev libdbus-1-dev \
  libudev-dev libvulkan-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev \
  libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev
```

### Build and run

Clone the repository outside the Steam folder.

```sh
git clone https://github.com/rowanG077/Resonance.git
cd Resonance
```

On **macOS** and **Linux with Nix**, run this from the repository root in
each new terminal. The shell provides Rust, Cargo and the build dependencies.

```sh
nix develop
```

You can check the game, importer and [texture tool](tools/media/README.md)
without game files.

```sh
cargo check --locked --profile release-fast --bin resonance --bin resonance-import --bin resonance-texture
```

From the repository root, import once using your Steam folder, then start the game.

```sh
cargo run --locked --profile release-fast --bin resonance-import -- steam "/path/to/Tales of Symphonia"
cargo run --locked --profile release-fast --bin resonance
```

The importer writes to `local/steam-assets` and `local/mods`. For subsequent
launches, run only the last command.

### Optional GameCube augmentation

Use an image of **either** North American disc (`GQSEAF` revision 0, RVZ,
ISO, GCM or GCZ). Both provide the same music and visuals. During augmentation,
the importer renders the music from the GameCube disc's arrangements and
instruments. The original Steam files stay intact.

Allow several minutes and about 3 GiB for the mod, plus up to 7 GiB on the
same drive for temporary files during import.

For a first import, append `--gamecube "/path/to/Disc1.rvz"` to the Steam
import command. If you've already imported Steam, close the game and run
this from the same directory to add or refresh just the mod.

```sh
cargo run --locked --profile release-fast --bin resonance-import -- augment "/path/to/Disc1.rvz"
```

Resonance loads `local/mods/000001-gamecube-augmentation` automatically.
To disable it, move that folder outside `local/mods` and restart the game.

### Start a mod

Run `resonance mod init workshop/my-mod` to create a [manifest and README](apps/website/modding/src/first-mod.md#start-a-mod).
Use `resonance --mod workshop/my-mod --check-mods` to check the project
against the imported game. The [example mods](mods/README.md) show how to
edit individual assets and share a mod with other players.
