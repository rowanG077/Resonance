# Package review

Battles can start and advance without a renderer. Authors can add a
[projectile](#what-a-new-attack-costs) or change an [item bonus](#what-a-new-item-bonus-costs)
without editing Rust. Martial attacks can now use a target's center,
a world position or an actor's feet as the starting point for a shot.
New behavior on impact can still require changes in three packages.

The game now chooses [which body to prepare](#who-owns-a-battle-actor)
for combat, scripted scenes and previews. The renderer can keep that
body ready for another battle. Losing the cache must leave the same
character, equipment and motions on screen. A predicted battle cannot
spend the live party's items or complete the live script's request.

The [importer](#who-owns-a-partial-update) uses the same distinction
between a named resource and the file that contains it. A tables
refresh leaves the installed menu code alone. A bank can acquire new
animation data while another language keeps the old file.

## Package verdicts

The [January audit](architecture-audit.md) found that a cancelled menu
could change combat rewards and that a successful update could leave a
translation unusable. A fresh reviewer traced these and the other
[transitions](architecture.md#ownership-across-transitions) through
successive revisions. The final review rated the architecture **very
good**. The design keeps simulation independent of the renderer and gives
the game one place to decide what leaves a battle and what can enter a
scene. The largest remaining gap is a full comparison against the
[original saved states](#what-the-paired-checks-can-prove).

The first six packages account for **85% of production Rust** and
**82% of test Rust**. The first seven have [detailed
reviews](#decisions-for-the-next-change) below. The website has a separate
workspace.

| Package | Verdict | What justifies it and what remains difficult |
|---|---|---|
| [resonance-presentation](#resonance-presentation) | Keep GPU lifetimes local | The renderer owns uploads. It samples committed accessory poses, even after skipped draws. One battle publication selects the prediction for the world and HUD. One writer switches controller vibration between scenes. |
| [resonance-importer](#resonance-importer) | Keep conversion separate from publication | Converters select the records they own. The installer finds them in the admitted library and protects other consumers. A new partial update still needs an explicit rule for shared documents. |
| [resonance-game](#resonance-game) | Keep battle entry and actor selection together | One request supplies the lineup, story state and random stream. The same fitting code handles story and menu equipment. A transformed fighter can still need two distinct rigs. |
| [resonance-content](#resonance-content) | Limit what each loading job captures | Save previews and menus now read the same validated definitions. Playable sessions still check for six required pages. Scripts and scene media have separate lifetimes. |
| [resonance-battle](#resonance-battle) | Bind temporary state to the action that acquired it | The actor keeps its scene reservation during a visit. Only the matching action can restore its temporary weapon. Poses and projectiles can outlive that action. |
| [resonance-events](#resonance-events) | Keep completion tied to the originating world | The same ID can occur in two predictions. Only the matching operation can resume its script. Native calls, party progression and emitter timing still have different reasons to change. |
| [symphonia-script](#symphonia-script) | Keep runtime compilation with the VM | Both use the same instruction graph and type layouts. A new selection must see edited sources while the active scene retains its previous program. |
| [resonance-audio](../crates/audio/src/lib.rs) | Keep cooking, playback and device features independent | The importer and headless tests share synthesis with the player. Keep native layouts in the [bank reader](../crates/audio/src/cook/bank.rs) and compare all three audio buses when changing a [command](../crates/audio/src/music_voice/execute.rs). |
| [symphonia-constants](../crates/symphonia-constants/src/lib.rs) | Keep one identity catalogue | Rust and scripts share IDs and descriptions. Mods can add keys outside those enums. Count [story data](../crates/symphonia-constants/story.md) when measuring authoring cost. |
| [resonance-oracle](../tools/oracle/src/pair.rs) | Keep original observations independent | [Recorded casts and views](../tools/oracle/README.md#recorded-combat-clocks-and-cameras) check the game and renderer against Dolphin samples. The [paired menu checks](#what-the-paired-checks-can-prove) can compare Tech and Unison navigation but still lack animation observations. |
| [resonance](../apps/resonance/src/main.rs) | Keep the player optional | The [mod check](../apps/resonance/src/assets.rs) delegates to [game](../crates/game/src/validation.rs) and retains the runtime compiler even with `--no-default-features`. That build drops from 405 to 124 normal dependencies. With all 17 example mods selected, the game checked 28,410 documents and 62 overrides for each of ten text and voice combinations. |
| [resonance-formats](../crates/formats/src/lib.rs) | Keep shared formats | The player and upload service share [path rules](../crates/formats/src/paths.rs). Optional features keep texture compression out of ordinary reads. Preserve the platform differences in [palette rounding](../crates/formats/src/texture/block.rs). |
| [asset-schema-derive](../crates/asset-schema-derive/src/lib.rs) | Keep the procedural macro boundary | One field declaration can drive serialization and script metadata. [Custom conversions](../crates/asset-schema-derive/src/asset.rs) still need explicit checks for unsupported shapes. |
| [plmpeg](../crates/media/plmpeg/src/lib.rs) | Keep the codec isolated | This dependency-free MPEG-1 decoder has a distinct [source and license history](../crates/media/plmpeg/NOTICE.md). Playback owns timing and color conversion. |
| [resonance-media](../crates/media/src/lib.rs) | Keep the stream interface | The [game](../crates/presentation/src/movie.rs) selects the localized movie. Removing content from the normal dependencies helped reduce this build from 94 dependencies to 50. Check [audio timing](../crates/media/src/stream.rs), frame progression and cancellation together. |
| [resonance-script](../apps/resonance-script/src/lib.rs) | Keep the command separate | The compiler can run without game hosts. Keep process and file discovery tests separate from [language examples](../apps/resonance-script/tests/readable/native.tsv). |
| [resonance-script-content](../crates/script-content/src/lib.rs) | Keep while multiple builds consume the pack | This [build script](../crates/script-content/build.rs) scans stock files for the importer, player and script tool. Keep the menu fallback test for absent screens. |
| [resonance-website](../apps/website/src/lib.rs) | Keep the separate release boundary | The service shares archive naming rules and owns [upload cleanup](../apps/website/src/uploads.rs). Its [web tests](../apps/website/src/web_tests.rs) exercise response details, request ordering and rejected uploads. |

## Cost of a change

[Package counts and changes since the checkpoint](#evidence) show where
the reductions came from. Presentation, game and battle together account
for 157,075 production lines and 140,728 test lines. Use a change that
crosses all three to check whether the boundaries hold. A new costume
using existing equipment rules should work without new rendering code.
A new rendering layer should leave combat random draws untouched.

[Past changes](#which-packages-changed-together) pointed to a second
problem. The importer, character profiles, game and battle simulation
all had to agree on which motions were required. The simulation now
selects guard clips for the actor and every mapped layer. The game
still decides which body to load for a scripted scene.

The 85 production functions longer than 150 lines span 17,675 lines
altogether. Trimming each to exactly 150 lines would save at most 4,925
lines even if the replacement logic took no space elsewhere. This puts a
limit on what a review based on function length can achieve. Track all
the code required to ship one change, including its importer, runtime
rules and independent checks.

### Who owns a battle actor

The [game](../crates/game/src/battle/simulation.rs) captures the party,
formation, story state and a copy of the random stream for one battle
request. The renderer receives the simulation and media together. The
[operation](../crates/resonance-events/src/operation.rs) that requested
the work must still be pending in the same world when it returns.

That last condition matters for prediction. Two API tests passed a
reply from a prediction into the live world. Previously a battle
outcome could change live actors and a resource reply could retire
a live request, even though the script waiting for the reply was a
copy. Both deliveries now fail before changing the live world. These
tests exercise a possible host error. We have no evidence that normal
play made either call.

The [costume](../crates/content/src/costumes.rs) identifies its wearer
and selects a physical rig. The 63 installed slots share 55 rigs.
[Outfit fitting](../crates/game/src/battle/encounter/outfit.rs)
distinguishes a combat form from the same character's native story
model. A doll can use Lloyd's body in combat and retain Colette's
expressions and equipment for a cutscene. A menu preview can reuse
the same fitting rules without spending the [random
draw](../crates/game/src/battle/encounter/preparation/props_tests.rs)
that substitutes a costume prop in combat.

Three checks make those decisions observable.

- **Preload only what the encounter needs.** In a temporary mod,
  Lloyd's Nobleman victory selector named a missing performance.
  Preloading used to reject a battle with no celebration even though
  preparing it from scratch succeeded. Now both succeed. A fight in
  a doll form also succeeds. Celebrating in the Nobleman costume
  still fails both ways. Across 63 costumes, four props, previews and
  Vidarr's two scripted sequences, 1,546 observations matched the
  previous build. Captures omitted 54 distinct victory paths and 63
  costume metadata paths, about 42 MB of logical inputs. These figures
  count file lengths. Disk traffic and resident memory can differ.
- **Keep the first battle responsive.** Deferring every victory motion
  added about 67 ms to the first preparation in one four-member trial.
  [Preloading the curves](../crates/game/src/battle/victory.rs)
  separately gave a median first preparation of 84.8 ms versus 82.1 ms
  before the change. Repeat visits took 84.0 versus 82.5 ms. Common
  startup took 1,172 versus 1,150 ms. These are three paired local CPU
  runs in the test profile during development. A celebrating battle
  always checks its own timeline.
- **Sample a pose without advancing it.** Skipping draws used to
  move a sparkle's birth to the next visible pose. A particle hidden
  for 40 updates could outlive its 32-update lifetime. The
  [accessory player](../crates/presentation/src/battle_view/accessories.rs)
  now advances on committed ticks. An idle portrait reconstructs
  only births that can still contribute. Skipping and playing
  continuously agreed across 7,740 comparisons with different joint
  counts, including rigs that fill the 256-particle pool.

### Who owns a partial update

A full import and an update have different starting points. Only the
full import gets to choose the layout of every file. An update starts
with the [declarations the game read](../crates/content/src/library/members.rs).
They include media in inactive languages. Reconstructing the default
path had left a stale French item name in a collection that an author
had moved.

| Requested update | What can change | What must survive |
|---|---|---|
| Gameplay tables | Gameplay definitions and five translated treasure message files | Installed scripts and menu screens |
| Field script | Scenario, dialogue and collision data, including their two references on the field | Entry tasks, scene settings and translations of unrelated fields |
| Media bank | Its complete set of clip, sprite or recording selectors | Other banks and languages, even if a converter reused a filename |

A private copy of the Steam library exercised all three. The tables
pass previously rewrote 230 physical files and now writes 62. The
new pass preserved an edited menu cue and treasure task, refreshed a
translated item in its new collection and restored the stock notices.
A field refresh retained a translated audio override on a moved Iselia
definition. Repeating the party model refresh twice kept both the old
French motion bytes and the new English bytes. The second run reused
the same replacement file.

A clean Steam import matched all 67,672 files from the previous clean
import. In a separate copy of the installed library, we refreshed each
of the 12 categories, using selected IDs for the field and enemy cases.
The final file list and hashes matched the installation.

Checking only stock files would have missed these problems. For example,
the [publication test](../crates/importer/src/publication.rs) must compare
the bytes behind the victory clip as well as its binding. In an isolated
texture test, a black pixel turned red while the unchanged bank still
named exactly the same sheet.

## Which packages changed together

In the history through `0d8ec94cc`, 958 non-merge commits changed up
to 500 Rust lines each. The two most frequent pairs were game with
presentation (93 commits) and content with game (78). Of those 78,
67 also touched Rust outside the pair. Combining those two packages
alone would still have left most changes spread across the tree.

| Maximum Rust lines added and deleted per commit | Commits | Both content and game | Also touched game’s battle code | Also touched a third package or tool |
|---:|---:|---:|---:|---:|
| 250 | 770 | 59 | 44 | 49 |
| 500 | 958 | 78 | 55 | 67 |
| 1,000 | 1,231 | 111 | 77 | 97 |

The last two columns overlap. Counts use
`git log --no-merges --no-renames --numstat 0d8ec94cc -- '*.rs'`.
Group paths by their first two components, including test files and
examples. Count `crates/game/src/battle.rs` and its sibling directory as
game battle code. These are historical changes. A commit can group
unrelated work or cover just part of one feature.

For example, `ee28f358d` added a separate aerial guard motion. It changed
seven Rust files in three packages. [The profile](../crates/content/src/battle_profile.rs)
names the override. [Battle](../crates/battle/src/model.rs) now resolves
the default and checks the requested clip on each [secondary
layer](../crates/battle/src/model/weapon.rs) using that layer's own offset.
The [existing tests](../crates/game/src/battle/model/body_tests.rs)
require an absent fallback to succeed and an explicitly requested missing
clip to fail, even on the second layer.

The [story body](../crates/game/src/battle/encounter/preparation/participants.rs)
keeps the original profile when a character fights in a doll costume.
Previously the loader copied the profile and cleared its guard override.
In Vidarr's opening and rescue, Colette wore a Lloyd doll for combat.
Her story model retained 70 bones and played clips 92 and 93. With
either a standing guard or an unavailable slot 300 on her own profile,
the world and bone matrices matched the previous build across 1,129
updates. Without the doll her combat body rejected slot 300. Removing
only the old override reset made both doll cases fail.

### What a new item bonus costs

To set the Dark Seal's experience bonus to 75%, put one property in
`items/dark-seal/item.patch.jsonc`.

```json
{ "properties": { "experience_percent": 75 } }
```

The [modding guide](../apps/website/modding/src/items.md#equipment-and-field-actions)
shows how to calculate a relative change in a script. Both forms use the
same item definition. In the original check, a script set the bonus to 75%.
The same game executable reported the mod as the source of the new
percentage. A separate check used the loaded item's properties on the
equipped accessory in the [victory fixture](../crates/game/src/battle/results/reward_tests.rs).
From a 19 XP enemy and zero combo XP, Lloyd gained 28 XP with the stock
50% bonus and 33 with 75%. This patch leaves the item's description alone.
A published mod would also update the description in each language.

The [equipment rules](../crates/game/src/battle/conditions.rs) choose the
highest equipped percentage. [Settlement](../crates/game/src/battle/results.rs)
chooses eligible combatants and [rewards](../crates/game/src/battle/rewards.rs)
round each bonus down separately. Those decisions still live in Rust.
The starting revision `0d8ec94cc` lacks the uncommitted gear scripts
described in the original comparison. This example establishes the cost
of a new percentage. It does not establish that a mod can change the
stacking rule.

### What a new attack costs

[Prism Cross](../mods/prism-cross/battle/artes/prism-cross) uses existing
battle commands. Its action takes 42 lines and its arte definition takes
14, plus assets. A genuinely new contact or targeting rule can still
require Rust in three packages. For the Hammer family, extracting the
original timeline, fitting its projectiles and simulating random outcomes
together account for about 360 lines before validation or tests. A new
attack that uses those rules need not repeat that work.

An author can now [retime Grand Chariot's burst](../apps/website/modding/src/artes.md#time-a-projectile)
with one assignment. The burst owns its launch time, projectile and hit
rule. Previously, a flag on the third launch selected a second projectile
and a numbered hit in a separate table. A temporary mod moved the burst
from tick 40 to 45. A second script kept the original burst and added
a fourth shot with its own hit rule. Its first 45 frames were unchanged.
Both edits preserved the opening shots on tick 28 and all 35 other
attack traces.

Changing the burst to start at the target's center also took one
assignment. The [origin](../crates/content/src/battle_action.rs) applies
to a single launch. The [simulation](../crates/battle/src/attack/shot.rs)
samples it at release. In the edited fight the target's root was at
X 251, but its sampled center was at X 253. With the original forward
offset of 200, the burst began at X 453. Using the current root would
have put it two units behind. The first 40 updates matched the original
and the two opening shots were unchanged.

The same trajectory rules apply to [Unison](../crates/game/src/battle/unison/authored.rs)
and [martial](../crates/game/src/battle/martial/shots.rs) projectiles.
Across 36 martial attacks we compared 3,589 updates, including 81 launches.
Eagle Fall required a jump first. For each of the 20 Unison combinations
with projectile callbacks we chose one eligible party. Across 11,576
updates and 325 launches the frame observations, random state and
projectiles agreed with the previous build.

A prepared attack now stores the shot directly in the event. The first
trial removed an allocation for each aimed launch but grew every event
from 72 to 80 bytes on this host. Distinguishing fixed and relative
headings and requiring nonzero random ranges brought events back to
72 bytes. The [comparison tool](../tools/oracle/src/battle/oracle/random_inputs.rs)
reads the same scatter type and independently checks signed remainders.
The change adds 15 production lines and saves 10 testing lines.

The [Martel Chamber overlay](../mods/martel-chamber/overlay.sym) supplies
six actions and the rules for choosing them. In a headless replay with
seed `0x4153`, the warden opened with Prism Rush on update 91 and Shatter
Chime on 218. Giving Shatter Chime priority, weight 1 and range `[0, 0]`
in a temporary mod reversed the order, with actions on updates 160 and
276. A missing action failed at `rules.actions.rows[1].execution` during
preparation. This change to enemy behavior needed no engine code.

## Reading the counts

Since the [format 161 checkpoint](architecture.md#consolidation-results)
the tree has lost 6,374 production and 3,950 testing lines. This includes
the website, tools and fixtures written in Rust. Moving battle comparisons
to the oracle tool accounts for most of the change in test ownership.
The battle entry, preload and accessory work added 290 production lines
and 210 test lines. Protecting edits during partial imports, fixing
reserve loading and refreshing media across language changes added
another 385 production and 94 test lines. Actor ownership, presentation
scheduling and independent recording checks added 290 production and
457 test lines. The [changes after the audit](architecture.md#ownership-across-transitions)
added 1,139 production and 1,002 test lines. The modding changes added
420 production and 170 test lines. The offline archive verifier and the
numeric observations are outside the Rust count.

### What a 290,000-line game used to include

The [historical size check](../tools/check-change-size.py) uses
`37ac9ebd`. Running today's Rust counter against that tree gives **287,211
production and 195,226 test lines**. That version already had a compiler.
It used binary scenarios with a separate assembly editor. Authors can now
edit [readable scenarios](../crates/symphonia-script/src/compiler/scenario.rs)
directly. The game compiles the selected source at runtime.

| Production Rust | Historical budget revision | Before this refactor | Current |
|---|---:|---:|---:|
| Script language, tools and stock script packaging | 9,337 | 21,917 | 19,611 |
| Importers, writer and import commands | 38,668 | 53,359 | 45,853 |
| Content, formats, model behavior, schema and persistence | 38,278 | 49,258 | 43,530 |
| Game, battle, events and simulation memory | 105,978 | 129,895 | 112,557 |
| Presentation and oracle | 75,661 | 91,520 | 78,359 |
| Remaining packages | 19,289 | 34,956 | 20,402 |
| Total | 287,211 | 380,905 | 320,312 |

The first three rows account for 22,711 of the 33,101 production lines
above that earlier tree. The modding merge (`7f71bd857`) added 10,646
production lines to the script group. The Steam importer merge
(`f22746ded`) added 12,385 to the import group. Each comparison uses
the merge's first parent. Later changes removed code in both areas.
The increases measure what changed together. They cannot establish
how much code the features require today.

### Where the test code went

A second estimate splits test Rust by the source of each case. The first
row includes test attributes, test functions and individual cases inside
the shared scenario macros. Shared setup outside those cases counts in the
remaining rows. This scan works on source text before macro expansion.
It can miss generated tests and misclassify helpers with several jobs.

| Test Rust | Start | Format 161 | At `8265fac59` |
|---|---:|---:|---:|
| Individual cases | 203,875 | 143,443 | 139,831 |
| Comparison code outside the cases | 16,035 | 14,354 | 14,169 |
| Other functions containing checks | 9,359 | 10,816 | 11,344 |
| Other functions containing setup | 20,156 | 19,809 | 19,366 |
| Remaining helper functions | 4,107 | 7,566 | 7,202 |
| Imports, types, macros and remaining lines | 13,527 | 19,972 | 19,928 |

Count the comparison files under [battle](../tools/oracle/src/battle/oracle.rs)
and [tools](../tools/oracle/src/pair.rs) first. Then count helper functions
with assertions, guards or observation macros. Identify likely setup in
the remainder by constructors, preparation calls, struct literals and
JSON builders. All rows use the same test file and conditional compilation
rules as the main count.

The cases shrank by 64,044 lines and the rest grew by 8,825.
Improving a fixture should shrink its callers as well. A good
candidate is one whose setup and repeated checks express a single
gameplay rule. Keep independent expectations for what happens when
inventory, character and display state disagree.

### How much the tests have in common

Running the ordinary library tests in fresh processes exposed a
[prediction failure](architecture.md#runtime-compilation-and-saves)
that a full run missed. A previous test had already initialized the
default key bindings outside the arena.

For each package we compared the sets of LLVM coverage counters reached
in its production code, then the counts for every counter in each set.
We excluded the game's allocation tracker, which runs for the test
harness itself, and skipped empty sets when looking for matches.

| Package | Tests run | No local counters | Same set as another test | Same set and counts |
|---|---:|---:|---:|---:|
| Presentation | 539 | 20 | 6 | 0 |
| Importer | 127 | 3 | 0 | 0 |
| Game | 535 | 25 | 10 | 2 |
| Content | 324 | 12 | 5 | 0 |
| Battle | 987 | 0 | 8 | 0 |
| Events | 169 | 1 | 2 | 0 |
| Total | 2,681 | 61 | 31 | 2 |

### What a smaller suite would miss

The 2,681 ordinary unit tests occupied 83,832 lines including case
bodies and declarations at the time of this survey. Of these
cases, 2,550 still have identical bodies. We used the original
measurements to ask how many lines could be removed by dropping whole
cases, even if we only aimed to keep their execution coverage.

| What the selection must preserve | Case lines needed | Maximum reduction |
|---|---:|---:|
| Every counter reached at least once | 61,677 | 22,155 |
| Every observed positive count for each counter | 81,257 | 2,575 |

For each package, assign one binary variable per test, weighted by its
line count. For each required observation, require at least one test
that made it. Minimize the sum of selected weights. Both estimates let
all 61 tests with no local counters disappear for free, including tests
that exercise dependencies. Keeping them would cost another 1,521 lines.
These figures exclude setup outside the cases, integration tests and
tests requiring explicit selection.

We checked the two selected sets against the current
[game tests](../crates/game/src/battle/encounter.rs). All 535 ordinary
tests passed in the unchanged build. We then introduced each fault in
isolation and recorded which of the 535 tests failed. The counts show
how many of those failures each selection would retain.

| Fault | Full set of 535 | 358 selected by reach | 497 selected by hit count |
|---|---:|---:|---:|
| Use variant zero for every enemy | 2 | 0 | 1 |
| Give missing coordinates the fixed position (0, 0) | 1 | 0 | 0 |

The variant and placement cases had identical execution counts. The
variant case observed 320 HP in place of 700. The combined formation
case also caught the wrong variant. Only the placement case caught the
wrong coordinates. These are two particular minimum selections. Other
selections of the same size could miss different faults.

We also looked for repeated sequences of actions and checks. Across
371 cases, 466 sequences covered 1,385 lines and fell into 174 groups.
Even one line per occurrence would save only 919 lines before writing
the helpers. A trial sharing the [stage color](../crates/presentation/src/battle_view/stage_color.rs)
updates and checks saved 13 lines. Changing any of the 13 expected
colors separately still caused a failure.

### What the alternative designs cost

We compared these designs in separate copies. Their line counts include
the changed callers. None of the changes below is part of the current
totals. The bone palette comparison covered source only.

| Trial | Change in formatted Rust | Reason to keep the current design |
|---|---:|---|
| Keep one parsed tree for the whole library | −56 production | In the full-library trial, peak memory grew by 610 to 623 MiB. Most documents can release their parsed form after publication. |
| Publish each imported document separately | −141 production, +6 testing | A source-only trial projected 48,031 additional files and 33,376 additional directories in a Steam installation. |
| Hold staged collection members in memory until publication | +55 production, +23 testing | The importer needs separate paths for pending and installed files. A clean Steam import wrote 49,475 distinct documents eligible for packing on the main stage. Their final contents alone occupied 76,638,832 bytes. |
| Share more test constructors across 747 cases | −909 lines | The trial changed 212 files. In 70 groups the tests that would share setup were at least 100 lines apart. Restricting the existing syntax to adjacent tests sharing multiple setup steps saved 15 lines. |
| Publish scene readiness and files under one lock | −8 production, −28 testing | The model blocked delayed completions during a handoff, but all status reads acquired a lock. A million simulated visits did not measure contention or establish an in-game failure. |
| Share one runner for 469 more battle cases | +203 lines | The names and assertions still need to be written. A typed table helped on 85 cases with several inputs, saving 108 lines across 47 files. |
| Represent delayed particle changes with typed vector settings | 0 production | The added declarations offset the shorter importer and simulator. Velocity still needs multiplication before addition. |
| Share field animation tracks across character rigs | +392 production | The storage savings warrant a separate investigation. The current scheduler assigns one job per physical bank, so combining banks also reduces parallelism. |
| Cache all message spans for source recovery and localization | +135 production | Recovering partial data and admitting an executable have different error policies. The smaller design shares the validated program and keeps recovery private. |
| Combine actor tasks and active attacks into typed tracks | +64 production, +1 testing | A finished task can have live effects. Contact can retire the action before its queued transition runs. The trial matched 139,527 actor updates but still needed both lifetimes. |
| Publish the field bone palette before shadows, dialogue and effects | −33 production, +7 testing | Those systems would depend on the renderer publishing first and on local transforms remaining fixed until propagation. |
| Send player and companion commands straight from selection to launch | +7 production, +1 testing | Every accepted launch would publish its target. A combatant can change equipment or targets during pursuit, so launch needs its own check. |
| Share the expression parser between authored scripts and original scenarios | +50 production over the shared instruction table | The result still needs different grouping, indexing and error handling for the two output forms. |
| Put sprites and refractions in a single pool | −62 production, −3 testing | Each refraction grows from 128 to 272 bytes on this host. Advancing refractions in sprite order can also reverse which slot the next two effects receive. |
| Parameterize the enemy action row from import through combat | −61 production, +14 testing | Four generic parameters still leave the native callback decoder and the checks on each spawn’s model and weapons. |
| Use live encounter admission for progression fixtures | +3 testing | Admission increments participation and rejects missing group members. Several reward tests intentionally start at zero participation or refer to absent members. |
| Publish all field model state from one actor snapshot | −36 production | A model edit left the outgoing light one tick stale. The fixture expected RGB (49, 45, 63) and saw (45, 41, 60). |
| Publish battle models from a single draw stream | +19 production, +42 testing | Each model still needs independent readiness and failure reporting. A failed model can otherwise prevent the renderer from tracking healthy ones. |
| Project battle evidence directly into comparison frames | −42 testing | Recoil and effect checks still need the original capture. Keeping the projection alongside it raised median peak memory from 147,600 to 241,744 KiB for two synthetic 3,600-frame, eight-actor traces. |
| Replace the shared binary readers with direct field bindings | +496 production | Across 104 importer files the bindings still needed 224 ordered checks. The trial passed 127 unit tests and nine installed checks. |
| Bind native event arguments from declarations and share registration with both menu hosts | +15 production | All 233 wire entries and 149 authored signatures matched. Most reads already share a line with a gameplay decision. |
| Give the simulator the generic imported projectile record | −19 production, +28 testing | Callers still need to bind effects and contact rules. Of 1,340 imported tracks, every one has at least one entry requiring binding or interpretation. |
| Send battle model geometry directly from the CPU to the renderer | +20 production, −23 testing | The renderer still needs stable owner IDs until the GPU is ready. Particle removal can change draw order. The trial did not verify GPU output. |
| Introduce typed partial state comparisons across game and battle tests | +241 testing | Selective use saved 185 lines. The existing observation helper saved as many on the same cases. A new helper did report three independent failures together. |

The motion trial shows why a useful redesign can miss a source budget.
Across the 8,276 field animation banks in a fresh Steam import, shared
tracks would take less than 321 MB of the original 2.86 GB, counting mixed
banks in full. All 50,539 transformed clips matched after binding. In a
debug replay of 24 fields, 16 loaded more slowly with the existing job
threshold. These are isolated reader and binding measurements. Before
adopting this format, measure full field transitions with work divided
by clip and verify that a mod can still replace one clip independently.

## Decisions for the next change

### [resonance-presentation](../crates/presentation/src/lib.rs)

**Keep rendering separate from pose timing.** The [model loader](../crates/presentation/src/model_asset.rs)
shares joint order and inverse bind transforms in one skin. The
[renderer](../crates/presentation/src/native.rs) checks visibility once
per model before it visits the mesh primitives. A visible [UI
draw](../crates/presentation/src/field_ui.rs) sends changed vertices
directly to the frame buffer. [Weapons](../crates/presentation/src/field_weapons/choreography.rs)
can read a predicted pose without changing the displayed skeleton.

A [language change](../crates/presentation/src/language.rs) can select a
different mesh at the same path. Asking the asset server for that path
again returned the old geometry. Staging under a separate name and
publishing only after decode keeps the previous scene usable on failure.
In a two-way test a triangle's width changed from one to two and back
to one under the same handle. Previously bound instances retain their
immutable layouts until the next binding.

Images and models share the same final check. In a separate test the
English sign was still loading when the French library was ready.
Publishing at that point left a 13-pixel English image in the French
scene. Waiting for the old request to finish first gave the expected
2-pixel French image. The [installed test](architecture.md#checking-behavior-across-packages)
also switches between two character models with 68 and 70 bones.

The [party loader](../crates/presentation/src/loading/party.rs) gives
unfinished active members priority. A script can wait for an entire
fight. Treating the wait as a reason to interrupt reserve work caused
30 cancellations in a 60-update queue test. The same test now starts
and finishes both jobs without a cancellation.

Field, world and preview equipment use the same [pose
reader](../crates/presentation/src/sparse_animation/affine.rs).

The [glTF reader](../crates/content/src/media.rs) lets collision, animation
and rendering borrow the embedded buffer. In a cold classroom replay
including startup, the renderer opened 143 models. The former loader
copied 38,632,216 bytes of mesh buffers. Each of two battle replays
opened 1,161 models and copied 146,929,680 bytes. Borrowing removes
those copies. The initial read from the asset server remains and its
JSON bytes live until mesh assembly finishes. These figures measure
cumulative copies. They cannot establish peak memory or frame time.

[Field scenery](../crates/content/src/field/document.rs) previously parsed
the same JSON separately for doors and geometry on a cold load. The 509
installed fields have 502 such parts. A door's position depends on the
part's placement, so only its geometry can come from the shared cache.
Keep the CPU checks on all indexed nodes. The renderer visits the first
scene and may never encounter an invalid index in a different scene.

[World graphics](../crates/presentation/src/overworld.rs) now keep the
map when the party changes. The two maps start with Lloyd alone. The 32
[archived world saves](../tests/save-archive/README.md) include ten
different sets of party members, all larger than the opening party.
Previously a different set of character models invalidated all the
prepared terrain as well as the bodies and riders.

In a temporary extension of the save replacement test, start with slot
079. Load the 32 world slots in numerical order, then 002, 004, 002 and
079. Count the placements submitted by the world renderer after startup.
One placement can include several mesh parts.

| First 32 replacements | Previous renderer | Current renderer |
|---|---:|---:|
| Loads reusing the map | 19 | 32 |
| New terrain placements | 1,486 | 0 |
| New placements of all kinds | 2,830 | 42 |

All 36 captures matched byte for byte. The change costs 27 production
lines. Startup still warms both maps. The comparison covers the
replacement frames and does not measure continuous travel or frame time.

We also tested a change the stock saves lack. A temporary mod gave
Lloyd's pirate costume Colette's world model and rider. In copies of
slot 079 we alternated that costume with his default, keeping the same
party for 16 replacements on foot and 16 in flight. Each costume gave
a different picture in both modes. All 32 pictures matched the previous
renderer. It placed 3,520 terrain tiles again. The revised renderer
replaced just the body and rider each time.

The [renderer](../crates/presentation/src/renderer.rs) owns its passes.
Removing the disabled Bevy core pipeline also removed its lighting
dependency from the player build. Keep the saved field and battle
captures as checks on the final color output.

Hair and cloth now use the same [solver](../crates/content/src/secondary_motion/simulation.rs)
and vector types in combat and exploration. After initialization a
single step made zero heap allocations, down from three. Keep testing
the differences in gravity, damping and recovery. The field interpolates
the actor's turn across missed ticks. Battle applies acceleration in the
selected coordinate system.

The [player input system](../crates/presentation/src/input.rs) samples
each device once for the title, field, world and battle. It records
battle ports before merging the devices. The risk is the handoff between
scenes. A tap during preview loading can belong to a menu even after the
key is released. A held key must survive the handoff without producing
a second press. Check the [modal cancellation case](../crates/presentation/src/saves/title/tests.rs)
and a recorded trip from a field into battle after changing this schedule.

The [fixed schedule](architecture.md#scheduling-a-scene-change) makes
handoffs explicit. In a reduced schedule, four of eight registration
orders could visit travel before the clock. Two could spend a press
on the Load screen that it had just opened. The ordered schedule
passed all eight. An installed credits run also reproduced two
increments of saved play time on the final hold. The field now resumes
and advances time once. A pending scripted Game Over keeps replay input
until the terminal screen is ready.

[Battle publication](../crates/presentation/src/battle/prediction.rs)
prepares a single sample for the world and HUD. The sample changes on
recorder edits even if the request, clock and physical inputs stay put.
Across 120 Demon Fang updates the predicted frames matched the next
committed visits. Building the branch and its interpolation data required
no system allocator calls inside the prediction arena. A separate
[device system](../crates/presentation/src/battle/rumble.rs) releases
a suspended scene's motors before issuing the next vibration. Tests
observe device commands. Physical motor response is outside that check.

A trial replaced the separate scene clock decisions with a single owner.
The decisions still needed separate inputs. In 36,000 synthetic state
combinations they produced twelve different sets of results, including
cases where the field can draw but cannot advance. These combinations
measure the logic, including states that play may never reach.

The [material publisher](../crates/presentation/src/materials/stream.rs)
keeps a GPU slot and a dirty flag per surface. A visible draw reads the
asset for its pipeline and textures. A battle model can now fade in its
own slots, with separate previous texture offsets for each pass. The cost
is a lookup per visible draw. Check the first frame after a parked model
returns, as it can have missed several material changes.

Field and battle already share mesh loading and GPU skinning. The field needs script edits,
scenery layers and wing echoes. Battle simulation needs solved joints for hit detection,
weapon contacts and camera anchors. Moving its clock to the renderer would change gameplay.
Of 968 installed field body and outline pairs, 165 have different node records and 148
differ in mesh count. Share the solved transforms where the joint indices match and keep
each mesh layout intact.

### [resonance-importer](../crates/importer/src/lib.rs)

**Simplify publication and motion storage.** A full import prepares enemy [models](../crates/importer/src/monsters.rs),
[effects](../crates/importer/src/battle_effects.rs) and
[rules](../crates/importer/src/battle_enemies/owner.rs) together. Record traversal and
caption lookup have shared readers. Import and gameplay use the same caption and title
types. Field, skit and world conversion contribute to one [set of audio
bindings](../crates/importer/src/audio_fields.rs). The importer applies [hair and cloth
corrections](../crates/importer/src/corrections/motion.rs) when it writes a model.
A single [party roster](../crates/importer/src/battle_party_mappings.rs)
identifies all 63 costume slots. The importer keeps 55 distinct rigs and
skeletons through victory and event conversion. That costs memory, but it
avoids reopening a package and a staged model whenever another pass needs
the same body. Preserve the independent native bindings for comparisons.

[Field preparation](../crates/importer/src/field_core.rs) now observes
native calls for models, services, movie requests, session commands and
audio in the same pass. Only unresolved model references need the
additional party lookup analysis. Dialogue can request a bare voice ID,
while a field voice command needs an archive. Keep both cases in the
comparison when changing the shared reader.

[Field corrections](../crates/importer/src/corrections/scenarios.rs)
now use the scenario compiler to match and replace instructions. The
[importer](../crates/importer/src/script/patch.rs) relocates them with
audio, coordinates and input changes. Previously, a text substitution
could change the playable program after the importer had already
inspected its dependencies. The new pass rejects overlapping edits,
partial instructions and jumps into the middle of a replacement.

The label correction changed five readable scenarios among 67,672
imported Steam files. Compiling all 11 corrected scenes in each of
five languages reproduced the previous program bytes.

[GameCube music](../crates/importer/src/augment/music.rs) uses one
[checked instrument group](../crates/audio/src/cook/bank.rs) for the batch.
It reads the two program tables once, down from once per track. The reader
now checks all 112 sets of channel controls before the workers start.
Duplicate IDs or invalid controls in unused setups also fail the import.
The same 103 arrangements produced matching controls and scores across
170,197 first-play events and 164,714 loop events. Across 80 retail banks,
the two readers agreed on 2,441 sound cues and 21,411,605 decoded sample
frames, including loops.

Both US discs produced the same 1,139 files for the GameCube add-on.
All 103 rendered FLACs and 12 translated documents matched the previous
installation by hash. The preceding importer reproduced all 98 files
that differed from that installation. The changes included new prose,
defaults, palette tables and shared animation data.

Resolving each channel's sampler and accessors in the
44 changed models gave the same 3,827 channels and 515,545 keys. For
the 15 changed textures, the [runtime lookup](../crates/content/src/battle_effect/texture.rs)
agreed on all 983,040 combinations of palette and selector, including
unavailable choices. The enemy reader gave the same repeat flag when
the writer omitted its default.

The [Steam texture descriptor](../crates/importer/src/texture.rs)
selects the authored dimensions and the [DDS reader](../crates/formats/src/texture/dds.rs)
checks every mip before decoding any pixels. UI crops need only the base
image. Models keep the complete chain. The revised readers matched every
pixel across 15,481 Steam texture records and 14,106 installed KTX2 files.

Each [import](../crates/importer/src/source.rs) carries the native source,
the output stage and the prerequisites it can read. A translation works
from the English stage. A [focused update](#who-owns-a-partial-update)
can use an installed model without deciding which collection supplies it.

The [reader](../crates/importer/src/output.rs) preserves the original
bytes of loose documents. Typed reads use the value that the collection
reader already parsed. We checked the old conversion to text and back on
37,280 document rows from 1,228 collections. All values matched, including
the bits of floating point numbers. Refreshing ten enemies with each
importer produced identical sets of 67,672 files.

A trace of the previous importer recorded 13,087 reads of 2,788 distinct
documents on the main stage before packing. This excludes the separate
scratch directories for translations. Buffering every document could
avoid the temporary writes and the final read for packing. We kept
files on disk to limit the memory needed for staging.

The same source animation can be stored once per target rig because the
[binder](../crates/importer/src/animation/bind.rs) bakes in each skeleton's rest pose. A
shared motion bank would have to reproduce the unkeyed resets and respect individual
overrides. Measure the new reader, exporter and importer together. Loading fewer bytes can
still delay a field if the bank prevents parallel preparation.

### [resonance-game](../crates/game/src/lib.rs)

**Keep playable encounters together.** The [game](../crates/game/src/battle/simulation.rs)
prepares the simulation, audio and render inputs from one snapshot.
Previously a caller could pair the Martel Chamber Warden's actions with
the files for formation 2. That battle started without the Warden's
definition. The caller can no longer supply a second set of files.
The host supplies the recording used for both defeat timing and playback.

[Battle playback](../crates/game/src/battle/simulation.rs) now has one
update for live and predicted frames. Previously, two presentation
callers had to finish the simulation after stepping it. Skipping that
second call would leave particles unpublished and the shake and motor
clocks stale. The game now gives the host one opportunity to play the
cues with the unshaken camera. It replaces the frame only after delivery
succeeds. The renderer still owns the prediction cache and device timing.

The change cost 27 production lines and saved 26 testing lines. The
[defeat test](../crates/game/src/battle/lifecycle/tests.rs) now fails a
real notice request after releasing pause. The former failure callback
was used only by the test. A failed request invalidates combat. A later
failure while delivering a frame leaves the previous frame visible
until the host retires the encounter.

We ran the previous and current game updates side by side for 1,250
ticks in each of five encounters. The frames agreed both at sound
delivery and after shake and particle publication. All 6,248 available
predictions agreed with the live frames. Vidarr held two transitions.
The host recorded cues without playing audio. One run began with a
synthetic shake. Vidarr also moved the displayed camera independently
of sound positioning on eight ticks.

A separate victory run advanced two results pages and returned the
same party and random state on update 1,419. Each battle accepted its
own [completion token](../crates/battle/src/outcome.rs) and rejected the
other's. Check ownership separately when comparing the terminal frame.

When a healing spell loses its target, the caster speaks as soon as the
channel is free. The [prediction cache](../crates/presentation/src/battle/prediction.rs)
used to check current announcements against the previous tick's occupied
channels. It could miss a line or request one too early. The
[mixer](../crates/presentation/src/battle_audio.rs) now reports both
sets together. Both sets are inputs to the update and the prediction
cache. A queued line reserves its channel even before playback starts.
Only committed frames dispatch audio.

An isolated comparison of the feedback player reproduced both errors
by changing occupancy between visits. Both predictions now match the
committed responses. Across 32,257 visits with simulated audio activity,
the committed cues and the order of title credits stayed identical.
The [playback test](../crates/presentation/src/battle_audio/tests.rs)
checks the gap between a line finishing and its successor starting.

[Encounter capture](../crates/game/src/battle/encounter/named.rs)
and menu previews use the same [outfit](../crates/game/src/battle/encounter/outfit.rs).
When changing a costume, check the [wearer and the physical rig](#who-owns-a-battle-actor)
separately. Test both a fresh preparation and one with preloaded models.

[Selecting equipment](../crates/game/src/battle/encounter/common.rs)
retains only the files read for that selection. The encounter still has
to own the union of those inputs and the formation's first reads.
Startup now reads profile sounds, normal actions and Unison dependencies
from the admitted links. A new named voice no longer needs a second
registration. The [live encounter](../crates/game/src/battle/encounter/named.rs)
still selects learned techniques and fits the active character or doll.
[World entry](../crates/presentation/src/overworld/preparation.rs)
has a similar split. The resident world can contribute geometry to a
cinematic without lending it a script captured on an earlier entry.

Supplying preloaded rules to a fresh battle snapshot exposed a missing mesh.
The [regression case](../crates/game/src/battle/encounter/common.rs)
prepares a battle without first installing the startup files. The loaders
now collect the full selection in that case. In the installed probe the
capture grew from 350 incomplete paths to 3,024, covering five actors and
252 models. A separate comparison with the same startup bytes took 635 ms
to capture and prepare the battle, or 72 ms when reusing the matching
typed data. Those timings come from a single unoptimized run.

The [battle command page](../crates/game/src/battle/command/script.rs)
now selects the script and editor layers together. When an editor links
directly from the command strip, the controller retains the editor while
scripts see the strip. Comparing formation changes, Tech, Strategy and
cancel paths before and after the change gave identical images and state
at 45 frames and identical audio on both runs.

### [resonance-content](../crates/content/src/lib.rs)

**Narrow its responsibilities.** [Admission](../crates/content/src/resources/registry.rs) validates named definitions and
records link destinations. [Native bindings](../crates/content/src/library/metadata.rs)
support aliases and unique original numbers without scanning each table for every script
command. Only documents that a translation or script can edit keep a VM
value. An overlay can edit every document. Each [asset
snapshot](../crates/content/src/library.rs) applies the loading job’s cancellation and
diagnostics policy to its readers. Menus and combat share [Unison
eligibility](../crates/content/src/battle_unison.rs) and [title
records](../crates/content/src/titles.rs). Resources own their captions. An
[item](../crates/content/src/items.rs) shares its optional battle form with an encounter. A
[model](../crates/content/src/animation/skeleton.rs) shares its indexed rig across captures
of the same geometry.

Each [animation bank](../crates/content/src/animation/codec.rs) shares its skeleton and
decodes named clips on demand. Music, effects and voices share a [typed
selection](../crates/content/src/field_audio/document.rs) across capture and playback.

[Session preparation](../crates/content/src/session.rs) now takes the
selected library and a diagnostic policy. [Save previews](../crates/presentation/src/loading.rs)
can use it before the first scene has loaded. [Menus](../crates/content/src/menu_data.rs)
and combat share monster statistics. The Monster Book supplies labels
and a preview selects its own model. We still check for the six required
page documents when loading a playable package.

| Gameplay selection in the installed library | Names | Logical bytes |
|---|---:|---:|
| With monsters, figurines and their previews | 1,457 | 5,995,609 |
| With the six menu documents and script sources | 170 | 1,512,402 |
| Script sources only | 164 | 1,173,260 |

Disk reads for the last two selections both came to 1,173,260 bytes.
The library already held the documents. Removing the selection also
removed the need for a preview to construct a file snapshot. The
prepared party, menu, character progression and shared battle tables
matched the previous build with stock content and with Ghost Wolf,
Prism Cross and Martel Chamber enabled together.

One issue surfaced when we removed the test helper that selected
every document. [World cinematics](../crates/game/src/overworld/cinematic.rs)
consulted the menu's files to check a scene's completion effects. Now
playback checks the prepared scenes that will actually run. The
[fixture](../crates/game/src/overworld/session/tests.rs) supplies the
chain of scenes, including the follow-up to 516.

The [customization settings](../crates/content/src/menu_data/customize.rs)
declare 12 switches in three groups. The same names supply the option
rows, saved fields, reset defaults and the menu script's typed fields.
The [controller](../scripts/menu/customize.sym) and
[painter](../scripts/menu/paint/customize.sym) still map option numbers
to those names. A change to the row order needs a replay of both.
The switch check pressed each direction twice for every option and
compared the entire resulting draft after all 48 presses.

The [field roster](../crates/content/src/field/document/actors.rs)
gets its model catalogue from the reader that supplies its meshes.
An earlier caller could combine a modded catalogue with the previous
scene's captured bytes. The [override check](../crates/content/src/field/document/actors/tests.rs)
now verifies the model order and placement in both selections.

The [field model list](../crates/content/src/field.rs) now gives events and
graphics the same handles and ordered parts. The [event package](../crates/resonance-events/src/resources/scene.rs)
owns the shared animation clock. Scenery can supply a fallback until the
first actor arrives. That actor takes over the fallback while scenery keeps
its own playback time. In a temporary mod the old and new code both gave
the actor 58 ticks, the scenery 7,380 and a third actor 58. Adding that
model went from rebuilding 72 existing event models to rebuilding none.

We compared 81 bank selections and 21 model additions with the previous
build. All 102 agreed on the captured file names, model bindings, effective
durations and motion checks. In the 11 installed fields that permit
dynamic selection, 44 bank requests cloned 2,089 actor records instead of
3,596 and rebuilt 2,089 event models instead of 3,630. The other ten fields
were extra probes using the same API. The requests were chosen to vary
the number of targets. They do not measure how often a player sees a load.

A separate [renderer](../crates/presentation/src/field_resources.rs)
check used prepared stand-ins for graphics plans and held readiness back
for four updates. Two callers waited for one bank. Seven of 78 actors
changed and all 153 parts kept their plans. The callers resumed in order.
The refactor added two production lines and 15 testing lines overall,
including changes to content validation. The game dropped 211 production
lines while events gained 193. Most of that change moved responsibility.

The [language check](../crates/content/src/library/editable/check.rs)
shares fixed collection members across selections. This added 64 production
lines and took the metadata module to 1,026 lines. The [memory comparison](architecture.md#consolidation-results)
justifies the extra work for large libraries. The cost is a rule that every
new kind of metadata edit must declare its targets before composition.

### [resonance-battle](../crates/battle/src/lib.rs)

**Keep the simulation boundary, simplify state.** The [actor setup](../crates/battle/src/prepare.rs) includes its target policy and optional
model. Predictions share prepared rules and palettes. Repeated [particle
spawns](../crates/content/src/battle_effect/timeline.rs) share their settings. Each prepared
[program](../crates/battle/src/effect/prepared.rs) retains the captured particle definitions
it uses. The scheduler resolves random draws and attachments as the particles appear.

The [ledger](../crates/battle/src/ledger/achievements.rs) owns settlement
facts by actor slot. AI knowledge and discoveries the player earns stay
distinct. [Combat](../crates/battle/src/state.rs) keeps all attacker
contributions in one matrix. Each victim has its own row. The public
actor frame still occupies 792 bytes here, down from 816 before hit
counts left the frame.

An eight-actor fixture took seven allocations to activate, down from
18. Cloning the battle for prediction took four, down from 14.
Allocated bytes per clone rose from 12,128 to 12,160. Clone allocation
counts stayed at four for two, 16, 70 and 256 actors. These figures
measure the simulation alone, excluding the renderer and installed
artwork.

A valid attack track could hide a weapon and stun its owner in a single
visit. The deferred visibility command ran after the rig had been
restored and the weapon was still hidden 192 ticks later. A same-tick
replacement could also reject the next action's temporary weapon.
[Stage release](architecture.md#interrupting-an-action) now restores
the rig immediately. Five previously failing fixture sequences and two
controls passed. These were constructed attacks. We have no evidence
that the stock game triggered those sequences.

With identical inputs across 987 battle tests, the actor and ledger
changes preserved 139,527 actor observations, 9,762 action transitions
and 11,959 pose visits. After expanding the interruption case, moving
the scene reservation to the actor preserved all 139,533 observations,
9,764 transitions and 11,966 pose visits in the expanded run. These
are comparisons between implementations. The [Dolphin measurements](../tools/oracle/README.md#recorded-combat-clocks-and-cameras)
supply independent expectations.

A combat pass owns pending hits and transitions, including interruption and rollback. Combat
checks the [active EX effects](../crates/content/src/menu_data/ex_skills.rs) directly.
Attack execution uses one [schedule](../crates/battle/src/attack.rs) with a separate
recovery task for a successful hit. Changes to movement or interruption can still span
[actor state](../crates/battle/src/state.rs) and the [player
model](../crates/battle/src/model/player.rs). Test who owns the clock for each interrupted
action, especially where a pose outlives the attack.

### [resonance-events](../crates/resonance-events/src/lib.rs)

**Separate script hosting from scene policy.** The
[party](../crates/resonance-events/src/party.rs) and each member use the
same copy-on-write type as the inventory, battle records and discovery
history. A menu that changes one member copies the roster of handles and
that member. The other eight members of a full roster remain shared.
Saves still contain ordinary records, lists and maps. Content that
temporarily loses its definition keeps its own
[saved references](../crates/resonance-events/src/party/recovery/inactive.rs).

The [field script host](../crates/resonance-events/src/authored/task.rs)
now checks the scene and task signature while preparing each entry
point. [Field preparation](../crates/game/src/authored.rs) compiles
each selected module once. A station script used by two interactions,
a field service and the field entry took one compilation instead of
three. The callers shared the same program and retained distinct entry
points. Private tasks, missing tasks and bad arguments still failed at
preparation. Editing a script in a new selection must leave the previous
selection playable.

Across [84 archived saves](../tests/save-archive/v33.zip), the median
number of allocations for changing one member's HP on a cloned party
fell from 264 to 27. Changing all nine went from 264 to 140. Advancing
the field clock went from 139 to six. These measurements used the
deserialized parties before rebinding their content. In all 1,008 trials,
serialized party records matched the earlier implementation byte for
byte and survived reload.

There are costs to sharing. An edit touching every member, the inventory,
books, skits, travel and battle records took 19 extra allocations.
Changing just the movement phase on a clone now costs six allocations
at the median. Editing a standalone preview copy of a member cost
one extra allocation. An ordinary [field tick](../crates/resonance-events/src/scheduler.rs)
also advances the party's travel clock, so both edits share one copy.
Constructing a new nine-member party in the synthetic fixture took 38
allocations instead of 18.

A skit borrows its parent’s resources to prepare its own session.
Scripts use the same typed resource keys as gameplay. A
[batch](../crates/resonance-events/src/effect.rs) assigns sprites and refraction pulses from
the same free slots. The event host still supplies the character context for titles and
costumes. [Voice waits](../crates/resonance-events/src/wait.rs) now follow the same
prediction branch as queued playback.

[Party progression](../crates/resonance-events/src/party.rs), [native
commands](../crates/resonance-events/src/native.rs) and [emission
schedules](../crates/resonance-events/src/emitter/stream.rs) still share a package. A new
command should decode once and call the same operation as a scripted task. Check suspension,
completion and cancellation together.

Of 149 authored command registrations, 45 directly forward to original
commands. Another 41 adapt the arguments or results. For example, several
[typed camera calls](../crates/resonance-events/src/authored/camera.rs)
use a single original property query. Keep the distinctions that let
the compiler reject a flag where the script needs a measurement.

### [symphonia-script](../crates/symphonia-script/src/lib.rs)

**Keep compiler and VM together.** The compiler and VM share instructions and type information. The
[game](../crates/game/Cargo.toml) and [content](../crates/content/Cargo.toml) enable runtime
compilation of edited sources through the compiler feature. A
[capture](../crates/content/src/prepared.rs) can reuse an unchanged module's
syntax when a different module changes. It still resolves imports again.
Only an identical selection can share the whole index and its standard
symbols. In a live library, 32 edits to an imported file included syntax
errors and cycles. Each new preparation agreed with a fresh compilation
while the active program stayed unchanged. See the [allocation counts](architecture.md#runtime-compilation-and-saves).

The [native command catalogue](../crates/symphonia-script/src/native.rs) supplies numeric IDs
and signatures without an intermediate trait. Operand names, script
types, actor slots and asset families travel together. The
[compiler](../crates/symphonia-script/src/compiler/compile/declarations.rs)
shares layouts when a field type appears repeatedly. Comparing two
independently compiled screen interfaces can still revisit the same
nested fields. The [link check](../crates/game/src/menu/script/catalog.rs)
compares both the type names and the layout of their values.

[Scenario analysis](../crates/symphonia-script/src/scenario.rs) and the
[VM](../crates/symphonia-script/src/program.rs) share the reachable instruction graph. The
[source renderer](../crates/symphonia-script/src/compiler/scenario/decode.rs) must preserve
unreachable code for binary round trips. Across 984 installed scenarios this accounts for
499,476 instructions in addition to the 6,622,493 reachable ones.
The importer now hands the renderer an immutable program and its own
analysis together. The renderer recovers the remaining instructions on
a private copy. This avoids decoding the same 984 programs twice while
keeping the independent reassembly and byte comparison.

[Native call analysis](../crates/symphonia-script/src/scenario/calls.rs)
now takes its operations from the same graph as its control flow. Field
setup examines all [special cases](../crates/resonance-events/src/native.rs)
against the original linked code before applying any changes. The VM
keeps partially evaluated arguments below the callee’s locals during a
nested call. This saves an allocation but requires separate limits for
locals, pending arguments and live expressions.

The analysis keeps a sparse index of branches and continuations. Readers
can now walk a basic block directly. A trial over 984 scenarios included
three walks per script, source recovery, replay and 64 finite lookups.
The branch index increased allocation requests during decoding by 11 MB.
Across the whole trial the total bytes requested fell from 9.58 GB to
8.39 GB. The largest proportional saving came from the finite lookups,
which requested 1.74 MB in place of 182 MB. These totals include repeated
allocations and cannot be used to estimate peak memory.

The [VM](../crates/symphonia-script/src/vm/memory.rs) and [saves](../crates/resonance-events/src/persistent.rs)
now share a typed asset cell. Menu snapshots share the 64 KiB bank until
its bytes change. An ordinary controller tick requested 701 bytes in the [stock menu
probe](architecture.md#runtime-compilation-and-saves), down from 66,741.
Test writing through a snapshot and editing a field script during play.
The runtime compiler must pick up the edit without a new import and
recover cleanly when the edit is invalid.

### What the paired checks can prove

The [Dolphin comparisons](../tools/oracle/README.md#paired-replay) have a
separate problem. The 99 paired cases still pin version 1 native inputs.
Even at the start of this refactor the runner already required version 2.
In a trial, 82 cases could express their inputs with current steps.
Replaying the Synopsis route on an available save captured the list at
update 301 after 300 requested inputs. Preserve the reference timing and
the original saves when revising these cases.

[Main, statistics, Status, Manual and Synopsis](../tools/oracle/src/pair.rs)
now read the same flat script slots the native recorder writes.
With an available save, 32 comparisons against constructed reference
words passed. Removing one required observation or changing a reference
word failed every comparison.

A second run covered 41 captures of Strategy, its name editor, Equipment,
Collection, World Map, Manual and Synopsis. Another 42 Tech and Unison
captures matched the constructed navigation values. Those comparisons
still failed overall because the recorder lacks required animation data.
The report lists each missing observation. Both runs used constructed
reference words. The pinned saves and Dolphin states were unavailable,
so neither run establishes parity with the original game.

The same approach covered 33 new captures of Customize, Items, EX Skills,
Monster List and Figurine Book. The latter used a temporary save with
two available figurines. The comparisons rejected 288 changed or missing
observations, including an omitted animated mesh. Nine Unison navigation
samples rejected 54 alterations. These are checks on the comparison
code using constructed reference values. The full Unison check still
requires its missing animation observations.

The independent [combat recordings](../tools/oracle/README.md#recorded-combat-clocks-and-cameras)
come from a different archive. Checking the compact rows against that
archive rejected 264 altered spell records and 140 altered camera records.
The projection check covers offscreen centers as well as visible ones.
Eleven centers failed the depth test in both consumers, and the remaining
131 agreed with the original matrices within 0.003 pixels.

The [native replay receipt](../tools/oracle/src/pair/native.rs) was exercised
with a two-frame GPU recording. Reusing the recording after a failed
comparison worked. Changing a frame invalidated the recording. The missing
matching original states still prevent an end-to-end version 2 comparison.

## Boundaries worth keeping

- [Preloading party gear](../crates/presentation/src/loading/party.rs) can
  postpone an error on a reserve item. The [equipped field weapon](../crates/presentation/src/field_weapons/equipment.rs)
  needs its own animation check and a deadline. Test both paths when
  changing the shared equipment reader.
- In the installed Steam library all 509 field collections include a
  script and other field data. In 257 enemy collections model, rules or
  effect data share a file. The [publisher](../crates/importer/src/publication.rs)
  must retain rows and translations outside a category refresh. A full
  cook can validate the same output without relying on old content.
- The [battle model fixture](../crates/battle/src/model/tests.rs) pairs
  each actor with its rig. Use it for setup. Keep combat, pose and
  presentation clocks explicit when a test checks that one advances
  while another stays paused.
- [Validation](../crates/content/src/lib.rs) can attach a message to a
  failed guard. Keep typed cancellation errors intact. The
  [script host](../crates/resonance-events/src/lib.rs) converts service
  errors at the VM boundary so the VM can report the script location.
- [Import publication](../crates/importer/src/publication.rs) opens the
  library and checks media references. The full
  [menu catalogue check](../crates/content/src/menu_data/presentation.rs)
  runs in tests. A [live menu](../crates/game/src/menu.rs) admits optional
  pages on demand so an incomplete page does not disable unrelated screens.
- The [menu controller and painter](../crates/game/src/menu/script.rs)
  share 98 script calls. Keep access to mutations with the controller.
  In particular, changing the party leader uses a formation slot in a
  menu and a character identity in the [field](../crates/resonance-events/src/authored.rs).

## Evidence

Use `python3 tools/check-architecture.py --details` for line counts.
Changes are relative to `fbcbda298`. Count the former
`symphonia-script-compiler` with `symphonia-script` at that checkpoint.
The MPEG decoder has its own nested manifest. The website contributes
to the Rust total and has a separate lockfile.

Normal dependencies count distinct package names and versions reachable
for a default build of each member on this Linux host. The count excludes
the member itself. These dependency sets overlap.

| Package | Production Rust | Test Rust | Production change | Test change | Normal dependencies |
|---|---:|---:|---:|---:|---:|
| resonance-presentation | 74,120 | 49,367 | −3,838 | −17,530 | 364 |
| resonance-importer | 45,853 | 5,923 | −1,060 | +103 | 159 |
| resonance-game | 45,100 | 46,821 | −151 | +743 | 92 |
| resonance-content | 40,112 | 15,109 | −294 | +195 | 83 |
| resonance-battle | 37,842 | 44,587 | −868 | −1,345 | 84 |
| resonance-events | 29,615 | 12,954 | +96 | −1,124 | 84 |
| symphonia-script | 18,541 | 4,603 | +26 | −175 | 22 |
| resonance-audio | 9,206 | 6,929 | −180 | +22 | 38 |
| symphonia-constants | 3,847 | 156 | −204 | 0 | 8 |
| resonance-oracle | 4,239 | 17,576 | +232 | +15,991 | 117 |
| resonance-website | 2,914 | 2,086 | 0 | −342 | 157 |
| resonance | 2,293 | 931 | +34 | 0 | 405 |
| resonance-formats | 2,225 | 427 | +235 | 0 | 13 |
| asset-schema-derive | 1,193 | 0 | −299 | −27 | 4 |
| plmpeg | 1,256 | 0 | 0 | 0 | 0 |
| resonance-media | 886 | 585 | −103 | +18 | 50 |
| resonance-script | 840 | 3,849 | 0 | −479 | 111 |
| resonance-script-content | 230 | 107 | 0 | 0 | 9 |

Including each package itself and its development dependencies, the
battle comparison tests previously needed the presentation graph of 420
packages. The oracle tool now reaches 170 and game tests reach 98.
Neither graph includes Bevy or wgpu. Presentation tests reach 383.
Their audio and texture fixtures enable the encoders directly in the
[test dependencies](../crates/presentation/Cargo.toml). Building the
presentation tests alone checks that they can run without the importer.
These are package counts from `cargo tree --edges normal,dev` on this
host, separate from the normal dependencies above.

For example, to reproduce the game dependency set, run

```sh
cargo tree --offline --locked --edges normal --prefix none -p resonance |
  awk '{print $1, $2}' | sort -u
```

This list includes the game itself. Changing the target platform or enabled
features can change it. The lockfile also includes other programs, build
tools, tests and platform dependencies.

The game reaches 405 dependencies. Of those, 213 appear exclusively
through Bevy, its window backend or wgpu in this build. To check the
remaining paths, repeat the command above with
`--prune bevy --prune bevy_winit --prune wgpu`. There are 192
dependencies left, plus the game. Pruning hides paths in the current
graph. Replacing a renderer would also introduce dependencies and could
change Cargo feature selection.

### What reached the executables

Immediately before removing the obsolete audio converter helpers,
12,030 functions and methods accounted for 234,779 production lines.
We matched each function to the first group below that had a linked
symbol in its source range.

| Linux test-profile build | Additional production lines |
|---|---:|
| Game | 176,527 |
| Four other workspace executables | 49,720 |
| 32 examples | 5,290 |
| 32 test binaries | 1,983 |
| No matching entry address | 1,259 |

Use `cargo build --profile test --workspace --bins` and
`cargo test --workspace --no-run` with line tables and incremental
compilation disabled for workspace members. Match the first address of
each text symbol from `nm -n --defined-only` through
`llvm-symbolizer --no-inlines --functions=none` to its enclosing
function. Count overlapping spans once. This excludes the website,
build scripts and procedural macros. Inlining and platform selection
can hide functions, including MPEG decoding and Windows crash reporting.
The result gives leads for a source review. It cannot establish what
executes in a playthrough or what can safely be removed.

The native command catalogue uses the `pastey` procedural macro to give
Rust enum variants and script functions their respective naming conventions.
This adds one build dependency to the game and media trees. The workspace
lockfile already contained that package.

[Checkpoint comparisons and verification commands](architecture.md#measuring-a-change)
