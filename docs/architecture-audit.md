# Architecture audit, 1 January 2027

> This is the pre-redesign audit. Its measurements, line references and
> verdict describe the tree before the fixes. See the [resulting ownership
> rules](architecture.md#ownership-across-transitions) and [current package
> review](package-review.md) for the follow-up.

**Verdict — keep the package structure. I would hold off on calling the whole
codebase great.** A battle can run without a renderer, a mod can compile at
runtime without the importer, and a save can be replaced safely. Those are
substantial wins. Yet opening and closing a menu can change rewards, an
artwork refresh can change a running script and a successful import can
break another language. Each example has two different answers to a
question that should have one owner.

I would spend the next round on the decisions below. Another package merger
or a line budget would do little for these failures.

| Priority | Decision and owner | Evidence required to close it |
|---|---|---|
| 1 | [Protect installed data](#protect-installed-data) in importer publication and player preferences | A failed write preserves the last usable files. Every installed language can open after a successful update. |
| 1 | [Make device recovery safe](#recover-audio-without-losing-the-tail) in audio | Every supported output queue can resume from its audible position. A draining voice cannot report completion early. |
| 1 | [Settle combat once](#settle-combat-once) in game | Victory, escape and menu entry agree on consumed equipment and legal vitals. A cancelled menu has no effect on rewards. |
| 1 | [Use gameplay preparation for mod checks](#check-what-the-game-will-run) in game and content | The three malformed overrides below fail before play. Valid live edits still compile on the next entry. |
| 1 | [Protect the evidence](#make-the-coverage-independent) in oracle before more sweeping rewrites | The verifier catches a missing cast and an omitted effect independently, even with matching totals. |
| 2 | [Keep one version of a scene](#keep-one-version-of-a-scene) through media and language changes | Loading art cannot change a script result. A new weapon uses the current library. |
| 2 | [Separate drawing, input and elapsed time](#separate-drawing-input-and-elapsed-time) in presentation | Skipping draws preserves opacity. A replay can unpause a movie. Preparation latency cannot change presentation age. |
| 2 | [Close interrupted work](#close-interrupted-work) in battle and events | Interruptions and failed steps release their state. A replay keeps its time source across transfers. |

Priority reflects impact, reach and the cost of trusting a false success.
The findings below distinguish player paths, custom content, isolated API
probes and source review. No production fixes were applied during this audit.

## Scope and evidence

This is the working tree **on top of** `fbcbda298`, including pending files.
Fifteen parallel reviews covered the packages, then focused experiments
tested the claims. The [package review](package-review.md) explains the
design. This audit asks which guarantees survive a change of state.

| Same counting method | Original `0d8ec94cc` | Checkpoint `fbcbda298` | Audited tree |
|---|---:|---:|---:|
| Production Rust | 380,905 | 326,686 | 318,753 |
| Test Rust | 267,059 | 215,960 | 210,838 |
| All Rust | 647,964 | 542,646 | 529,591 |
| Workspace packages | 30 | 18 | 17 |
| Locked packages | 623 | 597 | 595 |
| Files over 1,000 lines | 128 | 87 | 81 |
| Production functions over 150 lines | 193 | 91 | 84 |
| Production functions over 500 lines | 15 | 0 | 0 |
| Repeated ten-line windows | 266 | 5 | 5 |

The [counter](../tools/check-architecture.py) classifies test modules and
paths with the existing formatter. Rust totals include the separate website.
The opening essay estimated 392,737 production and 281,883 test lines on a
different snapshot. The table uses reproducible Git baselines for both deltas.

- **Reran** the locked offline workspace suite with 3,517 passes and 504
  ignored, the separate website suite with 27 passes and the Python oracle
  suite with 164 passes. Formatting, diff whitespace, dependency direction
  and all five feature checks passed.
- **Rechecked prior results** against the same 1,745 Rust sources. They
  cover 157 distinct opt-in tests including 246 Unison combinations. All
  117 compared outputs matched their earlier baselines, including 55 images,
  60 JSON files and two audio files. These comparisons detect change from
  Resonance's own baseline. This audit did not rerun the full GPU captures,
  play through the game or test physical audio devices.
- **Separate failing check.** [The change-size tool](../tools/check-change-size.py)
  compares against `37ac9ebd`. Growth outside constants and importer size
  exceed its older limits. This is separate from the [build workflow](../.github/workflows/build.yml#L131).
  Keep a clear distinction between measured trends and enforced rules.
- **Focused experiments** used scratch libraries, copies of code and
  instrumented tests. A passing scratch repair helps identify the cause.
  The checked-in fixtures, installed game and player files were left alone.

## Protect installed data

**Localized field loss, reproduced using the actual partial updater.**
In a two-field library, the French definition of field two referenced
`fields/one/collision.glb`. Both selections opened. Refreshing field one
[retired its optional collision mesh](../crates/importer/src/field_core.rs#L193).
[Publication](../crates/importer/src/publication.rs#L119) opened the default
English selection, committed and dropped the backup. French then failed
on field two. Running the [existing selection loop](../crates/content/src/library/editable/check.rs#L13)
before commit in a scratch copy rejected the candidate and restored the
old script and mesh. Use the same rule for every installed selection before
releasing the backup. This exercised publication with synthetic inputs,
without decoding a disc.

**Regrouping changes the result.** Renaming only the collection supplying
a French effect to `translations.collection.jsonc` left a valid library.
After augmentation the localized Indignation program count fell from one
to zero. Moving a terrain collection separately lost a required lookup.
[Augmentation](../crates/importer/src/augment.rs#L91) hands a path to the
converters. Give them the [installed member index](../crates/importer/src/output.rs#L41)
already used for partial updates. Also review [combined installs](../crates/importer/src/bin/resonance-import.rs#L148).
By inspection the base commits before optional layers. A late failure
needs either rollback across the installer-owned set or an explicit partial
result that keeps stale generated layers disabled.

**Settings can prevent the next launch.** A child process running the
[preference methods](../crates/presentation/src/config.rs#L82) wrote a valid
3,580-byte configuration. Limiting the next write to 13 bytes left only
`message_speed`. Commit returned an error, the applied settings remained
active and reloading failed to parse the file. The [startup path](../crates/presentation/src/lib.rs#L442)
propagates that error. Applied settings can also compare equal on the next
update, suppressing a retry. Reuse the [synced temporary file and replacement](../crates/formats/src/save/slots.rs#L75)
used for saves. Track unsaved preferences separately and persist a language
choice once the switch succeeds.

## Recover audio without losing the tail

**Reproduced with simulated callbacks.** The [output worker](../crates/audio/src/playback/output.rs#L236)
can queue three device periods while retaining about half a second of
source audio, 16,014 frames. Four audible callbacks followed by suspend
and resume at 48 kHz and 512 frames gave these results with zero additional
backend delay.

| Device rate | Period | Unheard source frames | Resume |
|---|---:|---:|---|
| 48 kHz | 512 | 1,194 | Passed |
| 48 kHz | 8,192 | 16,536 | Failed |
| 44.1 kHz | 8,192 | 18,122 | Failed |
| 8 kHz | 2,048 | 24,804 | Failed |

[Device recovery](../crates/presentation/src/audio_output.rs#L331) treats
the failure as fatal. Bound the queue or retain all frames since the
audible cursor, accounting for resampling, backend latency and supported
periods. On reconnect also compose device loss with the current player
pause. The saved pause value can become stale if F7 changes it during
disconnection. That last case comes from inspection.

**Early completion, reproduced concurrently.** For an 80-frame clip and
a 160-frame render with the device clock frozen at zero, `empty()` briefly
became true and then false in 21 of 25,000 trials and again in two of
25,000 on a repeat run. The voice returned to
`Draining` with zero frames heard. This demonstrates an ordering race.
The count depends on scheduling and says little about player incidence.
[The mixer](../crates/audio/src/playback/mixer.rs#L320) publishes the end
before publishing the last source span. [Movie playback](../crates/presentation/src/movie.rs#L411)
treats an empty voice as unlimited elapsed time. Publish the last span
before completion, keeping a temporary shortage of samples distinct from
the end of a clip.

## Settle combat once

**Reproduced with valid custom equipment.** A real Reverse Doll override
passed strict loading, party validation and encounter preparation with
consumable rescue, +50% XP, double Gald and +50% maximum TP. None of the
530 installed items combines consumable rescue and these bonuses. Separate
battle lifecycle probes isolated the bonuses using an injected lethal hit.

| After rescue and the same victory | XP awarded | Gald awarded |
|---|---:|---:|
| Continue immediately | 32 | 202 |
| Open Strategy and cancel | 22 | 101 |

[The combat snapshot](../crates/game/src/battle/results.rs#L680) removes
the consumed item. [Reward modifiers](../crates/game/src/battle/results.rs#L891)
still read the old party. Opening a menu synchronizes that party, so a
cancelled operation changes the answer. In the TP case, 100/120 became
100/80 after item removal. Victory failed validation. [Escape](../crates/game/src/battle/results.rs#L265)
committed an invalid in-memory party that fails admission to the next
battle. Escape itself did not write a save.

Make the game derive one party for this boundary. Apply all consumption,
[clamp vitals](../crates/resonance-events/src/party/stats.rs#L85) against
the resulting loadout and use that party for rewards, menu entry and exit.
A scratch version produced 22 XP, 101 Gald and 80/80 TP on both paths
and passed 69 existing result tests and two probes. The key guarantee is
that cancelling the menu cannot change settlement. Original-game evidence
cannot prescribe bonus semantics for this custom combination.

## Check what the game will run

**Reproduced through the player CLI.** With default mods disabled, three
separate test layers together passed `--check-mods --all-languages` for
all ten language pairs. Each reported 28,341 documents and three overrides.
These are the smallest inputs to repeat the checks against the Steam library.

| Override | Change | Independent observation |
|---|---|---|
| `scripts/world/rules.sym` | Replace all rules with a field script containing only a public empty `placeholder()` function. | [World preparation](../crates/game/src/overworld/scripts.rs#L314) failed on missing `refresh`. All five hooks were absent. |
| `fields/ymir-forest-0520/scenario.sym` | Declare entry `vanished` with `hello` as the only task. | Both scenario capture and the script CLI rejected the undefined entry. |
| `cooking/recipes/sandwich/recipe.patch.sym` | Assign `std::list::remove(edited.required, 0)` to `edited.required` in the generated recipe patch. | [The recipe validator](../crates/content/src/menu_data/cooking.rs#L60) rejected it. [Session preparation](../crates/content/src/session.rs#L134) succeeded. With empty inventory, `Party::cook` returned HP recovery 4 and zero ingredients. The stock recipe returned `MissingIngredients`. |

The cooking result comes from the actual party API. The full interactive
menu route was outside that experiment. The [player check](../apps/resonance/src/assets.rs#L152)
delegates to [menu linking](../crates/game/src/menu/script/catalog/link.rs#L54),
which skips world rules and only needs scenarios with interaction bindings.
Give the game responsibility for checking affected executable roots through
the same preparation calls used at entry, including changed imports and
localized parts. Keep optional screens lazy. Put local recipe constraints
and cross-references in [the typed resource checks](../crates/content/src/resources.rs#L43)
shared by player and tools.

**Two compiler discrepancies also reproduced.** The world host accepted
private functions with the right slot counts and the wrong types, including
`records_visit(i32) -> string` and `music(f32, bool) -> bool`. Check the
resolved signatures of the five root functions before flattening, preserving
the supported integer and music forms. Share that contract with the script
tool. For an enum with `A = 5, B(i32) = 20, C`, authored code emitted 21
for C while a scenario emitted 6 from the same source. [Scenario selection](../crates/symphonia-script/src/compiler/scenario/catalog.rs#L54)
skips payload variants before numbering. Use [the compiler's numbering](../crates/symphonia-script/src/compiler/compile/declarations.rs#L396)
first, then filter. All 9,410 installed standard members inspected had
explicit scalar tags.

**Cost of the next mechanic.** An existing meal effect can be changed with
a typed patch alone. Adding a new one couples [Steam bit and caption order](../crates/importer/src/cooking.rs#L85),
the content enum, [party policy](../crates/resonance-events/src/party/cooking.rs#L135)
and [menu payload width](../crates/game/src/menu/script/cooking.rs#L138).
Make the native mapping explicit so new author-facing effects cannot
renumber imported ones. A custom magic-defense meal queued a buff that
[battle entry excludes](../crates/game/src/battle/conditions.rs#L234).
The original intent needs evidence before changing that behavior.

## Make the coverage independent

**The strongest evidence against declaring victory is a test of the tests.**
In scratch copies, replacing both arte 138 rows with 137 and removing all
19 effect checks still passed both [archive verification](../tools/oracle/combat_recordings.py#L63)
and the [native replay test](../crates/game/tests/battle_preparation/physics/residents.rs#L35).
The verifier still counted 57 snapshots, 35 casts and 142 projections.
Checked visits fell from **38,223 to 10,176**, a loss of 73.4%. This shows
that coverage can disappear silently. It gives no reason to infer that
the current recorded outcomes are wrong.

Both checks let the same editable row select the command, determine
whether an effect matters and shorten the interval to inspect. Two spells
can agree at the sampled endpoints. Preserve the independent observations
and change how coverage is established.

1. Bind each original state and native selector to the expected actor and
   arte. Check the full roster, including distinct selectors for 137 and 138.
2. Derive required effects and expiry intervals from the raw trace. A missing
   expectation should produce a specific failure. Check the two mutations
   separately to prove both protections work.
3. Check fixture structure on public builds. Run the existing private replay
   against original samples where the assets are available. Keep comparison
   to the prior renderer as a separate regression check.

**Paired runs have a second gap.** All 99 historical paired cases, covering
6,400 frame rows, use v1 inputs. The [runner](../tools/oracle/src/pair.rs#L36)
requires v2. This is [documented](../tools/oracle/README.md#L26). Register
a small set of new v2 cases with verified starting state, timing and visible
outcomes. There is no need to support the old format. The [reuse path](../tools/oracle/src/pair.rs#L270)
also takes a native binary hash from an earlier report without checking
completion and case and recording digests. Eight inspected recordings lacked
the identity field being read. Require evidence that the native run finished
and bind it to its binary, content, inputs and output bytes. A legitimate
comparison failure should remain reproducible.

## Keep one version of a scene

**Runtime compilation works.** A retained program returned 41 across an
imported helper edit. New preparations returned 42, rejected two invalid
edits, then recovered to 43. Keep the [source cache](../crates/content/src/prepared.rs#L151)
and the runtime compiler. The weak point is what a live scene installs.

**Reproduced at the live game installation boundary.** A landmark and its
menu together set flag 42 in a complete version and 72 after both scripts
changed. Installing the second package in a running first world set **62**.
The [artwork refresh](../crates/presentation/src/new_game/media.rs#L236)
can prepare fresh sources. [Live installation](../crates/game/src/overworld/session.rs#L226)
replaces the menu and resources while the previous landmark task remains.
The experiment exercised the game call directly, without running a full
Bevy session. Keep the scene's executable sources, linked controllers and
tasks together when adding artwork. Recompile on fresh entry or a coordinated
switch, consistent with the [authoring contract](../apps/website/modding/src/scripts.md#L209).

**Reproduced during language switching.** A French override changed a
Wooden Blade model transform from 19.6242 to 39.6242. The live model held
39.6242, yet a newly instantiated weapon still used 19.6242. [Language
publication](../crates/presentation/src/language.rs#L587) changes the model
while the [equipment cache](../crates/presentation/src/field_weapons/equipment.rs#L178)
retains its old layout by item key. Invalidate affected plans and pending
loads with the same library change. Previously bound objects can retain
their old resources where the scene requires it.

## Separate drawing, input and elapsed time

**Draw frequency changed CPU visibility.** An isolated probe used installed
Martel Temple 1 scenery, real fade logic and synthetic camera poses. With
yaw 27° then 28°, drawing both visits yielded opacity 127. Drawing only
the last yielded 0. Returning from a settled 28° through 28° then 27°
yielded 128 versus 255, on opposite sides of the layer's cutoff of 129.
No final GPU pixels were measured. [The draw cache](../crates/presentation/src/battle_view/interpolation.rs#L112)
mutates committed opacity. Advance it once per [committed visit](../crates/presentation/src/battle_view.rs#L983)
and let interpolation read the result. Predicted draws should be disposable.

**Story movie replay stalled with both input devices.** After the first
classroom movie request in [new game](../crates/presentation/examples/scenarios/new-game.json),
hold Menu for one update, release for one, then press Menu for one.
The [replay check](../crates/presentation/src/saves/replay/scene.rs#L128)
waits for [active playback](../crates/presentation/src/movie.rs#L233), so
pausing blocks the release and resume inputs. The actual story script with
an offline mixer stopped at step two for keyboard and controller. A scratch
change allowing input while the movie owns its output resumed both on tick
three and reached capture step five. This is a replay failure. Live keyboard
controls were outside this test.

In the same exercise, [the clock gate](../crates/presentation/src/timing.rs#L103)
charged 112 and 100 presentation ticks during two accelerated preparation
runs while play time held still. These are counts of worker polls. Freeze
presentation age while awaiting the requested movie and keep polling the
worker. Control readiness, worker progress and playback time need distinct
conditions.

## Close interrupted work

**Combat.** All 987 existing battle tests passed. Three extra scratch probes
exposed stale state. The same probes plus the existing tests passed after
trial fixes in a separate copy.

- [Interrupting a normal attack](../crates/battle/src/state.rs#L1536) and
  starting a fresh normal in the same visit left a sword hidden. Separating
  them by one visit showed it. End the old visibility mask on interruption
  and preserve it on a genuine combo link.
- [Changing only a shield](../crates/battle/src/model/player.rs#L748)
  revealed an action-hidden sword. Keep visibility overrides separate from
  geometry when rebuilding equipment. This was an equipment API probe.
  Availability in a shipped finisher menu remains unverified.
- [Invalidation](../crates/battle/src/outcome.rs#L575) during Unison staging
  rejected future steps but still published the active run. Release the
  run and temporary weapons without granting completion or rewards.

**Event lifetime and determinism.** Keep ordered event slots, parent and
child joins, distinct gameplay clocks and identity checks on completions.
Three isolated probes found lifecycle gaps around those mechanisms.

- A [scene transfer](../crates/resonance-events/src/persistent.rs#L132)
  dropped an injected calendar value of 1,700,000,000. The next
  [synopsis write](../crates/resonance-events/src/native/field.rs#L1107)
  used wall time. Supply the replay calendar at every scene entry. Live
  play should retain real dates.
- A failed service callback left a notice pending and the next tick
  succeeded. [Early mutation](../crates/resonance-events/src/scheduler.rs#L1309)
  starts before the failure guard. Include every fallible mutation in the
  guard so only explicit recovery can resume a partial tick. Normal hosts
  often exit or reset on these failures.
- One unrelated operation in another world changed the first flashing
  glyph from RGB (236, 45, 10) to (222, 53, 88) after prediction, even
  though the source comparison passed. [The seed](../crates/game/src/dialogue.rs#L99)
  uses a process-wide operation ID. Use a scene-local visual seed carried by
  predictions and keep completion identity independent. The effect is cosmetic.

## Other issues from source review

- [Loading a clear save](../crates/presentation/src/loading.rs#L456) when
  its modded setup field has disappeared can take the ordinary world fallback
  and bypass Grade Shop. Resolve the current New Game Plus entry explicitly,
  or explain why it is unavailable. Reproduce this through the slot browser
  before choosing the recovery behavior.
- [Prediction failure](../crates/presentation/src/field_view/prediction.rs#L341)
  can leave two 64 MiB arenas reserved after smoothing is permanently
  disabled. Reserved address space and resident memory differ. Release
  storage once safe and profile real play before changing how maps are copied.
- [Installation guidance](installation.md#L58) promises save continuity
  across a break. The [decoder](../crates/formats/src/save.rs#L24) expects
  v33 and the [browser](../crates/presentation/src/saves/menu.rs#L252)
  ignores the old v0.7.0 slot names. Document backup and fresh-start
  requirements. Keep the deliberate format break. The [website](../apps/website/templates/home.html#L58)
  should link the instructions matching the [selected release](../apps/website/src/releases.rs#L63).
  Live deployment was outside this audit.

## Package verdicts

The 17 workspace members have 50 distinct declared internal dependency
edges excluding development dependencies and including optional ones.
They form an acyclic graph. Battle depends directly on content alone.
Game composes battle and events without the importer or renderer. Presentation
depends directly on nine workspace packages. Concentrate review on what
those packages can change during a frame and what callers can observe.

| Package | Production Rust | Test Rust | Recommendation |
|---|---:|---:|---|
| resonance-presentation | 73,749 | 48,987 | Highest coordination cost. Keep GPU and device lifetimes here. Move committed fade updates out of draw preparation and make scene changes invalidate derived models. |
| resonance-importer | 45,664 | 5,786 | Keep native decoding separate. Make every writer use installed ownership and validate the entire published selection set. |
| resonance-game | 44,981 | 46,538 | Right place to join simulation, events and content. Own settlement and executable root preparation here. |
| resonance-content | 39,623 | 14,977 | Keep typed declarations, layer composition and immutable captures. Enforce each gameplay constraint on the path consumers actually use. |
| resonance-battle | 37,828 | 44,497 | Strong headless boundary. Finish action cleanup across interruption, equipment replacement and terminal invalidation. |
| resonance-events | 29,593 | 12,913 | Preserve ordered dispatch and callback identity. Carry replay policy across transfers and guard a whole failed tick. |
| symphonia-script | 18,422 | 4,579 | Keep compiler and VM together. Assign tags once and check host types before lowering. |
| resonance-audio | 9,181 | 6,924 | Keep independent cooking, playback and device features. Fix recovery capacity and completion ordering. |
| resonance-oracle | 4,063 | 17,524 | Valuable access to original observations. Independently define required coverage and validate reused run evidence. |
| symphonia-constants | 3,847 | 156 | Keep one shared identity catalogue. Make native ordinals explicit where authors can extend a list. |
| resonance | 2,284 | 931 | Keep the small player and headless entry points. Delegate composed checks to game. |
| resonance-formats | 2,209 | 427 | Good shared path and file boundary. Apply the save store's durable write pattern to preferences. |
| plmpeg | 1,256 | 0 | Keep the decoder isolated. Exercise it through streaming tests. |
| asset-schema-derive | 1,193 | 0 | Keep shared serialization and script metadata generation. Check custom conversions through consuming types. |
| resonance-media | 886 | 585 | Keep bounded stream decoding independent of scene and input policy. |
| resonance-script | 830 | 3,823 | Keep the standalone tool. Share entry contracts with game for actual executable roots. |
| resonance-script-content | 230 | 107 | The small pack is justified by multiple independent consumers. Keep stock fallback separate from live edits. |
| resonance-website (separate workspace) | 2,914 | 2,084 | Keep separate release and deployment ownership. Match installation instructions to downloads. |

Zero local test lines means the counter found no Rust tests in that
package. Consumer tests can cover the code. These verdicts assess design
and observed problems. The smaller packages received boundary reviews,
with deeper experiments concentrated on cross-package behavior.

## How to repeat the baseline

Run from the repository root with the locked dependencies available.
The website's release test needs a local loopback listener.

```sh
python3 -B tools/check-architecture.py --base 0d8ec94cc --base fbcbda298
python3 -B tools/check-architecture.py --features
cargo fmt --all -- --check
git diff --check
cargo test --locked --offline --workspace
cargo test --locked --offline --manifest-path apps/website/Cargo.toml
python3 -B -m unittest discover -s tools/oracle -p 'test_*.py'
```

These commands repeat the standard checks. The experiments described
above used temporary inputs and instrumented copies. Keep focused checks
for the material failures as each owner is repaired. The most useful
progress measure is whether a single change of equipment, language,
script or device produces one coherent result across every supported path.
