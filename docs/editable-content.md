# Editing named content

Resonance loads an editable filesystem library and optional mod layers. The current
library format is **142**, declared by the base library's `content.jsonc`:

```json
{"game":"tales-of-symphonia","version":142}
```

Use a fresh current-format import. Changing that number does not convert an older
library. Ordinary modding needs no importer, registration command or numeric ID
allocation. This guide is maintained in the repository; the cooker does not copy
it or a README into the generated library.

## Make one change

1. Find the resource's entry document. For example,
   `items/apple-gel/item.jsonc` owns Apple Gel's rules, text and icon;
   `fields/iselia-0332/field.jsonc` points to that field's messages and scenery.
2. Create a regular mod directory outside the cook output. Preserve library-relative
   paths. Replace only the media you change, or supply a full entry document or its
   adjacent typed patch.
3. Enable the mod:

   ```sh
   cargo run --release -p resonance -- --assets local/all-assets --mod mods/my-mod
   ```

4. Quit and restart after editing. The application admits a new immutable namespace
   at startup; active scenes and recordings retain their selected generation.
   Re-entering a field is not a reload command.

For a texture-only mod, copy the referenced KTX2 to the same path under your mod.
No JSON change is needed when only pixels or resolution change. Keep the existing
coordinate size in UI metadata. See [textures and palettes](cooked-library.md#textures-and-palettes).

To change one property while preserving other mods' edits, create
`items/apple-gel/item.patch.sym`:

```rust
script assets;
use assets::Item;

pub fn patch(original: Item) -> Item {
    let mut item = original;
    item.price = 200;
    return item;
}
```

Do not also put `item.jsonc` in this same layer. A patch needs the inherited typed
entry. The [layer contract](cooked-library.md#mod-layers-and-typed-patches) explains
ordering, additions, removals and coordinated overlays.

## Find the actual owner

The key is the resource directory, such as `items/apple-gel`; `item.jsonc` is its
entry document. A reference to an item names the key, while a texture reference
names a real file. Paths use `/` from the library root, even on Windows. Names and
nested directories are ordinary UTF-8 paths. No percent-encoding or scalar-file
hierarchy is involved.

| Change | Start here |
| --- | --- |
| Item rules, captions, icon or equipment eligibility | `items/<name>/item.jsonc` |
| Character defaults and growth | `characters/<name>/character.jsonc`, `game/party.jsonc` |
| Learning contribution | `characters/<name>/learning.jsonc` or `learning.patch.sym` |
| Arte rules and executable action | `battle/artes/<name>/{arte,action}.jsonc` |
| Enemy rules and optional artwork | `battle/enemies/<name>/enemy.jsonc` |
| Shared model, equipment or preview | `models/field/`, `meshes/equipment/`, `models/previews/` |
| Field text, actors, collision or original scenario | Follow `fields/<name>/field.jsonc` |
| Skit availability, title and script | `skits/<name>/skit.jsonc` |
| Full portrait states or layered artwork | `portraits/<character>/<pose>/portrait.jsonc` |
| Music or spoken source | `audio/music/<name>/music.jsonc`, `audio/sounds/<name>/sound.jsonc` |
| UI, fonts, world or menu rules | Their named entry in `ui/`, `fonts/`, `world/` or `game/` |

Browse files or search their text with your normal editor. `bindings/*.jsonc`
translates original numeric requests to full keys; use it to locate a native
resource, not to register newly authored items. Two original namespaces can use
the same number for unrelated resources. Owner-qualified title, costume, model
and animation bindings retain their own contexts.

The [library reference](cooked-library.md#resource-owners) gives the complete
owner table and the editing rules for each domain. Rust definitions supply the
actual generated script types; no hand-written mirror structs are required.

## Add a resource and acquisition

Add a new directory under its typed family and a complete entry. Choose a stable
key, preferably including your mod name. Point ordinary typed references at that
key. Do not choose an unused native selector or rely on catalogue position.
An added definition is available content; acquisition is a separate contribution.

For an arte, add `battle/artes/my-mod/my-arte/arte.jsonc` and its selected
`action.jsonc`, then patch the chosen character's learning map. The shipped
Ghost Wolf contribution is:

```rust
script assets;
use assets::Learning;
use std;

pub fn patch(original: Learning) -> Learning {
    return std::map::insert(original, "ghost-wolf", Learning::Learnable {
        arte: "battle/artes/ghost-wolf",
        order: 260000,
    });
}
```

`order` sorts contributions with their stable keys; it is not a native ID.
Use an `overlay.sym` when an edit needs several resources, such as borrowing a
base icon and adding stock to an existing shop. The examples use generated
`assets::Library` and `assets::Shop::Stock`, with full item/shop keys. Collection
functions return new values: assign their result.

Adding a learning entry does not grant it while loading an existing high-level
party. New-game defaults apply only to new games; level learning and explicit
acquisition hooks retain their gameplay conditions. Saved references use stable
keys. Disabling a mod that supplies an owned or active resource produces a missing
resource error; a different catalogue entry cannot silently take its place.

## Start from a working example

All seven directories under [`mods/`](../mods/README.md) are ordinary enabled mods:

| Example | Demonstrates |
| --- | --- |
| [Ghost Wolf](../mods/ghost-wolf/README.md) | Authored motion, contacts, traversal, learning and Unison placement |
| [Haste](../mods/haste/README.md) | Ally spell, action speed, named audio and an effect |
| [Momentum Ring](../mods/momentum-ring/README.md) | Equipment property, description and shop stock |
| [Echo Charm](../mods/echo-charm/README.md) | Conditional TP benefit with committed-action ownership |
| [All-Multiply](../mods/all-multiply/README.md) | Item battle behavior and shared damage rules |
| [Unison Force](../mods/unison-force/README.md) | Item acquisition and Unison-gauge benefit |
| [Unlock Limit](../mods/unlock-limit/README.md) | Ally-targeted Over Limit item |

Enable one with `--mod mods/ghost-wolf`, or pass several `--mod` arguments in the
wanted layer order. Their READMEs describe acquisition and the expected gameplay.
The existing `example_mods` integration gate exercises them individually and together.

## Checking an edit

Run the same load order without opening a window. Both commands honor automatic
mods, `--mods-directory`, `--no-default-mods` and repeated `--mod` arguments.

```sh
resonance --mod mods/my-mod --check-mods
resonance --mod mods/my-mod --check-mods items/apple-gel/item.jsonc
```

The first command validates the library schema, asset patches, final resource
links and new-game party rules. The second also reports the selected layer, replacements and individual
property writers on standard error. For a metadata path, standard output contains
the merged JSON. For a media path, the report identifies the selected file without
decoding it. A removed entry is attributed to the overlay that removed it.

Then exercise the changed field, menu, skit or battle in the game to check
the actual GLBs, textures, recordings and gameplay scripts it uses.

Asset patches are checked when their containing library/mod is loaded. The
`resonance-script check` command is for ordinary gameplay/library modules; its
`--assets` option supplies standard modules, not a metadata patch target.
For script checks, formatting, field entries and native declarations, use the
[SymphoniaScript guide](symphonia-script.md#authoring-tools).

For Blender rigs, clip channels and reference-relative motion, use the
[animation guide](motion-format.md). For detailed media, clocks, collision,
profiles and domain rules, use the [library reference](cooked-library.md).
For producing a fresh base library, use the [cooking guide](cooking.md).
