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

The first command opens the library without a window. The second reports
the selected layers, replacements and changed properties on standard
error. For a metadata path the merged JSON goes to standard output. For
a media path the report identifies the selected file without decoding
it. A removed entry is attributed to the overlay that removed it.

The last command starts the game with stricter handling of missing or
unsupported content. Visit every affected field and exercise the menu,
battle, skit or movie itself. Library checks cannot play the game,
compile every future scene or detect an animation that looks wrong.
Compare the same route with the mod disabled if you're unsure which
issue belongs to it.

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

## Package the files

**Keep your import local.** Exclude `local/steam-assets` and the optional
`local/mods/000001-gamecube-augmentation` from downloads and sample packs.
They contain game artwork, models, recordings or dialogue.
If your mod needs the GameCube enhancements, say so in the README.
Check diffs for game text in removed lines and unchanged context, too.

1. Start a clean staging folder. Copy only your changes, your own artwork
   and any other files you can distribute. Reference installed assets by
   path. Leave out original game assets, disc images, saves, editor backups
   and the base `content.jsonc`. Use regular files and directories.
2. Add a short `README.md` with the tested Resonance version, content
   format, dependencies, order, known conflicts, acquisition steps and
   any save precautions. Get the game version from `./resonance --version`
   and the format from `local/steam-assets/content.jsonc`.
3. ZIP the **contents** of the staging folder. Opening the ZIP for Pear Gel
   should show this layout.

```text
orchard.zip
├── items/
│   └── orchard/
│       └── pear-gel/
│           └── item.jsonc
├── overlay.sym
└── README.md
```

Extract the archive into a fresh regular folder, for example
`workshop/unpacked-orchard`. The overlay should now be directly inside
that folder. Run a final check against this extracted copy.

```sh
./resonance --no-default-mods --mod workshop/unpacked-orchard --check-mods shops/marble-s/shop.jsonc
```

**ZIP is for distribution.** Players extract the archive to a separate
directory and pass the directory to `--mod`, or extract into a numbered
folder such as `local/mods/000300-orchard/`. Automatic discovery ignores
archives. An extra enclosing folder can hide your mod's library paths.

## Publish and update

Sign in to the [Resonance mod catalogue](https://resonance-project.net/mods)
and open **Your mods** to request upload access. Once an administrator
approves your request, choose **Upload a mod** and submit your ZIP for
review. Include the installation and play-test instructions in the
description. Use a higher version number for an update. Published archives
stay available as separate releases.

Keep the same item, costume, arte and location keys across updates when
possible. Test a new release with a save made on the previous version.
Use the changed resource, save to a new slot and reload. Then disable the
mod, load that slot, save again and re-enable the mod. Check that the
party can still travel and that earned items and artes return.
