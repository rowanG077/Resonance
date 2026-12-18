//! Context-dependent native identities. Unconditional domains live with the
//! recovered native ABI metadata, rather than a second list of signatures.
use super::{Context, Definitions};
use symphonia_constants::{
    ActorProperty, ActorSelector, AmbientSoundControl, AnimationControl, AnimationSource,
    BattleMusicSelection, BuiltinFieldModelId, CameraPathCommand as PathCommand,
    CameraTrackCommand, CharacterId, DialogueAnchor, ExGemUpdate, FIRST_SHARED_FIELD_RESOURCE,
    FieldOverlayId, FieldSystemCommand, FormationSlotSelector, MenuCommand, OverlayActorId,
    PartyCharacterId, PartySelection, RenderingCommand, SceneryLayer, SessionCommand,
    SorcerersRingMode, SoundBinding, SoundControl, SoundSlotOperation, SoundVolume,
    SpatialSoundVolume, TitleLookup, TitleSelection, TreasureRewardEncoding, WaitCondition,
    WorldTransferId,
};
use symphonia_script::{NativeCall, semantics::NativeProcedure};

fn known<T: TryFrom<i32>>(value: Option<i32>) -> Option<T> {
    T::try_from(value?).ok()
}

/// Dialogue, actor node names and door names share the scenario string table.
pub(super) fn message_slot(opcode: u8, index: usize, values: &[Option<i32>]) -> bool {
    use NativeCall::*;
    match (NativeCall::try_from(opcode), index) {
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

fn attachment(call: NativeCall) -> bool {
    use NativeCall::*;
    matches!(
        call,
        WaitActorAnimationFrame
            | FindActorBodyPart
            | ConfigureActorBoneRotation
            | FindActorNode
            | ConfigureActorAttachment
            | ConfigureActorBoneTranslation
            | ConfigureActorBoneScale
            | SetActorNodeVisibility
            | ReadActorAttachment
    )
}

/// These branches bypass the normal argument interpretation in the original host.
fn ignored(call: NativeCall, index: usize, values: &[Option<i32>], context: Context) -> bool {
    use NativeCall::*;
    let at = |index| values.get(index).copied().flatten();
    let controlled = at(0) == Some(ActorSelector::Controlled.raw());
    // A missing bone skips the entire operation, including the actor lookup.
    if (matches!(call, SetActorNodeVisibility | ReadActorAttachment) && at(1) == Some(-1))
        || (matches!(
            call,
            ConfigureActorBoneRotation
                | ConfigureActorAttachment
                | ConfigureActorBoneTranslation
                | ConfigureActorBoneScale
        ) && at(2) == Some(-1))
    {
        return true;
    }
    if index == 0 && attachment(call) && !context.is_field() {
        return call == ReadActorAttachment || controlled;
    }
    match (call, index) {
        (ConfigureBattleCamera, _) => context != Context::Battle,
        (MoveActorRelative, 0 | 4) => context == Context::Battle,
        // Only configure accepts actor aliases and the fourth scenery bank.
        (ClearSceneryAnimation | SeekSceneryAnimation | SetSceneryAnimationRate, 0) => matches!(
            known(at(0)),
            Some(
                SceneryLayer::Fourth
                    | SceneryLayer::FourthActor
                    | SceneryLayer::SecondActor
                    | SceneryLayer::ThirdActor
            )
        ),
        // Battle spawn uses heading/model requests instead of field emotes and autonomy.
        (SpawnActor, _) => {
            controlled || (index >= 4 && matches!(context, Context::Battle | Context::Unspecified))
        }
        // Constructors assign a new key rather than looking up an existing actor.
        (
            CreateRingStation
            | CreateSceneActor
            | SpawnCollisionActor
            | SpawnSceneryActor
            | SpawnInteractionActor,
            0,
        ) => true,
        (SetActorAmbientSound | SetCameraTargetActor | CameraPathCommand | PlayActorSound, _) => {
            context == Context::Battle
        }
        (ConfigureActorAnimation, 4) => {
            known(at(1)) == Some(AnimationSource::Automatic) && context != Context::Battle
        }
        _ => false,
    }
}

pub(super) fn argument<'a>(
    native: &'a NativeProcedure,
    index: usize,
    values: &[Option<i32>],
    context: Context,
    definitions: &'a Definitions,
) -> Option<&'a str> {
    use NativeCall::*;
    let call = NativeCall::from_opcode(native.opcode)?;
    let at = |index| values.get(index).copied().flatten();
    if ignored(call, index, values, context) {
        return None;
    }
    if index == 0
        && attachment(call)
        && context.is_field()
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
    let declared = native.argument_types.get(index).copied();
    if declared == Some("story::StoryFlag")
        && let Some(domain) =
            at(index).and_then(|value| definitions.scoped_flag_domain(context, value))
    {
        return Some(domain);
    }
    if call == FindPartyMember
        && let Some(value) = at(0).filter(|v| v & !0xffff != 0)
    {
        return formation_slot(value).then_some("scenario::FormationSlotSelector");
    }
    if call == SelectPartyMember && known::<PartySelection>(at(index)).is_some() {
        return Some("scenario::PartySelection");
    }
    // get_title (80041318) reads the character only for the equipped-title
    // query. Ownership tests use the character packed into the title itself.
    if call == GetTitle && index == 0 && known(at(1)) != Some(TitleLookup::Equipped) {
        return None;
    }
    if call == GetTitle && index == 1 && known(at(1)) == Some(TitleLookup::Equipped) {
        return Some("scenario::TitleLookup");
    }
    // configure_ex_gem (8004D550) consumes the skill only when assigning
    // a gem. A query or clear ignores the entire fourth operand.
    if call == ConfigureExGem && index == 3 && at(2).is_none_or(|level| level <= 0) {
        return None;
    }
    if declared == Some("characters::CharacterId")
        && at(index) == Some(ActorSelector::Controlled.raw())
        // These handlers use character records directly, without resolving actors.
        && !matches!(call, GetTitle | ConfigureExGem | SetEquippedTitle)
    {
        return Some("scenario::ActorSelector");
    }
    // The fourth dialogue operand is either an actor, a grid cell or screen Y.
    // In particular grid cell 4 is not Raine despite having the same number.
    if call == ConfigureDialogue {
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
    if call == CreateOverlay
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
    if native.actors.contains(&index) {
        return actor_domain(at(index), context);
    }
    let dynamic = match (call, index) {
        // SetFieldLeader and per-character BattleCount both accept only
        // playable members. BattleCount(0) requests the party total.
        (FieldSystem, 1)
            if matches!(
                known(at(0)),
                Some(FieldSystemCommand::SetFieldLeader | FieldSystemCommand::BattleCount)
            ) && known::<PartyCharacterId>(at(1)).is_some() =>
        {
            Some("characters::CharacterId")
        }
        (ConfigureBattleCamera, 0) => Some("battle::BattleCameraCommand"),
        (MoveActorRelative, 4) if context.is_field() || context == Context::Skit => {
            Some("scenario::MovementFacing")
        }
        (ConfigureCameraTrack, 1) if known(at(0)) == Some(CameraTrackCommand::SetRepeat) => {
            Some("scenario::CameraTrackRepeat")
        }
        (ConfigureCameraTrack, 1) if known(at(0)) == Some(CameraTrackCommand::SetTargetActor) => {
            actor_domain(at(1), context)
        }
        (CameraPathCommand, 1)
            if context.is_field()
                && matches!(
                    known(at(0)),
                    Some(PathCommand::SetActor | PathCommand::ReadAnglesToActor)
                ) =>
        {
            actor_domain(at(1), context)
        }
        (ConfigureRendering, 1) if known(at(0)) == Some(RenderingCommand::Enabled) => {
            Some("scenario::RenderingToggle")
        }
        (ConfigureSession, 1)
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
        (ConfigureSceneryAnimation, 2)
            if context.is_field() && at(2).is_some_and(shared_resource) =>
        {
            Some("resources::FieldAnimationId")
        }
        // World-service transfers reinterpret field X as a landmark. Ordinary
        // field coordinates and unknown dynamic destinations remain scalars.
        (ChangeField, 0) | (PlayWorldCinematic, 1) if at(index).is_some_and(world_transfer) => {
            Some("scenario::WorldTransferId")
        }
        (ChangeField, 1) if at(0).is_some_and(world_transfer) => Some("locations::WorldLocationId"),
        (PlayWorldCinematic, 2) if at(1).is_some_and(world_transfer) => {
            Some("locations::WorldLocationId")
        }
        (SelectPartyMember | AddPartyMember | RemovePartyMember | FindPartyMember, 0)
            if at(0) == Some(ActorSelector::Controlled.raw()) =>
        {
            Some("scenario::ActorSelector")
        }
        (SpawnActor, 4) if at(0).is_some_and(|id| (-299..=-100).contains(&id)) => {
            Some("scenario::EmoteId")
        }
        (SpawnActor, 5) if at(0).is_some_and(|id| (-299..=-100).contains(&id)) => {
            actor_domain(at(5), context)
        }
        (SpawnActor, 5) if context.is_field() && at(0).is_some_and(|id| id >= 0) => {
            model_domain(at(5), context, definitions)
        }
        (
            CreateRingStation
            | CreateSceneActor
            | SpawnCollisionActor
            | SpawnSceneryActor
            | SpawnInteractionActor,
            5,
        )
        | (SpawnEnemyActor, 10)
        | (CreateEnemySource, 11)
            if context.is_field() =>
        {
            model_domain(at(index), context, definitions)
        }
        (ResolveScriptResource, 0)
            if context.is_field()
                && at(0).is_some_and(|id| {
                    u32::try_from(id).is_ok_and(|id| FieldOverlayId::try_from(id).is_ok())
                        || definitions.name("resources::FieldOverlayId", id).is_some()
                }) =>
        {
            Some("resources::FieldOverlayId")
        }
        (ResolveScriptResource, 0) | (ConfigureActorAnimation, 1)
            if context.is_field() && at(index).is_some_and(shared_resource) =>
        {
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
        (SpawnActor, 6) if at(0).is_some_and(|id| id >= 0) => Some("scenario::ActorBehavior"),
        (CreateSceneActor | SpawnCollisionActor | SpawnSceneryActor | SpawnInteractionActor, 6) => {
            Some("scenario::ActorBehavior")
        }
        (SpawnEnemyActor, 2) | (CreateEnemySource, 3) => Some("battle::ArenaId"),
        (SetActorProperty, 2) if known(at(1)) == Some(ActorProperty::Behavior) => {
            Some("scenario::ActorBehavior")
        }
        (CreateTreasureChest, 1)
            if at(1).is_some_and(|reward| {
                (0..i32::from(TreasureRewardEncoding::GaldBase)).contains(&reward)
            }) =>
        {
            Some("items::ItemId")
        }
        (CreateTreasureChest, 1)
            if at(1).is_some_and(|reward| {
                (i32::from(TreasureRewardEncoding::GaldBase)..=i32::from(u16::MAX))
                    .contains(&reward)
            }) =>
        {
            Some("treasure::TreasureRewardEncoding")
        }
        (YieldCommand, 1) => match known(at(0)) {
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
        (OpenMenu, 0) => known::<MenuCommand>(at(0))
            .and_then(|command| definitions.name("scenario::MenuCommand", command.raw()))
            .map(|_| "scenario::MenuCommand"),
        // Only -1 indexes the actor's model table. Other resources resolve
        // directly to an animation pointer, while zero restores automatic
        // animation. Neither branch reads this operand as a model-table slot.
        (ConfigureActorAnimation, 2)
            if context.is_field() && known(at(1)) == Some(AnimationSource::CurrentModel) =>
        {
            Some("scenario::AnimationSlot")
        }
        (ConfigureActorAnimation, 1)
            if known(at(1)) == Some(AnimationSource::CurrentModel)
                || (known(at(1)) == Some(AnimationSource::Automatic)
                    && matches!(
                        context,
                        Context::Field | Context::FieldScene(_) | Context::World | Context::Skit
                    )) =>
        {
            Some("scenario::AnimationSource")
        }
        (SetActorAnimationFlags, 1) if known(at(1)) == Some(AnimationControl::Resume) => {
            Some("scenario::AnimationControl")
        }
        (AudioCommand, 0) if at(0).is_some_and(|v| v < 0) => Some("scenario::MusicControl"),
        (StartBattle, 3) if known::<BattleMusicSelection>(at(3)).is_some() => {
            Some("battle::BattleMusicSelection")
        }
        (StartBattle, 3) if at(3).is_some_and(|v| (1..=i32::from(i16::MAX)).contains(&v)) => {
            Some("music::MusicId")
        }
        (PlaySound, 0)
            if known(at(0)) == Some(SoundControl::StopSlot)
                && at(3).is_some_and(|slot| slot != i32::from(SoundBinding::Unbound)) =>
        {
            Some("scenario::SoundControl")
        }
        // A bound cue-1 stops without applying volume. Unknown cue/binding
        // values cannot establish which branch consumes this operand.
        (PlaySound, 2)
            if known(at(2)) == Some(SoundVolume::FieldDefault)
                && (at(0).is_some_and(|cue| cue != SoundControl::StopSlot.raw())
                    || known(at(3)) == Some(SoundBinding::Unbound)) =>
        {
            definitions
                .name("scenario::SoundVolume", SoundVolume::FieldDefault.into())
                .map(|_| "scenario::SoundVolume")
        }
        (ConfigureSound, 2)
            if known(at(1)) == Some(SoundSlotOperation::Volume)
                && known(at(2)) == Some(SoundVolume::FieldDefault) =>
        {
            definitions
                .name("scenario::SoundVolume", SoundVolume::FieldDefault.into())
                .map(|_| "scenario::SoundVolume")
        }
        (PlaySound, 3) if known(at(3)) == Some(SoundBinding::Unbound) => definitions
            .name("scenario::SoundBinding", SoundBinding::Unbound.into())
            .map(|_| "scenario::SoundBinding"),
        (SetActorAmbientSound, 1) if known(at(1)) == Some(AmbientSoundControl::Disable) => {
            Some("scenario::AmbientSoundControl")
        }
        (SetActorAmbientSound, 2)
            if at(1).is_some_and(|cue| cue != AmbientSoundControl::Disable.raw())
                && known(at(2)) == Some(SpatialSoundVolume::Default) =>
        {
            Some("scenario::SpatialSoundVolume")
        }
        (PlayActorSound, 2) if known(at(2)) == Some(SpatialSoundVolume::Default) => {
            Some("scenario::SpatialSoundVolume")
        }
        (SetEquippedTitle, 1) if known(at(1)) == Some(TitleSelection::Query) => {
            Some("scenario::TitleSelection")
        }
        (ConfigureExGem, 2) if known::<ExGemUpdate>(at(2)).is_some() => {
            Some("scenario::ExGemUpdate")
        }
        (ConfigureSorcerersRing, 1) => match known(at(0)) {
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
    use NativeCall::*;
    let call = NativeCall::from_opcode(native.opcode)?;
    let at = |index| values.get(index).copied().flatten();
    match call {
        FindPartyMember if at(0).is_some_and(formation_slot) => Some("characters::CharacterId"),
        GetTitle if known(at(1)) == Some(TitleLookup::Equipped) => Some("characters::TitleId"),
        FieldSystem
            if matches!(
                known(at(0)),
                Some(FieldSystemCommand::FieldLeader | FieldSystemCommand::SetFieldLeader)
            ) =>
        {
            Some("characters::CharacterId")
        }
        _ => native.result_type.filter(|t| t.contains("::")),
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
