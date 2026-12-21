# Editing named content

Resonance loads an editable filesystem library and optional mod layers. The current
library format is **152**. The base library declares it in `content.jsonc`.

```json
{"game":"tales-of-symphonia","version":152}
```

The [optional GameCube mod](cooking.md#optional-gamecube-mod) uses ordinary
resource keys in the Steam library. A mod that refers to a specific resource
needs that key in the selected library. Matching native
numbers alone do not establish that two resources have the same identity.

Use a fresh current-format import. Changing that number does not convert an older
library. Ordinary modding needs no importer, registration command or numeric ID
allocation. This guide is maintained in the repository; the cooker does not copy
it or a README into the generated library.

To ship one script with several translations, see
[adding a language and patching dialogue](cooked-library.md#add-a-language-in-a-mod).
An enabled language mod can add a choice to Customize and translate individual
resources without copying their gameplay settings.

## Make one change

1. Find the resource's entry document. For example,
   `items/apple-gel/item.jsonc` owns Apple Gel's rules, text and icon;
   `fields/iselia-0332/field.jsonc` selects its script and scenery.
   For [dialogue edits](cooked-library.md#dialogue-text-and-controls), edit the
   selected language's `scenario.messages` file. Patch the shared
   `scenario.sym` to change logic for every language.
2. Create a regular mod directory outside the cook output. Preserve library-relative
   paths. Replace only the media you change, or supply a full entry document or its
   adjacent typed patch.
3. Enable the mod:

   ```sh
   cargo run --release -p resonance -- --assets local/steam-assets --mod mods/my-mod
   ```

4. For an existing gameplay `.sym` file in the selected directory, save the
   edit and re-enter the field or replay the skit. The active scene keeps its
   current program. Re-enter the field to refresh a cutscene that belongs to
   the field script. Restart after changing metadata, `.patch.sym`, `overlay.sym`,
   the set of files or the order of mods.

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
| Victory drops | `monsters/<name>/monster.jsonc` or `battle/formations/<name>/formation.jsonc` |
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
Ghost Wolf patch adds its arte using the full path.

```rust
script assets;
use assets::Learning;
use std;

pub fn patch(original: Learning) -> Learning {
    return std::map::insert(original, "battle/artes/ghost-wolf", 260000);
}
```

Shop stock, vendor recipes and character learning all use the full path as the
key. The integer sets the display order. Ties sort by path. Two mods can use
the same number freely. Inserting the same path again changes its order.

An `overlay.sym` can borrow an icon and add an item to an existing shop in the
same patch. Assign the updated shop back to the library.

```rust
let mut shop = library.shops["shops/marble-s"];
shop.stock = std::map::insert(shop.stock, "items/unison-force", 5000);
library.shops["shops/marble-s"] = shop;
```

Adding a learning entry does not grant it while loading an existing high-level
party. New-game defaults apply only to new games; level learning and explicit
acquisition hooks retain their gameplay conditions. Saved references use stable
keys. When a definition disappears, its saved progress stays inactive until
the key returns. Players can keep playing and saving in the meantime.
A replacement item needs the same key to inherit that ownership.

### Add victory drops

Use the item path as the key in `bonus_drops`. Each mod can insert its own item
while preserving the two original Monster Book slots and other mods' entries.
Inserting the same item path on the same owner replaces that bonus rule.

For example, add `monsters/wolf-0017/monster.patch.sym` to your mod.

```rust
script assets;
use assets::Monster;
use std;

pub fn patch(original: Monster) -> Monster {
    let mut wolf = original;
    wolf.bonus_drops = std::map::insert(wolf.bonus_drops, "items/apple-gel",
        Monster::BonusDrop { chance: 25, count: 2, modifiers: true });
    return wolf;
}
```

Each eligible defeated wolf gets one roll for two gels. To roll once per
formation instead, patch `battle/formations/<name>/formation.patch.sym` with
the same code, replacing `Monster` with `Formation` throughout. Combined battles
roll each participating formation in encounter order, including repeated ones.

- `chance` is a percentage. Zero disables the entry.
- `count` is the quantity per success. Results total identical
  items and flag overflow when the inventory cannot hold them all.
- `modifiers: false` keeps the listed chance fixed. With `true`, Technical
  Smash, item bonuses and the combined-battle multiplier apply. Each monster
  or formation gets one shared Happiness check for its eligible bonus entries
  when it could improve their chances.

Bonus rolls follow all ordinary victory rolls. Monsters go first in roster
order, followed by formations. Entries on each owner roll in item-path order.
Bonus items leave the Monster Book discovery slots unchanged.

## Narikiri Dolls and battle forms

Create an item at `items/<name>/item.jsonc` with category `doll`, a
`stack_limit` of 1 and a `properties.battle_form` definition. Set
`characters` to the allowed wearers. A battle form adds a separate slot to
the field Equip menu. The wearer keeps their field appearance, equipment
and stats. Each encounter uses the form equipped at its start.

Use full resource paths in the [battle form definition](../crates/content/src/menu_data/status.rs).

- Set `model` to a battle party model and `profile` to its combat profile.
  Set a positive `normal_combo_limit`. An optional `weapon` supplies the
  displayed weapon.
- List the form's artes in `artes`, including its `guard`. Supply four
  `shortcuts`, using `null` for empty slots. The guard and starting shortcuts
  must be base artes.
- For an elemental variant, set `menu.elemental` to true,
  `menu.elemental_base` to the base arte path and `rules.element` to the
  triggering element. Set `menu.elemental_uses` to the required base use
  count, including the current use. Steam uses 200. Omitting it allows the
  first use. Include both artes with matching TP costs and target types.
- Set `ex_skills.name`, `ex_skills.board` and `ex_skills.initial`. Choose one
  starting skill from each of the board's four gem levels in ascending order.
- List eligible Unison artes in `unison_artes`. The first entry is the default
  and must be a base arte. Use `unison` for the form's participant events in
  combined attacks and `battle/unison.patch.sym` for new combinations.

To grant the doll at the start of a new game, patch the starting inventory
in `game/party.patch.sym`. Keep the item, arte and skill paths stable across
versions. Learned variants, use counts, shortcuts, the Unison selection and
EX skill progress follow the doll between wearers.

## Change a stored spell or battle title

To give Angel Feathers 75 ticks of armor and fire its first feather two ticks
earlier, put this script in `battle/scenes/angel-feathers-0267/scene.patch.sym`.
The other two feathers retain their original timing. The match keeps any
different recipe supplied by an earlier mod.

```rust
script assets;
use assets::Scene;

pub fn patch(original: Scene) -> Scene {
    let mut scene = original;
    scene.caster_protection = Some(Scene::CasterProtection::Armor(75));
    match original.spell_recipe {
        Some(recipe) => {
            match recipe {
                Scene::SpellRecipe::FixedPattern(pattern) => {
                    let mut changed = pattern;
                    changed.contacts[0].tick = 18;
                    scene.spell_recipe = Some(changed);
                },
                _ => {}
            }
        },
        None => {}
    }
    return scene;
}
```

To require a four-hit normal chain for Zelos's Tetra Slash title, create
`titles/zelos/tetra-slash/title.patch.sym`. The `battle` key replaces that
award while preserving any other awards on the title.

```rust
script assets;
use assets::Title;

pub fn patch(original: Title) -> Title {
    let mut title = original;
    title.awards["battle"] = Title::Award::Battle {
        order: 13,
        manual: true,
        at_entry: false,
        formation: None,
        check: Title::BattleCheck::NormalChain { minimum: 4 }
    };
    return title;
}
```

Run `resonance --mod mods/my-mod --check-mods battle/scenes/angel-feathers-0267/scene.jsonc`
to see the resolved scene. Pass `titles/zelos/tetra-slash/title.jsonc` to check
the award. See the [asset guide](cooked-library.md) for the available settings.

## Start from a working example

Browse the [example mods](../mods/README.md) to see what each changes and where
to try it in the game. Enable one with `--mod mods/ghost-wolf`, or pass several
`--mod` arguments in the order you want the layers applied.

Three examples patch different parts of the same Ossa Trail script.
[Ossa Duel](../mods/ossa-duel/README.md) changes the music for one battle,
[Moonlit Pass](../mods/moonlit-pass/README.md) adds a field and encounter, and
[Traveller](../mods/traveller/README.md) gives Lloyd a costume and animation.

The [integration tests](../mods/README.md#running-the-integration-tests) cover
the Ossa Trail examples together in `scenario_path_mods` and the seven item and
arte mods individually and together in `example_mods`.

## Checking an edit

Run the same load order without opening a window. These commands honor automatic
mods, `--mods-directory`, `--no-default-mods` and repeated `--mod` arguments.

```sh
resonance --mod mods/my-mod --check-mods
resonance --mod mods/my-mod --check-mods items/apple-gel/item.jsonc
```

The first command loads the library and applies the patches.
The second also reports the selected layer, replacements and individual
property writers on standard error. For a metadata path, standard output contains
the merged JSON. For a media path, the report identifies the selected file without
decoding it. A removed entry is attributed to the overlay that removed it.

To check a translation or its `.jsonc.patch`, pass the localized resource
path without `.patch`. For example, on a Steam import, this prints the
complete Apple Gel definition with French text and reports who wrote each
changed property.

```sh
resonance --mod mods/my-mod --check-mods localization/french/items/apple-gel/item.jsonc
```

The directory name selects the text language for most documents and the
audio language for documents under `audio/` and the sound, music and voice
bindings. The other setting stays English. Use any ID supplied by the library
or an enabled mod. Checks without a language prefix use English for both.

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
