# Find a resource and choose an edit

Start with something you can identify in the game. Suppose you want to
change Apple Gel's icon. Search for `Apple Gel` in the imported library's
`.jsonc` files, then open the item that owns the name. Follow its `icon.image`
field to the artwork. Search for that image path in the rest of the library
before repainting it. Other items may use the same sheet.

## Three names for an item

| Form | Where to use it |
| --- | --- |
| Resource key | Use `items/apple-gel` for shop stock, ingredient lists and script arguments expecting an item. |
| Document path | Open `items/apple-gel/item.jsonc` to read the definition, or pass that path to `--check-mods`. |
| Media path | Reference the image at `ui/menu/icons.ktx2` or replace it with a file at that path. |

All begin at the library root. Use forward slashes even on Windows, match
case exactly, and leave out `local/steam-assets/` and the name of your mod
folder. A file named `items/Apple-Gel/item.jsonc` can collide with the
lowercase path even on a case-sensitive filesystem.

One directory may have several independent documents. For example,
`battle/artes/ghost-wolf/arte.jsonc` describes how Lloyd learns the arte,
while `action.jsonc` describes when he hits. You can replace one and leave
the other inherited. A character's `character.jsonc` and `learning.jsonc`
work the same way.

## Follow an original number

Open `bindings/items.jsonc`. The entry `"1": "items/apple-gel"` translates
an original numeric request into a key. Original scripts may also spell a
selector with a named constant. A number only means something in its own
table. A costume selector can depend on the character, and the same number
can mean different things for a voice and a sound cue.

Use these tables when tracing an existing request. New items can go straight
into places that expect an item key, such as a shop's `stock`. Choose a stable
path like `items/orchard/pear-gel` and put `item.jsonc` there. You don't need
a new native number. Keep actual counts, animation slots, trigger numbers
and coordinates in the forms their operations expect. Only arguments that
accept a resource can take a resource path.

**Keep published keys stable.** A mod can change an item's `text.name` and
retain the same save identity. Moving its directory changes that identity.
An item with a missing key [stays in the save](layers.md#disable-a-mod-and-keep-playing)
until its key returns. Giving a new item the same display name won't
restore the old one.

## Choose a file format

| Goal | File to put in the mod | What to write |
| --- | --- | --- |
| Change a field on an existing item | `items/apple-gel/item.patch.sym` | A typed program taking and returning an `Item` |
| Supply a new item | `items/orchard/pear-gel/item.jsonc` | A complete item definition |
| Edit several resources together | `overlay.sym` at the root | A program taking and returning a `Library` |
| Change a line of English dialogue | `localization/english/fields/iselia-0332/scenario.messages.patch` | A unified diff |
| Write a new scenario | `fields/moonlit-pass/scenario.sym` | A complete program with an entry point |
| Replace every use of a recording or image | The referenced media path | The actual file in the expected format |

Watch the last two extensions. **`.patch.sym` runs code to change JSONC.
`.sym.patch` edits the text of code.** Asset patches and overlays run when
the library opens. They can read typed values and build new ones. They have
no player, frame clock or filesystem access. To give a reward during play,
use a [gameplay event](story.md).

## Read a definition

JSONC allows comments and trailing commas. The filename, directory family
and expected fields matter. Duplicated object keys, unknown typed fields
and metadata saved as `.json` can prevent loading. A complete replacement
gets the schema's defaults for omitted optional fields. It doesn't inherit
missing fields from the earlier document.

For a typed patch, start with an example for the same document. The
[resource registry](https://github.com/rowanG077/Resonance/blob/main/crates/content/src/resources/builtin.rs)
connects document families to their script types and library fields.
The [library reference](https://github.com/rowanG077/Resonance/blob/main/docs/cooked-library.md#resource-owners)
lists the owners of the individual systems. Check your copy of an entry
for the exact keys and media paths before adapting an example.

A map such as shop stock looks up contributions by key. A sequence such as
an animation timeline depends on position and order. Preserve repeated
entries in a sequence. They might represent two ingredients, two chances
in a weighted choice or two hits.
