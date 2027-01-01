# GameCube combat checkpoints

These are measurements from North American disc 1 (GQSEAF, revision 0).
The archive contains numeric observations and scenario settings. Disc images,
emulator states, memory snapshots, models, audio and video stay local.
The Rust test runner in Resonance reads the same files from
`tools/oracle/checkpoints` at build time. It runs offline.

## Run a comparison

From the repository root, use a current stock Resonance content library at
`local/steam-assets` or set `RESONANCE_TEST_ASSETS` to an absolute library path.
No running Steam client, Dolphin process or original disc is needed for replay.

```sh
cargo test --locked -p resonance-oracle --bin resonance-oracle playable_artes_match_gamecube -- --ignored --nocapture
```

Set `RESONANCE_ARTE_CASES` to comma-separated IDs for a focused run. Use a
fresh path for the optional machine-readable report. The test writes the
report even when the comparison fails. Each difference gives the GameCube
measurement first.

```sh
RESONANCE_ARTE_CASES=party-1-1,party-4-98,unison-1 \
RESONANCE_CHECKPOINT_REPORT=local/arte-comparison.json \
cargo test --locked -p resonance-oracle --bin resonance-oracle playable_artes_match_gamecube -- --ignored --nocapture
```

Each case has two recordings. The strict test needs two complete matches.
It can swap the two recordings because the engines use different random
generators. Each recording may be used once. All hits, poses, costs and
conditions in a match must come from the same recording.

| Verdict | Meaning |
|---|---|
| `match` | Both replays match distinct GameCube recordings |
| `partial` | Only one complete pair matches. The strict test fails |
| `different` | Neither pair matches. The strict test fails |
| `extension` | A later combined scene executed on Resonance only |
| `failed` | The replay could not establish execution. Both tests fail |

The JSON report lists the two observations in Resonance run order. When
`swapped` is true the first comparison uses the second GameCube sample.
The test logs the first difference in each category for each failing pair.
Two samples cannot establish the probability of a random outcome.

The separate `playable_artes_activate_and_finish` test checks native
activation, animation, completion and payment or combined damage. Its summary
still reports differences. Run
`cargo test --locked -p resonance-oracle --bin resonance-oracle gamecube`
to check archive integrity and comparator behavior without a game library.

## Coverage

| Slot | Character | Individual bindings |
|---|---|---:|
| 1 | Lloyd | 31 |
| 2 | Colette | 23 |
| 3 | Genis | 35 |
| 4 | Raine | 28 |
| 5 | Sheena | 37 |
| 6 | Zelos | 26 |
| 7 | Presea | 20 |
| 8 | Regal | 23 |
| 9 | Kratos | 26 |

* `party-<character>-<arte>` covers each of the 249 playable character and
  arte bindings in the [GameCube catalogue](https://github.com/rowanG077/Resonance/blob/0d8ec94ccdf41bbdc1c43189396e94e479fd3c3d/tools/oracle/cases/battle-artes.json). The 277 learning entries include
  28 existing exclusions for unused or unreachable entries. The reference
  checks execution with learned moves and controlled starting conditions.
  It does not test unlocking, alternate elemental substitutions or every
  conditional branch. Falcon's Crest uses a prepared shortcut. Indignation
  Judgment and Holy Judgment must replace the underlying spell.
* `unison-<row>` covers each named combined attack using one legal pair in
  `unison-attacks.json`. Both ingredients and a spent full gauge must be
  observed. The 18 shared combinations also require the combined selector
  on both performers. The comparison starts at that scene. Row 7 has no
  ingredient pair on the disc and rows 20 through 29 are later additions.
  Their recordings show the two individual actions without a combined
  scene. The native combination must execute, and the result is reported
  as `extension`. Extensions are excluded from the parity denominator.

## Reading the evidence

`manifest.json` pins inputs and archive hashes (SHA-256, LF line endings).
`roster.json` holds the nine starting equipment and stat profiles.
`gamecube.jsonl` and `alternate.jsonl` each contain one observation per line,
in catalogue order.
`selected` contains the observed action selectors. `scene` is the observed
combined selector, when present. `seed` initializes battle randomness.
The primary seed is 1 and the alternate seed is 2. Holy Judgment uses seed
4 in both recordings to exercise the replacement branch.

Time is measured in updates relative to admission or combined-scene entry.
The owner is slot zero, allies follow in formation order and the opponent
comes last. A solo martial encounter has one party member, other encounters
have four. Formation 399 and arena 30 provide a single neutral opponent.
The lead actor's slash, thrust and intelligence are set to 400. Roster
equipment is ordered by weapon, body, head, accessories and arm. Colette
uses the Angel costume in battle.

| Field in `run` | Measurement | Comparison |
|---|---|---|
| `recovery` | Updates to return to idle or scene restoration, including Sacrifice's special defeat outcome | Within 3 updates |
| `changes` | Update, slot, signed HP and TP changes, including 120 updates after recovery | Same event count, target, sign and order within 3 updates. TP and healing are exact. Enemy damage can vary by 25% per impact and 15% overall, each with a two-point minimum tolerance |
| `conditions` | Update, slot, flags gained and flags lost | Same actors and masks within 3 updates |
| `poses` | Update and lead actor clip ID | Same non-idle sequence within 5 updates. The pre-action sample on solo moves is ignored |
| `travel` | Minimum X, maximum X and peak height relative to the origin | Within 12 world units or 5%, whichever is larger |

HP and TP changes are net changes per participant per update. Simultaneous
contacts on one recipient cannot be separated by these observations.
Animation and travel are presentation checks. They do not establish pixel,
camera, particle, item theft, audio or full-game equivalence. Review random
branches and edition differences before treating a mismatch as a game bug.
