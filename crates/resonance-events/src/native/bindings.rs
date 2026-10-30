//! The host selects supported calls and handlers. Signatures come from the game ABI.
use super::NativeHost;
use crate::world::TriggerKind;
use symphonia_script::NativeCall::*;
use symphonia_script_vm::NativeBindings;

macro_rules! bindings {
    (@handler $call:ident, $handler:ident [values]) => {
        |host, args, memory| host.$handler($call, args, memory)
    };
    (@handler $call:ident, $handler:ident [with $mode:path]) => {
        |host, args, memory| host.invoke_scalar_values(
            $call, args, memory, |host, _, values, _, _| host.$handler($mode, values), None,
        )
    };
    (@handler $call:ident, stage []) => {
        |host, args, memory| host.invoke_scalar_values($call, args, memory, |h,c,a,m,_| h.stage(c,a,m), None)
    };
    (@handler $call:ident, skit []) => {
        |host, args, memory| host.invoke_scalar_values($call, args, memory, |h,c,a,m,_| h.skit(c,a,m), None)
    };
    (@handler $call:ident, $handler:ident [controlled $index:literal]) => {
        |host, args, memory| host.invoke_scalar_values($call, args, memory, Self::$handler, Some($index))
    };
    (@handler $call:ident, $handler:ident []) => {
        |host, args, memory| host.invoke_scalar_values($call, args, memory, Self::$handler, None)
    };
    ($($call:ident = $handler:ident $([$($operand:tt)*])?;)*) => {
        NativeBindings::<Self>::new()$(.register_values(
            $call as u8,
            $call.procedure().arguments.len(),
            $call.procedure().returns_value.expect("registered call must have a known return shape"),
            bindings!(@handler $call, $handler [$($($operand)*)?]),
        ))*
    };
}
impl NativeHost<'_> {
    pub(crate) const SCENARIO_NATIVES: NativeBindings<Self> = bindings! {
        ConfigureBattleCamera = stage;
        StageOpcode148 = stage;
        StageOpcode206 = stage;
        CloseDialogue = dispatch;
        GetDialogueStatus = dispatch;
        ConfigureDialogue = dispatch;
        SetDialogueSlotFlag = dispatch;
        CreateSavePoint = field;
        CreateSealedSavePoint = field;
        CreateRingStation = field;
        CreateTreasureChest = field;
        SetTreasureModel = field;
        SpawnActor = spawn_actor [values];
        SpawnEnemyActor = field;
        CreateEnemySource = field;
        SpawnCollisionActor = spawn_actor [values];
        SpawnSceneryActor = spawn_actor [values];
        DespawnActor = field;
        DespawnActorAfterMovement = dispatch [controlled 0];
        SetActorHeading = field [controlled 0];
        GetActorHeading = actor_query [values];
        IsActorMoving = actor_query [values];
        SetSceneryAnimationRate = field;
        FaceActorAfterMovement = dispatch [controlled 0];
        TransformActorNode = dispatch [controlled 1];
        ConfigureActorBoneRotation = field;
        MoveActorRelative = field [controlled 0];
        MoveActor = field [controlled 0];
        SetActorPathPoint = field;
        SetActorPosition = dispatch [controlled 0];
        GetActorProperty = actor_property_values [values];
        SetActorProperty = actor_property_values [values];
        GetItemCount = party [values];
        IsTreasureOpened = party [values];
        MarkTreasureOpened = party [values];
        GetItemStackLimit = party [values];
        ChangeItemCount = party [values];
        SelectPartyMember = field_values [values];
        SetPlayerModel = field;
        AddPartyMember = party [values];
        RemovePartyMember = party [values];
        FindPartyMember = party [values];
        LearnTitle = party [values];
        GetTitle = party [values];
        SetCharacterCostume = party [values];
        SetCharacterName = party [values];
        ConfigureExGem = party [values];
        BindEffectTexture = field;
        SetActorOrientation = field [controlled 0];
        EquipItem = party [values];
        GetEquippedItem = party [values];
        UnequipItem = party [values];
        LearnTechnique = party [values];
        ForgetRecipe = party [values];
        HasRecipe = party [values];
        LearnRecipe = party [values];
        CreateTouchLineTrigger = create_trigger [with TriggerKind::Touch];
        CreateAutomaticLineTrigger = create_trigger [with TriggerKind::Automatic];
        CreateCircleTrigger = create_trigger [with TriggerKind::Touch];
        CreateAutomaticCircleTrigger = create_trigger [with TriggerKind::Automatic];
        CreateConfirmedCircleTrigger = create_trigger [with TriggerKind::Confirmed];
        RemoveAutomaticEventTriggers = field;
        RemoveTouchTriggers = field;
        RemoveConfirmedTriggers = field;
        TriggerExists = field;
        CreateTriangleTrigger = create_trigger [with TriggerKind::Touch];
        AdjustPartyVitals = party [values];
        ReleaseEvent = dispatch;
        SpawnEvent = dispatch;
        ControlEvent = dispatch;
        CreateConfirmedLineTrigger = create_trigger [with TriggerKind::Confirmed];
        CreateAreaTrigger = create_trigger [with TriggerKind::Touch];
        CreateConfirmedTriangleTrigger = create_trigger [with TriggerKind::Confirmed];
        CreateConfirmedAreaTrigger = create_trigger [with TriggerKind::Confirmed];
        SetTriggerMetadata = field;
        SetTouchTriggerMetadata = field;
        PlayWorldCinematic = field_values [values];
        ChangeField = field_values [values];
        ConfigureRendering = dispatch;
        ConfigureScreenCopy = dispatch;
        PreloadField = field_values [values];
        PreloadVoiceBank = field;
        SetSoundReverb = field;
        CreateOverlay = dispatch;
        SetEffectSetting = dispatch;
        AudioCommand = media [values];
        SetAudioFade = media [values];
        PlaySoundSimple = media [values];
        SetActorAmbientSound = media [values];
        PlayMovieBlocking = media [values];
        PlayVoice = media [values];
        CreatePortrait = skit_values [values];
        LoadPortrait = skit_values [values];
        WaitMediaPosition = skit;
        ScalePortrait = skit;
        SetPortraitTalking = skit;
        SetSkitSubtitle = skit;
        PlaySkit = request_skit [values];
        PreviewSkit = request_skit [values];
        GetReplaySkit = dispatch;
        ReturnFieldControl = field;
        DisableMappedInput = field;
        IsMappedInputDisabled = field;
        EnableMappedInput = field;
        SetTransitionMode = dispatch;
        YieldCommand = yield_values [values];
        RandomMod = field;
        SinDegrees = dispatch;
        CosDegrees = dispatch;
        ScaledSquareRoot = dispatch;
        Atan2Degrees = dispatch;
        SetRingTimer = party [values];
        GetRingTimer = party [values];
        GetFieldTicks = party [values];
        SetFieldCountdown = party [values];
        GetFieldCountdown = party [values];
        ShowChoice = dispatch;
        ShowNumberInput = dispatch;
        OpenMenu = request_menu [values];
        StartBattle = request_battle [values];
        SetEventBit = field;
        ClearEventBit = field;
        TestEventBit = field;
        AddGald = party [values];
        AddGrade = party [values];
        HasTechnique = party [values];
        ForgetTechnique = party [values];
        ForgetTitle = party [values];
        ConfigureFigurine = party [values];
        ConfigureMonsterKnowledge = party [values];
        SetEquippedTitle = party [values];
        ResetFieldTicks = party [values];
        ResetScenarioTicks = party [values];
        GetScenarioTicks = party [values];
        RecipeProficiency = party [values];
        IsDebugSession = dispatch;
        ConfigureSession = party [values];
        ConfigureBattleRules = party [values];
        ConfigureSorcerersRing = party [values];
        SetPlayerSize = field;
        SnapshotParty = party [values];
        SetSynopsisRecord = field;
        AdjustCharacterAffinity = party [values];
        RankCharacterAffinity = party [values];
        DiscardValue = dispatch;
        GetEventActor = dispatch;
        ActorExists = actor_query [values];
        IsSkitViewed = party [values];
        GetSynopsisStatus = field;
        FieldSystem = field_values [values];
        ResolveScriptResource = resource_values [values];
        ReleaseScriptResource = field;
        ConfigureActorAnimation = dispatch [controlled 0];
        SetActorAnimationFlags = dispatch [controlled 0];
        ConfigureSceneryAnimation = field;
        ClearSceneryAnimation = field;
        SeekSceneryAnimation = field;
        SetActorAnimationProperty = field [controlled 0];
        RumbleController = field;
        ShakeCamera = field;
        SelectCamera = field;
        SetCameraProperty = field;
        GetCameraProperty = field;
        SetCameraEye = field;
        SetCameraOrbit = field;
        SetCameraTargetActor = field;
        SetCameraTargetOffset = field;
        ConfigureCameraParameters = field;
        ConfigureCameraFog = field;
        ResetCameraBounds = field;
        StopCameraTrack = dispatch;
        PlayCameraTrack = dispatch;
        MapCameraTrackPosition = dispatch;
        ConfigureCameraTrack = dispatch;
        MeasureActorGeometry = field;
        WaitActorAnimationFrame = dispatch;
        IsActorAnimationFinished = actor_query [values];
        SetActorFace = field [controlled 0];
        SetActorMouth = field [controlled 0];
        FindActorBodyPart = field [controlled 0];
        AttachActorToMember = attach_actor_to_member [values];
        CreateSceneActor = dispatch;
        SpawnInteractionActor = dispatch;
        FindActorNode = dispatch [controlled 0];
        ReadResultRegister = dispatch;
        ReadActorLocalOffset = dispatch [controlled 1];
        ReadActorOffset = dispatch [controlled 1];
        StartBattleSimple = request_battle [values];
        StartEnemyBattle = request_enemy_battle [values];
        GetCurrentField = field_values [values];
        ReadMappedInput = field;
        ConfigureBattleControl = party [values];
        ConfigureActorAttachment = field [controlled 0];
        ConfigureActorBoneTranslation = field [controlled 0];
        ConfigureActorBoneScale = field [controlled 0];
        ConfigureActorHeadNeck = field [controlled 0];
        TurnActorHead = field [controlled 0];
        SetActorNodeVisibility = field [controlled 0];
        RaisePartyMemberLevel = party [values];
        ReadActorAttachment = dispatch [controlled 0];
        CreateParticle = dispatch;
        SetEffectProperty = dispatch;
        CreateEffectObject = field;
        CreateEffectEmitter = field;
        CreateModelParticle = field;
        SetModelParticleProperty = field;
        CameraPathCommand = field;
        PlaySound = media [values];
        PlayActorSound = media [values];
        ConfigureSound = media [values];
        SelectAudioBank = media [values];
    }
    .register_values(
        crate::battle_party::BATTLE_PARTY_CHECK,
        1,
        true,
        Self::battle_party_check,
    )
    .register_values(super::SET_FROM_SHADE, 3, true, Self::set_from_shade);
}

#[cfg(test)]
mod tests {
    use super::*;
    use symphonia_script_vm::Host;

    #[test]
    fn original_dispatch_supports_the_reviewed_procedures() {
        let bindings = NativeHost::NATIVES;
        let calls = symphonia_script::NativeCall::ALL
            .iter()
            .filter(|call| bindings.get(**call as u8).is_some());
        assert_eq!(calls.count(), 211);
        assert!(bindings.get(Native17 as u8).is_none());
        for (opcode, arguments, returns_value) in [
            (0x40, 5, false), // change_field
            (0x5a, 2, true),  // set_character_costume
            (0xcd, 12, true), // start_battle
            (crate::battle_party::BATTLE_PARTY_CHECK, 1, true),
        ] {
            let signature = bindings.get(opcode).unwrap().signature;
            assert_eq!(
                (signature.arguments, signature.returns_value),
                (arguments, returns_value),
                "{opcode:#04x}"
            );
        }
    }
}
