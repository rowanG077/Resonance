# Field and world flags

**Spoilers for the entire game.** Use the four-digit field number to look
up a name in [Flags](#flags). The room determines what the bit means.
Room 0009 can refer to bit 150 as `Field0009Flag::Torch102Lit`, while
other rooms use that bit for unrelated events. These names refer to
shared storage. A change to a bit can affect the next room.

`World` denotes `WorldFlag`. [Flag bases](#flag-bases) name the first
bit of an indexed group, such as a set of party assignments. Follow the
notes to work out the offset. See [story progress](story-reference.md)
for the permanent story flags and quest stages.

{{#include ../../../../crates/symphonia-constants/scene-flags.md}}
