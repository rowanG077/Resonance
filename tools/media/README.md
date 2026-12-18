# Optional texture tools

Build `resonance-media-tools` to get `resonance-texture`. Mods themselves use
ordinary files at the corresponding library paths; editing them needs no tool.

```sh
resonance-texture convert artwork.dds --output replacement.ktx2 --transfer linear
resonance-texture decode replacement.ktx2 --output preview.png --mip 0
resonance-texture portraits \
  --library /path/to/base --archive /path/to/disc1/files/skit.skt \
  --artwork /path/to/GQS/Skits --output /path/to/mods/000100-gqs-skits \
  --review /path/to/portrait-review --transfer linear --cropped transparent
```

Conversion accepts eight-bit PNG, RGBA8/BGRA8 or BC1/2/3/7 DDS, and the runtime's
RGBA8/BC7 KTX2 profiles. DDS files marked opaque decode with full alpha on every mip.
BC7 is the default for conversion and portrait packs. Supplied mip levels keep their dimensions. `--base-only`
discards smaller levels explicitly. The tool never resizes or generates mips.
BC7 compression is lossy and preserves zero alpha. Use `--format rgba8` when every
channel must round-trip exactly. Transfer declares how to sample the stored channels.
Original portraits require linear transfer. Symbolic links and unsupported image
layouts fail.

The portrait command matches original CMPR texture identities to complete native
copy states. Whole supplied images stay whole: contradictory eye/mouth cutout
observations are reported, never mixed or used to overwrite another observation.
Width must have an integer logical scale. Short sources fail unless the explicit
transparent crop policy is selected; that policy keeps top-left coordinates and
leaves only the uncovered bottom rows transparent. Missing artwork is not repaired.

The output contains only replacement KTX2 files and README.txt. Zip this directory
with ordinary tools. The base retains its metadata and original native cutouts;
valid native copy combinations outside the published full states remain faithful
to those cutouts. Inherited states are labeled as base artwork, never HD.

The separate offline index.html starts at 400%. Search or left/right selects a
portrait; GameCube, supplied source, explicit canvas, runtime and encoding
difference share one position. Four PNG collages use the same ordering.
The difference view amplifies encoding errors eight times. It compares the
explicit canvas to decoded output; it does not compare HD art to GameCube art or
certify the artist's expression. report.json records cutout conflicts and coverage.

Use dedicated output and review directories outside every input. Both are cleared
only after all inputs and crop choices validate. Failed output is disposable;
rerun from the inputs. There are no resume markers or recovery files.
