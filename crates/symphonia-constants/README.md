# Symphonia constants

This leaf crate owns known numeric game identities. One `ids!` declaration supplies
an explicit `#[repr(...)]` enum, iteration, checked numeric conversion, symbolic
parsing/printing and optional initial resource names. It depends only on optional
Serde support.

```rust
use symphonia_constants::{FieldId, ItemId};
assert_eq!(ItemId::MemoryGem.raw(), 491);
assert_eq!(ItemId::try_from(491), Ok(ItemId::MemoryGem));
assert_eq!(ItemId::MemoryGem.to_string(), "MemoryGem");
assert_eq!(FieldId::Iselia0332.resource_name(), Some("iselia-0332"));
```

`resonance-script-content` generates `.sym` definitions from `KnownId` during
cooking and for development checks. Add or correct IDs in this crate. Derived
subsets such as playable party characters and caravan stops reference the
parent enum's discriminants.

Use Rust documentation comments (`///`) on enums and members for notes that
modders should see. `KnownId` retains them and the cooker publishes them beside
the corresponding `.sym` declarations.

## Names and resources

Enum names are stable symbols. Resource names provide initial editable asset
paths. Localized captions live separately. Unknown and mod-added IDs stay
numeric at asset and script boundaries. A failed `TryFrom` means the catalog
has no entry for that number. The resource may still be valid.

Technique, recipe, EX skill, packed title, skit, portrait and shared model/motion
catalogs also supply the importer's publication names. `FieldModelId` and
`FieldAnimationId` identify separate kinds of resources. Scene-local IDs and
loaded handles require the scene's context. `KnownId::script_value()` preserves
the sign of scenario selectors in generated definitions.

Use `fields::FieldId` for physical fields and `scenario::WorldTransferId` for
overworld transfers. Neither transfer ID selects a particular world.

The `FieldOverlayId` names for shared images drive overlay cooking, scene
bindings and shared texture banks. `OverlayActorId::LocationCaption` selects
a renderer independently of the image supplied to `create_overlay`.

`FieldEquipmentModelId` is the opt-in list of generic field equipment placeholders.
Only these models follow the equipped item when attached to a playable character's
weapon joint. Other models, including scene-local props and specific story swords,
keep their authored appearance. Add reviewed placeholder identities to this
enum. Unknown IDs remain valid models and keep their appearance by default.

## Scripts and gameplay

Numeric values can overlap across domains. `SoundControl::StopSlot` applies
to `play_sound` with a known, non-default slot. `SoundSlotOperation` names the
volume, pan and stop operations of `configure_sound`. Music and sound cues
have their own identities.

`FormationId` names battle formations by enemy group and multiplicity.
`VariantNNNN` suffixes distinguish matching groups that can differ in position
or battle settings. Weighted encounter pools have separate IDs.

`BattleOutcome` names escape, victory and defeat. The decompiler uses these
names in comparisons only when it can identify the value as a battle result.

`TriggerKind` names touch, automatic and confirmed triggers queried by
`trigger_exists`. Use `EventKind` for entries in the event registry.

`ActorProperty::EmitterParameter0` through `EmitterParameter9` identify the
ten parameters of `create_effect_emitter`. Their meanings depend on the
`EmitterRecipe`, such as `Fire`, `Smoke` or `Rain`. `ParticleRecipe` names
billboard effects for `create_particle` and `create_effect_object`. Keep these
IDs separate from actor emitters and cooking recipes.

## Story and scene aliases

Use each global's stage enum in its own context. For example,
`ColetteAngelStage` belongs to `GlobalId::ColetteAngelProgress`.
`LuinRebuildingStage` describes the rebuilding phase, while
`GlobalId::LuinDonationProgress` tracks credited gald.

Define scene aliases in `scene_flags.rs`. The cooker publishes them as
`story::FieldNNNNFlag` enums for the corresponding field. `story::WorldFlag`
supplies overworld aliases. A flag can serve different purposes in different
scenes, and aliases share the same session state.

Use `FieldNNNNFlagBase` or `StoryFlagBase` to declare indexed flag families.
The decompiler recognizes only explicit families. Leave unresolved values
numeric until their meaning is established.
