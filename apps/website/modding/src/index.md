# Modding Resonance

A mod is a folder of changes to the game. A single text file can change a shop
price. A handful of files can send the party down a new path on Ossa Trail,
create a new enemy, and play a different song for one fight. The trick is
finding **what defines a resource** and **what makes the player encounter it**.

**[Make your first mod](first-mod.md)** with a text editor. Then
[combine two mods](layers.md) and see why reversing their order can give
different results. You can also [try the load order controls](layers.md#gel-layers)
in this book before installing anything.

For a longer project, make [Pear Gel](items.md), stock it in a shop,
then [give it to the player on Ossa Trail](story.md). The quest remembers
whether the player collected it. All three steps use the same item key.

Ready to make something larger? [Animate Prism Cross in Blender](prism-cross.md)
and preview its effects in Resonance. Or build [the Glass Choir](martel-chamber.md),
a new room in Martel Temple with a puzzle, roaming enemies,
[a glass guardian](shatter-chime.md) and
[a party skit](just-like-the-professor.md).

## Pick a project

| I want to… | Try this |
| --- | --- |
| Learn SymphoniaScript by writing a playable event | [Build a trail log](symphonia-script.md) and [look up the syntax](language-reference.md) |
| Translate a line without replacing a cutscene | [Patch a script](scripts.md) and [edit dialogue](story.md) |
| Add another language or change the voice track | [Translations and dubs](localization.md) |
| Sell an item, craft it or cook with it | [Shop stock](items.md) and [recipes](recipes.md) |
| Make a ring that rewards long combos | [Equipment effects](equipment.md) |
| Change a party member or give Lloyd a new look | [Growth and skills](characters.md) and [costumes and animation](models.md) |
| Edit an existing animation | [Blender workflow](animation.md#edit-in-blender) |
| Teach a two-hit arte or a support spell | [Ghost Wolf and Haste](artes.md) |
| Give a monster a reward and mark the fight with a beacon | [Enemies and drops](enemies.md) and [visual effects](effects.md) |
| Add a detour, an arrival event or a skit | [Fields](fields.md), [story events](story.md) and [skits](skits.md) |
| Change travel or encounters on the map | [Overworld](world.md) |
| Add a main menu command or change an existing screen | [Write a Notes screen](language-reference.md#menu-screens) or [edit a menu script](interface.md#change-an-existing-menu-screen) |
| Score a battle or replace a recording | [Music and sound](audio.md) |
| Repaint the interface or change the intro | [UI and fonts](interface.md) and [movies](movies.md) |
| Diagnose a conflict or publish a download | [Testing and sharing](sharing.md) |

## Use the examples

**Reading on GitHub?** If a code block shows an include directive,
follow the filename link above it to open the example. To see the code
inline and try the load order controls, [serve the book locally](https://github.com/rowanG077/Resonance/blob/main/apps/website/README.md#write-the-tutorial).

For each new mod, [run `mod init`](first-mod.md#start-a-mod) once. For example,
`./resonance mod init workshop/gel-price` creates the required manifest
(`mod.jsonc`) and player instructions (`README.md`). Put your changes
alongside those files and pass their folder to `--mod`.

When a lesson starts from an existing mod, copy the **whole folder**,
including those two files. The complete examples live in the
[repository's mods folder](https://github.com/rowanG077/Resonance/tree/main/mods).
If you installed the game from a release, get the source for your game
version and copy the example folders you need into `mods/` beside the
executable. For example, you should have `mods/ossa-duel/mod.jsonc`
beside `README.md`, `audio/` and `fields/`. A copy still has the original
mod's name. [Load just one copy](layers.md#work-out-the-order).

Commands use the [first lesson's launch conventions](first-mod.md#start-with-a-working-installation).
The examples use `--no-default-mods` so you can test exactly the layers shown.
When a lesson asks you to open or copy a JSONC document, use
[`--check-mods` with its document path](resources.md#read-a-definition).
The importer can store many definitions together in a
[collection](resources.md#group-definitions-in-a-collection).
For a sprite, motion or recording named `bank#member`, see
[Replace one media member](resources.md#replace-one-media-member).
For play tests, `--save-directory local/modding-player` keeps your test
slots separate. To start near a particular encounter,
[bring a copy of an existing save](first-mod.md#use-an-existing-save).

## What can a mod change?

You can edit or add entries in the game's supported resource families, supply
media, and write scripts that call operations exposed by the engine. A new
shop listing, a field trigger and an arte's learning rule are three different
ways to bring content into play. A file by itself won't give the party a new
item or guarantee that a scene runs.

Names, file formats and script operations have specific meanings. For
example, you can configure a ring's combo bonus with an existing equipment
property. Inventing a new property requires an engine implementation for
its behavior. [Find the owning files](resources.md) before you decide how
to implement an idea.

## What needs an engine change?

| You can do this in a mod | This needs engine support |
| --- | --- |
| Set the price of an item, its use action and the shops that sell it | Implement a new kind of item effect outside the available actions |
| Give a new arte custom motion, hit timing, visuals and sound | Change how the battle engine resolves every collision |
| Add a field with its own terrain, events and exits | Teach the renderer a new mesh format |
| Add a menu screen, change controls or draw live 3D party members | Expose a new gameplay operation to menu scripts |

When in doubt, look for a property in the owning document or a call in the
[script API](scripts.md#choose-a-script-tool). The chapters explain which
part of each example the game supplies and which part your mod defines.
