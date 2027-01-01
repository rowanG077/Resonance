# Architecture and change review

Follow one definition from its author to its consumers. When adding a type
between them, identify what the new representation guarantees. A resource name
can become a checked catalogue handle, for example. A second table of the same
names and values usually means two places to fix a mistake.

Read the [package review](package-review.md) for a verdict on each
workspace member, the separate website and the dependencies behind the
game executable. For changes that cross package boundaries, start with
[ownership across transitions](#ownership-across-transitions).

| When changing | Trace | Check |
|---|---|---|
| An asset or translation | [Declaration](#declaring-a-resource) and [selection](#selecting-resources) | [Partial updates](package-review.md#who-owns-a-partial-update) |
| A combat rule | [Encounter](#following-an-encounter) and [arte](#following-an-arte) | [Predicted and live frames](#predicting-a-frame) |
| A character model | [Costume](#following-a-costume) and [scene loading](#loading-a-scene) | [Cold and preloaded battles](package-review.md#who-owns-a-battle-actor) |
| A script | [Runtime compilation](#runtime-script-compilation) | [Reloads and saves](#runtime-compilation-and-saves) |

## Where a change belongs

| Responsibility | Owner |
|---|---|
| Read and write manifests, JSONC, save slots, textures and other media | [formats](../crates/formats/src/lib.rs) |
| Decode the original data, resolve native selectors and publish a library | [importer](../crates/importer/README.md) |
| Check metadata, apply overlays, index resources and diagnose missing references | [content](../crates/content/src/library.rs) |
| Define script types, instructions and execution | [symphonia-script](../crates/symphonia-script/src/lib.rs) and its [VM](../crates/symphonia-script/src/vm.rs) |
| Translate source to executable modules | [compiler](../crates/symphonia-script/src/compiler.rs) |
| Load source trees and expose authoring commands | [script tools](../apps/resonance-script/src/lib.rs) |
| Run field events and combat rules | [events](../crates/resonance-events/src/lib.rs) and [battle](../crates/battle/src/lib.rs) |
| Own the session, choose resources and translate decisions between scenes | [game](../crates/game/src/lib.rs) |
| Submit draws, handle devices and present results | [presentation](../crates/presentation/src/lib.rs) |

Keep CLI argument handling in the binaries. The importer package builds
`resonance-import` and `resonance-texture`. Its format readers share
checked output and publication. Runtime code can use the resulting library
without linking the importer. In [audio](../crates/audio/Cargo.toml), the
`cook` feature enables source conversion, `playback` enables streaming and
`device` adds platform output. A headless game build needs no audio device.

The [movie player](../crates/media/src/lib.rs) accepts captured video and
audio streams. Select the movie, language and enabled mods at the call
site. Media and content can each use the audio reader without depending
on one another.

The website uses [formats](../crates/formats/Cargo.toml) without optional
features. `saves` adds the versioned player file and slot store. `media`
adds texture and model formats. Only the importer needs `encode` for GPU
compression. The game can export silent audio with `flac-encode` alone.

`resonance-script` checks host APIs and translates scenarios. To work on scenario decoding without
building the game, use

```sh
cargo build -p resonance-script --no-default-features
```

The game command can check mods and inspect assets without installing the
window, renderer, audio device or crash monitor dependencies. For example,
to check all supported language selections against the installed library,
run

```sh
cargo run --locked -p resonance --no-default-features -- --check-mods --all-languages
```

This build still compiles scripts. Launching the game needs the default
`player` feature. The [command](../apps/resonance/src/main.rs) keeps
player options with the player and shares the asset arguments across
both builds.

### Declaring a resource

The [asset attribute](../crates/asset-schema-derive/src/asset.rs) derives
Serde and script metadata from the same fields. Use `strict` to reject
unknown fields, `snake_case` for named variants and `kind` for a tagged
enum with snake-case names. Preserve the difference between an omitted
field and an explicit null when editing an existing format.

| How a document stores a field | Declaration |
|---|---|
| An absent optional value is omitted | `asset(omit_none)` |
| A few named fields are omitted when equal to their type defaults | `asset(sparse(speed, flags))` |
| Most fields are omitted at their type defaults | `asset(sparse)` with `#[required]` on exceptions |
| A field starts at a specific value and is omitted at that value | `#[initial(1.0)]` on the field |
| Only differences from the record's own defaults are stored | `asset(overrides)` on a settings record |
| A record must pass its own validation at decode time | `asset(checked)` on a concrete struct with a `validate(&self)` method |
| Named fields also form a fixed engine table in declaration order | `asset(array)` on a homogeneous record |

Explicit Serde field attributes take precedence over `sparse` and
`omit_none`. Neither policy skips positional tuple elements. Use `overrides`
when the record has a custom default that differs from the field's type
default. Combining that default with `sparse` could discard an explicit
zero or false on save. See the
[technique definitions](../crates/content/src/arte.rs) for examples.

Use generated array conversions for homogeneous records such as
[contact sounds](../crates/content/src/battle_rules/party.rs). The named
fields follow element order. For an indexed table such as
[recoil](../crates/content/src/battle_recoil.rs), the request byte selects
a row directly. Each impulse in `battle/recoil.jsonc` lists horizontal
speed first, then vertical speed. Keep both row and component order stable.

Use [`Required`](../crates/content/src/lib.rs) to return a validation
result from a boolean expression. Use `require_with` when constructing
the diagnostic takes work, as in [scene import](../crates/importer/src/battle_scenes.rs).
Keep bounds checks before indexing. Combine terms with `&&` when they
have one diagnostic. Propagate separate checks with `?` in order so that
checkpoint recovery and mod validation report the first failure.

### Publishing native identities

The [Steam importer](../crates/importer/src/source.rs) binds a language,
an output directory and the source of prerequisite documents in one
`Import`. Use `job.inputs()` for an existing prerequisite and `job.output`
for a document this pass just wrote. They coincide on a full English
import. An update reads prior resources from the installed library.
A translation reads the just-produced English stage, even when the
English pass was itself an update. A [model writer](../crates/importer/src/model/write.rs)
or [effect atlas](../crates/importer/src/battle_effects/atlases.rs)
carries the import that selected its inputs.

For a [focused update](../crates/importer/src/category.rs), start from
the [base library's members](../crates/content/src/library/members.rs).
A definition can be loose or in a collection chosen by an author. Read it
through `job.inputs()`. The converter decides which records to refresh,
including any former records it can retire. A partial edit of a document
must preserve translations of unrelated properties. See the [field script
update](../crates/importer/src/field_core.rs) for an example.

The [publication plan](../crates/importer/src/collections.rs) maps those
logical changes to files. A media bank is one replacement unit, even if
its old members span several collections. If a surviving bank needs the
old bytes, [redirect](../crates/importer/src/media.rs) only the staged
bindings to a private copy. Check inactive languages too. The
[installer](../crates/importer/src/publication.rs) keeps the old files
until the combined library passes admission and all media references
resolve. Only then can it retire unreferenced storage.

Use `ids!` for individual identities with independent names. For an
indexed table, [catalogue!](../crates/asset-schema-derive/src/catalogue.rs)
expands into the same declaration. Both supply the Rust enum and the
script names, documentation and initial resource keys. Each range declares
both ends, so adding a name without assigning it an ID fails the build.

- Use `plain` for IDs without resource keys, `named` for kebab-case keys
  and `numbered` to append the four-digit ID to a key. The `motion` tables
  use lowercase selectors.
- A directory string sets the prefix for following keys. A name before
  the directory sets the Rust variant prefix. Use `= "key"` for an
  exception within that directory or `= ""` for an unmapped member.
- Write the IDs as a list or an inclusive range followed by the names
  in order. A single name ending in `*` gets the padded ID appended to
  each variant, as in [formations](../crates/symphonia-constants/src/formations.rs).
  Duplicate IDs fail the build. Publication sorts by ID unless the table
  specifies `in_source_order`. [Treasure](../crates/symphonia-constants/src/treasure.rs)
  uses that option to publish scripted pickups after ordinary chests.

The modding guide and Rust use the same [story](../crates/symphonia-constants/story.md)
and [field flag](../crates/symphonia-constants/scene-flags.md) tables.
Add an alias once and name the rooms in its Field cell. The
[build script](../crates/symphonia-constants/build.rs) emits typed `ids!`
declarations. Each room still has a distinct `FieldNNNNFlag` type and the
script visitor traverses rooms in table order. A line break in a published
comment is written as `<br>` in a table cell.

### Selecting resources

The [catalogue](../crates/content/src/resources.rs) and the library share
each admitted definition through an `Arc`. A selection retains just its
chosen rows in key order. Handles are local to each view. Use a typed key
when crossing views or saving state.
The [registry](../crates/content/src/resources/registry.rs) associates a
family with its schema, validation and native lookup rules.

The [inventory](../crates/content/src/library/selection.rs) records every
asset patch and the selected translations before [composition](../crates/content/src/library/metadata.rs).
A worker validates each definition and writes the canonical bytes of fixed
documents immediately. Targets of an edit stay in the VM's shared representation
until the last writer has run. A whole-library overlay can see every row,
so all rows take that path. Both representations must serialize identically.
The loader rejects [duplicate keys](../crates/formats/src/json.rs)
before [normalization](../crates/symphonia-script/src/schema.rs).

During a [multi-language check](../crates/content/src/library/editable/check.rs),
reuse a fixed collection member only within the scanned input that supplied
it. Resolve its links against each final catalogue. A later selection that
translates the member must start with the source value. Reread loose files
and executable patches on every selection, and discard the shared rows on
reopen.

A validated link records its destination in the full catalogue. Resolve
its key there before passing it to a smaller selection. Effect programs
also keep the program name. Diagnostics point to the source property.

Use a [native binding](../crates/content/src/library/metadata.rs) for
an original game number. A domain such as voice can select a sound
without granting it another original number. All aliases participate
in equality checks. Only one distinct original number can be returned
to a script. Titles and costumes also need the owning character.
Use `Key::reference` at the save boundary and `Key::script_value` at
the VM boundary.

Use `Files::resource` when the caller must have prepared the resource.
Use `Library::entry` for one admitted definition and the catalogue for
a batch of lookups. Neither captures the entry's bytes in a snapshot.
For example, an encounter can use the suspended
field's music preference without loading its scenery into the battle.

[SessionData::prepare](../crates/content/src/session.rs) takes the
library and the caller's diagnostic policy. Use it for save recovery
and other operations on admitted rules. For a scene that already has
a selection, `SessionData::load` uses that selection's library and
diagnostics. Use `Library::check_menu` at playable entry points. Editors
can load partial libraries. A menu page reads its typed document from
that same library, even when the scene has captured no page bytes.

A [world cinematic](../crates/content/src/overworld/document/cinematics.rs)
selects all the scenes reachable through its completion effects. Check
the destination and continuation against those prepared scenes before
activation. An unrelated menu snapshot can omit every one of them.

For readers that accept either a library or standalone files, read the
selected bytes through the reader first. This records the dependency
and enforces cancellation and size limits. Then use
[`decode_selected`](../crates/content/src/library.rs) to reuse the
validated value when its path, bytes and Rust type match. An edited mod
file or a different requested type takes the normal decoding path. The
[selection tests](../crates/content/src/library/tests/metadata.rs)
exercise both cases.

The [field package](../crates/presentation/src/new_game/fields.rs) keeps
the menu, session data and event resources together. Entering a field
can share its prepared tables when the selected catalogues are identical.
An activation with a different set of available fields must keep its own
selection. Comparing only the number of fields would let one subset
serve a different one of the same size.

The [field probe](../crates/presentation/src/field_events.rs) explores
the choices for each registered target from a fresh start or checkpoint.
It shares menu input timing with the Iselia route tests. The probe
enumerates the choices that occur on each path. The route tests steer
the cursor to chosen answers with controller input.

### Following an encounter

1. The [event world](../crates/resonance-events/src/battle.rs) publishes a single
   request. A script or the overworld waits on its completion token.
   After the host transfers audio and finishes the required uploads,
   [Entry::capture](../crates/game/src/battle/simulation.rs) selects the
   lineup, neighboring pools and seed. Drawing from a private copy of
   the random stream lets the field cancel without changing the next roll.
   The worker returns a `Ready` value bound to that operation. Activation
   checks the token against both the request and its retained world.
2. [Capture](../crates/game/src/battle/encounter/named.rs) selects the
   formation, gear, actions and media from one library snapshot. Retain the
   definition when the next operation needs it. A catalogue's `lookup`
   returns the handle and definition from a single search. The same
   captured audio catalogue supplies admission and playback. All enemies
   share the encounter's action catalogue. An enemy retains the keys it
   can perform and those it can release periodically. Both need artwork.
   Only a performed action installs clips on the enemy's model.
   The [battle entry](../crates/presentation/src/battle.rs) keeps the
   preloaded battle data paired with the snapshot used to select the
   formation. A snapshot can borrow bytes on demand with `reuse`. Skipping
   a loader entirely requires [inherited inputs](../crates/content/src/prepared.rs)
   that already include the worker's files, media bindings and resident
   recordings. Otherwise a cached model can arrive without its mesh.
3. [Preparation](../crates/game/src/battle/encounter/preparation.rs) builds a
   candidate without changing the suspended session. Participant setup owns
   loadouts and models. Fitting a weapon records the primary model alongside
   its source, so a thrown weapon can use the matching appearance after a
   costume or equipment change. The encounter takes ownership of the
   captured party. The [model definition](../crates/battle/src/model.rs) owns
   the weapon alternatives fitted to its rig. The field, preview and battle
   read the same two equipped item keys in weapon and arm order. A doll contributes its starting artes when the member's
   active repertoire is read. Only learned variants travel with the doll.
4. [Effect banks](../crates/game/src/battle/encounter/preparation/banks.rs)
   share prepared artwork across names for the same source. Action binding
   expands child effects in the requesting bank before merging requests.
   The [scene tables](../crates/game/src/battle/encounter/assets.rs)
   carry the same scene keys through binding for both a preview and a
   playable encounter. The battle receives handles and prepared definitions.
   [Drawing](../crates/game/src/battle/encounter/render.rs) reads the timelines
   that [simulation](../crates/battle/src/effect/prepared.rs) has already checked.
   If a timeline was skipped during warm-up, check the source when selecting its
   artwork. Different models or muted sounds can make it usable.
5. The [battle worker](../crates/presentation/src/battle.rs) sends the
   captured entry to [`Entry::prepare`](../crates/game/src/battle/simulation.rs).
   It binds one encounter to its files, event actors and party. The host
   resolves icons and selects the [recordings](../crates/presentation/src/battle_audio.rs).
   Defeat timing comes from those same recordings. Only a successful
   preparation can hand the simulation and its media back to the host.
   The suspended party supplies the tension benefit. Costume selection,
   victory dialogue and Devil’s Arms scaling all read the same captured
   event flags. The [renderer](../crates/presentation/src/battle_view.rs)
   gives each asynchronous model or effect request a ticket that keeps
   its files available even if the player leaves the scene immediately.
6. The [mixer](../crates/presentation/src/battle_audio.rs) reports active
   announcements and all occupied voice channels together. During the
   visit, [feedback](../crates/game/src/battle/feedback/player.rs)
   inserts speech next to the event that caused it. Hit effects follow
   the other cues. A recovery flash comes last. Sample the actor models
   before resolving an effect attached to a moving bone. The audio host
   uses the unshaken camera. The game then applies the visible shake,
   flashes and vibration. A prediction forks this same state without
   dispatching sound or changing the committed ledger.
7. On victory, [reward calculation](../crates/game/src/battle/rewards.rs)
   reads a single `MemberBonuses` record per character from
   `RewardModifiers.members`. It applies changes to a candidate party and
   random state. The results screen consumes the ordered `Awarded.notices`
   for maximum HP, TP and Happiness payouts without recalculating them.

A [prediction](../crates/resonance-events/src/prediction.rs) keeps the
numeric IDs that let the renderer match two frames. Each outstanding
[operation](../crates/resonance-events/src/operation.rs) gets a new
completion token inside that prediction. Use `same_token` for a callback
that can wake a script, retire a resource or replace a dialogue player.
A battle stays registered with the originating world after the host
takes its request. Completion checks that registration before applying
party, random stream, fade or enemy changes.

### Interrupting an action

The [actor slot](../crates/battle/src/state.rs) owns the current task.
An action visit takes the sequence out of its slot so it can mutate
the battle. The actor keeps its [scene reservation](../crates/battle/src/action_scene.rs)
throughout that visit. The sequence records whether a hit increased its
target's combo. A later action by the same actor starts with a new ID
and no hit credit.

On recovery, replacement, interruption or a failed visit,
[`release_stage`](../crates/battle/src/action.rs) releases the reservation
and the temporary weapon for that ID. A late release cannot touch a
successor. [Unison](../crates/battle/src/unison.rs) keeps the original
equipment for the whole scene and gives each ingredient and combined
role its own turn with the rig. Apply a scripted visibility change in
order with replacement and restoration. Sending it to the next draw
could hide the restored weapon after a same-tick stun.

Keep pose playback, the normal-attack chain's draw mask and released
projectiles on their own clocks. A spell can still hit after its caster
returns to idle. The [ledger](../crates/battle/src/ledger/achievements.rs)
keeps per-slot kills, deaths, consumed items, eligibility and discoveries
until settlement. An AI's knowledge of a weakness alone gives the party
no discovery. Only combat needs the full matrix of hits by attacker and
victim. Snapshots expose the totals.

### Following a costume

The saved [costume](../crates/content/src/costumes.rs) belongs to a
character. Several costumes can select the same physical `PartyKey`.
The [game](../crates/game/src/battle/encounter/common.rs) uses that key
to share the rig and its motion curves. The actor keeps its own profile,
equipment, learned actions and victory selection.

- `PartyAsset::equipped` identifies background work for the whole party.
  `PartyAsset::for_battle` limits the wait to the active lineup, including
  a script's replacement lineup. Reserve items remain available for swaps.
  A doll selects the form's model. Scripted appearances of the wearer
  are separate event dependencies.
- The [upload queue](../crates/presentation/src/loading/party.rs) publishes a
  selection after its GPU batch succeeds. The batch owner retains the
  prepared asset. Lookups use a weak reference scoped to the startup
  instance that launched the job. Replacing the batch or changing language
  cannot retire a different selection by key. Unfinished members of
  the active lineup take priority. Resume reserve work once those
  members are ready, even if the script is still waiting for the result.
- [Fitting](../crates/game/src/battle/encounter/outfit.rs) resolves the
  attachments and visible costume details. A scripted pose uses the
  wearer's equipment and the script's motions and expressions. Menu
  previews use the equipped items. Only combat can replace a weapon
  with a random prop or register a trail.
- [Victory](../crates/game/src/battle/victory.rs) can predecode the
  rig's curves in a separate snapshot. A celebrating battle still reads
  its performance and validates its timeline. It can reuse a curve only
  when the clip, source bytes and ordered joint names match.
- [Wing effects](../crates/presentation/src/battle_view/accessories.rs)
  advance on simulation ticks. The renderer samples committed poses and
  advances a copy for prediction. A skipped draw cannot move a sparkle's
  birth to a later pose. [AccessoryStyle](../crates/game/src/battle/encounter/render.rs)
  supplies the same layers to the upload and to the pose sampler.
  Idle portraits can skip expired bursts while preserving the number
  of random draws and the limit on live particles.
- During a [language change](../crates/presentation/src/language.rs),
  decode replacements for live models under temporary names. Wait for
  outstanding requests for both images and models before publishing the
  replacements. Keep the old scene and bindings usable until the change
  succeeds. New bindings under the same handle then use the selected geometry.

### Following an arte

The [arte catalogue](../crates/content/src/arte/document.rs) supplies the
same rows to [menu queries](../crates/game/src/menu/techniques.rs) and
[party progression](../crates/resonance-events/src/party/techniques.rs).
The selected [library](../crates/content/src/library.rs) owns one catalogue
of ordered learning sheets, resolved prerequisites and native priorities.
A language or mod change selects a new library. Cold and preloaded battles
within a selection share the catalogue. Level grants and on-use learning
share the base level check. Level grants also exclude routes, parents and
prerequisites.

[Action selection](../crates/content/src/action.rs) follows the profile's
motion slots and keeps distinct scene and weapon bindings for aliases.
Each enemy track supplies its spells, skill scenes and sounds together.
Menus and combat read the same Unison ingredient and placement. Check
the owner and active guard at assignment time.

In [format 163](asset-catalogues.md), a [salvo](../crates/content/src/battle_martial.rs)
owns its launch times and the projectile's member and hit rule. The game
[binds the projectile](../crates/game/src/battle/martial/shots.rs) once
per salvo. Each launch keeps its own offset and heading. A rebound
supplies its child projectile on contact. Seals, hammers and contact
bursts have independent schedules. Preserve the order of simultaneous
launches when applying blend holds.

Unison and martial attacks share the [origin](../crates/content/src/battle_action.rs)
and the [shot](../crates/battle/src/attack/shot.rs) used for an independent
launch. A shot can use the actor's heading, add a turn, or fix a world
heading. Sample its anchor when the event runs. Apply actor-local offsets
before the projectile template's own transform. Contact bursts require
a hit victim. Keep their admission separate from independent launches.
Scatter and hammer launches have nonzero random ranges. A zero range
fails when reading the document or preparing the lateral jitter.

For a [spell pattern](../crates/content/src/battle_scene/spell.rs),
`PatternOrigin::first_tick` determines when its origin is available to
admission, preparation and playback. A target sampled after release
needs one update. An origin attached to a scene needs one update after
the transition. These clocks can differ for two effects in one spell.

The [combatant](../crates/battle/src/learning.rs) keeps the ordered
repertoire, use counts and acquisitions. Preserve both the acquisition
order and the owner when committing a result. In particular, changing a
doll can change the active repertoire without replacing the wearer's
own progress.

### From a title to the menu

The importer and mod authors specify [title growth](../crates/content/src/titles.rs)
in points. Admission checks the precision and stores seven bytes in statistic
order. Each byte holds a whole point for HP and TP or a tenth of a point
for the other stats. Party progression, costume selection, awards and the
menu all look up the same title. Preserve tie order when sorting awards.

Each item, arte, recipe, EX skill and title owns its [caption](../crates/content/src/menu.rs).
Use the corresponding [menu query](../crates/content/src/menu_data/presentation.rs)
to respect the scope of failures. A bad recipe caption affects that recipe.
A bad EX skill caption can make the EX section unavailable. Dialogue can
still use a name when a different part of its caption was malformed.
Keep saved names and optional display names independent.

An [EX loadout](../crates/resonance-events/src/party/ex_skills.rs) resolves
to a set of effects. Read the set directly for presence. Use the ordered
source callback when the granting skill matters, such as the first source
of Self Cure. Test G. Breaker against the four active slots separately
from compound effects.

### Loading a scene

A loading job starts with [`Library::prepare`](../crates/content/src/library.rs).
Choose diagnostics and a stop signal once. Attach any shared startup
inputs with `with_common` before reading the first file. Use `snapshot()`
for an inspection that can run to completion with default diagnostics.

Parallel [views](../crates/content/src/library/capture.rs) share the first
read of each path. Each view inherits the job's policy and records only
the dependencies it requests. `finish` collects their combined inputs.
A battle that selected its formation before the worker started uses
`scoped` to attach the worker's stop signal to those same bytes.

Use `Snapshot::preload` for an optional dependency and `check` around
expensive work between reads. [Cancellation](../crates/content/src/diagnostics.rs)
stops even a tolerant load. The final check in
[`Files::from_snapshot`](../crates/content/src/prepared.rs) protects publication.
Action effects still require valid artwork when an unrelated preview
may be skipped.

For a small deterministic fixture, use the
[cancellation check](../crates/presentation/src/test_support.rs) to
repeat a load with a stop request at each point reached in a reference run.
For an asynchronous decoder, exercise its waiting loop directly. How many
reads precede that loop can change as resources are shared.

Use the [model loader](../crates/presentation/src/model_asset.rs) to request
a mesh and its images from one capture. A [load ticket](../crates/presentation/src/loading.rs)
pins that capture until Bevy finishes the request. A cached field or world
retains a completion counter. A costume or script can add a new batch to
the same counter without keeping earlier file snapshots alive.

For a script or costume change, the [resource worker](../crates/presentation/src/field_resources.rs)
extends a private copy of the running [field](../crates/game/src/field/prepared.rs).
Keep its current event services, available destinations and files. Camera
tracks need no new artwork. [Content selection](../crates/content/src/field/document/actors/selection.rs)
returns the actors affected by a bank or a new model. The event and
graphics systems both consume that list. A resident model keeps its
mesh and sampled textures when only its animation clips change. Deferred
outfits still go through the ordinary loader. Resume the script after the
selected artwork is ready and the request is still active.

The [event resource library](../crates/resonance-events/src/resources/scene.rs)
binds title, field and battle models. The first field actor to supply a
shared animation slot sets its default duration. Until then, the first
scenery layer can supply the default. Each layer retains its own playback
time when a script adds an actor. Check both arrival orders and a third
actor without a local override in [the timing test](../crates/game/src/field.rs).

A [model batch](../crates/presentation/src/model_asset.rs) owns its
materials by slot. Multiple primitives may share one slot and still have
different visibility. A battle fade switches prepared variants. Preserve
the order of bound draws when a model has unused materials.

The model loader builds meshes, skeletons and material slots directly
from the first glTF scene. Authored order controls named attachment
lookup. Preserve the reverse draw order for ties between transparent
surfaces. [Model tests](../crates/presentation/src/model_asset/tests.rs)
use Bevy's glTF loader in a separate app to compare transforms, parents,
vertex data, bounds, materials and skin palettes.

The [animation bank](../crates/content/src/animation/codec.rs) reads
keyframes directly from its captured GLB. Aliases for the same clip
share a decoded motion. All clips share the joint lookup and skin
membership. A replacement file at the same path needs a new bank.
Bind each [named motion](../crates/content/src/animation/named.rs)
to the receiving model. An editor's parent group, a joint in a declared
skin and a camera in world coordinates have different boundaries.

A catalogue preview can be replaced while its uploads are outstanding.
Each selection uses its own path prefix in the preview source. An old
request can read only its original capture, even if a live field and a
new preview both offer the same texture name. Validate the resource name
after splitting off the selection ID.

### Scheduling a scene change

The [fixed schedule](../crates/presentation/src/timing.rs) orders clock,
menu, defeat, scripted screens, title, credits, travel, field, movie and
battle. A system that hands off control must make its change visible to
the next owner in this order. A fixed update can run several times before
the renderer sees the result.

- A live input sample and its prompt device come from the same
  `PreUpdate`. Replay gathers both in `FixedPreUpdate`. A pending
  terminal screen holds the replay cursor until it can accept input.
- Defeat handles a press before the Load screen it can open. Closing
  Load returns control on the same command flush. A scripted Game Over
  can take input after its field has retired.
- [Credits](../crates/presentation/src/credits.rs) own play time during
  playback and the final hold. On completion the field resumes the
  script and owns that tick's increment.
- Combat advances before the shatter transition. After the fixed visits,
  battle publication prepares the picture and HUD together. The
  [controller writer](../crates/presentation/src/battle/rumble.rs)
  retires old vibration before sending new effects to the same pad.
  A suspended field cannot renew a motor after combat takes its request.

### Predicting a frame

Use the [command page](../crates/game/src/battle/lifecycle.rs) for both
committed and predicted battle menus. It borrows the active command,
its roster and its script together. A direct link keeps the editor on
the controller stack so it can be closed. The [visible view](../crates/game/src/battle/command.rs)
still reports the command strip to scripts and recordings. The
[layer selection](../crates/game/src/battle/command/script.rs) decides
whether it paints over the editor or yields the whole window.

The [scene declaration](../crates/resonance-events/src/lib.rs) puts the
initial state and prediction policy beside each field. Use the
[fork operation](../crates/resonance-events/src/prediction.rs) for state
whose backing storage must be detached before a speculative update.
Sharing immutable tables keeps a prediction from duplicating the library.
A predicted voice wait and its queued command
must point to the same private completion signal. A change to the live
signal invalidates the prediction.

Cloning a [party](../crates/resonance-events/src/party.rs) shares its
state until the first write. A field tick or a change to Gald copies
the top-level record if another branch is alive. Inventory, travel
history, battle statistics and the roster remain shared. Changing one
character detaches the roster and that character. The step counter and
temporary voice and opening settings follow each branch and reset on load.

A [menu transaction](../crates/game/src/menu/script/runtime.rs) saves
the party, the change flag and the gameplay random state before a tick.
Restore them together on failure, even if a controller already made a
successful edit before a child screen failed.

An active battle shares [prepared rules](../crates/battle/src/prepare.rs)
and model definitions with its predictions. Each branch owns its actors,
held items, released participants, pose clocks and random state.
The [battle prediction cache](../crates/presentation/src/battle/prediction.rs)
includes the controller sample, whether the results have another page
and the mixer’s occupied and announcing channels. A queued line reserves
its actor’s channel even when no announcement is playing. Changing either
set invalidates the cached result. A simulation without playback can
omit the sample and use authored timings.

The cache distinguishes battle requests, committed visits and edits
between visits. Recording an arte binding or abandoning a failed page
can change the next visit while the simulation clock is stopped.
The [controller latch](../crates/presentation/src/battle/input.rs) shares
pending assignments until the fixed update consumes them. A cache miss
builds the sample, forecast and interpolation data in the same scene
arena. The renderer samples that branch in `PostUpdate`, including a
separate check for whether the battle clock advanced. The next fixed
visit always reads committed state.

[Simulation::predict](../crates/game/src/battle/simulation.rs) runs
the same update as a committed frame with a headless host. The game
keeps the previous pose at event boundaries and suppresses predictions
during settlement. The host can reject a result request before the
game advances the phase. It gets an immutable view of combat with the
current cues before the game publishes particles, flashes and shake.
A delivery error leaves the previous frame intact. It does not roll
back simulation or device commands that have already run. The desktop
host retires that encounter.

[Palette reuse](../crates/content/src/animation/pose.rs) requires the same
local transforms, hierarchy and visibility. Secondary motion is applied
after this check.

During an [action pass](../crates/battle/src/state.rs), an actor can
submit melee contacts or discard its own submissions. Weapons and moving
projectiles follow the actor visits. Resolve deferred anchors after the
pose is ready. Detach the pass before resolving contacts and committing
transitions in action order. A summon or a failed visit must leave no
pending contacts for the next visit, including an extra Haste visit.

[GLB containers](../crates/formats/src/gltf.rs) must declare their exact
file length. Earlier versions of the typed loader accepted some files
with a shorter declared length. The reader validates the JSON and
optional embedded buffer headers before passing slices to its consumers.
Skeleton queries can read just the JSON chunk. A scene's root part
must also pass the buffer check when the field reads its door settings.
The [renderer](../crates/presentation/src/model_asset.rs) borrows the
embedded bytes until it has built the meshes and skin palettes. Data
URIs and external buffers still produce owned bytes.

The [world renderer](../crates/presentation/src/overworld.rs) retains a
separate scene for each world in the prepared definition. When a new
party arrives, retire only bindings whose role changed or disappeared.
A returning character can need a new body and still share the old rider.
Place new roles before releasing the loading cover. Failed bindings,
cinematics and other definitions cannot replace the retained map.

Field, world, title and preview models keep joints in indexed pose arrays.
Attachments read the selected joint directly. The
[pose resolver](../crates/presentation/src/sparse_animation/affine.rs)
walks the same hierarchy for authored motion, live joints, attached actors
and predicted motion. Cache products before adding the inherited world
translation. A child can replace its parent's translation boundary, so
including the offset in the cached product would apply it twice.
The [weapon system](../crates/presentation/src/field_weapons/choreography.rs)
reads the predicted endpoint through a private sample. Publishing that
sample to the live skeleton would change the pose seen by other systems
between prediction and drawing.

### Adding an item or a case

For an existing mechanic, start with [Echo Charm](../mods/echo-charm).
Its [item](../mods/echo-charm/items/echo-charm/item.jsonc) sets
`properties.free_arte_chance` and names another item as its icon source.
The [shop patch](../mods/echo-charm/shops/snow-white/shop.patch.jsonc)
sets its display order on one shelf. Another charm using this rule needs
content only. Check the [other examples](../mods/README.md) and
[script APIs](../scripts/README.md) before adding a host function.

The [menu](../crates/content/src/menu_data.rs) shares admitted rows with
the item and monster catalogues. Only a doll needs a private item row to
resolve its battle form. Keep explicit sort priorities ahead of the
fallback to the first native binding. Check field usability when the
menu offers the action so a field restriction preserves the battle use.

Use the [battle fixtures](../crates/battle/src/tests/fixtures.rs) for deterministic
simulation and the [game helpers](../crates/game/tests/common/mod.rs) when a
test needs real session data. Share setup and vary the inputs and expected
observations together. Keep the failing case identifiable. In a timing test,
assert the frame and the outcome. A successful replay alone says little
about whether an attack connected.

The [scenario runner](../crates/content/src/scenarios.rs) creates a named
test for each case. Each input row gets a fresh fixture. A stage advances
the fixture and declares at least one observation. Use `actual => expected`
for a comparison that prints both values on failure, or a predicate when
checking a range or invariant. The [battle admission cases](../crates/battle/src/tests.rs)
check the actor roster, payment, and emitted actions at different stages
of one encounter. A standalone `observe!` block uses the same comparisons.

When several tests need the same starting state, put its construction in
one `setup { ... }` block. The [library cases](../crates/content/src/library/tests.rs)
give each named test its own writable fixture this way. For input rows,
the runner repeats setup before each row and prints the row on failure.
Use `@owned` when an operation consumes the fixture. The default binding
borrows it mutably. Keep observations beside each action or in the
shared driver that evaluates every row.

The [battle trace driver](../crates/battle/src/tests/scenario.rs) runs
typed input rows and compares a projection of every sampled state. For
systems without a battle frame, `check_steps` accepts a state, rows of
input and expected output, and a function that advances the real system.

For example, the [guard test](../crates/battle/src/control/tests.rs) sets
two ticks of hit stop before testing release. Each row says what the
player should be doing after a tick. The second row catches early release
and the third catches a guard that stays active too long.

```rust
battle.trace_actor(
    PLAYER,
    [
        (Tick, (Activity::Guarding, true)),
        (Tick, (Activity::Guarding, true)),
        (Tick, (Activity::Idle, false)),
    ],
    |actor| (actor.activity, actor.guard.active),
)?;
```

Use `commands!` when the expected observations change from step to step.
The driver can compare a live actor with the frame published to the
renderer. `Wait(n)` checks the final frame only. Use one observation per
tick for changes that must occur on an exact frame. Use `drive_until` with
a limit when the test concerns the transition and permits variable timing.

With a current import in `local/steam-assets`, the existing example test
checks acquisition, execution and saves, including combinations of mods.

```sh
cargo test --locked -p resonance-game --features test-support --test exploration -- --ignored --exact example_mods::seven_examples_acquire_execute_and_save_alone_and_together
```

## Runtime script compilation

The game compiles the selected `.sym` sources at runtime. Both the
[game](../crates/game/Cargo.toml) and the [content library](../crates/content/Cargo.toml)
enable the `compiler` feature of `symphonia-script`. This lets the library
compile metadata patches against the selected namespace and the game
[compile field services](../crates/game/src/authored.rs) from captured
sources. A script edit takes effect on a fresh preparation without a new
import. The VM and compiler share one executable representation. Tools
that only use the VM can omit the compiler.

[Field and world tasks](../crates/resonance-events/src/authored/task.rs)
bind a script entry address to the immutable program containing it.
During preparation, the event host checks the function signature and
the services reachable from that entry, including spawned tasks. A field
compiles each root module once across its services, interactions and
optional entry. Activation checks field control and the live arguments.
The VM still checks native bindings when execution resumes. Replacing
field resources also replaces the script bindings used by chests, save
points and ring stations.

The [scenario decoder](../crates/symphonia-script/src/scenario.rs)
indexes code by word address. An immediate operand occupies space but
has no executable entry. Sparse registry targets allocate only the pages
they use. The [source renderer](../crates/symphonia-script/src/compiler/scenario/decode/registry.rs)
can recover disabled instructions without changing the running program.
Inspect an address with `analysis.instruction(pc)` and walk instruction
starts in order with `analysis.instructions()`.

The game [specializes native calls](../crates/resonance-events/src/native.rs)
after linking. Match the producer or consumer through the instructions
immediately beside the call. A gap or a branch into an operand cannot
supply part of this sequence. The reserve party check and direct shade
copy use this mechanism. Both leave event, branch and suspended return
addresses intact.

## Ownership across transitions

The [January audit](architecture-audit.md) found several ways to get a
different result by changing when a menu opened, a draw ran or a load
finished. These are the rules to preserve when changing those paths.

| Transition | Who decides | What to check |
|---|---|---|
| Combat to party | [Game](../crates/game/src/battle/results.rs) projects the actors into a party with `Setup::settle_party`. It removes consumed equipment before clamping HP and TP. Victory applies rewards to that party. Only a matching completed encounter can commit it. | Compare direct victory with cancelling Strategy or Equip. All three must pay the same rewards. Check the same equipment and vitals on escape. |
| Script edit to playable scene | [Game](../crates/game/src/validation.rs) checks the selected library. The [field binder](../crates/game/src/authored.rs), world rules, battle events, preview behaviors and [skit media](../crates/content/src/skit/document.rs) use the same entry contracts as play. | Break a referenced task, host signature or numeric voice selector. A fresh selection should reject it. A running scene keeps its previous compiled program. |
| New artwork to live scene | The [world session](../crates/game/src/overworld/session.rs) retains its program while extending the model set. [Field equipment](../crates/presentation/src/field_weapons/equipment.rs) is reconciled when the language is published. | Change a model and a script together. The live script keeps its result. A new session sees the edit. Switching languages twice restores the original gear. |
| Fixed step to display | [Presentation](../crates/presentation/src/timing.rs) advances scenery on committed steps. [Movie controls](../crates/presentation/src/movie.rs) remain available while playback time is paused. | Skip draws during a fade and compare opacity on the next draw. Pause a replay during a movie and use the recorded input to resume. |
| Failed script to recovery | The [event scheduler](../crates/resonance-events/src/scheduler.rs) stops after a failed step. Recovery revokes outstanding callbacks. A transfer carries the session's time source. | A failed runtime cannot step, save or transfer. A replay crossing a field boundary keeps the same calendar. |
| Queued audio to device | The [mixer](../crates/audio/src/playback/mixer.rs) publishes the last span before completion. [Output](../crates/audio/src/playback/output.rs) bounds queued audio by the history it can replay. | Lose the device during a pause and resume from the audible position. Check a short clip through its last sample. |
| Import to installation | The [installer](../crates/importer/src/installation.rs) stages the requested outputs together. [Publication](../crates/importer/src/publication.rs) retains the backups through validation of the base and any retained GameCube layer across installed languages. | Break a translated field and verify rollback. A successful update preserves edits outside its selection. |
| Settings to disk | [Preferences](../crates/presentation/src/config.rs) uses the [save store's file replacement](../crates/formats/src/save.rs). A failed write leaves a retry pending. | Interrupt the write. The previous file must still decode, and the next successful retry must persist the applied settings. |

### Independent gameplay evidence

The [recording verifier](../tools/oracle/combat_recordings.py) reads the
original combat observations and checks the [required casts](../crates/game/tests/battle_preparation/physics/resident-sources.json).
Changing an arte or dropping an effect must fail even if the total visit
count stays the same. The recorded set covers 35 casts and 38,223 visits.

For paired comparisons, the [native replay receipt](../tools/oracle/src/pair/native.rs)
binds the case, selected content, inputs and outputs. A failed comparison
can reuse intact native output. A changed frame requires a new recording.
A native receipt alone makes no claim about agreement with Dolphin.
That requires the corresponding original run for the same starting state.

## Measuring a change

From the repository root, run

```sh
python3 tools/check-architecture.py --base HEAD --details
python3 tools/check-architecture.py --features
cargo fmt --all -- --check
cargo test --locked --workspace
```

The [architecture check](../tools/check-architecture.py) runs on Linux CI.
It rejects production functions over 500 lines, uncategorized workspace
packages and normal or build dependencies that point across or up a layer.
Runtime packages cannot depend on import or authoring tools. Development
dependencies can use fixtures from other layers.

The [release build](../.github/workflows/build.yml) invokes Cargo
separately for the desktop player and importer. A shared invocation
enables both sets of features on their common dependencies. After Cargo
has fetched dependencies, `--features` checks the five production
entry points offline. Desktop and headless players both need the runtime
script compiler. Cooking and texture compression belong to the importer.
Only the desktop player needs the renderer and device audio. Release
jobs also check the emitted Cargo artifacts. [Notices](../tools/ci/release_notices.py)
cover the union of the two shipping dependency graphs.

The detailed report lists production functions above 150 lines, files above
1,000 lines and repeated windows of ten significant lines. Review those
locations when editing them. Some large files are documented catalogues,
and independent checks can deliberately repeat the same expected values.
Repeated windows can overlap. Use them to find candidates for sharing and
measure the actual lines saved separately.

Use the same revision and checker on both sides of a comparison. The report
counts physical Rust lines including comments, blank lines, test support,
and untracked sources visible to Git. It estimates test spans from paths
and conditional compilation, and function boundaries from formatted Rust.
Scripts, data files, and tools in other languages need a separate review.
Treat the counts as evidence of change. For each redesign, identify
which component owns the decision and test what happens when it fails,
is cancelled or is replayed. Keep distinct assertions, safety checks
and diagnostics.

### Consolidation results

Compare the starting revision and a checkpoint with the working tree
using `python3 tools/check-architecture.py --base 0d8ec94cc --base fbcbda298`.
Repeat `--base` for additional revisions. Change measures the difference
from the last revision.
Use the same formatter at every revision. The website has a separate
workspace. Its sources count toward Rust totals, while its lockfile
is separate.

The [change-size check](../tools/check-change-size.py) has a different
baseline. It measures growth in all text outside selected constants since
`37ac9ebd` and caps the size of the importer directory. The project still
exceeds both limits. The directory now includes packages that were
separate when the limits were set.

| Stage | Production Rust | Testing Rust | Total Rust | Workspace packages | Locked packages |
|---|---:|---:|---:|---:|---:|
| Start `0d8ec94cc` | 380,905 | 267,059 | 647,964 | 30 | 623 |
| Package consolidation `da33f1323` | 374,577 | 241,521 | 616,098 | 18 | 597 |
| Runtime rebuild `4cefa9ebf` | 350,563 | 241,502 | 592,065 | 18 | 597 |
| Shared definitions and scenarios `fbcbda298`, format 161 | 326,686 | 215,960 | 542,646 | 18 | 597 |
| Scene ownership and runtime compilation, format 162 | 322,400 | 213,778 | 536,178 | 17 | 596 |
| Shared validation across the importer and game | 320,357 | 212,524 | 532,881 | 17 | 596 |
| Model preparation, effects and script scenarios | 319,838 | 211,436 | 531,274 | 17 | 596 |
| Battle references, language checks and session fixtures | 319,273 | 210,629 | 529,902 | 17 | 596 |
| Captured content, script import and texture loading | 318,283 | 210,082 | 528,365 | 17 | 596 |
| Battle command publication, asset tools and importer inputs | 318,194 | 210,084 | 528,278 | 17 | 596 |
| Shared party collections and live combo tracking | 318,209 | 210,083 | 528,292 | 17 | 596 |
| Headless battle simulation, asset cells and model loading | 318,181 | 210,108 | 528,289 | 17 | 595 |
| Inline projectile hits and independent release times, format 163 | 318,073 | 210,102 | 528,175 | 17 | 595 |
| Field tasks, model functions and body motions, format 164 | 317,973 | 210,130 | 528,103 | 17 | 595 |
| Shared instrument groups and direct keymap reads | 317,840 | 210,137 | 527,977 | 17 | 595 |
| Voice activity as input to live and predicted battles | 317,847 | 210,156 | 528,003 | 17 | 595 |
| Scenario analysis, monster records, menu comparisons and script capture | 317,775 | 210,115 | 527,890 | 17 | 595 |
| One battle update for prediction and playback | 317,802 | 210,089 | 527,891 | 17 | 595 |
| Session rules from the library and prepared cinematic chains | 317,768 | 210,078 | 527,846 | 17 | 595 |
| Shared scenery metadata and borrowed mesh buffers | 317,775 | 210,078 | 527,853 | 17 | 595 |
| Retain world terrain across changes of party | 317,802 | 210,078 | 527,880 | 17 | 595 |
| Read typed records from importer collections | 317,771 | 210,072 | 527,843 | 17 | 595 |
| Bind only affected field models | 317,773 | 210,087 | 527,860 | 17 | 595 |
| Share projectile placement across attacks | 317,788 | 210,077 | 527,865 | 17 | 595 |
| Give the game ownership of battle entry and outfit selection | 318,078 | 210,287 | 528,365 | 17 | 595 |
| Preserve edited resources during partial imports and language changes | 318,463 | 210,381 | 528,844 | 17 | 595 |
| Bind equipment to actions, order scene updates and verify recorded combat | 318,753 | 210,838 | 529,591 | 17 | 595 |
| Settle combat once, validate scene entry and protect published data | 319,892 | 211,840 | 531,732 | 17 | 595 |
| Named equipment and monster data, JSONC patches and field discovery, format 165 | 320,312 | 212,010 | 532,322 | 17 | 595 |

The table groups related packages, including the former device, cooking
and playback packages under Audio. The battle comparisons count toward
Presentation at the start and at format 161. They now run in Oracle.
Their move changes the package totals and leaves the overall count intact.

| Area | Production start | 161 | Current | Testing start | 161 | Current |
|---|---:|---:|---:|---:|---:|---:|
| Presentation | 87,018 | 77,958 | 74,120 | 80,895 | 66,897 | 49,367 |
| Battle | 44,472 | 38,710 | 37,842 | 60,114 | 45,932 | 44,587 |
| Game and simulation memory | 50,635 | 45,251 | 45,100 | 55,253 | 46,078 | 46,821 |
| Events | 34,788 | 29,519 | 29,615 | 18,353 | 14,078 | 12,954 |
| Content, schema and model behavior | 48,520 | 41,898 | 41,305 | 17,875 | 14,941 | 15,109 |
| Audio | 10,922 | 9,386 | 9,206 | 9,772 | 6,907 | 6,929 |
| Scripting and script commands | 21,917 | 19,585 | 19,611 | 11,126 | 9,213 | 8,559 |
| Importers and texture command | 52,254 | 46,913 | 45,853 | 6,781 | 5,820 | 5,923 |
| Media, file formats and saves | 5,384 | 4,235 | 4,367 | 1,168 | 994 | 1,012 |
| Oracle | 4,502 | 4,007 | 4,239 | 1,707 | 1,585 | 17,576 |
| Constants, game command and website | 20,493 | 9,224 | 9,054 | 4,015 | 3,515 | 3,173 |
| **Total** | **380,905** | **326,686** | **320,312** | **267,059** | **215,960** | **212,010** |

The first pass combined packages and shared test setups and observations.
Outside Rust, it added 70 lines of tabular test cases and a 241-line
architecture checker. The second pass added no scripts, fixtures or tools.
Workspace packages fell from 30 to 18 and lockfile entries from 623 to
597. Both counts held through the second pass. Fifteen production
functions exceeded 500 lines at the start. At the second checkpoint, the largest
spanned 470 lines. The encounter coordinator went from 1,774 to 458 to 415 lines.
Its helpers still count toward the game total.

The second pass removed 24,014 production lines and 19 test lines.
The largest changes affected how subsystems share data.

- Battle contact checks read the actors directly. They no longer need to
  copy a frame for the renderer. Combat and menu previews use the same
  arte and equipment bindings.
- Menu queries share their registration, backing data and caches across
  the two script hosts. Event handlers share command decoding, and the
  compiler reuses the control-flow analysis for lowering.
- Animation bindings select nodes from the decoded graph. Native draw
  passes share GPU bindings, and dialogue and menu surfaces share the
  UI renderer.
- Indexed identities and room aliases use the declarations above. Changes
  to those declarations must preserve numeric values, resource keys,
  order and the documentation exposed to script authors.

The format 161 pass removed 23,877 production lines and 25,542 testing
lines since the runtime rebuild. Two reference tables add 2,722 Markdown
lines. These supply the story and field identities used in both compiled
code and the modding guide. Include the tables when estimating the total
maintenance cost. The importer also writes more explicit clip and
material metadata in the installed library.

- A sound definition selects a recording or synthesis recipe directly.
  One command type carries shared action instructions from content through
  battle timeline binding. Individual clips and draw orders live on the
  part that uses them.
- Field resource selection, enemy actions, inventory rules and sprite
  slots keep their identities through preparation. Capture and playback
  can share the validated data while keeping mutable session state local.
- The [menu replays](../crates/game/tests/menus/menu_equivalence.rs) compare
  bundled and published stock programs with recorded results. The native
  and scripted paths were compared before the duplicate test controllers
  were retired. Keep those observations independent of any new implementation.

Format 162 keeps the runtime compiler in the script package. The
consolidation table includes every workspace crate, including tools. The
production and test split is an estimate. A conditional field in a macro
can cause surrounding code to count as test support. During validation
work, 43 unchanged lines in battle state crossed that boundary. In the
model cache, 23 removed production lines were attributed to tests. The
totals include both groups.

In the format 163 import, compared with format 162,
eight battle collections and the format marker changed. Transforming
the old records independently reproduced all 103 release times and
the rest of the new records. This check caught a missing 200-unit
forward offset on Grand Chariot's delayed burst. After correction,
36 attacks with sufficient TP and Over Limit matched the previous
simulation for 3,589 updates, including projectile positions and random
state. The [modding example](../apps/website/modding/src/artes.md#time-a-projectile)
exercises a separate change to the delayed burst.

For format 164 a clean Steam import produced 67,672 files. Rewriting
only the eight scripted [model previews](../scripts/preview/bindings.json)
and the format marker in the format 163 library gave the same files,
byte for byte. Seven of the preview definitions live in enemy collections.
For each of four combinations of story flags 147 and 148 the eight
previews produced the same translations and bone scales as before.
Both battle recordings and the field recording matched all 55 images,
60 state files and two audio tracks.

### Checking behavior across packages

For a focused check with real assets, set `RESONANCE_TEST_ASSETS` to the
absolute path of a multilingual Steam import and `RESONANCE_TEST_STEAM`
to the original game directory. The last test needs a native GPU.

```sh
cargo test --locked -p resonance-importer --lib -- --ignored installed_gameplay_menu_tables
cargo test --locked -p resonance-game --features test-support --lib --test battle_preparation -- --ignored \
    common_inputs_match_fresh all_costumes_prepare two_dolls_share
cargo test --locked -p resonance-presentation --lib -- --ignored --test-threads=1 \
    switch_language_preserves boot_and_field_reentry
```

Compare the same starting library, party and inputs. Measurements below
come from individual comparisons during the refactor on 64-bit Linux.
They cover different changes and cannot be added together. Counts of
allocator requests include temporary storage. Peak resident memory is a
separate measurement.

#### Import and content

The [publisher](../crates/importer/src/publication.rs) validates staged
files and checks paths again when installing them, including directories
and link rejection. Compare a clean import with a clean import. To check
a category update, take two copies of the same installed library. Apply
the same update to each. Compare the files written and the hashes of
their contents, including translations and unchanged members of merged
collections. A library can have older output from a previous writer even
when it has the same format number.

Mesh, animation and collision output use the same [binary buffer](../crates/formats/src/gltf.rs).
The [motion writer](../crates/content/src/animation/codec/writer.rs)
stores an array once per file when its width and floating-point bits match.
Clip sampler numbers stay local to the clip. When exporting a single clip,
follow its actual accessor indices. Arrays can be shared across clips and
can appear in any order. The reader stores one-key curves and one-node
tracks inline. Longer curves use heap storage as before.

In a full Steam import, the 12,284 GLB files with animations decreased
from 4,451,336,048 to 3,719,895,280 bytes. Only 8,545 of the 67,672 files
changed. The new files decoded to the same 72,847 clips, including
4,522,166 tracks and 13,551,904 channels. The comparison covered the
ordered file and clip names, transforms, interpolation and keyframes.
The model, audio and gameplay checks use the runtime readers.

Compare the ordered names and normalized bytes of documents, property
sources and override chains. Check stock English, French, a scripted
overlay, and GameCube Augmentation with Ghost Wolf. A sound name shared
by two mods still needs the file selected from the right package. The
[schema cases](../crates/symphonia-script/tests/runtime/schema.rs) cover
overlapping alternatives, inherited fields and the effect of defaults
on resource links.

For a memory comparison, scan the installed GameCube Augmentation and
Ghost Wolf packages once. Check English with both English and Japanese
audio, French with English audio and Italian with Japanese audio. Include
the inventory, composition and media reference checks in the allocation
counts. Exclude hashing and menu compilation. The four selections together
went from 82.88 million allocations requesting 12.42 GB to 51.99 million
requesting 8.01 GB. The document, source, override and localized media
hashes matched. In two runs in opposite order, peak resident memory for
the process including hashing fell from 2,040–2,064 MiB to 1,610–1,624 MiB.
For a single stock English open the ranges were 1,487–1,505 MiB and
979–1,025 MiB. The single open made about 37,000 additional allocations.

For numeric resource lookups, 18,019 installed keys gave the same
results, including equality checks. Of these, 14,707 had a single
number. A sample of 200 evenly spaced keys in both directions went
from 1,578 allocations to zero. Include the cost of constructing the
reverse index when measuring admission.

#### Runtime compilation and saves

The [VM](../crates/symphonia-script/src/vm/memory.rs) reads static zeros
until a write changes the bytes in its 64 KiB bank. Snapshots share
the bank until their bytes diverge. A typed asset cell keeps its original
offset, width and name through a [save](../crates/resonance-events/src/persistent.rs).
Test partial writes as well as reads. Writing even one zero byte over a
deferred cell cancels its restoration when a missing mod returns.

In the stock battle menu probe, an ordinary controller tick requested
701 bytes across nine allocations, down from 66,741 across eleven.
Painting each of four sampled slots requested 89,323 bytes across 28
allocations, down from 231,871 across 35. Each slot still produced
41 draws and nine operations. The probe counted allocation requests
after initialization, including reallocations.

Creating an empty bank and cloning a populated bank each went from one
65,536-byte allocation to none. Changing a shared bank still costs a
full copy. Creating a bank and immediately writing a nonzero word took
10.4 microseconds, up from 4.3 in six alternating runs per build on one
CPU in the unoptimized test profile.

We repeated the comparison with the VM alone compiled at optimization
level 3. The trace matched across 131,072 mixed operations, including
copies, deferred cells and reads spanning the end of the bank. These
medians cover eight runs per build on one CPU. They exclude the renderer
and the rest of the script interpreter.

| Memory operation | Before | After |
|---|---:|---:|
| Create and write one nonzero word | 681 ns | 764 ns |
| Clone a populated bank | 3,082 ns | 17 ns |
| Clone and change one word | 3,112 ns | 3,131 ns |
| Clone and issue 30 writes | 3,537 ns | 3,872 ns |

Run the prediction test in a fresh process. Creating a VM or loading
the [default controls](../crates/content/src/input.rs) for the first time
inside a prediction used to leave a global allocation in the frame's
temporary storage. The next frame could no longer reuse the arena.
Predictions can now read shared defaults and build missing ones locally.

```sh
cargo test -p resonance-presentation --lib cached_scene_and_pose_endpoints_share_scene_storage_and_release_before_reuse
```

A namespace can retain its latest immutable [script selection](../crates/content/src/prepared.rs)
with the parsed imports and standard scenario symbols. Each new preparation
still reads the selected files, applies patches and checks the module names
and bytes before sharing those results. Keep host checks and root compilation
specific to the caller. When the namespace first gained this cache, ten
new captures of the same installed Iselia scenario showed a drop in
average allocation requests from 161,227 to 70,300. Rotating
through four fields changed the average from 163,756 to 72,829. Both probes
used fresh snapshots in one library. They measure compilation and input
capture, excluding graphics, audio and scene setup.

The [source index](../crates/content/src/prepared.rs) now follows file
order. It can compare a capture against the previous selection before
building a map. An edit at a stable path leaves the parsed syntax of
other modules in place. The compiler still checks new import edges,
names, types and permissions. Workers lock the cache only to read or
publish a selection.

| Operation | Previous allocation requests | Current allocation requests |
|---|---:|---:|
| First capture of 164 installed modules | 3,285 | 3,410 |
| 16 further captures, reading the files again and looking up the frozen sources | 58,400 | 43,968 |
| 100 lookups on one frozen capture | 35,700 | 100 |
| Index a single edited module among 167 | 361 | 8 |

These counts include reallocations in a local test build. The last row
uses three additional modules forming an import chain. The first capture
costs more requests because individual modules can now be shared. In a
separate check, six concurrent workers made 552 changes to the imported
constants, including syntax errors and cycles. Results matched fresh
compilation in all cases. Earlier selections remained usable.

The [native command catalogue](../crates/symphonia-script/src/native.rs)
builds the inspection table and numeric call IDs directly. The four
interpreter instructions have inspection rows only. A procedure must
declare the type of every argument or leave them all unaudited. The
compile-time checks reject duplicate opcodes, duplicate flags and
conflicting return declarations. The VM, reference generator and script
compiler read the same 237 rows.

Each argument owns its name, type, actor role and allowed asset families.
Audited native types refer to the [published
domain](../crates/symphonia-constants/src/script.rs) so that a misspelling
fails at build time. For a new [motion
bank](../crates/symphonia-constants/src/resources.rs), give the actor, base
address and slot numbers. The same slot determines the numeric ID and
the native motion name. Leave irregular aliases explicit. The change
preserved all 9,499 published members and the 18 generated source files.

The [script compiler](../crates/symphonia-script/src/compiler/compile/declarations.rs)
shares each named record or variant layout with every use. A type that
stores no VM words can still have many fields. For example, 19 declarations
starting with an empty record and pairing two copies of the preceding
record used to expand the final type to 524,287 nodes. The
[layout](../crates/symphonia-script/src/authored.rs) now records slot
count, text use and screen transfer restrictions once per group. The VM
still checks values in wire order.

The [event launcher](../crates/resonance-events/tests/common/launch.rs)
builds the same programs for direct VM tests, field sessions and world
sessions. Use the actual scene owner for input and clock updates. A paused
script can still have moving actors. Before and after this change, the
1,657 event and 175 game program buffers matched byte for byte.

The [instruction table](../crates/symphonia-script/src/scenario.rs)
declares each original opcode with its operand width, signedness,
mnemonic and executable operation. Decode fixed control words before
the native call range that contains them. Keep unsupported and truncated
instructions readable for round trips. Comparing all 65,536 first words
at nine input lengths and 17,640 generated source cases gave the same
results as the previous decoder and compiler.

For a loaded session, check the order and contents of `rules.texts()`.
All 4,550 labels matched. After one warmup, a session load went from
14,762 allocations to 3,093 on average over 100 calls. These counts
exclude opening the library and reading files.

To isolate a save edit, clone a party and change a single field. Serialize
the original, the edited copy and the edited copy after reloading. Test
changing several collections too. An edit that touches every collection
pays for all their copies. Test New Game Plus, saved references to
temporarily unavailable mods and script globals as well as ordinary edits.

#### Battle

Run the [recorded combat checks](../tools/oracle/README.md#recorded-combat-clocks-and-cameras)
when changing action retirement, resident spells, the camera or HUD placement.
The recorded caster phase, spell-slot age and condition counter have
separate end points. Compare all three. For camera placement, use the
stored view and projection matrices to compute expected pixels.

Use formation 2 with no learned skills and parties (1, 2, 3), (4, 5, 6, 7)
and (8, 9). Repeat formation 43 for selection and audio checks. Compare
the chosen files, prepared audio and ordered sound requests. Repeat
with a costume prop, a doll and an enemy variant. Use the story model's
scale to fit its markers and apply enemy scale after spawn rules.

The [battle preload](../crates/game/src/battle/encounter/common.rs) borrows
startup bytes as it reads them. An early measurement reduced the
Material Blade selection from 5,824 file names to 15 and the Nobleman
model from 5,892 to 84. The [current selection](package-review.md#who-owns-a-battle-actor)
also separates a model's dependencies from its victory performance.
During battle preparation, include the requested files in the encounter
and restore its original source for subsequent reads. Executable
sources are always selected again at a new preparation boundary.

The party [roster](../crates/importer/src/battle_party_mappings.rs)
maps each costume slot to a field model and a battle body. Repeated
packages use the first battle name for that character. The model pass
checks props before sharing each rig and skeleton with the victory and
event passes. Across two focused imports, 3,059 staged entries matched
byte for byte, including the comparison fixtures and probe records.

The following probes isolate different parts of the battle lifecycle.

| Operation | Measured change | What to keep fixed |
|---|---|---|
| Capture all 1,382 installed actions | 12,390 to 8,207 allocations | 175 sound keys and 1,557 files. Test named effect banks with mods. |
| Prepare shared battle inputs | 1,377,623 to 630,979 allocations | Begin after capturing UI and gameplay data. |
| Prepare each of the three parties | 9,896 to 6,545, 16,956 to 9,377 and 5,568 to 3,962 allocations | Average ten preparations per party with the same shared inputs. |
| Copy battle state after entry | 110 to 91 allocations and 96,029 to 65,533 requested bytes | Average 100 copies, excluding setup. |
| Fork the results lifecycle | 8, 11 and 21 allocations to 3 at each size | Use zero, one and 40 inventory entries. Measure host state separately from simulation. |
| Select particle materials | About 74 to 4.5 ms per call in the test profile | Prepare the library first. Compare blend and palette sets across 106 banks and 543 schedules. |

For a 450-update comparison, press attack every 48 updates and hold for
four. Check predictions against committed frames and compare both builds.
The measured run included 344 frames with active actions and 74 cues.
Where a recording omits a random draw, retain independent checks on
allowed outcomes, timing and attribution.

The [combat runtime](../crates/battle/src/state.rs) owns each victim's hit
counts by contributor. Verify amounts during a combo and at the first idle
tick. Defeat, interrupted recovery and a Unison follow-up can have different
reset rules. The published frame carries the public combo totals.

A particle [schedule](../crates/content/src/battle_effect/document/programs.rs)
keeps each draw relative to the spawn that reads it. A negative offset
reuses a draw from an earlier spawn in the same program. A motion change
counts back through spawns, ignoring intervening sounds. Validate these
references in the final stable time order. Repetitions share the settings
but consume their own draws. Only the comparison export converts
references to absolute positions.

A measurement on 64-bit Linux loaded the schedules from 332 installed banks
together, retaining template names and substituting inert declarations
for artwork and behavior. All 29,317 spawns kept their timing, resolved
references and editable representation. The number of separately stored
birth records fell from 29,317 to 9,543. At 2,928 bytes each, these records
occupied 27,941,904 bytes, down from 85,840,176. This counts only the
records themselves. Heap contents, reference counts and allocator overhead
are extra. Live battles can use a smaller selection of banks.

#### Fields and presentation

[Field preparation](../crates/game/src/field/prepared.rs) validates the
supplied collision groups while building both ground and regional meshes.
Field entry requires ground before starting the script. Of the 509 Steam
fields, Meltokio 393 contains a script and an empty actor table with no room
geometry or collision. The [inventory check](../crates/presentation/src/new_game/tests/world.rs)
must still prepare it and reject attempts to enter it. All other fields
must support walking and checkpoint creation.

To check incremental field loading, add Mithos to fields 2, 193, 340,
545 and 552 and Remiel to field 238. Check selector routes, clip
durations, service motions, collisions, visibility, camera tracks and
save notices against a full rebuild. In ten repetitions for each field,
the sum of average allocation counts fell from 378,892 to 210,998.
Exclude GPU uploads and initial entry.

Prepare [world collision](../crates/content/src/overworld/collision_mesh.rs)
once for each terrain variant. A [world
transition](../crates/presentation/src/overworld/preparation.rs) can reuse
the resident geometry and add models and cinematics. Replay the selection
of scripts, dialogue and audio. Keep the chosen collision map and visible
tile mask separate because an entry script can change the scenery. Compare
the [rendered frames](../crates/presentation/examples/overworld_capture.rs)
and the material state by actor, model and part. Entity iteration order
can change when an instance and its draw batch are bound together.

A [model instance](../crates/presentation/src/model_asset.rs) shares joint
order and inverse bind transforms in a single skin. There is no separate
Bevy asset label for the inverse binds. The preview owns the prepared
parts once. Motion endpoints and predicted transforms still belong to
each live instance. Rigid scenery may declare zero channels
even if its mesh has a skin. When a file has no buffer views, the
[writer](../crates/formats/src/gltf.rs) omits its empty accessors and
buffer declarations. A fresh library comparison found 16 such models.
Each retained its binary payload, node hierarchy and bind pose.

A [material](../crates/presentation/src/materials/stream.rs) owns its
images and appearance. Its GPU record keeps a slot and a dirty flag.
The first upload includes hidden surfaces. Subsequent changes wait for
a visible draw. A body can switch to a faded pipeline without allocating
a second asset. Both pipelines still need prewarming, and the texture
offset for each pass must survive toggles. The render world takes a
snapshot of changed rows during extraction and uploads contiguous ranges
from its own copy.

The [GPU shader collection](../crates/presentation/src/renderer/shaders.rs)
registers the same sources for drawing and validation. Draw the same
[HUD layer](../crates/presentation/src/battle_ui/layers.rs) twice to
catch offsets applied to the source vertices. Join only consecutive
menu draws with the same material. A 3D scene ends the current batch.
Hide an empty stream without discarding its geometry. A shorter run
releases surplus materials and keeps vertex storage for the next burst.
