# Asset library and modding contract

Status: fresh implementation of the full contract from the pre-refactor base
`97e94435`, retaining its committed hotfixes. The rejected implementation is
reference material only: do not bulk-restore it or resume reducing its source.
Implement shared production paths from this base and migrate their callers.
Earlier format-137/save-29 results do not establish completion of this work.
The full feature set must be implemented and validated within the budget;
removing the implementation is not a completion path. Windows portability remains
required; native Windows execution is explicitly user-deferred and unverified.
WebAssembly is out of scope.

## Budget and design rules

The complete diff against frozen main (`37ac9ebd`) may add at most **20,000 net
lines** across all text files, including production code, tests, tools, documentation
and data. Subtract only the raw LF on actual constant, ID and name declarations
in `crates/symphonia-constants/` and their attached Rust documentation on both
sides. Count generic macro implementations, exports, manifests, tests, helpers,
ordinary comments and blank lines. Gameplay and publication logic belong in their
owning crates. Run `python3 tools/check-change-size.py` in the development shell.
Its JSON report includes the eligible source lines on each side and the separate
Rust growth diagnostic. Moving code,
repository archives, generated wrappers and new fixture frameworks do not avoid
this limit. Prefer shared existing implementations and material integration checks
over parallel type systems, per-feature machinery and repetitive tests. Preserve
useful baseline test coverage. Remove a test or its support/data only when it is
demonstrably useless or redundant, with a specific rationale and identification
of any retained coverage. Do not fund this budget through unrelated test deletion.
Reuse existing checks; add a regression only for a material risk they cannot
verify. Preserve production validation and ordinary authoring tools, and avoid
new test frameworks or a test for every implementation detail.

The importer and its CLI also retain their independent pre-change budgets:
130 Rust files / 37,991 lines / 1,401,243 bytes for `crates/importer/src`, and
one file / 290 lines / 9,901 bytes for `apps/resonance-import/src`. Do not fund
growth by relocating importer code to another crate.

- The filesystem is the authoring interface. Use readable resource directories,
  conventional entry documents and adjacent media; no registration/export/build
  command is required for ordinary edits or runtime-format replacements.
- Use static JSONC and optional SymphoniaScript transformations. Reuse the Rust
  compiler/interpreter; do not introduce another language or a JSON patch DSL.
- Make a clean pre-alpha break: no old-format readers, migration, compatibility
  aliases, fallback layouts or automatic repair. Keep one explicit format version.
- Use upstream `nod` and its native codecs without a local parser fork. Keep the
  importer, loader, compiler and evaluator in Rust.
- Use regular files/directories; retain symbolic-link rejection throughout.
- Fresh cooks are deterministic. No recovery, resume markers, rollback directories,
  persistent cook cache, output-exists skipping or dependency on previous output.

## Shared architecture

- Use one generic typed catalogue for resource discovery, keys, lookup and final
  reference validation. Domain entry documents retain their real Rust types and
  existing gameplay rules; each domain must not add its own registry/index layer.
- Use one resource-source interface for regular filesystem, archive and in-memory
  inputs, with one immutable snapshot of selected layers, bytes and provenance.
  Metadata evaluation, script imports/constants, media capture and diagnostics
  consume that snapshot rather than reconstructing parallel effective libraries.
- Derive script schemas and constructors from the Rust/Serde document definitions.
  Preserve typed references and wire/default rules without handwritten mirror
  structs, a separate per-domain schema language or a generic JSON patch walker.
- Extend the existing SymphoniaScript compiler/VM for metadata values and native
  resource payloads. Reuse its imports, checking, calls and diagnostics; add no
  second interpreter or per-property patch setter framework.
- Route preparation and save binding through these shared identities. Native
  number adapters stay at explicit native boundaries; authored resources do not
  acquire a parallel allocated-ID catalogue or a key/number compatibility union.
- Keep binary conversion in the existing importer owners and publish their final
  documents directly. Shared mechanisms need concrete callers before expansion;
  avoid speculative frameworks and duplicate owner/capture/cache representations.

Review the catalogue/source/snapshot and compiler/schema interfaces together
before extending domain callers. Reference archives may inform semantics, but
builds, checks, authoring and runtime must not depend on those archives.

## Resources and ownership

A resource key is its library-relative directory, with portable `/` boundaries;
media references name real files. Keep display names independent of keys.

```text
items/my-mod/berry-gel/item.jsonc
items/my-mod/berry-gel/icon.ktx2
characters/my-mod/hero/character.jsonc
characters/my-mod/hero/learning.jsonc
battle/artes/ghost-wolf/{arte.jsonc,action.jsonc,ghost-wolf.glb}
battle/effects/ghost-wolf/impact/effect.jsonc
battle/arenas/my-mod/courtyard/arena.jsonc
fields/my-mod/garden/{field.jsonc,actors.jsonc,messages.jsonc,scenario.sym}
skits/portraits/{skit.jsonc,messages.jsonc,scenario.sym}
portraits/presea/neutral/{portrait.jsonc,states/resting.ktx2}
audio/sounds/my-mod/impact/sound.jsonc
bindings/{items,characters,fields,artes,portraits}.jsonc
```

A skit named `portraits`, `catalogue` or `effects` cannot collide with another
domain. Entry documents discover added resources; no global registration table
or ancestor-based virtual-document guessing is involved. Eliminate encoded
hierarchy, scalar files, collection markers, separate order files and one-use
wrapper documents. Split metadata only for a meaningful independent owner.

Keep independently owned media independent even when its bytes match. Hashes,
cook selection/order and existing output must never choose an unrelated owner.
Intentional sharing uses explicit stable references. Within-owner deduplication
and genuine native/maintained shared-source dependencies remain valid.

Resource catalogues and independently editable contributions use stable keys.
Ordered contributions carry `order` in the entry and sort by `(order, key)`;
frames/timelines remain ordered lists. Preserve repeated weighted entries and
meaningful sequence instead of turning every list into a set.

JSONC was chosen for consistent local grouping of nested conditions, timelines
and mixed dialogue. TOML works with Serde and is reasonable for small records;
compatibility and the existing JSON shape were not reasons to choose JSONC.
Keep one static syntax, reject duplicate keys/unknown fields, omit unnecessary
nulls and redesign awkward records for readability rather than copying serializers.

## Typed SymphoniaScript layers

An adjacent `item.patch.sym` transforms the preceding typed document:

```rust
script assets;
use assets::Item;

pub fn patch(original: Item) -> Item {
    let mut item = original;
    item.price = 200;
    return item;
}
```

The interface is `patch(original: T) -> T`, including supporting documents such
as messages and action timelines. Values, including nested collections, have
copy semantics. Changing a copy must not mutate `original` or earlier layers.

For each enabled mod, in the user's explicit order:

1. Apply complete documents and media replacements.
2. Apply document patches; a patch requires an inherited document, and a layer
   cannot supply both its full document and patch.
3. Apply optional root `overlay.sym`, whose `patch(Library) -> Library` can
   coordinate typed resources and references across the library.

Complete files intentionally replace; patches preserve whatever they do not
change. A translation and balance patch compose. Cross-resource references are
checked against the final library so independent additions can refer to each
other. Media remain ordinary last-layer-wins files, outside script execution.
No `$remove`, JSON pointers, string-addressed setters or automatic conflict repair.

Generate script records, enums, references and supporting constructors from the
Rust/Serde document definitions. Do not make amateur modders reproduce every
struct or maintain a second schema. Preserve real key types, optional fields,
flattened records, numeric ranges/precision and recursive schema edges.

The asset profile provides synchronous pure functions, imports, conditional and
loop control, variable lists/maps and UTF-8 metadata strings. It has no live
battle, task scheduling, suspension or filesystem writes. Lists/maps support
iteration, lookup, insertion, removal, replacement and deliberate reordering.
Large metadata stays in Rust-owned storage rather than consuming a catalogue-sized
fixed VM stack. Missing keys and unsupported constructs fail with useful context.

For example, a `Victory` patch can add nested typed entries without redefining
its schema:

```rust
script assets;
use assets::Victory;
use std;

pub fn patch(original: Victory) -> Victory {
    let mut victory = original;
    victory.timelines = std::map::insert(victory.timelines, "festival",
        Victory::Timeline {
            events: Some([[0, Victory::Event::Pose { rate: 1.0 }]]),
        });
    victory.costumes = std::map::insert(victory.costumes, "festival",
        std::map::insert(std::map::new(), "ordinary", Victory::Performance {
            motion: "battle/party/my-mod/hero/festival/victory.glb",
            timeline: "festival",
        }));
    return victory;
}
```

Context supplies `map::new()`'s key/value types. Collection functions return new
values; assign their result. A root overlay exposes typed maps such as
`library.items`, `library.characters` and `library.actions`, not binary media.

## Native scripts, identity and persistence

Integrate `rowan/readable-scripts` (`41522823`) and the relevant learnings from
`rowan/mod-support-foundation` (`2d568f37`) through existing compiler/runtime paths.
Readable original scenarios declare `script scenario;`; authored gameplay and
asset profiles keep their own value/host contracts.

Decompile/compile original scenarios byte-for-byte, retaining operand widths,
event registry order, auxiliary data and control flow. Name operands only where
their domain/native evidence supports the name; unrelated integers stay integers.
Compile selected source and standard constants from one captured mod snapshot.
Retain the prepared program; playback does no compilation or loose-file reads.
Preserve native camera, dialogue, inventory, collection, field-service and audio
semantics without importing positional save identities or binary/source fallbacks.

Original numeric requests resolve only through the owning typed bindings.
Ordinary definitions and authored tasks use full typed resource keys, with no
number-or-key union or need to choose unused original slots. Animation names are
local to an action and bind to its selected rig. Runtime handles are transient;
an added item must never inherit another item's icon, prop, behavior, voice or
Unison recipe because its handle happens to match an original number.

Native resource query results retain kind/key payloads through expressions,
arguments, assignment, calls, registers and exact-width memory. Equality resolves
numeric selectors forward, including aliases. Only actual arithmetic/numeric
formatting requests a genuine unambiguous native projection; absent or ambiguous
projection fails instead of allocating an invented original ID. Fixed physical
slots, simulation modes and documented sentinels stay ordinary scalar values.

Save stable keys for all owned/active references and script resource cells:
items/equipment, characters/formation/leader/chef, titles/costumes/EX skills,
artes/shortcuts/uses/Unison, recipes/mastery, fields/world locations, shops,
collections, battle history and authored resources. Validate before constructing
live state or calculating stats. Reordered catalogues cannot redirect saves.
Missing active/owned resources fail by key; absent historical records retain
their keys. Resource-valued legacy memory records offset, width and kind/key,
validates range/overlap and restores atomically without encoding handles in bytes.
Preview, full load, actual asynchronous worker and runtime resave share this path.

## Runtime content and acquisition

Cover the whole editable library: items, character growth/titles/costumes,
shops/cooking/crafting/foraging, formations/arenas/enemies, actions/effects,
models/materials/motions, fields/world/skits, UI/fonts, sound/music and movies.
Use KTX2, GLB, FLAC, H4M and MKV without duplicating information carried by those formats.
A fundamentally new simulation/rendering algorithm may require engine work;
metadata loading alone is not evidence of executable support.

- Separate field and battle item behavior. Target scope/history flags are rules,
  not original ID ranges; supported enemy use resolves allies/opponents relative
  to the user without spending party inventory.
- Acquisition is editable: independent keyed shop, learning, crafting, foraging,
  enemy/formation reward and scripted-gift contributions compose. Shop count is
  not fixed at 52. Reward scope/chance/count/modifiers are explicit and atomic.
- New-game defaults apply only on creation. Level learning runs through progression;
  installing a learning mod must not silently grant/assign eligible artes on load.
  Explicit hooks handle immediate acquisition, including existing high-level parties.
- Equipment owns eligibility, icon, optional model, properties and descriptions.
  Define stacking/lifetime/combo scope and exclusions. Target/cost/AI/menu queries
  are pure; admitted actions commit payment/procs once. Inactive properties consume
  no random draws. Invalid rewards publish neither partial items nor random state.
- Haste preserves event order/hits while changing its declared action clocks.
  Echo Charm displays the TP actually charged; Momentum Ring follows combo scope.
  All-Multiply/All-Divide cancel before rounding, including odd damage/absorption
  and Unison contacts. Status expiry/reapply/stacking has explicit semantics.
- Party and enemy authored spells share preparation, targeting, TP, AI and release
  primitives. Prepare effects/sounds/projectile/rebound closure and mid-battle
  learnable actions before playback. Keep action, spell-slot, cosmetic and condition
  clocks distinct; cosmetic changes cannot silently alter cast availability.
- Authored martial event/contact/feedback payloads use typed named effect, sound
  and projectile resources. Optional payloads are optional references, never
  numeric mute/legacy-bank unions. Direct sounds require effects; action voices
  support recorded and synthesized sources under the explicit voice policy.
- Ordinary profile/normal/enemy/Unison/field/skit audio uses named Sound resources;
  per-use clocks do not retime shared owners. Roles and nested recipes validate
  before activation, including unused local tables and tolerant diagnostics.
- Authored arenas, world Models/Markers/Landmarks/Cinematics and two-participant
  Unison scenes work without native bindings. Native special families use explicit
  adapters/provenance. Combination duration controls its shared 15-tick neutral
  tail: duration 90 publishes RGB 1–75, neutral 76–91, then completion.

A cinematic that resumes world travel uses the saved return position. An initial
cinematic without one must declare `return_state` in its own world; validate that
placement and the finite completion chain before activation. Reserve the next
transition before committing completion effects, and never run the ordinary world
VM during cinematic playback.

Keep capability limits honest. Custom spell motions, stored participant/weapon
tracks, cut-ins/summons, native Aqua Edge/model-animation/seal specialties and
martial flight/hammer/steal/callback recipes need either an implemented reusable
primitive or explicit rejection. A shared `Throw` representation alone does not
promise authored martial throwing; normal-attack throwing is a separate route.
Do not disguise unsupported behavior behind accepted fields or native slot limits.

## Portraits and ordinary media mods

A portrait is independent of its skit. Keep complete native copy states and named
tracks, explicit source bindings, authored logical dimensions and independent
physical resolution. A neutral base can serve several expressions; the folder
label describes the set, not necessarily the base image. Track identity must not
come from a representative character or byte-equal recipe.

A pure texture mod supplies replacement KTX2 files and package notes only. It
must not require JSONC, script/binding overrides or generated mapping files.
Preserve alpha, color space, authored mips and logical coordinates at higher
resolution. Represent contradictory full-portrait cutout observations faithfully;
never select one observation to overwrite another. Short supplied images require
an explicit policy, never silent padding/native fill. The optional Rust texture
tool produces a GameCube/source/canvas/runtime/difference review at 400% with a
same-position portrait selector. Pixel equality proves the conversion adds no
seams; it does not certify the supplied expression or invent missing artwork.

## Loading, diagnostics and clean conversion

One Rust implementation indexes metadata, evaluates layers, admits references
and prepares selected media for game and developer checks. Normal opening admits
all metadata; existing paranoid checks decode exhaustive media/host bindings.
Ordinary startup streams movies and does not eagerly decode every unused asset.
Keep selected metadata/source generations immutable. Captured optional absence
and selected bytes remain stable within preparation/playback. Restart opens the
new namespace; missing/invalid selected files fail instead of revealing lower layers.

Errors name resource, property, physical file/mod and script source span.
Distinguish base replacement from mod-to-mod overlap; report actual relevant
writers, including consumer references/constraints and changed target kinds,
rather than unrelated later patches or equal display labels. Retain strict
wrong-family/role, path/case, duplicate, binding and media diagnostics.

Disc extraction works independently for either disc; disc-two failure preserves
an already extracted disc one. Validate all inputs/output overlap before cleanup.
Clean each declared converter scope and publish deterministically from source;
Rogue alone/together with Thief must have identical definitions/paths. Do not
infer shared ownership from hashes or existing destination files.

## Acceptance

- Skits named `portraits`, `catalogue`, or `effects` load without namespace
  collisions.
- Asset paths have readable directory boundaries and no importer-generated
  percent-encoded hierarchy.
- Metadata is grouped by meaningful resources/documents, without scalar files,
  collection markers, or separate order files.
- The exact `patch(original: Item) -> Item` interface can change one field while
  preserving all unrelated values, including nested values changed by earlier
  mods.
- Translation and balance overlays compose; an explicit full replacement has
  clear, documented precedence.
- Scripts can add/remove keyed entries, edit variable-length timelines, perform
  conditional transformations, and construct new metadata strings.
- The `rowan/readable-scripts` work is integrated: readable original scenarios
  preserve binary semantics and exact roundtrips, proven operand names retain
  their evidence, and selected source/constants compile from one mod snapshot.
  Re-run the branch's applicable corpus, native semantic and gameplay checks
  against the current resource format; its earlier test results are not current
  integration evidence.
- Whole-library overlays can coordinate changes across resource types without a
  catalogue-sized VM stack allocation.
- New items, artes, and skits work without coordinating original numeric IDs or
  adding hard-coded engine registrations.
- Adding or reordering independent mods preserves inventory, equipment, learned
  artes, shortcuts, use counts, and history across save/load. Missing required
  content produces an error naming its stable key.
- Added items never acquire unrelated native equipment, art, or behavior through
  a coincidentally equal runtime handle.
- Two mods can add shop entries, learning rules, and formation/monster rewards
  to the same owner while preserving one another's entries and original content.
- New shops are not limited to the original 52 slots. Crafting, foraging, chest,
  and scripted-gift acquisition have documented editable records or typed
  gameplay hooks, with direct references to added content.
- All seven gameplay examples named in phase 6 work alone and together. Their
  definitions, acquisition, captions, icons, equipment, and actual execution are
  checked; merely loading their catalogues does not satisfy this criterion.
  Exercise purchases, learning, and victory awards through their gameplay paths,
  rather than inferring them from a stock list, learning table, or prepared reward.
- Learning additions work for new parties and existing saves through their
  declared progression/acquisition events. Check a party already above the
  learning level; loading alone does not rewrite its learned or assigned artes.
- Haste preserves action events while changing the specified clocks. Echo Charm
  keeps displayed and charged TP consistent. Momentum Ring follows its combo
  scope/stacking rules. Unmodified actors retain their original random sequence.
- Repeated menu, AI, and target queries leave payment, pending benefits, and
  random state unchanged. Admitted actions settle them once; invalid reward
  definitions cannot publish partial party or random-state changes.
- Item effects, recipient scope, and gel/potion history follow their definitions
  after handle allocation changes. Supported enemy uses affect the intended
  side without spending party inventory. All-Multiply and All-Divide cancel
  before rounding, including an odd-valued contact.
- Authored spells use the shared preparation path for party and enemy actors;
  required media and mid-battle learnable actions are captured before playback.
- Shared ownership is intentional and visible. Equal bytes alone never redirect
  one resource into an unrelated resource's directory.
- Cooking Rogue alone or with Thief produces identical Rogue definitions and
  media paths. The same invariant applies to other focused converters.
- Corrupt or stale output cannot suppress conversion. Reruns regenerate a clean
  declared scope, with no recovery state.
- Known input images and extracted sources cannot be deleted by output cleanup.
  Disc extraction works independently for either disc.
- The skit-only texture mod supplies media without asset declarations, binding
  overrides, or scripts. Resolution changes preserve logical coordinates.
- Missing resources and incompatible formats/bindings fail validation with
  useful source context; parsing metadata alone is insufficient.
- Prepared reads and playback retain the chosen layer and captured inputs.
  Restart observes current files; a missing or invalid selected replacement
  reports an error instead of exposing a lower layer's content.
- Diagnostics distinguish ordinary base replacements from mod-to-mod overlaps,
  identify the actual contributors, and admit valid new resource families absent
  from the base. Package notes stay outside content, and a declared obsolete
  format fails early without an old-format reader.
- Texture conversion preserves dimensions, alpha, color space, and declared mip
  behavior without silent coordinate-changing padding.
- Conflicting HD cutout observations are reported explicitly and can be expressed
  faithfully through the supported portrait representations.
- Native Windows and Linux evaluate the same definitions and overlays using the
  shared Rust compiler/evaluator and the same resource-source interface.
- Mod creation, installation, and packaging need ordinary filesystem operations,
  text/media editors, and an archive tool. There is no mandatory asset CLI.
- The importer and its CLI stay within their pre-change source-size budgets;
  obsolete publication and recovery machinery is deleted.
- A fresh cook and recreated examples use only the new format. No obsolete
  format readers, compatibility aliases, migration tools, or failure-recovery
  mechanisms remain.

## Verification and rebuild completion

Meet the 20,000-line whole-diff budget, discounting only constant definitions and their attached documentation,
before claiming completion. Preserve useful baseline tests and run the checks
appropriate to each change. Any removed test needs a specific uselessness or
redundancy rationale; unrelated test deletions cannot fund production growth.
Use production validation, focused manual checks and generic corpus tools, adding
only necessary material regressions. Finish schema/compiler/runtime, fresh cook/admission and independent
output comparisons, the seven examples separately/together, actual save-worker
and retained-owner/residency routes. Rebuild the pure portrait pack and 400% review
through the normal layer path. Keep source-size and input-protection checks.
Do not replace runtime evidence with metadata success or compiled-only fixtures.

Preserve strict native diagnostics: the all-field audit identified Flying Dragon
137's wrong-kind camera and Luin 449/450's wrong-kind/absent overlay. Traversal and
original-native diagnosis do not mean those invalid requests pass. Do not invent
assets/debug algorithms or weaken errors to force universal green host binding.
Bounded GPU/PCM checks do not establish all-branch playback, complete-pack GPU
rendering, all-frame RGB equality, general leak freedom or hardware performance.
Native Windows execution remains accepted deferred work, never a passing result.
The repository documents contracts and normal workflows, not checkpoint diaries,
ephemeral local receipts or parallel archived implementations.
