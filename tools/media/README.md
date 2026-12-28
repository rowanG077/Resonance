# Optional texture tools

The [release archive](https://github.com/rowanG077/Resonance/releases)
includes `resonance-texture` alongside the game and importer. Run these
commands from the extracted folder. In Windows PowerShell, substitute
`.\resonance-texture.exe` for `./resonance-texture` and join lines ending
in `\` into one command without the backslashes. From a source checkout,
use `cargo run --locked --release -p resonance-media-tools --` instead.

```sh
./resonance-texture convert artwork.dds --output replacement.ktx2 --transfer linear
./resonance-texture decode replacement.ktx2 --output preview.png --mip 0
./resonance-texture documents --library local/steam-assets \
  battle/party/lloyd/default/party.jsonc meshes/equipment/wooden-blade/equipment.jsonc
```

The `documents` command reads logical paths from the base library and prints a
JSON array in the order requested. Blender helpers can read models and material
references the same way whether they are loose or stored in a collection.

Conversion accepts eight-bit PNG, RGBA8/BGRA8 or BC1/2/3/7 DDS, and the runtime's
RGBA8/BC7 KTX2 profiles. DDS files marked opaque decode with full alpha on every mip.
BC7 is the default. Supplied mip levels keep their dimensions. `--base-only`
discards smaller levels explicitly. The tool never resizes or generates mips.
BC7 compression is lossy and preserves zero alpha. Use `--format rgba8` when every
channel must round-trip exactly. Transfer declares how to sample the stored channels.
Symbolic links and unsupported image layouts fail.

[Skit portraits](../../apps/website/modding/src/skits.md#repaint-a-portrait)
use ordinary textures. Export the base or an individual cutout with
`resonance assets export`, then use `decode` and `convert` as above.
Keep the original dimensions, BC7 format and linear transfer when replacing
one of the imported textures.
