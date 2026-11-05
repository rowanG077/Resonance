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
    match (NativeCall::from_opcode(opcode), index) {
        (Some(ConfigureDialogue), 6 | 7)
        | (Some(SetCharacterName | FindActorNode), 1)
        | (Some(SetSkitSubtitle), 2) => true,
        (Some(FieldSystem), 1) => known(values[0]) == Some(FieldSystemCommand::SelectExitDoor),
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
    native: &NativeProcedure,
    index: usize,
    values: &[Option<i32>],
    context: Context,
    definitions: &'a Definitions,
) -> Option<&'a str> {
    use NativeCall::*;
    let call = NativeCall::from_opcode(native.opcode)?;
    let at = |index| values.get(index).copied().flatten();
    let (first, second, value) = (at(0), at(1), at(index));
    let field = context.is_field();
    let battle = context == Context::Battle;
    let controlled = Some(ActorSelector::Controlled.raw());
    let declared = native
        .argument_types
        .get(index)
        .copied()
        .filter(|t| t.contains("::"));
    let actor = || actor_domain(value, context);
    let attachment = |bone| {
        // A missing bone skips the entire operation, including the actor lookup.
        if bone == Some(-1) {
            return None;
        }
        if index != 0 {
            return declared;
        }
        if !field && (call == ReadActorAttachment || first == controlled) {
            return None;
        }
        // Attachment lookups recognize all field actor selectors, including scenery.
        if field && known::<ActorSelector>(first).is_some() {
            return Some("scenario::ActorSelector");
        }
        actor()
    };

    match (call, index) {
        (SetActorNodeVisibility | ReadActorAttachment, _) => attachment(second),
        (
            ConfigureActorBoneRotation
            | ConfigureActorAttachment
            | ConfigureActorBoneTranslation
            | ConfigureActorBoneScale,
            _,
        ) => attachment(at(2)),
        (WaitActorAnimationFrame | FindActorBodyPart | FindActorNode, _) => attachment(None),
        // Only configure accepts actor aliases and the fourth scenery bank.
        (ClearSceneryAnimation | SeekSceneryAnimation | SetSceneryAnimationRate, 0) => {
            use SceneryLayer::{Fourth, FourthActor, SecondActor, ThirdActor};
            match known(first) {
                Some(Fourth | FourthActor | SecondActor | ThirdActor) => None,
                _ => declared,
            }
        }
        (SetActorAmbientSound | SetCameraTargetActor | CameraPathCommand | PlayActorSound, _)
            if battle =>
        {
            None
        }
        (MoveActorRelative, 0 | 4) if battle => None,
        (ConfigureBattleCamera, _) => {
            (index == 0 && battle).then_some("battle::BattleCameraCommand")
        }
        // Scene constructors assign a key. SpawnActor also accepts an
        // existing actor and uses negative keys for emotes.
        (SpawnActor, _) if first == controlled => None,
        (SpawnActor, 0) => actor(),
        (SpawnActor, _) if battle || context == Context::Unspecified => None,
        (SpawnActor, _) if matches!(first, Some(-299..=-100)) => match index {
            4 => Some("scenario::EmoteId"),
            5 => actor(),
            _ => None,
        },
        (SpawnActor, _) if first.is_none_or(|id| id < 0) => None,
        (
            SpawnActor
            | CreateRingStation
            | CreateSceneActor
            | SpawnCollisionActor
            | SpawnSceneryActor
            | SpawnInteractionActor,
            _,
        ) => match index {
            5 if field => model_domain(value?, context, definitions),
            6 if call != CreateRingStation => Some("scenario::ActorBehavior"),
            _ => None,
        },
        // The fourth dialogue operand is either an actor, a grid cell or screen Y.
        (ConfigureDialogue, 2) if value.is_some_and(|v| v >= 0) => None,
        (ConfigureDialogue, 3) => match known(at(2)) {
            Some(DialogueAnchor::Actor) => actor(),
            Some(DialogueAnchor::ScreenGrid) => Some("scenario::DialogueGrid"),
            _ => None,
        },
        (CreateOverlay, 0) if field && known(first) == Some(OverlayActorId::LocationCaption) => {
            let domain = "scenario::OverlayActorId";
            definitions.name(domain, value?).map(|_| domain)
        }
        (FindPartyMember, 0) if first.is_some_and(|v| v & !0xffff != 0) => {
            formation_slot(first?).then_some("scenario::FormationSlotSelector")
        }
        // Only the equipped-title query takes a character. Ownership tests
        // use the character packed into the title itself.
        (GetTitle, 0) if known(second) != Some(TitleLookup::Equipped) => None,
        // Only assigning a gem uses the skill.
        (ConfigureExGem, 3) if at(2).is_none_or(|level| level <= 0) => None,
        (ConfigureActorAnimation, 4)
            if !battle && known(second) == Some(AnimationSource::Automatic) =>
        {
            None
        }
        // RestoreFieldLeader shares the Controlled actor sentinel.
        (SelectPartyMember, 0) if known::<PartySelection>(value).is_some() => {
            Some("scenario::PartySelection")
        }
        _ if native.actors.contains(&index) => actor(),
        // Enemy sources add a leading actor. Use the ABI's resource slots
        // instead of maintaining separate offsets for both signatures.
        (SpawnEnemyActor | CreateEnemySource, _) => match *native.asset_families.get(index)? {
            ["arena"] => Some("battle::ArenaId"),
            ["field_model"] if field => model_domain(value?, context, definitions),
            _ => None,
        },
        _ if declared == Some("story::StoryFlag") => value
            .and_then(|id| definitions.scoped_flag_domain(context, id))
            .or(declared),
        // These three handlers access character records without resolving actors.
        _ if declared == Some("characters::CharacterId")
            && value == controlled
            && !matches!(call, GetTitle | ConfigureExGem | SetEquippedTitle) =>
        {
            Some("scenario::ActorSelector")
        }
        _ => encoded_domain(call, index, values, context, definitions).or(declared),
    }
}

/// Special values that reinterpret an otherwise ordinary scalar or ID.
/// Unrecognized encodings leave the ABI's declared type intact.
fn encoded_domain(
    call: NativeCall,
    index: usize,
    values: &[Option<i32>],
    context: Context,
    definitions: &Definitions,
) -> Option<&'static str> {
    use NativeCall::*;
    let at = |index| values.get(index).copied().flatten();
    let (first, second, value) = (at(0), at(1), at(index));
    let field = context.is_field();
    let named = |domain: &'static str| definitions.name(domain, value?).map(|_| domain);
    match (call, index) {
        (MoveActorRelative, 4) if field || context == Context::Skit => {
            Some("scenario::MovementFacing")
        }
        (SetActorProperty, 2) if known(second) == Some(ActorProperty::Behavior) => {
            Some("scenario::ActorBehavior")
        }
        (GetTitle, 1) if known(second) == Some(TitleLookup::Equipped) => {
            Some("scenario::TitleLookup")
        }
        (SetEquippedTitle, 1) if known(value) == Some(TitleSelection::Query) => {
            Some("scenario::TitleSelection")
        }
        (ConfigureExGem, 2) if known::<ExGemUpdate>(value).is_some() => {
            Some("scenario::ExGemUpdate")
        }
        (ConfigureSceneryAnimation, 2) if field && value.is_some_and(shared_resource) => {
            Some("resources::FieldAnimationId")
        }
        // World-service transfers reinterpret field X as a landmark. Ordinary
        // field coordinates and unknown dynamic destinations remain scalars.
        (ChangeField, 0) | (PlayWorldCinematic, 1) if value.is_some_and(world_transfer) => {
            Some("scenario::WorldTransferId")
        }
        (ChangeField, 1) | (PlayWorldCinematic, 2) if at(index - 1).is_some_and(world_transfer) => {
            Some("locations::WorldLocationId")
        }
        (ResolveScriptResource, 0)
            if field
                && (known::<u32>(value).is_some_and(|id| FieldOverlayId::try_from(id).is_ok())
                    || named("resources::FieldOverlayId").is_some()) =>
        {
            Some("resources::FieldOverlayId")
        }
        (ResolveScriptResource, 0) | (ConfigureActorAnimation, 1)
            if field && value.is_some_and(shared_resource) =>
        {
            named("resources::FieldAnimationId").or(Some("resources::FieldModelId"))
        }
        (OpenMenu, 0) if known::<MenuCommand>(value).is_some() => named("scenario::MenuCommand"),
        (ConfigureActorAnimation, 1) => match (known(second)?, context) {
            (AnimationSource::Automatic, Context::Battle | Context::Unspecified) => None,
            (AnimationSource::Automatic | AnimationSource::CurrentModel, _) => {
                Some("scenario::AnimationSource")
            }
        },
        // Only -1 indexes the actor's model table. Other resources resolve
        // directly to animation pointers, while zero restores automatic animation.
        (ConfigureActorAnimation, 2)
            if field && known(second) == Some(AnimationSource::CurrentModel) =>
        {
            Some("scenario::AnimationSlot")
        }
        (SetActorAnimationFlags, 1) if known(value) == Some(AnimationControl::Resume) => {
            Some("scenario::AnimationControl")
        }
        (CreateTreasureChest, 1) => {
            let reward = u16::try_from(value?).ok()?;
            if reward < TreasureRewardEncoding::GaldBase.raw() {
                Some("items::ItemId")
            } else {
                Some("treasure::TreasureRewardEncoding")
            }
        }
        (AudioCommand, 0) if first.is_some_and(|v| v < 0) => Some("scenario::MusicControl"),
        (StartBattle, 3) if known::<BattleMusicSelection>(value).is_some() => {
            Some("battle::BattleMusicSelection")
        }
        (StartBattle, 3) if value.is_some_and(|v| (1..=i32::from(i16::MAX)).contains(&v)) => {
            Some("music::MusicId")
        }
        (PlaySound, 0)
            if known(first) == Some(SoundControl::StopSlot)
                && at(3).is_some_and(|slot| slot != i32::from(SoundBinding::Unbound)) =>
        {
            Some("scenario::SoundControl")
        }
        // A bound stop request ignores volume. Require a known playing cue
        // or an unbound slot before interpreting a volume argument.
        (PlaySound | ConfigureSound, 2) if known(value) == Some(SoundVolume::FieldDefault) => {
            let consumes_volume = if call == PlaySound {
                first.is_some_and(|cue| cue != SoundControl::StopSlot.raw())
                    || known(at(3)) == Some(SoundBinding::Unbound)
            } else {
                known(second) == Some(SoundSlotOperation::Volume)
            };
            if consumes_volume {
                named("scenario::SoundVolume")
            } else {
                None
            }
        }
        (PlaySound, 3) if known(value) == Some(SoundBinding::Unbound) => {
            named("scenario::SoundBinding")
        }
        (SetActorAmbientSound, 1) if known(value) == Some(AmbientSoundControl::Disable) => {
            Some("scenario::AmbientSoundControl")
        }
        (SetActorAmbientSound | PlayActorSound, 2)
            if known(value) == Some(SpatialSoundVolume::Default)
                && (call == PlayActorSound
                    || second.is_some_and(|cue| cue != AmbientSoundControl::Disable.raw())) =>
        {
            Some("scenario::SpatialSoundVolume")
        }
        (_, 1) => command_value(call, first, value, context),
        _ => None,
    }
}

/// Command-style natives use their first operand to select the second's meaning.
fn command_value(
    call: NativeCall,
    command: Option<i32>,
    value: Option<i32>,
    context: Context,
) -> Option<&'static str> {
    use NativeCall::*;
    match call {
        // SetFieldLeader and per-character BattleCount both accept only
        // playable members. BattleCount(0) requests the party total.
        FieldSystem
            if matches!(
                known(command),
                Some(FieldSystemCommand::SetFieldLeader | FieldSystemCommand::BattleCount)
            ) && known::<PartyCharacterId>(value).is_some() =>
        {
            Some("characters::CharacterId")
        }
        ConfigureCameraTrack => match known(command)? {
            CameraTrackCommand::SetRepeat => Some("scenario::CameraTrackRepeat"),
            CameraTrackCommand::SetTargetActor => actor_domain(value, context),
            _ => None,
        },
        CameraPathCommand
            if context.is_field()
                && matches!(
                    known(command),
                    Some(PathCommand::SetActor | PathCommand::ReadAnglesToActor)
                ) =>
        {
            actor_domain(value, context)
        }
        ConfigureRendering if known(command) == Some(RenderingCommand::Enabled) => {
            Some("scenario::RenderingToggle")
        }
        ConfigureSession => {
            use SessionCommand::*;
            match known(command)? {
                EventVoiceover | Rumble | SkitNotifications | Stereo | LeaderLocked
                | MenuDisabled => Some("scenario::SessionToggle"),
                _ => None,
            }
        }
        YieldCommand => match known(command)? {
            WaitCondition::DialogueClosed | WaitCondition::DialogueReady => {
                Some("scenario::DialogueSlot")
            }
            WaitCondition::ActorMotion
            | WaitCondition::ActorExit
            | WaitCondition::ActorAnimation
            | WaitCondition::ActorHeading => actor_domain(value, context),
            WaitCondition::Resource if context == Context::Skit => Some("skits::PortraitId"),
            _ => None,
        },
        ConfigureSorcerersRing => match known(command)? {
            SorcerersRingMode::Lightning => Some("scenario::RingLightningColor"),
            SorcerersRingMode::AnimalCall => Some("scenario::RingCallColor"),
            SorcerersRingMode::Bubble => Some("scenario::RingBubblePhase"),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn result(native: &NativeProcedure, values: &[Option<i32>]) -> Option<&'static str> {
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
    if value == Some(ActorSelector::Controlled.raw()) {
        return Some("scenario::ActorSelector");
    }
    match context {
        Context::World => Some("world::WorldActorId"),
        Context::Unspecified => None,
        Context::Field | Context::FieldScene(_) | Context::Battle | Context::Skit => {
            (known::<CharacterId>(value)? != CharacterId::Reserved0)
                .then_some("characters::CharacterId")
        }
    }
}

fn model_domain(id: i32, context: Context, definitions: &Definitions) -> Option<&str> {
    if let Some(domain) = definitions.scoped_model_domain(context, id) {
        return Some(domain);
    }
    // Key 24 selects Sphere01 before field-bank lookup. Other small keys and
    // negative instance handles require an explicit scene binding.
    if id == BuiltinFieldModelId::Sphere.raw() {
        let domain = "resources::BuiltinFieldModelId";
        return definitions.name(domain, id).map(|_| domain);
    }
    shared_resource(id).then_some("resources::FieldModelId")
}
