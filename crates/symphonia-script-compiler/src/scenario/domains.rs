//! Context-dependent native identities. Unconditional domains live with the
//! recovered native ABI metadata, rather than a second list of signatures.
use super::{Context, Definitions};
use symphonia_constants::{
    ActorProperty, ActorSelector, AmbientSoundControl, AnimationControl, AnimationSource,
    BattleMusicSelection, BuiltinFieldModelId, CameraPathCommand, CameraTrackCommand, CharacterId,
    DialogueAnchor, ExGemUpdate, FIRST_SHARED_FIELD_RESOURCE, FieldOverlayId, FieldSystemCommand,
    FormationSlotSelector, MenuCommand, OverlayActorId, PartyCharacterId, PartySelection,
    RenderingCommand, SceneryLayer, SessionCommand, SorcerersRingMode, SoundBinding, SoundControl,
    SoundSlotOperation, SoundVolume, SpatialSoundVolume, TitleLookup, TitleSelection,
    TreasureRewardEncoding, WaitCondition, WorldTransferId,
};
use symphonia_script::semantics::NativeProcedure;

fn known<T: TryFrom<i32>>(value: Option<i32>) -> Option<T> {
    T::try_from(value?).ok()
}

/// Dialogue, actor node names and door names share the scenario string table.
pub(super) fn message_slot(opcode: u8, index: usize, values: &[Option<i32>]) -> bool {
    use symphonia_script::NativeCall::*;
    match (symphonia_script::NativeCall::try_from(opcode), index) {
        (Ok(ConfigureDialogue), 6 | 7)
        | (Ok(SetCharacterName | FindActorNode), 1)
        | (Ok(SetSkitSubtitle), 2) => true,
        (Ok(FieldSystem), 1) => known(values[0]) == Some(FieldSystemCommand::SelectExitDoor),
        _ => false,
    }
}

fn shared_resource(id: i32) -> bool {
    id >= FIRST_SHARED_FIELD_RESOURCE as i32
}

fn world_transfer(map: i32) -> bool {
    map >= i32::from(WorldTransferId::Standard)
}

// The native check accepts any nonzero high word, including encodings
// without an exact enum name.
fn formation_slot(value: i32) -> bool {
    value & !0xffff != 0 && (value & 0xffff) < FormationSlotSelector::ALL.len() as i32
}

pub(super) fn argument<'a>(
    native: &'a NativeProcedure,
    index: usize,
    values: &[Option<i32>],
    context: Context,
    definitions: &'a Definitions,
) -> Option<&'a str> {
    let at = |index| values.get(index).copied().flatten();
    // These operands go to battle services in mode9. Camera commands are
    // ignored outside that mode; relative movement's battle request keys
    // and final option have not been established as field actor/facing IDs.
    if native.opcode == 0x93 && context != Context::Battle {
        return None;
    }
    if native.opcode == 0x18 && context == Context::Battle && matches!(index, 0 | 4) {
        return None;
    }
    // Node or bone -1 skips the entire request, including actor lookup.
    if (matches!(native.opcode, 0xc5 | 0xcc) && at(1) == Some(-1))
        || (matches!(native.opcode, 0xb5 | 0xc1 | 0xc3 | 0xc4) && at(2) == Some(-1))
    {
        return None;
    }
    // Model and bone requests resolve these actor keys only in the field.
    // The attachment query (0xcc) ignores its actor operand outside the field.
    if index == 0
        && matches!(
            native.opcode,
            0xb1 | 0xb4 | 0xb5 | 0xbc | 0xc1 | 0xc3..=0xc5 | 0xcc
        )
    {
        if !context.is_field()
            && (native.opcode == 0xcc || at(0) == Some(ActorSelector::Controlled.raw()))
        {
            return None;
        }
        if context.is_field()
            && matches!(
                known(at(0)),
                Some(
                    ActorSelector::FourthScenery
                        | ActorSelector::MainScenery
                        | ActorSelector::SecondScenery
                        | ActorSelector::ThirdScenery
                )
            )
        {
            return Some("scenario::ActorSelector");
        }
    }
    // Only configure accepts actor-key aliases and a fourth bank. The edit
    // handlers send these values to the main bank, so don't imply that alias.
    if matches!(native.opcode, 0x43..=0x45)
        && index == 0
        && matches!(
            known(at(0)),
            Some(
                SceneryLayer::Fourth
                    | SceneryLayer::FourthActor
                    | SceneryLayer::SecondActor
                    | SceneryLayer::ThirdActor
            )
        )
    {
        return None;
    }
    // Field spawn ignores the controlled-player key; battle spawn forwards
    // it as a request key, not as an existing-actor selector.
    if native.opcode == 0x10 && at(0) == Some(ActorSelector::Controlled.raw()) {
        return None;
    }
    // Mode9 uses heading/model requests rather than field emotes or autonomy.
    // An unspecified host cannot establish those mode-dependent identities.
    if native.opcode == 0x10
        && index >= 4
        && matches!(context, Context::Battle | Context::Unspecified)
    {
        return None;
    }
    // These constructors assign a new scene actor key at object+B8; they
    // do not resolve an existing actor or the controlled-player alias.
    if matches!(native.opcode, 0x5c | 0xb9 | 0xba | 0xbb | 0xd6) && index == 0 {
        return None;
    }
    // Battle events skip camera path commands. Camera target and spatial
    // sound lookups also return no field actor in this mode.
    if matches!(native.opcode, 0x53 | 0xa6 | 0xd7 | 0xe2) && context == Context::Battle {
        return None;
    }
    // Resource0 restores automatic playback outside battle without reading
    // flags. Without an execution context, their consumption is also unproven.
    if native.opcode == 0x9b
        && index == 4
        && known(at(1)) == Some(AnimationSource::Automatic)
        && context != Context::Battle
    {
        return None;
    }
    let declared = native.argument_types.get(index).map(String::as_str);
    if declared == Some("story::StoryFlag")
        && let Some(domain) =
            at(index).and_then(|value| definitions.scoped_flag_domain(context, value))
    {
        return Some(domain);
    }
    if native.opcode == 0x27
        && let Some(value) = at(0).filter(|v| v & !0xffff != 0)
    {
        return formation_slot(value).then_some("scenario::FormationSlotSelector");
    }
    if native.name == "select_party_member" && known::<PartySelection>(at(index)).is_some() {
        return Some("scenario::PartySelection");
    }
    // get_title (80041318) reads the character only for the equipped-title
    // query. Ownership tests use the character packed into the title itself.
    if native.opcode == 0x2a && index == 0 && known(at(1)) != Some(TitleLookup::Equipped) {
        return None;
    }
    if native.opcode == 0x2a && index == 1 && known(at(1)) == Some(TitleLookup::Equipped) {
        return Some("scenario::TitleLookup");
    }
    // configure_ex_gem (8004D550) consumes the skill only when assigning
    // a gem. A query or clear ignores the entire fourth operand.
    if native.opcode == 0x81 && index == 3 && at(2).is_none_or(|level| level <= 0) {
        return None;
    }
    if declared == Some("characters::CharacterId")
        && at(index) == Some(ActorSelector::Controlled.raw())
        // These handlers use character records directly, without resolving actors.
        && !matches!(native.opcode, 0x2a | 0x81 | 0x8c)
    {
        return Some("scenario::ActorSelector");
    }
    let name = &native.arguments[index];
    let actor = name.ends_with("actor_id")
        || matches!(
            name.as_str(),
            "portrait_id" | "actor" | "source_actor" | "enemy_actor" | "owner_id"
        );
    // The fourth dialogue operand is either an actor, a grid cell or screen Y.
    // In particular grid cell 4 is not Raine despite having the same number.
    if native.opcode == 0x0c {
        match index {
            2 if at(2).is_some_and(|v| v >= 0) => return None,
            3 => {
                return match known(at(2)) {
                    Some(DialogueAnchor::Actor) => actor_domain(at(3), context),
                    Some(DialogueAnchor::ScreenGrid) => Some("scenario::DialogueGrid"),
                    _ => None,
                };
            }
            _ => {}
        }
    }
    // This constructor key selects a renderer rather than resolving an actor.
    if native.opcode == 0x4b
        && index == 0
        && context.is_field()
        && known(at(0)) == Some(OverlayActorId::LocationCaption)
    {
        return definitions
            .name(
                "scenario::OverlayActorId",
                OverlayActorId::LocationCaption.raw(),
            )
            .map(|_| "scenario::OverlayActorId");
    }
    if actor {
        return actor_domain(at(index), context);
    }
    let dynamic = match (native.opcode, index) {
        // SetFieldLeader and per-character BattleCount both accept only
        // playable members. BattleCount(0) requests the party total.
        (0x92, 1)
            if matches!(
                known(at(0)),
                Some(FieldSystemCommand::SetFieldLeader | FieldSystemCommand::BattleCount)
            ) && known::<PartyCharacterId>(at(1)).is_some() =>
        {
            Some("characters::CharacterId")
        }
        (0x93, 0) => Some("battle::BattleCameraCommand"),
        (0x18, 4) if context.is_field() || context == Context::Skit => {
            Some("scenario::MovementFacing")
        }
        (0xae, 1) if known(at(0)) == Some(CameraTrackCommand::SetRepeat) => {
            Some("scenario::CameraTrackRepeat")
        }
        (0xae, 1) if known(at(0)) == Some(CameraTrackCommand::SetTargetActor) => {
            actor_domain(at(1), context)
        }
        (0xd7, 1)
            if context.is_field()
                && matches!(
                    known(at(0)),
                    Some(CameraPathCommand::SetActor | CameraPathCommand::ReadAnglesToActor)
                ) =>
        {
            actor_domain(at(1), context)
        }
        (0x46, 1) if known(at(0)) == Some(RenderingCommand::Enabled) => {
            Some("scenario::RenderingToggle")
        }
        (0x6d, 1)
            if matches!(
                known(at(0)),
                Some(
                    SessionCommand::Rumble
                        | SessionCommand::SkitNotifications
                        | SessionCommand::Stereo
                        | SessionCommand::LeaderLocked
                        | SessionCommand::MenuDisabled
                )
            ) =>
        {
            Some("scenario::SessionToggle")
        }
        (0x42, 2) if context.is_field() && at(2).is_some_and(shared_resource) => {
            Some("resources::FieldAnimationId")
        }
        // World-service transfers reinterpret field X as a landmark. Ordinary
        // field coordinates and unknown dynamic destinations remain scalars.
        (0x40, 0) | (0x4c, 1) if at(index).is_some_and(world_transfer) => {
            Some("scenario::WorldTransferId")
        }
        (0x40, 1) if at(0).is_some_and(world_transfer) => Some("locations::WorldLocationId"),
        (0x4c, 2) if at(1).is_some_and(world_transfer) => Some("locations::WorldLocationId"),
        (0x22 | 0x24 | 0x25 | 0x27, 0) if at(0) == Some(ActorSelector::Controlled.raw()) => {
            Some("scenario::ActorSelector")
        }
        (0x10, 4) if at(0).is_some_and(|id| (-299..=-100).contains(&id)) => {
            Some("scenario::EmoteId")
        }
        (0x10, 5) if at(0).is_some_and(|id| (-299..=-100).contains(&id)) => {
            actor_domain(at(5), context)
        }
        (0x10, 5) if context.is_field() && at(0).is_some_and(|id| id >= 0) => {
            model_domain(at(5), context, definitions)
        }
        (0x5c | 0xb9 | 0xba | 0xbb | 0xd6, 5) | (0x1f, 10) | (0xc6, 11) if context.is_field() => {
            model_domain(at(index), context, definitions)
        }
        (0x98, 0)
            if context.is_field()
                && at(0).is_some_and(|id| {
                    u32::try_from(id).is_ok_and(|id| FieldOverlayId::try_from(id).is_ok())
                        || definitions.name("resources::FieldOverlayId", id).is_some()
                }) =>
        {
            Some("resources::FieldOverlayId")
        }
        (0x98, 0) | (0x9b, 1) if context.is_field() && at(index).is_some_and(shared_resource) => {
            if at(index).is_some_and(|id| {
                definitions
                    .name("resources::FieldAnimationId", id)
                    .is_some()
            }) {
                Some("resources::FieldAnimationId")
            } else {
                Some("resources::FieldModelId")
            }
        }
        (0x10, 6) if at(0).is_some_and(|id| id >= 0) => Some("scenario::ActorBehavior"),
        (0xb9 | 0xba | 0xbb | 0xd6, 6) => Some("scenario::ActorBehavior"),
        (0x1f, 2) | (0xc6, 3) => Some("battle::ArenaId"),
        (0x1d, 2) if known(at(1)) == Some(ActorProperty::Behavior) => {
            Some("scenario::ActorBehavior")
        }
        (0x35, 1)
            if at(1).is_some_and(|reward| {
                (0..i32::from(TreasureRewardEncoding::GaldBase)).contains(&reward)
            }) =>
        {
            Some("items::ItemId")
        }
        (0x35, 1)
            if at(1).is_some_and(|reward| {
                (i32::from(TreasureRewardEncoding::GaldBase)..=i32::from(u16::MAX))
                    .contains(&reward)
            }) =>
        {
            Some("treasure::TreasureRewardEncoding")
        }
        (0x64, 1) => match known(at(0)) {
            Some(WaitCondition::DialogueClosed | WaitCondition::DialogueReady) => {
                Some("scenario::DialogueSlot")
            }
            Some(
                WaitCondition::ActorMotion
                | WaitCondition::ActorExit
                | WaitCondition::ActorAnimation
                | WaitCondition::ActorHeading,
            ) => actor_domain(at(1), context),
            Some(WaitCondition::Resource) if context == Context::Skit => Some("skits::PortraitId"),
            _ => None,
        },
        (0x67, 0) => known::<MenuCommand>(at(0))
            .and_then(|command| definitions.name("scenario::MenuCommand", command.raw()))
            .map(|_| "scenario::MenuCommand"),
        // Only -1 indexes the actor's model table. Other resources resolve
        // directly to an animation pointer, while zero restores automatic
        // animation. Neither branch reads this operand as a model-table slot.
        (0x9b, 2) if context.is_field() && known(at(1)) == Some(AnimationSource::CurrentModel) => {
            Some("scenario::AnimationSlot")
        }
        (0x9b, 1)
            if known(at(1)) == Some(AnimationSource::CurrentModel)
                || (known(at(1)) == Some(AnimationSource::Automatic)
                    && matches!(
                        context,
                        Context::Field | Context::FieldScene(_) | Context::World | Context::Skit
                    )) =>
        {
            Some("scenario::AnimationSource")
        }
        (0x9c, 1) if known(at(1)) == Some(AnimationControl::Resume) => {
            Some("scenario::AnimationControl")
        }
        (0x50, 0) if at(0).is_some_and(|v| v < 0) => Some("scenario::MusicControl"),
        (0xcd, 3) if known::<BattleMusicSelection>(at(3)).is_some() => {
            Some("battle::BattleMusicSelection")
        }
        (0xcd, 3) if at(3).is_some_and(|v| (1..=i32::from(i16::MAX)).contains(&v)) => {
            Some("music::MusicId")
        }
        (0xe0, 0)
            if known(at(0)) == Some(SoundControl::StopSlot)
                && at(3).is_some_and(|slot| slot != i32::from(SoundBinding::Unbound)) =>
        {
            Some("scenario::SoundControl")
        }
        // A bound cue-1 stops without applying volume. Unknown cue/binding
        // values cannot establish which branch consumes this operand.
        (0xe0, 2)
            if known(at(2)) == Some(SoundVolume::FieldDefault)
                && (at(0).is_some_and(|cue| cue != SoundControl::StopSlot.raw())
                    || known(at(3)) == Some(SoundBinding::Unbound)) =>
        {
            definitions
                .name("scenario::SoundVolume", SoundVolume::FieldDefault.into())
                .map(|_| "scenario::SoundVolume")
        }
        (0xe1, 2)
            if known(at(1)) == Some(SoundSlotOperation::Volume)
                && known(at(2)) == Some(SoundVolume::FieldDefault) =>
        {
            definitions
                .name("scenario::SoundVolume", SoundVolume::FieldDefault.into())
                .map(|_| "scenario::SoundVolume")
        }
        (0xe0, 3) if known(at(3)) == Some(SoundBinding::Unbound) => definitions
            .name("scenario::SoundBinding", SoundBinding::Unbound.into())
            .map(|_| "scenario::SoundBinding"),
        (0x53, 1) if known(at(1)) == Some(AmbientSoundControl::Disable) => {
            Some("scenario::AmbientSoundControl")
        }
        (0x53, 2)
            if at(1).is_some_and(|cue| cue != AmbientSoundControl::Disable.raw())
                && known(at(2)) == Some(SpatialSoundVolume::Default) =>
        {
            Some("scenario::SpatialSoundVolume")
        }
        (0xe2, 2) if known(at(2)) == Some(SpatialSoundVolume::Default) => {
            Some("scenario::SpatialSoundVolume")
        }
        (0x8c, 1) if known(at(1)) == Some(TitleSelection::Query) => {
            Some("scenario::TitleSelection")
        }
        (0x81, 2) if known::<ExGemUpdate>(at(2)).is_some() => Some("scenario::ExGemUpdate"),
        (0x78, 1) => match known(at(0)) {
            Some(SorcerersRingMode::Lightning) => Some("scenario::RingLightningColor"),
            Some(SorcerersRingMode::AnimalCall) => Some("scenario::RingCallColor"),
            Some(SorcerersRingMode::Bubble) => Some("scenario::RingBubblePhase"),
            _ => None,
        },
        _ => None,
    };
    dynamic.or_else(|| declared.filter(|t| t.contains("::")))
}

pub(super) fn result<'a>(native: &'a NativeProcedure, values: &[Option<i32>]) -> Option<&'a str> {
    let at = |index| values.get(index).copied().flatten();
    match native.opcode {
        0x27 if at(0).is_some_and(formation_slot) => Some("characters::CharacterId"),
        0x2a if known(at(1)) == Some(TitleLookup::Equipped) => Some("characters::TitleId"),
        0x92 if matches!(
            known(at(0)),
            Some(FieldSystemCommand::FieldLeader | FieldSystemCommand::SetFieldLeader)
        ) =>
        {
            Some("characters::CharacterId")
        }
        _ => native.result_type.as_deref().filter(|t| t.contains("::")),
    }
}

fn actor_domain(value: Option<i32>, context: Context) -> Option<&'static str> {
    match (value, context) {
        (Some(id), _) if id == ActorSelector::Controlled.raw() => Some("scenario::ActorSelector"),
        (Some(id), Context::Field | Context::FieldScene(_) | Context::Battle | Context::Skit)
            if matches!(CharacterId::try_from(id), Ok(character) if character != CharacterId::Reserved0) =>
        {
            Some("characters::CharacterId")
        }
        (_, Context::World) => Some("world::WorldActorId"),
        _ => None,
    }
}

fn model_domain(value: Option<i32>, context: Context, definitions: &Definitions) -> Option<&str> {
    // An explicitly declared scene model can name a local handle or small ID.
    // Other scenes and unknown contexts cannot borrow that binding. The native
    // operand guards above still establish whether this argument selects a model.
    value
        .and_then(|id| definitions.scoped_model_domain(context, id))
        .or_else(|| {
            // Key24 is a fixed built-in Sphere01 descriptor, selected before
            // the field-bank lookup. The optional editable enum supplies its
            // name; other small keys still need a reviewed scene binding.
            (known(value) == Some(BuiltinFieldModelId::Sphere)
                && definitions
                    .name(
                        "resources::BuiltinFieldModelId",
                        BuiltinFieldModelId::Sphere.raw(),
                    )
                    .is_some())
            .then_some("resources::BuiltinFieldModelId")
        })
        .or_else(|| {
            // Small IDs otherwise depend on the field's native bank; negative
            // handles are local instances rather than global catalogue entries.
            value
                .filter(|&id| shared_resource(id))
                .map(|_| "resources::FieldModelId")
        })
}
