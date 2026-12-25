<p align="center"><img src="resources/logo.svg" alt="Resonance" width="640"></p>

Resonance is an open-source reimplementation of *Tales of Symphonia* built
with Rust and Bevy. It runs natively on Windows, Linux and macOS. The importer
turns game data into editable files so you can change dialogue, build new
areas or add battle moves.

## What you need to play

You need your own **Steam copy of Tales of Symphonia** and about **15 GiB**
of free space for the imported files. In Steam, choose **Manage → Browse local
files** to find the folder containing `TOS.exe` and `P12E`.

For [optional visual enhancements](docs/installation.md#optional-gamecube-visuals),
you can also import an image of either North American GameCube disc.

| Platform | Graphics |
| --- | --- |
| Windows 10 or 11 (x64) | DirectX 12 or Vulkan |
| Linux (x64 or ARM64, Ubuntu 24.04 or compatible) | Vulkan |
| macOS 14 or newer (Apple Silicon) | Metal |

See the [installation guide](docs/installation.md) for this version.
If you [download a release](https://github.com/rowanG077/Resonance/releases),
follow its bundled README. Older versions require both GameCube discs.

## Development setup

Install Git and [rustup](https://rustup.rs/) on the system where you'll build.
Rustup selects the [pinned Rust version](rust-toolchain.toml) automatically.

### Windows

For a native build, install [Visual Studio Build Tools](https://rust-lang.github.io/rustup/installation/windows-msvc.html)
with **Desktop development with C++** and the Windows SDK.

For [WSL](https://learn.microsoft.com/en-us/windows/wsl/install), run
`wsl --install -d Ubuntu-24.04` in PowerShell as administrator. Follow the
Linux steps inside Ubuntu. WSL builds Linux executables and needs a graphical
session with Vulkan to run the game.

### Linux

On Ubuntu 24.04, install your GPU's Vulkan driver and these packages.

```sh
sudo apt update
sudo apt install git curl build-essential pkg-config libasound2-dev libdbus-1-dev \
  libudev-dev libvulkan-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev \
  libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev
```

If you use Nix with flakes enabled, `nix develop` in the repository root
provides Rust and the build dependencies.

### macOS

Run `xcode-select --install` in Terminal to install the Xcode Command Line Tools.

### Build and run

Clone the repository outside the Steam folder.

```sh
git clone https://github.com/rowanG077/Resonance.git
cd Resonance
```

If `crates/steam-importer` is missing, run `git switch steam-importer`.
You can check both executables without game files.

```sh
cargo check --locked --profile release-fast --bin resonance-import --bin resonance
```

From the repository root, import once using your Steam folder, then start the game.

```sh
cargo run --locked --profile release-fast --bin resonance-import -- steam "/path/to/Tales of Symphonia"
cargo run --locked --profile release-fast --bin resonance
```

The importer writes to `local/steam-assets` and `local/mods`. For subsequent
launches, run only the last command.
