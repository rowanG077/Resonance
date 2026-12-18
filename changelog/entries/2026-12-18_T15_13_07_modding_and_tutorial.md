---
issues: []
prs: [200]
---

# Changed
**Mods now work in layers.** You can give Lloyd a new outfit, add a side
path to Ossa Trail and change the music for the first Sheena battle, all
with separate mods that edit the same scene. Resonance applies each mod
to the result of the previous one and leaves your imported files untouched.

Put each mod in a numbered folder such as `local/mods/000100-ghost-wolf`.
Higher numbers load later. You can also pass `--mod` more than once to load
extra folders in the order you choose. Use `--check-mods` with a file path
to inspect the result and see which mod changed a particular value.

**For mod authors**, new items, music, fields and other resources have
paths you choose. You can refer to a track as `audio/music/ossa-duel/quickstep`
without reserving a numeric ID or replacing Fatalize everywhere it plays.
Supply a complete file, change individual properties with a typed
`.patch.sym` script, or use `overlay.sym` to connect several resources,
such as a new item and the shop that sells it. A `.sym.patch` diff can
change a single line of dialogue or a battle call. You can split a field's
puzzles and cutscenes into separate SymphoniaScript files and try edits
to existing scripts by re-entering the field.

**You can keep playing after disabling a mod.** Saves remember items and
learned artes from missing mods so they can return when you enable them
again. If you saved in a room that disappears, the party returns to the
world map. When upgrading, reimport your discs with the new importer.
It backs up and converts saves in versions 10 and 30.

The new [modding tutorial](https://resonance-project.net/modding/) starts
with changing the price of Apple Gel. Try the interactive load order
exercise, write your first event in SymphoniaScript, then explore the
[playable example mods](https://github.com/rowanG077/Resonance/tree/main/mods).
To try the three Ossa Trail edits together, copy the example folders into
`mods/` beside the game and launch it with
`--mod mods/ossa-duel --mod mods/moonlit-pass --mod mods/traveller`.

[Prism Cross](https://resonance-project.net/modding/prism-cross.html)
walks you through animating a new arte in Blender and using `--preview-effect`
to inspect its effects frame by frame in Resonance.
[The Glass Choir](https://resonance-project.net/modding/martel-chamber.html)
shows how to build a new room in Martel Temple with roaming enemies,
a puzzle, cutscenes, a party skit and a Glass Golem boss whose attacks
bring the puzzle back into battle.
