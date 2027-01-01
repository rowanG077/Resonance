# Resource collections and shared media

The importer groups files to reduce the cost of opening them, especially on
Windows. Mods still replace one definition, clip, sprite or recording at a
time. For examples, see the [modding guide](../apps/website/modding/src/resources.md).
Format 165 requires a [fresh Steam import](installation.md#import-from-steam).
Equipment uses [named stat bonuses](../apps/website/modding/src/items.md#equipment-and-field-actions).
Monsters store [affinities and loot](../apps/website/modding/src/enemies.md)
with their names and chances. A [JSONC patch](../apps/website/modding/src/layers.md#change-only-the-fields-you-need)
can change one property without copying its neighbours.
[Field entries](../apps/website/modding/src/language-reference.md#running-authored-field-entries),
actor interactions, world landmarks and [model previews](../apps/website/modding/src/language-reference.md#model-behavior)
use a single qualified script name. For example, an entry that previously
set `module` to `errand::hint` and `task` to `show` now sets just
`task` to `errand::hint::show`. A preview sets `behavior` to a string
such as `preview::sword_dancer::apply`.

[Martial attacks](../apps/website/modding/src/artes.md#time-a-projectile)
keep each projectile's hit rule next to its member. Each volley, seal,
contact burst or hammer pattern owns its release times.
[Recipes](../apps/website/modding/src/recipes.md#give-lloyd-a-different-sandwich)
now specify three mastery grades per cook. [Enemy actions](../apps/website/modding/src/enemies.md)
put physical callbacks on the attack and name projectile and voice commands
directly. The game reads the same ordered cells, action timelines, model bindings
and equipment rules that the importer writes. Use the newly imported
documents as templates when updating mods. In particular, keep the slots
in a [menu sprite sheet](../apps/website/modding/src/interface.md#sprite-slots)
in script order, including empty cells.

## What identifies an asset?

A [collection](../crates/content/src/library/collection.rs) maps each document
path to its definition. Moving an entry between collections leaves its patch
target unchanged. A media member or effect program has a unique `bank#member`
name. For example, `battle/party/lloyd/default/motions#idle` can share a GLB
with other motions. A mod can replace just that clip with
`media/battle/party/lloyd/default/motions/idle.glb`.

Assign names **before** deduplication. Use the authored action, palette,
terrain slot or cue as the identity. Sheet coordinates, clip indices and
hashes can change on reimport. Two slots that happen to have identical
pixels today must remain independently replaceable.

## How the engine shares files

1. **Import.** Full and focused imports use the same [grouping rules](../crates/importer/src/collections.rs).
   A focused import preserves untouched entries. Keep a shared file until
   the last reference disappears, including references in inactive languages.
2. **Select.** Loose files and collection entries participate in the same
   [layer order](../apps/website/modding/src/layers.md#inside-one-layer).
   Select each member independently. All dubs share one voice key.
   A [localized recording](../apps/website/modding/src/audio.md#replace-one-voice)
   overrides that key for one audio language.
3. **Capture.** A [binding](../crates/content/src/media.rs) selects a whole
   file, a clip, a rectangle or a duration of silence. Cache shared bytes by
   [declaring layer and path](../crates/content/src/library/members.rs).
   Two mods can each own `_packed/motions.glb`. Include the selected clip
   or rectangle when caching a decoded member.
4. **Export.** [Extract one member](../crates/content/src/media/export.rs)
   into a standalone file. A full document includes the selected edits.
   [Check its destination](../crates/content/src/library/editable/destination.rs)
   so those edits cannot run twice or change what an earlier overlay reads.

## Earlier Steam import measurements

| Physical entries | Loose (153) | Grouped definitions (154) | Named media (156) |
| --- | ---: | ---: | ---: |
| JSONC | 52,525 | 1,425 | 1,428 |
| GLB | 81,625 | 81,625 | 21,062 |
| KTX2 | 19,004 | 19,004 | 14,106 |
| FLAC | 27,508 | 27,508 | 25,282 |
| Other | 5,765 | 5,765 | 5,765 |
| **Files** | **186,427** | **135,327** | **67,643** |
| Directories | 72,349 | 55,229 | 22,380 |

On Linux, tracing startup and one battle with `openat` counted 65,801
file and directory opens in format 154 and 27,767 in 156. Both resolved
43,511 English documents. Sprite sheets reduced file opens at the cost of
loading unused pixels. Padding increased decoded sprite pixel count by 16%.

The clearest timing comparison used four alternating warm runs per build,
six CPUs and `release-fast`. Adding shared media to grouped definitions
(154 to 155) reduced median CPU startup from 4.79 to 3.79 seconds on a
Windows 11 ARM64 VM with NTFS and from 2.35 to 2.15 seconds on Linux.
CPU startup includes opening the library and preparing title and common
assets. It excludes GPU uploads, rendering and playback.

A separate eight-run session with named media (156) measured 4.39 seconds
on Windows and 2.45 seconds on Linux. Host load differed between sessions.
These measurements predate format 158.
