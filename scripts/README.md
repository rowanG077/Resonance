# Gameplay scripts and generated definitions

For authoring, see the [trail log](../apps/website/modding/src/symphonia-script.md),
[language reference](../apps/website/modding/src/language-reference.md) and
[script patching guide](../apps/website/modding/src/scripts.md).

Cooking copies these defaults to `<assets>/scripts` and generates
[standard definitions](std/README.md) from
[`symphonia-constants`](../crates/symphonia-constants/src/lib.rs). The game
prepares the selected copies and their imports before activation. Edit
a cooked copy through a mod to try a change without cooking again.

| Source | Responsibility |
| --- | --- |
| [world/rules.sym](world/rules.sym) and [world/terrain.sym](world/terrain.sym) | World entry, landmark discovery, visibility, travel music and terrain selection |
| [world/caravan.sym](world/caravan.sym) | Caravan route, camp appearances and saved stop. The entry hook runs once per world entry. |
| [field/treasure.sym](field/treasure.sym) | Chest animation, sounds, rewards and acknowledgement |
| [field/memory.sym](field/memory.sym) | Save-circle tutorial and unlock dialogue |
| [field/station.sym](field/station.sym) | Station interaction and transfer effect |
| [preview](preview) | Per-instance overrides selected by a preview model's behavior binding |

## Check the defaults

```sh
cargo run -p resonance-script -- check --host world scripts world::rules
cargo run -p resonance-script -- check scripts field::treasure field::station field::memory preview::sword_dancer
cargo run -p resonance-script -- fmt --check scripts
```

By default the checker generates standard definitions from Rust. Add
`--assets local/steam-assets` after `check` to use that library's definitions.
For a host-independent library, `resonance-script check --standalone ROOT MODULE`
uses an empty native API.

## Implement a script operation

For original scenarios, keep the opcode in the
[game ABI](../crates/symphonia-script/src/native.rs) stable. The declaration
generates the `NativeCall` ID, argument metadata and return shape. Implement
the operation against game state and select its handler in
[the scenario bindings](../crates/resonance-events/src/native/bindings.rs).
Only registered calls run. Use a resource-aware handler for named operands.

For authored scripts, register the signature and handler together in the
host's `AUTHORED_NATIVES`. The [field host](../crates/resonance-events/src/authored.rs)
uses these same declarations for compilation and `resonance-script api field`.
The [compiler](../crates/symphonia-script/src/compiler/compile.rs) records
static dependencies. [Field preparation](../crates/game/src/authored.rs)
checks assets, glyphs and entry arguments before activation.

The [VM](../crates/symphonia-script/src/vm/native.rs) checks argument and
result layouts. Flatten records and arrays in declaration order. A tagged
value starts with its discriminant, then the active payload, then zeroes
to the widest payload. A message takes nine slots, one for its ID and
eight for substitutions. Native calls accept at most 64 argument slots.
Return aggregates immediately. When a handler suspends, arrange for the
scheduler to complete it exactly once with the declared return shape.
Check the resulting game state and the timing of completion.

## Inspect original scenarios

Keep working binaries and assembly outside the library. Ship readable
`.sym` at the path selected by the resource document. Named asset keys
have no representation in the original `.ssb` format.

```sh
cargo run -p resonance-script --no-default-features -- scenario compile \
    local/steam-assets/fields/ossa-trail-0349/scenario.sym local/ossa.ssb \
    --assets local/steam-assets \
    --messages local/steam-assets/localization/french/fields/ossa-trail-0349/scenario.messages
cargo run -p resonance-script --no-default-features -- scenario decompile local/ossa.ssb local/ossa.sym --assets local/steam-assets --utf8
cargo run -p resonance-script --no-default-features -- scenario disassemble local/ossa.ssb local/ossa.ssasm
cargo run -p resonance-script --no-default-features -- scenario assemble local/ossa.ssasm local/edited.ssb
```

For a localized source inside `--assets`, omitting `--messages` selects
English. A standalone copy needs an explicit table. Binaries carry no
encoding tag. Use `--utf8` for `u"..."` literals. The default is Shift-JIS.

Disassembly verifies a byte-for-byte round trip. Unknown words and unused
data stay as raw directives. Branch labels follow moved instructions.
Header, registry and auxiliary offsets stored in raw words need manual
adjustments. Assembly validates the result before replacing the output.
The limits are 4 MiB of bytecode and 64 MiB of source or assembly.

## Verify the importer and runtime

```sh
cargo run -p resonance-script --example verify_cooked_sources -- local/steam-assets
cargo test -p symphonia-script --features symphonia-script/compiler -p resonance-script -p resonance-events
RESONANCE_TEST_ASSETS="$PWD/local/steam-assets" cargo test -p resonance-game --test exploration -- --ignored classroom_script::
RESONANCE_TEST_ASSETS="$PWD/local/steam-assets" cargo test -p resonance-game --test menus -- --ignored new_game_setup::
```

The example checks compilation and decompilation across the installed
scenarios. Supply a second directory of normalized originals to compare
compiled bytes. To inspect the generated source, append `--write-sources`
and a fresh output directory. The export folds English dialogue into
each source and refuses to overwrite existing files.
