# Story progress and flags

**Spoilers for the entire game.** These tables list the reviewed members of
`std::story` in the base game. A stage describes a value observed by a
script. Some entries mark the boundary of a comparison and have no known
assignment. For example, a check against the start of the next stage can
also describe the end of the current stage.

Look up the word in [GlobalId](#globalid-u16) first. Then use the table
for that quest to interpret the number. Equal numbers in two quests can
mean different things. For one-bit checks use [StoryFlag](#storyflag-u16)
or the [field and world flags](field-flags.md). A gap has no reviewed
name. For a new quest, keep progress in [your own state](story.md).

{{#include ../../../../crates/symphonia-constants/story.md}}
