# GameCube arte duration audit

**Dolphin confirmed that Keenness and Permaguard last through the battle
unless explicitly removed.** Resonance now keeps both +15% bonuses active
and preserves the 1,800-update timers on the four +10% spells.
The [gameplay checks and fixes](dolphin.md) also cover Sheena's seals,
Acid Rain, Retribution, refreshes and Fire Ball's spell slot.

The findings below and the five original inventory tables describe the
**pre-fix baseline** at `1db52da53` against the US GameCube base game
(GQSEAF revision 0). Keep that comparison separate from the new
[condition measurements](dolphin.csv) and [spell slot measurements](dolphin-slots.csv).

## Findings

For a fresh application, **11 of 249 active party bindings** and **6 of 1,197
active enemy bindings** have a condition lifetime discrepancy. Nine of the
party cases require Prolong. One enemy case depends on a random roll. Recasting
over an existing effect and spell slot timing are separate findings below.

| Source | Affected effect | GameCube | Resonance | When it matters |
|---|---|---|---|---|
| Raine, Keenness (109) | ATK +15% | Battle | 1,800 | Successful application |
| Raine, Permaguard (112) | DEF +15% | Battle | 1,800 | Successful application |
| Acid Rain (226), five enemy rows | DEF down flag | Battle | 1,800 | When the application survives cancellation |
| Mithos, Retribution (239 row 5) | Paralysis, ATK down or DEF down | Until cleared | 600 for paralysis, 1,800 for either stat | Only when that condition is selected and accepted |
| Sheena, Force Seal (140) | Recovery down | 1,350 | 900 | Caster has Prolong |
| Sheena, eight elemental seals (137–138, 229–234) | Weapon enchantment | 1,800 | 1,200 | Caster has Prolong |

“Battle” means there is no natural timeout during the battle. A cure, opposing
effect, consumption or other explicit removal can still matter. Values are
counter loads before recipient modifiers. The simulation runs at
[60,000/1,001 Hz](../../README.md). Paused or skipped visits make wall time
unreliable. Read the effect columns for buff lifetime. The chant, scene,
attack, projectile and recovery have their own clocks.

### Raine's six buffs

| Arte | Catalogue / selector | GC apply call | Magnitude | GC persistence bit | GC lifetime | Resonance |
|---|---|---|---|---|---|---|
| Sharpness | 107 / 245 | `0x73e5c` | ATK +10% | 0 | 1,800 | 1,800 |
| Acuteness | 108 / 246 | `0x73f94` | ATK +10% | 0 | 1,800 | 1,800 |
| Keenness | 109 / 247 | `0x741ec` | ATK +15% | 1 | Battle | 1,800 |
| Barrier | 110 / 248 | `0x640f4` | DEF +10% | 0 | 1,800 | 1,800 |
| Field Barrier | 111 / 249 | `0x73880` | DEF +10% | 0 | 1,800 | 1,800 |
| Permaguard | 112 / 250 | `0x73ad8` | DEF +15% | 1 | Battle | 1,800 |

All six GC calls pass zero for the duration override. They differ in a
separate argument. [Stored recovery](../../crates/game/src/battle/stored_recovery.rs#L23)
assigns 1,800 to all four stored buffs. [Resident support](../../crates/game/src/battle/support_spells.rs#L27)
does the same for Sharpness and Barrier. Keenness and Permaguard both have
190 base chant ticks (70 + 120), 120 recovery ticks, and respective active
scenes of 165 and 195 ticks. Those inputs agree.

### Why the effects expire

The US battle module has 64 direct calls to its condition helper. I traced the
arte callbacks, the ordinary hit path and enemy commands through it. Offsets
below refer to section 1 of `US_r_Top2Btl.rel` unless another section is given.

1. At `0x207e4`, the helper takes the condition mask in `r5:r6`, the signed
   amount in `r7`, a duration override in `r8` and persistence in `r10`.
   At `0x20d84–0x20dbc` it sets the active flags and, for a persistent
   application, ORs the mask into actor offsets `+0x1a50/+0x1a54`.
2. A persistent effect can still have a finite counter at `+0x1a58 + 2 × bit`.
   The update at `0x224b0` decrements a positive counter. On the next eligible
   visit at zero, `0x22824–0x228e8` checks intrinsic and persistent flags and
   reloads 360 without removing the effect. Otherwise the expiry table
   (section 5, `0xa60`, indexed by bit minus 3) handles timed conditions.
3. [Conditions::apply_stat_condition](../../crates/battle/src/conditions.rs#L426)
   converts zero to 1,800 and always stores a finite lifetime. The
   [summon path](../../crates/battle/src/summon.rs#L355) already supports untimed
   effects. Changing the two spell durations to zero alone would leave this bug.

**A later timed cast can shorten an existing permanent effect.** On GC a plain
refresh leaves the persistence bit set. Resonance can retain the higher
magnitude while replacing the timer in [set_effect](../../crates/battle/src/conditions.rs#L329).
Examples include Efreet followed by Sharpness, Gnome followed by Barrier, or
Origin followed by either. The same overwrite applies to Volt followed by
Restore and Shadow followed by Anti-Magic. The reverse order ends with the
persistent blessing.

Opposing ATK or DEF effects are different. GC cancels the existing effect,
clears its persistence and returns without installing the incoming one
(`0x20944–0x20b58`). Preserve that behavior. The separate cure routine at
`0x1da3c` masks active flags. Whether stale persistence survives every cure,
KO and reapplication sequence needs a live trace.

### Enemy applications

* **Acid Rain** occurs on Samael 56/5, Kilia 186/4, Pronyma 222/9 and 223/12,
  and Meredy 233/6. These are enemy IDs and zero-based action rows. GC applies
  it at scene age 120 with persistence set at `0x76624`. The
  [recipe](../../crates/game/src/battle/stored_recovery.rs#L180) passes zero into
  [DefenseDown](../../crates/battle/src/release.rs#L364). An existing
  [test](../../crates/battle/src/release.rs#L1685) explicitly expects 1,800.
  Compare the flag as well as damage. The signed minimum at `0x2141c` can
  retain zero or an existing negative amount despite the positive 15 argument.
* **Retribution** dispels, then selects one of curse, paralysis or severe poison
  and one of ATK down, DEF down or weak. GC sets persistence on both calls
  (`0x8d914`, `0x8d954`, masks in section 4 at `0x8f98`). The
  [importer](../../crates/importer/src/battle_enemy_rules.rs#L1460) records the
  groups. The [battle event](../../crates/battle/src/attack.rs#L1806) applies
  ordinary hit defaults. Both stat amounts are zero, so check the flags.
  Curse, weak and severe poison already stay active until cleared.
* **Severe poison from Retribution** has a second difference. GC rearms a
  persistent cycle at 360. [Resonance](../../crates/battle/src/conditions.rs#L646)
  uses 300 for this direct application on an otherwise ordinary target.
  Both pulse every 30 decrements. The rearm visit causes a cadence difference
  after the first 300. This is a periodic damage issue, independent of expiry.
  Ordinary hit ailments use `r10 = 0` at `0x631a8`.

### Sheena and duration modifiers

GC's Prolong helper (`0x7f738`, caster EX 35) adds half the base duration.
For Force Seal, `0x87018–0x87040` passes 900 through that helper. The
[Force Seal event](../../crates/game/src/battle/martial/advanced_seals.rs#L31)
calls [apply_recovery_down](../../crates/battle/src/seals.rs#L33) without caster
duration information. For S. Seal Fire, Water, Wind, Light and T. Seal Earth,
Ice, Lightning, Darkness, GC passes 1,200 through the same helper at
`0x7d96c` and `0x7dacc`. [Enchant seals](../../crates/game/src/battle/enchant_seals.rs#L43)
use the [fixed Quartz duration](../../crates/battle/src/conditions.rs#L545).
All nine base durations agree with Prolong off.

Recipient EX 118 (Item Master) independently adds a quarter, rounded down.
With both modifiers the expected counters are **1,687** for a 900-tick seal
and **2,250** for a 1,200-tick enchantment. The ordinary, Pinion and Absolute
forms of Power, Serpent and Mirage Seal (126–134) already implement the
[caster extension](../../crates/battle/src/seals.rs#L147). Their base durations
are 900, or 1,350 with Prolong. The shared enemy Power Seal is 225/5.

## Other results

| Effect family | Result for a fresh application |
|---|---|
| Holy Song and Holy Judgment | Holy Song lasts 1,800. Both GC callbacks pass persistence zero. |
| Restore and Anti-Magic | Physical and magical barriers last 900. Recover, Purify, Dispel and Nullify do not add these barriers. |
| Revive | No natural expiry before consumption or removal. |
| Summons | Efreet, Sylph, Luna, Gnome, Celsius, Volt, Shadow, Origin and Maxwell grant persistent effects. Undine heals. Corrine and Heart share a scene without a lasting blessing. |
| Pow Hammer, Pow Pow Hammer, Hammer Rain | Conditional mild poison has no natural expiry. Ice Hammer selects the ice hit. |
| Dreaded Wave, Gravity Well | Heavy lasts 600 on a successful roll. |
| Ordinary enemy hits | Paralysis and heavy 600, accuracy down 1,800. Poison, curse, weak, petrification and reduced item effectiveness have no natural expiry. |
| Enemy commands | Four self-buff rows use 1,800. Stun has a separate 180 or 90 base clock before struggle and airborne handling. The Flare Bottle and Hourglass commands use 1,200 and 300 respectively. |
| Special guards | The nine bindings share the Guardian track. [Special guard](../../crates/battle/src/state.rs#L3692) is action state, cleared on exit or interruption. |
| Reaction armor | Rising Phoenix loads 30 at tick 46 on the ground or tick 0 in the air. The respective clear commands are at 76 and 33. All four command values and 38 enemy armor commands agree. |

### Spell slot follow-up

**Fire Ball** has a confirmed difference in the programmed lifetime. GC loads
90 from the resident parameter (`0x858`, `0x37fa8`), launches at callback
ages 2, 10 and 18 (`0x60b3c`), and checks retirement at `0x37e70`.
[Resonance](../../crates/game/src/battle/fire_ball.rs#L26) launches at release
ticks 4, 12 and 20 and retires the volley at 20. Projectiles fly independently.
The two clocks start at different points. The possible impact is an earlier
[free spell slot](../../crates/battle/src/casting.rs#L852), especially for a
fast second cast. This needs a live comparison before changing recast behavior.
It touches Genis, Zelos and Kratos, nine direct enemy rows (one excluded)
and Samael's secondary release at 56/1.

[Aqua Edge, Wind Blade and Icicle](../../crates/game/src/battle/resident_spells.rs)
add one release tick to their resident parameters. Compare the first callback
and retirement visits before calling this a one-frame error. Purgatory Seal
has a zero resident member pointer. Its GC initializer at `0x886cc` performs
the revival directly and Resonance uses a one-tick release. The exact slot
boundary remains unresolved.

## Evidence and coverage

The links below contain every reviewed binding, including the exclusions in
the [oracle inventory](../../tools/oracle/battle-artes.md). An empty finding
means no discrepancy identified in the checked fields. It does not certify
every frame or conditional branch.

| Table | Coverage and how to read it |
|---|---|
| [Party](party.csv) | All 252 catalogue IDs. The nine learning lists give 249 active bindings across 221 IDs and 28 excluded bindings. Six IDs sit outside those lists, including Acid Rain. Ten extra rows cover seven derived elemental IDs, both knight owners and the aerial variants of Rising Falcon and Rising Phoenix. |
| [Spells](spells.csv) | All 86 used selectors. The 68 stored scene lifetimes agree with the GC initializer arguments. In 65 of 68 cases the package parameter differs from the live GC limit. Use `GC_active` for comparison. `Res_release_limit` includes 60 transition and three boundary ticks for ordinary stored spells, or two extra ticks for summon recipes 284–293. |
| [Martial](martial.csv) | 145 imported tracks including 127 distinct base party tracks. Checked the end, chain point, recovery, 333 contacts or emissions and 30 additional callback hit records. The nine special guards share member 34. |
| [Enemies](enemies.csv) | 251 packages and 1,210 rows, including 13 exclusions. Checked 914 local attacks, 39 shared physical actions, 256 spells (197 nonzero overrides) and one arena exit. The 953 attacks include 2,014 contact or projectile entries, 23 rows with hit waits, 18 with motion-relative continuations and 14 contact recovery branches. Eleven actions also release spells. |
| [Unison](unison.csv) | 19 combinations across 18 scenes and 68 ingredient recipes. All duration fields agree. Also checked 252 placement durations including 23 zeroes and the three opening tracks (30 action, 10 recovery). Genis and Raine have a separate 45-tick contact limit in Resonance. |

**Clock conventions.** Party `GC_clock` and `Res_clock` are the raw and
prepared action ends for martial artes, or the active scene limits for spells.
For martial comparisons, apply [pose holds and preceding contact delays](../../crates/content/src/battle_martial.rs#L98)
and the inclusive end adjustment first. Guardian's raw 60 becomes 67 after
the opening eight-tick blend and end adjustment. `catalogue_recovery` is
the literal DOL field. The martial action uses its own `recovery`.
`base_chant` excludes live modifiers, interrupted casts and AI overrides.
The seal effect pairs show Prolong off / on. Blank effect cells mean no
separate lasting condition identified.

In the action tables, `12+7` means a seven-tick contact starting at tick 12,
and `20p` means a projectile emission at 20. `hit_timing` lists hitstun,
repeat cooldown and recoil delay in that order. These lists cover the
authored streams. Callbacks can create additional hits, so a blank contact
cell for Pow Hammer still allows the hammer to be released at tick 25.
A dash in a projectile list
means no positive fixed lifetime. The Plantix 246/4 ground burst emits two
shots through a separate callback. The enemy row field supplies a cast override
for spells or an action end for attacks. `GC_deadline` includes script
extensions, and `Res_end` includes pose holds. Waits can delay the observed end.

Nine martial tracks defer pose conversion to [runtime](../../crates/game/src/battle/martial/authored.rs#L70).
Their contacts and chain fields use the native clock. The prepared end uses
the default motion or special schedule. [Falcon's Crest](../../crates/game/src/battle/martial/sword.rs#L159)
has a 300-tick source track and a 365-tick schedule including the cut-in.
Item Thief and Item Rover switch from 176 to 136 on success. These branch
limits still need frame traces, as do landing-dependent exits.

### Source and verification

* The retained disc 1 extraction supplied the DOL learning table at
  `0x80202dc8`, 88-byte technique records at `0x80202f90` (index by ID),
  and 64-byte Unison records at `0x802086c8`. The cast adjustment, catalogue
  recovery and placement duration are at `+0x38`, `+0x3a` and `+0x4e`.
  Checked all three fields and the nine party and 251 enemy base cast values.
* I decoded `BTLusual.dat` members 7–10, `BTLmagic.dat` and `BTLenemy.dat`.
  All decompressed enemy package hashes and 68-byte row hashes matched
  [the manifest](../../tools/oracle/cases/enemy-artes.json). For spells, follow
  section 5 at `0x1238 + 4 × (selector − 200)` through the REL relocations.
  The stored initializer passes its active limit to `0x37b10` in `r6`.
* For martial actions, the 28-byte variants start at member offset 16.
  End, recovery and chain point are at offsets 0, 2 and 6 within each variant.
  For enemy actions, read the row table offset at package `+0x0a`, then the
  clock at row `+0x0e` and selector at `+0x40`. For 400-byte projectiles,
  lifetime, active start and active length are at `+0x0c`, `+0x84` and `+0x86`.
* Compared projectile lifetime and active intervals for 26 resident records,
  163 scene records and 916 enemy emissions, plus both Plantix callback shots.
  Checked hitstun, cooldown and recoil delay against the native hit rows,
  including the serialized defaults of 20, 30 and 0. No mismatches surfaced
  in those fields. Actual collision, repeated damage and early despawn depend
  on the live battlefield.
* This is a static audit using the current importer and runtime source and
  the existing `local/symphonia-v118` data for row comparisons. I reviewed the
  timing conversions through the format 144 migration. No fresh full cook or
  synchronized Dolphin replay was performed. The 883 battle library tests and
  42 offline arte oracle tests passed. They do not prove long-term expiry.

The [oracle's stopping rule](../../tools/oracle/arte_equivalence.py#L3508)
waits for the actor to return, the spell slots to clear and the observable
effects to retire. It also waits for time stop when requested. An ordinary
buff can still be active at that point. The [support observations](../../tools/oracle/support_outcomes.py#L257)
can establish a successful application while missing a timeout 1,800 updates
later. A duration check needs to keep observing the recipient through expiry.

| Original file | SHA-256 |
|---|---|
| `sys/main.dol` | `72dabc9590bb96796b0a89942b637c8f5106d86ddbed6587e689e6caaf136493` |
| `files/US_r_Top2Btl.rel` | `b2acfb222246fbbecf5ab8025fb08241c736da65031104fd4be9c51c301df214` |

### Original verification plan

1. Carry explicit persistence from the source through application and refresh.
   Use Sharpness and Barrier as timed controls. Inspect active flags, magnitude
   and persistence on application, at zero, on the following visit, and again
   after 360 visits. Repeat with a blessing first, then an opposing stat.
2. Check Acid Rain on a neutral target, an existing DEF debuff and a DEF buff.
   Exercise each Retribution outcome separately. Trace poison through visits
   300 and 360 and the first pulse after each rearm.
3. Cross caster Prolong on/off with recipient EX 118 on/off. Compare a Pinion
   seal, Force Seal and one of each elemental seal family. Keep ordinary hit,
   item and summon controls separate.
4. Trace the caster's occupied slot, projectile births and first permitted
   second release for Fire Ball and the resident boundary cases. Compare
   elapsed actor updates from a common release event.
