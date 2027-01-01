# Test, troubleshoot and share

A useful release includes a way for another player to reach the change.
For example, “Adds Pear Gel” tells them what to look for. “Buy it at
Marble's for 170 Gald before discounts, then use it in the field or in
battle” gives them a quick way to confirm that the mod works.

## Check the exact combination you intend to play

Run the smallest setup first. Then add dependencies and other mods in the
order your players will use. For the [supply cache quest](story.md), try
these checks.

```sh
./resonance --no-default-mods --mod workshop/orchard --check-mods
./resonance --no-default-mods --mod workshop/orchard --mod workshop/cache --check-mods fields/ossa-trail-0350/field.jsonc
./resonance --no-default-mods --mod workshop/orchard --mod workshop/cache --save-directory local/modding-player --paranoid
```

The first command checks English and each language supplied by an enabled
mod. It reports the text and audio languages for each pass, including
fallbacks. It checks metadata, media references and message tables, applies
script diffs and joins translated dialogue to new and replaced scripts.
It also checks required menus and builds a new party to catch broken
starting rosters and equipment before you launch the game.

The second command inspects one asset in the requested language. It reports
the selected layers, replacements and changed properties on standard
error. For a metadata path the merged JSON goes to standard output. For
a media path the report identifies the selected file. For [named
media](resources.md#replace-one-media-member), pass the whole name,
such as `--check-mods "battle/effects/techniques/sprites#glint"`.
A removed entry is attributed to the overlay that removed it.

The last command starts the game with stricter handling of missing or
unsupported content. Visit every affected field and exercise the menu,
battle, skit or movie itself. Library checks cannot play the game,
compile every future scene or detect an animation that looks wrong.
Compare the same route with the mod disabled if you're unsure which
issue belongs to it.

Before publishing, check every installed combination of text and voice
languages. This includes languages supplied only by the base game.
For example, English text with Japanese voices can reveal a problem
that neither English alone nor a paired translation and dub exposes.

```sh
./resonance --no-default-mods --mod workshop/orchard --check-mods --all-languages
```

This takes longer because the loader composes the layers for each pair.
Use it without an asset name.

To check a translated resource, pass its path including the language
directory and omit any `.patch` suffix. For example, on Steam,
`--check-mods localization/french/items/apple-gel/item.jsonc` prints
the whole item with French text. To see which file supplies the French
title button, run `--check-mods localization/french/ui/title/new-game.ktx2`.
For files under `audio/`, FLAC recordings and the sound, music and voice
bindings, the directory selects the audio language.
You can also use a language ID added by an enabled mod.

## Read the first useful error

| Symptom | What to check |
| --- | --- |
| Mod absent from the startup list | Check the launch directory. Use an extracted folder with `--mod`. Automatic folders need names such as `000300-orchard`. |
| Missing manifest or README | Check the mod root. For an older project without `mod.jsonc`, [run `mod init`](first-mod.md#start-a-mod) there. If only `README.md` is missing, add it beside the manifest. |
| Duplicate mod name | Compare `name` in the manifests. Keep one copy of each mod. Renaming a folder changes neither its identity nor its version. |
| Incompatible Resonance version | Compare `./resonance --version` with the [required range](#choose-versions). Use a compatible release of the mod or game. |
| Price or label still has the old value | Check the resulting `.jsonc` path, read the property writer, then try the mod alone. Look for a later full replacement or overlay. |
| Patch needs an inherited document or script | Check the suffix, path and order. The base or an earlier mod must provide the target. |
| Both a patch and a full file are supplied | Keep one approach per target per directory. Move your reference copy outside the mod. |
| Missing resource | Follow the key in the error. Check spelling, family, exact case and dependencies. A file path ending in `.jsonc` rarely belongs in a typed resource argument. |
| Script diff fails on field entry | Compare its removed and context lines with the script after earlier edits. Regenerate the diff for this version. |
| `asset outside executable code` after removing a call | Look for a task that still uses an asset but has no path from an entry or event. Restore the call or remove the unused task too. |
| A scene still uses old code | Leave and re-enter or replay. Restart after changing metadata or the file list. |
| An item or arte is missing in a loaded save | Verify shop, reward or learning contributions. Test the actual acquisition event. |
| An item disappears after disabling a mod | [Enable the mod again](layers.md#disable-a-mod-and-keep-playing) and load the same slot. Check that the item still has its original key. |

If a conflict takes several mods to reproduce, add them one at a time
until the result changes. Record the command and first failing path.
For in-game failures, check the matching `logs/session-.../` folder.
Include the game version, load order and reproduction steps when reporting
a problem.

## Choose versions

Open [`mod.jsonc`](first-mod.md#start-a-mod) and check the two version fields
before you test a release.

- Use a **semantic version** for `version`. For example, release your mod
  as `1.0.0`, then change it to `1.0.1` for a bug fix. Keep `name` stable.
- Use a **Cargo-style version requirement** for `resonance`. Choose a range
  you support. Check the game version with `./resonance --version`. The
  content format in `local/steam-assets/content.jsonc` is a separate number.

| `resonance` in the manifest | Compatible stable releases |
| --- | --- |
| `"0.7"` or `"^0.7.0"` | Any 0.7.x release |
| `"=0.7.0"` | Only 0.7.0 |
| `">=0.7, <0.9"` | All 0.7.x and 0.8.x releases |

## Write the README

Update the generated `README.md` with the tested Resonance version, content
format, installation steps, dependencies, load order, known conflicts and
any save precautions. Tell players where to find the change and how to
confirm it worked.

You can include screenshots. For example, put `pear.png` in a
`screenshots/` folder next to `README.md`, then add this line to the README.

```markdown
![Pear Gel in the shop](screenshots/pear.png)
```

Keep the path relative to the README and include the image in the ZIP.
The Markdown link is enough. Screenshots need no entry in `mod.jsonc`.

## Package the files

**Keep your import local.** Exclude `local/steam-assets` and the optional
`local/mods/000001-gamecube-augmentation` from downloads and sample packs.
They contain game artwork, models, recordings or dialogue.
If your mod needs the GameCube enhancements, say so in the README.
Check diffs for game text in removed lines and unchanged context, too.

1. Start a clean staging folder. Copy only your changes, your own artwork
   and any other files you can distribute. Reference installed assets by
   name or path. Leave out original game assets, disc images, saves, editor backups
   and the base `content.jsonc`. Use regular files and directories.
2. Copy `mod.jsonc` and `README.md` to the root of the staging folder.
   Include any images you linked from the README.
3. ZIP the **contents** of the staging folder. Opening the ZIP for Pear Gel
   with the optional screenshot should show this layout.

```text
orchard.zip
├── items/
│   └── orchard/
│       └── pear-gel/
│           └── item.jsonc
├── screenshots/
│   └── pear.png
├── shops/
│   └── marble-s/
│       └── shop.patch.jsonc
├── mod.jsonc
└── README.md
```

Extract the archive into a fresh regular folder, for example
`workshop/unpacked-orchard`. Look for `mod.jsonc` directly inside that
folder. Open the README, check its images and run a final check against
this extracted copy.

```sh
./resonance --no-default-mods --mod workshop/unpacked-orchard --check-mods shops/marble-s/shop.jsonc
```

**ZIP is for distribution.** Players extract the archive to a separate
directory and pass the directory to `--mod`, or extract into a numbered
folder such as `local/mods/000300-orchard/`. Automatic discovery ignores
archives. An extra enclosing folder hides the manifest.

## Publish and update

Sign in to the [Resonance mod catalogue](https://resonance-project.net/mods)
and open **Your mods** to request upload access. Once an administrator
approves your request, choose **Upload a mod** and submit your ZIP for
review. Include the installation and play-test instructions in the
description.

The website requires `mod.jsonc` and `README.md` at the ZIP root.
Copy **Mod version** exactly from `version` in the manifest. For
**Tested Resonance version**, enter the actual release you tested,
such as `0.7.0`. It must satisfy the `resonance` requirement. Pick a
unique `name` for the first release. For an update, keep the same `name`
and raise `version` in the manifest before packaging.

Players can search the catalogue by the manifest name. Each release shows
its supported range and the version you tested.

The website reports an upload error for conflicting names, duplicate ZIP
entries or inconsistent release details. A loose `media/shop/item.ktx2`
and `media/shop/item.flac` both claim `shop#item`, for example.
Correct the ZIP or the form and submit again.
Run `--check-mods` locally to test how your content loads with the game
and its dependencies.

Keep the same item, costume, arte and location keys across updates when
possible. Test a new release with a save made on the previous version.
Use the changed resource, save to a new slot and reload. Then disable the
mod, load that slot, save again and re-enable the mod. Check that the
party can still travel and that earned items and artes return.
