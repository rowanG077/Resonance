# Prism Cross

Lloyd learns Prism Cross on reaching level 4. Open **Tech** in the field
menu to reach **Artes**. Select Prism Cross, press **Confirm**, then hold
and release your combo. Try it at close range. It costs 7 TP before
modifiers. On a miss you should still see the two teal rays. A hit adds
a burst of gold sparks.

Run these from the repository root after importing your game assets.

```sh
cargo run --release --bin resonance -- --no-default-mods --mod mods/prism-cross --preview-effect "battle/effects/prism-cross/flare#main"
cargo run --release --bin resonance -- --no-default-mods --mod mods/prism-cross --preview-effect "battle/effects/prism-cross/spark#main"
cargo run --release --bin resonance -- --no-default-mods --mod mods/prism-cross --save-directory local/modding-player
```

Space pauses, Left and Right step, Home restarts and R reloads the layers.
Use the [Blender walkthrough](https://resonance-project.net/modding/prism-cross.html)
to rebuild the linked preview library from your own game files before
opening the editable scene. To share the playable mod, include `mod.jsonc`,
`README.md`, `battle/` and `characters/`. The `source/` folder is optional.
