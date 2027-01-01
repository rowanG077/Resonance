//! Context-dependent native identities. Unconditional domains live with the
//! recovered native ABI metadata, rather than a second list of signatures.
use super::{Context, Definitions};
use crate::{NativeCall, semantics::NativeProcedure};
use symphonia_constants::{CameraPathCommand as PathCommand, *};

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
    let operand = native.arguments.get(index)?;
    let declared = operand.ty.filter(|ty| ty.contains("::"));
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
            return Some(ActorSelector::SCRIPT_DOMAIN);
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
            (index == 0 && battle).then_some(BattleCameraCommand::SCRIPT_DOMAIN)
        }
        // Scene constructors assign a key. SpawnActor also accepts an
        // existing actor and uses negative keys for emotes.
        (SpawnActor, _) if first == controlled => None,
        (SpawnActor, 0) => actor(),
        (SpawnActor, _) if battle || context == Context::Unspecified => None,
        (SpawnActor, _) if matches!(first, Some(-299..=-100)) => match index {
            4 => Some(EmoteId::SCRIPT_DOMAIN),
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
            6 if call != CreateRingStation => Some(ActorBehavior::SCRIPT_DOMAIN),
            _ => None,
        },
        // The fourth dialogue operand is either an actor, a grid cell or screen Y.
        (ConfigureDialogue, 2) if value.is_some_and(|v| v >= 0) => None,
        (ConfigureDialogue, 3) => match known(at(2)) {
            Some(DialogueAnchor::Actor) => actor(),
            Some(DialogueAnchor::ScreenGrid) => Some(DialogueGrid::SCRIPT_DOMAIN),
            _ => None,
        },
        (CreateOverlay, 0) if field && known(first) == Some(OverlayActorId::LocationCaption) => {
            let domain = OverlayActorId::SCRIPT_DOMAIN;
            definitions.name(domain, value?).map(|_| domain)
        }
        (FindPartyMember, 0) if first.is_some_and(|v| v & !0xffff != 0) => {
            formation_slot(first?).then_some(FormationSlotSelector::SCRIPT_DOMAIN)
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
            Some(PartySelection::SCRIPT_DOMAIN)
        }
        _ if operand.actor => actor(),
        // Enemy sources add a leading actor. Use the ABI's resource slots
        // instead of maintaining separate offsets for both signatures.
        (SpawnEnemyActor | CreateEnemySource, _) => match operand.families {
            ["arena"] => Some(ArenaId::SCRIPT_DOMAIN),
            ["field_model"] if field => model_domain(value?, context, definitions),
            _ => None,
        },
        _ if declared == Some(StoryFlag::SCRIPT_DOMAIN) => value
            .and_then(|id| definitions.scoped(StoryFlag::SCRIPT_DOMAIN, context, id))
            .or(declared),
        // These three handlers access character records without resolving actors.
        _ if declared == Some(CharacterId::SCRIPT_DOMAIN)
            && value == controlled
            && !matches!(call, GetTitle | ConfigureExGem | SetEquippedTitle) =>
        {
            Some(ActorSelector::SCRIPT_DOMAIN)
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
            Some(MovementFacing::SCRIPT_DOMAIN)
        }
        (SetActorProperty, 2) if known(second) == Some(ActorProperty::Behavior) => {
            Some(ActorBehavior::SCRIPT_DOMAIN)
        }
        (GetTitle, 1) if known(second) == Some(TitleLookup::Equipped) => {
            Some(TitleLookup::SCRIPT_DOMAIN)
        }
        (SetEquippedTitle, 1) if known(value) == Some(TitleSelection::Query) => {
            Some(TitleSelection::SCRIPT_DOMAIN)
        }
        (ConfigureExGem, 2) if known::<ExGemUpdate>(value).is_some() => {
            Some(ExGemUpdate::SCRIPT_DOMAIN)
        }
        (ConfigureSceneryAnimation, 2) if field && value.is_some_and(shared_resource) => {
            Some(FieldAnimationId::SCRIPT_DOMAIN)
        }
        // World-service transfers reinterpret field X as a landmark. Ordinary
        // field coordinates and unknown dynamic destinations remain scalars.
        (ChangeField, 0) | (PlayWorldCinematic, 1) if value.is_some_and(world_transfer) => {
            Some(WorldTransferId::SCRIPT_DOMAIN)
        }
        (ChangeField, 1) | (PlayWorldCinematic, 2) if at(index - 1).is_some_and(world_transfer) => {
            Some(WorldLocationId::SCRIPT_DOMAIN)
        }
        (ResolveScriptResource, 0)
            if field
                && (known::<u32>(value).is_some_and(|id| FieldOverlayId::try_from(id).is_ok())
                    || named(FieldOverlayId::SCRIPT_DOMAIN).is_some()) =>
        {
            Some(FieldOverlayId::SCRIPT_DOMAIN)
        }
        (ResolveScriptResource, 0) | (ConfigureActorAnimation, 1)
            if field && value.is_some_and(shared_resource) =>
        {
            named(FieldAnimationId::SCRIPT_DOMAIN).or(Some(FieldModelId::SCRIPT_DOMAIN))
        }
        (OpenMenu, 0) if known::<MenuCommand>(value).is_some() => named(MenuCommand::SCRIPT_DOMAIN),
        (ConfigureActorAnimation, 1) => match (known(second)?, context) {
            (AnimationSource::Automatic, Context::Battle | Context::Unspecified) => None,
            (AnimationSource::Automatic | AnimationSource::CurrentModel, _) => {
                Some(AnimationSource::SCRIPT_DOMAIN)
            }
        },
        // Only -1 indexes the actor's model table. Other resources resolve
        // directly to animation pointers, while zero restores automatic animation.
        (ConfigureActorAnimation, 2)
            if field && known(second) == Some(AnimationSource::CurrentModel) =>
        {
            Some(AnimationSlot::SCRIPT_DOMAIN)
        }
        (SetActorAnimationFlags, 1) if known(value) == Some(AnimationControl::Resume) => {
            Some(AnimationControl::SCRIPT_DOMAIN)
        }
        (CreateTreasureChest, 1) => {
            let reward = u16::try_from(value?).ok()?;
            if reward < TreasureRewardEncoding::GaldBase.raw() {
                Some(ItemId::SCRIPT_DOMAIN)
            } else {
                Some(TreasureRewardEncoding::SCRIPT_DOMAIN)
            }
        }
        (AudioCommand, 0) if first.is_some_and(|v| v < 0) => Some(MusicControl::SCRIPT_DOMAIN),
        (StartBattle, 3) if known::<BattleMusicSelection>(value).is_some() => {
            Some(BattleMusicSelection::SCRIPT_DOMAIN)
        }
        (StartBattle, 3) if value.is_some_and(|v| (1..=i32::from(i16::MAX)).contains(&v)) => {
            Some(MusicId::SCRIPT_DOMAIN)
        }
        (PlaySound, 0)
            if known(first) == Some(SoundControl::StopSlot)
                && at(3).is_some_and(|slot| slot != i32::from(SoundBinding::Unbound)) =>
        {
            Some(SoundControl::SCRIPT_DOMAIN)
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
                named(SoundVolume::SCRIPT_DOMAIN)
            } else {
                None
            }
        }
        (PlaySound, 3) if known(value) == Some(SoundBinding::Unbound) => {
            named(SoundBinding::SCRIPT_DOMAIN)
        }
        (SetActorAmbientSound, 1) if known(value) == Some(AmbientSoundControl::Disable) => {
            Some(AmbientSoundControl::SCRIPT_DOMAIN)
        }
        (SetActorAmbientSound | PlayActorSound, 2)
            if known(value) == Some(SpatialSoundVolume::Default)
                && (call == PlayActorSound
                    || second.is_some_and(|cue| cue != AmbientSoundControl::Disable.raw())) =>
        {
            Some(SpatialSoundVolume::SCRIPT_DOMAIN)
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
            Some(CharacterId::SCRIPT_DOMAIN)
        }
        ConfigureCameraTrack => match known(command)? {
            CameraTrackCommand::SetRepeat => Some(CameraTrackRepeat::SCRIPT_DOMAIN),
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
            Some(RenderingToggle::SCRIPT_DOMAIN)
        }
        ConfigureSession => {
            use SessionCommand::*;
            match known(command)? {
                EventVoiceover | Rumble | SkitNotifications | Stereo | LeaderLocked
                | MenuDisabled => Some(SessionToggle::SCRIPT_DOMAIN),
                _ => None,
            }
        }
        YieldCommand => match known(command)? {
            WaitCondition::DialogueClosed | WaitCondition::DialogueReady => {
                Some(DialogueSlot::SCRIPT_DOMAIN)
            }
            WaitCondition::ActorMotion
            | WaitCondition::ActorExit
            | WaitCondition::ActorAnimation
            | WaitCondition::ActorHeading => actor_domain(value, context),
            WaitCondition::Resource if context == Context::Skit => Some(PortraitId::SCRIPT_DOMAIN),
            _ => None,
        },
        ConfigureSorcerersRing => match known(command)? {
            SorcerersRingMode::Lightning => Some(RingLightningColor::SCRIPT_DOMAIN),
            SorcerersRingMode::AnimalCall => Some(RingCallColor::SCRIPT_DOMAIN),
            SorcerersRingMode::Bubble => Some(RingBubblePhase::SCRIPT_DOMAIN),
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
        GetActorProperty if known(at(1)) == Some(ActorProperty::Behavior) => {
            Some(ActorBehavior::SCRIPT_DOMAIN)
        }
        FindPartyMember if at(0).is_some_and(formation_slot) => Some(CharacterId::SCRIPT_DOMAIN),
        GetTitle if known(at(1)) == Some(TitleLookup::Equipped) => Some(TitleId::SCRIPT_DOMAIN),
        FieldSystem
            if matches!(
                known(at(0)),
                Some(FieldSystemCommand::FieldLeader | FieldSystemCommand::SetFieldLeader)
            ) =>
        {
            Some(CharacterId::SCRIPT_DOMAIN)
        }
        _ => native.result_type.filter(|t| t.contains("::")),
    }
}

fn actor_domain(value: Option<i32>, context: Context) -> Option<&'static str> {
    if value == Some(ActorSelector::Controlled.raw()) {
        return Some(ActorSelector::SCRIPT_DOMAIN);
    }
    match context {
        Context::World => Some(WorldActorId::SCRIPT_DOMAIN),
        Context::Unspecified => None,
        Context::Field | Context::FieldScene(_) | Context::Battle | Context::Skit => {
            (known::<CharacterId>(value)? != CharacterId::Reserved0)
                .then_some(CharacterId::SCRIPT_DOMAIN)
        }
    }
}

fn model_domain(id: i32, context: Context, definitions: &Definitions) -> Option<&str> {
    if let Some(domain) = definitions.scoped(FieldModelId::SCRIPT_DOMAIN, context, id) {
        return Some(domain);
    }
    // Key 24 selects Sphere01 before field-bank lookup. Other small keys and
    // negative instance handles require an explicit scene binding.
    if id == BuiltinFieldModelId::Sphere.raw() {
        let domain = BuiltinFieldModelId::SCRIPT_DOMAIN;
        return definitions.name(domain, id).map(|_| domain);
    }
    shared_resource(id).then_some(FieldModelId::SCRIPT_DOMAIN)
}
