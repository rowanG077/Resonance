# GameCube battle duration checks in Dolphin

**Keenness and Permaguard kept their +15% bonuses past the 30-second mark.**
Both counters reached zero at combat tick 2,310. On tick 2,311 the game
reloaded 360 and kept the bonus. It did the same at 2,672 and 3,033. The
comparison spells lost their bonuses on the first update after zero.

These runs cover every fresh condition discrepancy identified in the
[original audit](README.md), selected refreshes, and the flagged resident
spell boundaries. The full catalogue comparison remains a static audit.
The [43 condition checks](dolphin.csv) and [16 slot checks](dolphin-slots.csv)
include the recording name and SHA-256 of each underlying trace.

## Raine

| Spell | TP spent | Bonus | Applied | Counter zero | Following update |
|---|---:|---|---:|---:|---|
| Sharpness | 12 | ATK +10% | 424 | 2,224 | Cleared |
| Acuteness | 32 | ATK +10% | 541 | 2,341 | Cleared |
| Keenness | 32 | ATK +15% | 510 | 2,310 | Kept, reloaded 360 |
| Barrier | 8 | DEF +10% | 424 | 2,224 | Cleared |
| Field Barrier | 48 | DEF +10% | 541 | 2,341 | Cleared |
| Permaguard | 40 | DEF +15% | 510 | 2,310 | Kept, reloaded 360 |

The game initially loaded 1,800 in all six runs. Only Keenness and
Permaguard set the corresponding persistence bit. The [stored spell
definitions](../../crates/game/src/battle/stored_recovery.rs) now pass an
explicit untimed lifetime for those two. [Conditions](../../crates/battle/src/conditions.rs)
stores a live effect with no expiry. The ordinary zero-duration override
still selects the default timer for other callers.

**Refreshing a persistent effect.** After Keenness, Sharpness spent another
12 TP and reset the counter at tick 1,314. After Permaguard, Barrier spent
8 TP and did the same. Both recipients kept +15% through zero and the next
reload. After Summon Lightning (Volt) and Summon Darkness (Shadow), Raine
paid 24 TP for Restore and 28 TP for Anti-Magic in separate runs. The
respective physical and magical barriers reloaded 900, then 360 after zero.
Refreshing an existing effect in Resonance now preserves its persistence.

**Cancellation.** In a separate Kilia fight, Acid Rain applied DEF down at
271. Permaguard spent 40 TP and cancelled it at 510. Neither stat flag nor
persistence bit remained. A subsequent Barrier applied +10% at 1,126 and
expired at 2,927. Removal ends the old lifetime. A new cast starts its own.

## Sheena

| Application | Base | Prolong | Item Master on recipient | Both |
|---|---:|---:|---:|---:|
| S. Seal Fire on Raine | 1,200 | 1,800 | 1,500 | 2,250 |
| All eight elemental seals on Sheena | 1,200 | 1,800 | — | — |
| Force Seal on an enemy | 900 | 1,350 | — | — |

Each elemental seal was cast twice, once with caster EX 35 and once
without. The first Force Seal samples showed 899 and 1,349 because the
target had already decremented its counter that update. Recovery down
cleared exactly 900 and 1,350 ticks after application. The [seal
calculation](../../crates/battle/src/seals.rs) now applies the caster's
50% extension before the recipient's 25% extension. Quartz items bypass
the caster bonus.

For the four Fire casts on Raine, the weapon element and Enchanted bit
cleared together on the first update after zero. The GC high condition
word went from `0x21` to `0x01`. The raw Quartz bit remained set even
after the weapon lost its element. Resonance clears both bits at expiry.
This change matches the weapon lifetime and leaves that internal flag
difference in place. No Item Master trial was performed on an enemy.

## Enemy artes

**Acid Rain.** All four recipients kept the DEF down flag through multiple
reloads in each encounter. The tested enemy IDs and action rows were
Samael 56/5, Kilia 186/4, Pronyma 222/9 and 223/12, and Meredy 233/6.
The [recovery pulse](../../crates/battle/src/release.rs) now preserves that
flag. Its signed magnitude rule and opposition checks are unchanged.
The flag alone does not establish a 15% reduction in damage calculations.

**Retribution.** Mithos 239/5 applied both selected effects at tick 134.
The runs included all six possible conditions. Paralysis reached zero at
734 and reloaded 360 at 735. ATK down and DEF down reached zero at 1,934
and reloaded at 1,935. The [opponent affliction event](../../crates/battle/src/attack.rs)
now applies persistent ailments. Ordinary contact ailments retain their
timed defaults.

Severe poison started its 360-count cycle at 135. The recipient lost
600 of 30,000 HP at 165, then every 30 decrements through 495. The
counter rearmed at 496 and damage resumed at 526. Retribution now uses
this cycle. Ordinary hit poison still rearms at 300. Curing the ailment
removes the special cycle.

## Resident spells

**Fire Ball** occupied its slot through age 90 and released it at age 91.
This held for Genis, Zelos, Kratos, eight active enemy spell rows and
Samael's secondary slot. Enemy 189/4 remains excluded per the original
inventory. In Genis's run the slot opened at tick 432, projectile objects
appeared at 435, 443 and 451, and the slot cleared at 523. The last
projectile was still present after that point.

The [Fire Ball recipe](../../crates/game/src/battle/fire_ball.rs) now uses
the imported resident duration plus the release visit. The old value of
20 was the final shot's scheduled launch. Projectile timing, speed,
caster recovery and chant length are unchanged. These observations measure
slot occupancy directly. They do not measure the earliest possible second
player command.

| Control | Occupied at | First free at | Existing release duration |
|---|---:|---:|---:|
| Aqua Edge | 432 | 583 | 151 |
| Wind Blade | 432 | 523 | 91 |
| Icicle | 432 | 523 | 91 |
| Purgatory Seal | 481 | 482 | 1 |

## Capture method and limits

* Ran the US Disc 1 image, GQSEAF revision 0, in Dolphin 2609a. The RVZ
  SHA-256 was `e9328d7b825269d1d834c3c53fa71cef6b8e4b973b516113d5a53f32bff1bce3`.
  Keenness used Vulkan. The remaining timing runs used the Null video
  backend. The original game executed the battle logic in both cases.
* The usual classroom checkpoint was unavailable. The starting field
  state was a copy of `group45.s01`, SHA-256
  `bcb378b82644d3f8558ccec9f985a5ded86050e7f6b1c243d93edb5a13ffec82`.
  The original controller history was unavailable. A neutral DTM prefix
  resumed at poll 37,377. The party fixtures used the
  [arte setup](../../tools/oracle/battle_artes.py) with the first B press
  at poll 38,377 for four polls, generally in formation 399, arena 30.
* These were controlled gameplay fixtures. Copied saves supplied the party,
  learned moves, EX skills, shortcuts, resources, positioning, manual
  controls and saved Over Limit as needed. Follow-up casts resumed from
  checkpoints. The Fire Seal stacking test selected Raine as recipient
  during the chant. Item Master used Raine's compound skills 32, 30 and 33.
* Enemy fixtures matched the [authored row hashes](../../tools/oracle/cases/enemy-artes.json)
  and checked the selected row during execution. To isolate a cast, setup
  could adjust action weights, priority, follow-up eligibility, repeat
  rules, HP, positioning or the starting battle RNG. These runs do not
  establish natural AI selection rates. No timer, persistence bit, bonus
  magnitude or expiry handler was patched to produce the measured result.
* The read-only MEM1 observer sampled every video interrupt. Checks rejected
  gaps in the presentation counter. Times in the tables are combat ticks.
  For condition bit `b`, read the actor counter at `+0x1a58 + 2*b`, the
  persistence mask at `+0x1a50/+0x1a54` and the active mask through the
  condition pointer at `+4`, offsets `+0x10/+0x14`. The CSV records the
  relevant high or low word. Check the active flag at zero and on the
  next visit. For slots, follow the active bits and age at `+0x16e0`
  (primary) or `+0x17d8` (secondary).
* The local traces and capture receipts are in
  `local/battle-capture-work/expiry/`. A recording name identifies a
  directory there or its `live/` child. Keenness uses `observations.json`
  and the other recordings use `trace.jsonl`. The copied checkpoints are
  archived locally in `snapshots.tar.zst`. Only measured summaries are
  included here. The game disc and saves remain local.

## Resonance regression checks

The [spell preparation test](../../crates/game/src/battle/stored_recovery.rs)
checks the four stored buff definitions. The [battle tests](../../crates/battle/src/release.rs)
advance both persistent stats beyond 1,800 updates, refresh them with a
weaker timed spell, and verify cancellation and a fresh timed application.
The [condition tests](../../crates/battle/src/conditions/tests.rs) cover
barrier refreshes and the combined seal modifiers. These are independent
runtime checks. No frame-by-frame replay of the entire catalogue was run.
