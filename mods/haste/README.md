# Haste

Enable with `--mod mods/haste`. Raine learns Haste on a level-up from level 12;
loading an existing save grants nothing. It costs 14 TP and speeds one ally's
actions, casting, recovery, skeletal animation, walking and running by 20% for
1,800 ordinary battle updates. Hit-stop, items and hit reactions keep their clocks.
Reapplying replaces its strength and lifetime; curing all ailments removes it.

The Arte owns learning and targeting, the Action owns its 240-update cast,
120-update recovery and 134-update release slot. Its benefit and clock start at
release update 12. Explicit timed sounds follow the visual clock; the effect
contains only visuals. The action references imported named sounds directly, with no audio copies.
The mod uses `battle/effects/haste/clock.ktx2`. Its editable source is
`tools/media/artwork/haste-clock.png` in the repository.
Learning and chanting use typed SymphoniaScript patches. Haste targets an ally,
so it cannot be selected for Unison Attacks.
