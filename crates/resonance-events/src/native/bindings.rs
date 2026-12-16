//! The supported ABI: each row binds a typed ID, argument count, return shape
//! and service handler. IDs without a row remain unavailable to scripts.
use super::NativeHost;
use crate::world::TriggerKind;
use symphonia_script::NativeCall::*;
use symphonia_script_vm::NativeBindings;

macro_rules! bindings {
    (@returns ()) => { false };
    (@returns i32) => { true };
    // A value handler owns its per-argument type checks. Scalar handlers accept a full
    // character key at the listed actor positions. A controlled operand also accepts
    // the native controlled-actor alias outside portrait dispatch.
    (@handler $call:ident, $handler:ident [values]) => {
        |host, args, memory| host.$handler($call, args, memory)
    };
    (@handler $call:ident, $handler:ident [with $mode:path]) => {
        |host, args, memory| host.invoke_scalar_values(
            $call, args, memory, |host, _, values, _| host.$handler($mode, values), &[], None,
        )
    };
    (@handler $call:ident, $handler:ident [controlled $index:literal]) => {
        |host, args, memory| host.invoke_scalar_values($call, args, memory, Self::$handler, &[$index], Some($index))
    };
    (@handler $call:ident, $handler:ident [$($index:literal),*]) => {
        |host, args, memory| host.invoke_scalar_values($call, args, memory, Self::$handler, &[$($index),*], None)
    };
    ($($call:ident($arguments:literal) -> $returns:tt = $handler:ident $([$($operand:tt)*])?;)*) => {
        NativeBindings::<Self>::new()$(.register_values(
            $call as u8, $arguments, bindings!(@returns $returns),
            bindings!(@handler $call, $handler [$($($operand)*)?]),
        ))*
    };
}
impl NativeHost<'_> {
    pub(crate) const SCENARIO_NATIVES: NativeBindings<Self> = bindings! {
        ConfigureBattleCamera(7) -> i32 = stage;
        StageOpcode148(7) -> i32 = stage;
        StageOpcode206(7) -> i32 = stage;
        CloseDialogue(1) -> () = dispatch;
        GetDialogueStatus(1) -> i32 = dispatch;
        ConfigureDialogue(8) -> () = dispatch [3];
        SetDialogueSlotFlag(3) -> () = dispatch;
        CreateSavePoint(4) -> () = field;
        CreateSealedSavePoint(4) -> () = field;
        CreateRingStation(6) -> () = field [0];
        CreateTreasureChest(7) -> () = field;
        SetTreasureModel(2) -> () = field;
        SpawnActor(8) -> () = spawn_actor [values];
        SpawnEnemyActor(16) -> () = field [0];
        CreateEnemySource(21) -> () = field [0,1];
        SpawnCollisionActor(8) -> () = spawn_actor [values];
        SpawnSceneryActor(8) -> () = spawn_actor [values];
        DespawnActor(1) -> () = field [0];
        DespawnActorAfterMovement(1) -> () = dispatch [controlled 0];
        SetActorHeading(2) -> () = field [controlled 0];
        GetActorHeading(1) -> i32 = actor_query [values];
        IsActorMoving(1) -> i32 = actor_query [values];
        SetSceneryAnimationRate(3) -> () = field;
        FaceActorAfterMovement(2) -> () = dispatch [controlled 0];
        TransformActorNode(6) -> () = dispatch [controlled 1];
        ConfigureActorBoneRotation(6) -> () = field [0];
        MoveActorRelative(5) -> () = field [controlled 0];
        MoveActor(5) -> () = field [controlled 0];
        SetActorPathPoint(6) -> () = field [0];
        SetActorPosition(4) -> () = dispatch [controlled 0];
        GetActorProperty(2) -> i32 = actor_property_values [values];
        SetActorProperty(3) -> i32 = actor_property_values [values];
        GetItemCount(1) -> i32 = party [values];
        IsTreasureOpened(1) -> i32 = party [values];
        MarkTreasureOpened(1) -> () = party [values];
        GetItemStackLimit(0) -> i32 = party [values];
        ChangeItemCount(2) -> i32 = party [values];
        SelectPartyMember(1) -> i32 = field_values [values];
        SetPlayerModel(1) -> () = field;
        AddPartyMember(1) -> i32 = party [values];
        RemovePartyMember(1) -> i32 = party [values];
        FindPartyMember(1) -> i32 = party [values];
        LearnTitle(1) -> () = party [values];
        GetTitle(2) -> i32 = party [values];
        SetCharacterCostume(2) -> i32 = party [values];
        SetCharacterName(2) -> () = party [values];
        ConfigureExGem(4) -> () = party [values];
        BindEffectTexture(3) -> () = field;
        SetActorOrientation(3) -> () = field [controlled 0];
        EquipItem(2) -> () = party [values];
        GetEquippedItem(2) -> i32 = party [values];
        UnequipItem(2) -> () = party [values];
        LearnTechnique(2) -> () = party [values];
        ForgetRecipe(1) -> () = party [values];
        HasRecipe(1) -> i32 = party [values];
        LearnRecipe(1) -> () = party [values];
        CreateTouchLineTrigger(8) -> () = create_trigger [with TriggerKind::Touch];
        CreateAutomaticLineTrigger(8) -> () = create_trigger [with TriggerKind::Automatic];
        CreateCircleTrigger(6) -> () = create_trigger [with TriggerKind::Touch];
        CreateAutomaticCircleTrigger(6) -> () = create_trigger [with TriggerKind::Automatic];
        CreateConfirmedCircleTrigger(9) -> () = create_trigger [with TriggerKind::Confirmed];
        RemoveAutomaticEventTriggers(1) -> () = field;
        RemoveTouchTriggers(1) -> () = field;
        RemoveConfirmedTriggers(1) -> () = field;
        TriggerExists(2) -> i32 = field;
        CreateTriangleTrigger(11) -> () = create_trigger [with TriggerKind::Touch];
        AdjustPartyVitals(1) -> () = party [values];
        ReleaseEvent(1) -> () = dispatch;
        SpawnEvent(1) -> i32 = dispatch;
        ControlEvent(2) -> () = dispatch;
        CreateConfirmedLineTrigger(11) -> () = create_trigger [with TriggerKind::Confirmed];
        CreateAreaTrigger(14) -> () = create_trigger [with TriggerKind::Touch];
        CreateConfirmedTriangleTrigger(14) -> () = create_trigger [with TriggerKind::Confirmed];
        CreateConfirmedAreaTrigger(17) -> () = create_trigger [with TriggerKind::Confirmed];
        SetTriggerMetadata(4) -> () = field;
        SetTouchTriggerMetadata(4) -> () = field;
        PlayWorldCinematic(6) -> () = field;
        ChangeField(5) -> () = field_values [values];
        ConfigureRendering(2) -> () = dispatch;
        ConfigureScreenCopy(2) -> i32 = dispatch;
        PreloadField(1) -> () = field_values [values];
        PreloadVoiceBank(2) -> () = field;
        SetSoundReverb(1) -> () = field;
        CreateOverlay(13) -> () = dispatch [0];
        SetEffectSetting(5) -> () = dispatch;
        AudioCommand(1) -> () = media [values];
        SetAudioFade(3) -> () = media [values];
        PlaySoundSimple(2) -> () = media [values];
        SetActorAmbientSound(4) -> () = media [values];
        PlayMovieBlocking(1) -> () = media [values];
        PlayVoice(1) -> () = media [values];
        CreatePortrait(13) -> () = skit_values [values];
        LoadPortrait(1) -> i32 = skit_values [values];
        WaitMediaPosition(1) -> () = skit;
        ScalePortrait(3) -> () = skit;
        SetPortraitTalking(2) -> () = skit;
        SetSkitSubtitle(3) -> () = skit;
        PlaySkit(3) -> () = request_skit [values];
        PreviewSkit(1) -> () = request_skit [values];
        GetReplaySkit(1) -> i32 = dispatch;
        ReturnFieldControl(1) -> () = field;
        DisableMappedInput(0) -> () = field;
        IsMappedInputDisabled(0) -> i32 = field;
        EnableMappedInput(0) -> () = field;
        SetTransitionMode(2) -> () = dispatch;
        YieldCommand(2) -> () = yield_values [values];
        RandomMod(1) -> i32 = field;
        SinDegrees(1) -> i32 = dispatch;
        CosDegrees(1) -> i32 = dispatch;
        ScaledSquareRoot(1) -> i32 = dispatch;
        Atan2Degrees(2) -> i32 = dispatch;
        SetRingTimer(1) -> () = party [values];
        GetRingTimer(0) -> i32 = party [values];
        GetFieldTicks(0) -> i32 = party [values];
        SetFieldCountdown(1) -> () = party [values];
        GetFieldCountdown(0) -> i32 = party [values];
        ShowChoice(5) -> i32 = dispatch;
        ShowNumberInput(5) -> i32 = dispatch;
        OpenMenu(1) -> i32 = request_menu [values];
        StartBattle(12) -> i32 = request_battle [values];
        SetEventBit(1) -> () = field;
        ClearEventBit(1) -> () = field;
        TestEventBit(1) -> i32 = field;
        AddGald(1) -> i32 = party [values];
        AddGrade(1) -> i32 = party [values];
        HasTechnique(2) -> i32 = party [values];
        ForgetTechnique(2) -> () = party [values];
        ForgetTitle(1) -> () = party [values];
        ConfigureFigurine(2) -> i32 = party [values];
        ConfigureMonsterKnowledge(2) -> i32 = party [values];
        SetEquippedTitle(2) -> i32 = party [values];
        ResetFieldTicks(0) -> () = party [values];
        ResetScenarioTicks(0) -> () = party [values];
        GetScenarioTicks(0) -> i32 = party [values];
        RecipeProficiency(3) -> i32 = party [values];
        IsDebugSession(0) -> i32 = dispatch;
        ConfigureSession(2) -> i32 = party [values];
        ConfigureBattleRules(2) -> i32 = party [values];
        ConfigureSorcerersRing(2) -> i32 = party [values];
        SetPlayerSize(4) -> () = field;
        SnapshotParty(1) -> () = party [values];
        SetSynopsisRecord(3) -> () = field;
        AdjustCharacterAffinity(2) -> i32 = party [values];
        RankCharacterAffinity(9) -> i32 = party [values];
        DiscardValue(1) -> () = dispatch;
        GetEventActor(0) -> i32 = dispatch;
        ActorExists(1) -> i32 = actor_query [values];
        IsSkitViewed(1) -> i32 = party [values];
        GetSynopsisStatus(1) -> i32 = field;
        FieldSystem(2) -> i32 = field_values [values];
        ResolveScriptResource(1) -> i32 = resource_values [values];
        ReleaseScriptResource(1) -> i32 = field;
        ConfigureActorAnimation(5) -> () = dispatch [controlled 0];
        SetActorAnimationFlags(2) -> () = dispatch [controlled 0];
        ConfigureSceneryAnimation(6) -> () = field;
        ClearSceneryAnimation(2) -> () = field;
        SeekSceneryAnimation(3) -> () = field;
        SetActorAnimationProperty(3) -> i32 = field [controlled 0];
        RumbleController(3) -> () = field;
        ShakeCamera(3) -> () = field;
        SelectCamera(1) -> i32 = field;
        SetCameraProperty(2) -> i32 = field;
        GetCameraProperty(1) -> i32 = field;
        SetCameraEye(4) -> () = field;
        SetCameraOrbit(4) -> () = field;
        SetCameraTargetActor(1) -> () = field;
        SetCameraTargetOffset(3) -> () = field;
        ConfigureCameraParameters(8) -> () = field;
        ConfigureCameraFog(6) -> () = field;
        ResetCameraBounds(0) -> () = field;
        StopCameraTrack(0) -> () = dispatch;
        PlayCameraTrack(3) -> () = dispatch;
        MapCameraTrackPosition(8) -> () = dispatch;
        ConfigureCameraTrack(2) -> i32 = dispatch;
        MeasureActorGeometry(3) -> i32 = field [1,2];
        WaitActorAnimationFrame(2) -> () = dispatch [0];
        IsActorAnimationFinished(1) -> i32 = actor_query [values];
        SetActorFace(2) -> () = field [controlled 0];
        SetActorMouth(2) -> () = field [controlled 0];
        FindActorBodyPart(2) -> i32 = field [0];
        AttachActorToMember(3) -> () = attach_actor_to_member [values];
        CreateSceneActor(8) -> () = dispatch [0];
        SpawnInteractionActor(8) -> () = dispatch [0];
        FindActorNode(2) -> i32 = dispatch [controlled 0];
        ReadResultRegister(1) -> i32 = dispatch;
        ReadActorLocalOffset(9) -> () = dispatch [controlled 1];
        ReadActorOffset(5) -> () = dispatch [controlled 1];
        StartBattleSimple(3) -> i32 = request_battle [values];
        StartEnemyBattle(2) -> i32 = request_enemy_battle [values];
        GetCurrentField(0) -> i32 = field_values [values];
        ReadMappedInput(2) -> i32 = field;
        ConfigureBattleControl(2) -> i32 = party [values];
        ConfigureActorAttachment(7) -> () = field [controlled 0];
        ConfigureActorBoneTranslation(7) -> () = field [controlled 0];
        ConfigureActorBoneScale(7) -> () = field [controlled 0];
        ConfigureActorHeadNeck(7) -> () = field [controlled 0];
        TurnActorHead(6) -> () = field [controlled 0];
        SetActorNodeVisibility(3) -> () = field [controlled 0];
        RaisePartyMemberLevel(2) -> () = party [values];
        ReadActorAttachment(2) -> () = dispatch [controlled 0];
        CreateParticle(13) -> i32 = dispatch;
        SetEffectProperty(3) -> i32 = dispatch;
        CreateEffectObject(14) -> i32 = field;
        CreateEffectEmitter(18) -> () = field [0];
        CreateModelParticle(11) -> i32 = field;
        SetModelParticleProperty(3) -> i32 = field;
        CameraPathCommand(6) -> () = field;
        PlaySound(4) -> () = media [values];
        PlayActorSound(4) -> () = media [values];
        ConfigureSound(3) -> () = media [values];
        SelectAudioBank(1) -> () = media [values];
    }
    .register_values(
        crate::battle_party::BATTLE_PARTY_CHECK,
        1,
        true,
        Self::battle_party_check,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use symphonia_script_vm::Host;

    #[test]
    fn registered_signatures_match_the_script_analysis_catalog() {
        let catalog = symphonia_script::semantics::NativeRegistry::gqseaf();
        let bindings = NativeHost::NATIVES;
        for opcode in 0..=u8::MAX {
            if opcode == crate::battle_party::BATTLE_PARTY_CHECK {
                continue;
            }
            let Some(binding) = bindings.get(opcode) else {
                continue;
            };
            let spec = catalog
                .get(opcode)
                .expect("registered call is missing from the catalog");
            assert!(!spec.control_flow);
            assert_eq!(
                binding.signature.arguments,
                spec.arguments.len(),
                "{opcode:#04x}"
            );
            assert_eq!(
                Some(binding.signature.returns_value),
                spec.returns_value,
                "{opcode:#04x}"
            );
        }
    }
}
