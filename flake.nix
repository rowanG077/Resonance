{
  description = "Resonance development and asset conversion environment";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  inputs.qlog = {
    url = "github:qbaylogic/qlog";
    flake = false;
  };
  outputs =
    { nixpkgs, qlog, ... }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];
      eachSystem = nixpkgs.lib.genAttrs systems;
    in
    {
      packages = eachSystem (
        system:
        let
          pkgs = import nixpkgs { inherit system; };
        in
        {
          dolphin-observer = import ./nix/dolphin.nix { inherit pkgs; };
        }
      );
      devShells = eachSystem (
        system:
        let
          pkgs = import nixpkgs { inherit system; };
          dolphinObserver = import ./nix/dolphin.nix { inherit pkgs; };
          # Upstream's uv.lock omits colorama; package its declared dependencies.
          qlogPackage = pkgs.python3Packages.buildPythonApplication {
            pname = "qlog";
            version = (builtins.fromTOML (builtins.readFile "${qlog}/pyproject.toml")).project.version;
            src = qlog;
            pyproject = true;
            build-system = [ pkgs.python3Packages.setuptools ];
            dependencies = with pkgs.python3Packages; [
              colorama
              cssselect
              lxml
              pyyaml
              requests
            ];
            pythonImportsCheck = [ "qlog.cli" ];
          };
          linkerEnv = pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
            "CARGO_TARGET_${
              pkgs.lib.toUpper (builtins.replaceStrings [ "-" ] [ "_" ] pkgs.stdenv.hostPlatform.rust.rustcTarget)
            }_LINKER" =
              pkgs.writeShellScript "resonance-linker" ''
                exec ${pkgs.clang}/bin/clang "$@" -fuse-ld=${pkgs.mold}/bin/mold
              '';
          };
          platformLibraries =
            with pkgs;
            lib.optionals stdenv.hostPlatform.isLinux [
              alsa-lib
              dbus
              udev
              vulkan-loader
              libx11
              libxcursor
              libxi
              libxrandr
              libxkbcommon
              wayland
            ];
          common =
            with pkgs;
            [
              rustc
              cargo
              rustfmt
              clippy
              rust-analyzer
              rustPlatform.rustLibSrc
              clang
              cmake
              ninja
              pkg-config
              git
              gh
              qlogPackage
              ripgrep
              jq
              (python3.withPackages (p: [
                p.numpy
                p.scipy
                p.soundfile
                p.pillow
              ]))
              lz4
              dolphinObserver
              nodejs
              typescript
              esbuild
              cargo-nextest
              lldb
              nixfmt
            ]
            ++ platformLibraries
            ++ pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux [
              pkgs.xorg-server
              pkgs.xdotool
            ];
          shell =
            extras:
            pkgs.mkShell (
              {
                packages = common ++ extras;
                RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}/lib/rustlib/src/rust/library";
                LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (
                  platformLibraries
                  ++ [
                    pkgs.lz4
                  ]
                );
              }
              // linkerEnv
            );
        in
        {
          default = shell [ ];
          art = shell [ pkgs.blender ];
          website = pkgs.mkShell {
            packages = with pkgs; [
              rustc
              cargo
              rustfmt
              clippy
              sqlite
              mdbook
            ];
          };
          website-cross = pkgs.mkShell {
            packages = with pkgs; [
              rustup
              cargo-zigbuild
              binutils
              file
            ];
          };
        }
      );
      formatter = eachSystem (system: nixpkgs.legacyPackages.${system}.nixfmt);
      checks = eachSystem (
        system:
        let
          pkgs = import nixpkgs { inherit system; };
          source = pkgs.lib.fileset.toSource {
            root = ./.;
            fileset = pkgs.lib.fileset.unions [
              ./Cargo.toml
              ./Cargo.lock
              ./LICENSE
              ./rust-toolchain.toml
              ./apps
              ./crates
              ./menus
              ./scripts
              ./mods
              ./resources
              ./tools/media
              ./tools/oracle
            ];
          };
        in
        {
          format =
            pkgs.runCommand "resonance-format"
              {
                nativeBuildInputs = [
                  pkgs.cargo
                  pkgs.rustfmt
                ];
              }
              ''
                cd ${source}
                cargo fmt --all --check
                touch "$out"
              '';
          workspace = pkgs.rustPlatform.buildRustPackage {
            pname = "resonance-workspace-check";
            version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;
            src = source;
            cargoLock = {
              lockFile = ./Cargo.lock;
              outputHashes."ffv1-0.0.0" = "sha256-/ENsKVXIivMPsubqzfKUdGE/4rz8jev3LO/L+/4EVjY=";
              outputHashes."texture-compressor-0.2.4" = "sha256-tE5N/hFVKwD8PJxaPM/Ozj1LgPBb4UfM2CIi1X/TaTg=";
              # Every wgpu crate comes from this one fork commit; update with Cargo.lock.
              outputHashes."wgpu-core-30.0.1" = "sha256-VtaCG51VHQJyUWmwRgMT1A3d8pobnNTF0tTtFgMS1z8=";
            };
            nativeBuildInputs = [
              pkgs.pkg-config
              pkgs.cmake
            ];
            buildInputs = pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux [
              pkgs.alsa-lib
              pkgs.dbus
              pkgs.udev
              pkgs.vulkan-loader
              pkgs.libx11
              pkgs.libxcursor
              pkgs.libxi
              pkgs.libxrandr
              pkgs.libxkbcommon
              pkgs.wayland
            ];
            cargoBuildFlags = [ "--workspace" ];
            cargoTestFlags = [ "--workspace" ];
            doCheck = true;
          };
        }
      );
    };
}
