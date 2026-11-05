//! Register the supported commands with the game ABI. Scalar handlers declare
//! their own command names, including any operand that accepts a leader alias.
use super::NativeHost;
use crate::world::TriggerKind;
use symphonia_script::vm::NativeBindings;

macro_rules! bind {
    (@handler $call:ident, $handler:ident [values]) => {
        |host, args, memory| host.$handler($call, args, memory)
    };
    (@handler $call:ident, $handler:ident [typed $adapter:ident]) => {
        |host, args, memory| host.$adapter($call, args, memory)
    };
    (@handler $call:ident, $handler:ident [with $mode:path]) => {
        |host, args, memory| host.invoke_scalar_values(
            $call, args, memory, |host, _, values, _, _| host.$handler($mode, values), None,
        )
    };
    (@handler $call:ident, $handler:ident [simple]) => {
        |host, args, memory| host.invoke_scalar_values(
            $call, args, memory, |h, call, values, mem, _| h.$handler(call, values, mem), None,
        )
    };
    (@handler $call:ident, $handler:ident [controlled $index:literal]) => {
        |host, args, memory| host.invoke_scalar_values(
            $call, args, memory, Self::$handler, Some($index),
        )
    };
    (@handler $call:ident, $handler:ident []) => {
        |host, args, memory| host.invoke_scalar_values($call, args, memory, Self::$handler, None)
    };
    ($api:ident, $handler:ident, $mode:tt, $($call:ident)|+) => {
        $({
            use symphonia_script::NativeCall::$call;
            let procedure = $call.procedure();
            $api = $api.register_values(
                $call as u8,
                procedure.arguments.len(),
                procedure.returns_value.expect("registered call must have a known return shape"),
                bind!(@handler $call, $handler $mode),
            );
        })+
    };
}

// Keep the implementation and the accepted opcode set in lockstep. Each match
// arm also contributes a checked function pointer to the VM's constant table.
macro_rules! native_group {
    (@output _void $output:ident) => { let $output = None; };
    (@output $kind:ident $value:ident) => { let mut $value = None; };
    ($handler:ident, $register:ident, ($this:ident, $a:ident, $memory:ident, $args:ident, $value:ident),
       match $op:ident {
           $($(#[$adapt:ident($index:tt)])? $($call:ident)|+ => $body:block $(,)?)*
       } $(,)?) => {
        pub(super) const fn $register(
            mut api: symphonia_script::vm::NativeBindings<Self>,
        ) -> symphonia_script::vm::NativeBindings<Self> {
            $(bind!(api, $handler, [$($adapt $index)?], $($call)|+);)*
            api
        }

        pub(super) fn $handler(
            &mut $this,
            $op: NativeCall,
            $a: &[i32],
            $memory: &mut Memory,
            $args: &[NativeValue],
        ) -> Result<NativeResult, String> {
            native_group!(@output $value $value);
            match $op {
                $($(NativeCall::$call)|+ => $body,)*
                _ => return Err(format!("unimplemented native {:?}", $op)),
            }
            Ok(NativeResult::Continue($value))
        }
    };
}

// Adapters take a typed value slice or translate one family of operands
// (for example trigger geometry) before invoking the relevant service.
macro_rules! services {
    ($api:ident; $($handler:ident $mode:tt => $($call:ident),+;)*) => {
        $(bind!($api, $handler, $mode, $($call)|+);)*
    };
}

impl NativeHost<'_> {
    pub(crate) const SCENARIO_NATIVES: NativeBindings<Self> = {
        let mut api = NativeBindings::<Self>::new();
        api = Self::register_dialogue(api);
        api = Self::register_actor_state(api);
        api = Self::register_actor_animation(api);
        api = Self::register_actor_spawn(api);
        api = Self::register_actor_command(api);
        api = Self::register_system(api);
        api = Self::register_overlays(api);
        api = Self::register_dispatch(api);
        api = Self::register_field_input(api);
        api = Self::register_interactions(api);
        api = Self::register_movement(api);
        api = Self::register_field(api);
        api = Self::register_event_record(api);
        api = Self::register_scenery_animation(api);
        api = Self::register_bones(api);
        api = Self::register_scenery(api);
        api = Self::register_camera_selection(api);
        api = Self::register_field_camera(api);
        api = Self::register_emitters(api);
        api = Self::register_effect_command(api);
        services! {api;
            stage [simple] => ConfigureBattleCamera, StageOpcode148, StageOpcode206;
            spawn_actor [values] => SpawnActor, SpawnCollisionActor, SpawnSceneryActor;
            actor_property_values [values] => GetActorProperty, SetActorProperty;
            party [values] => GetItemCount, IsTreasureOpened, MarkTreasureOpened,
                GetItemStackLimit, ChangeItemCount, AddPartyMember, RemovePartyMember,
                FindPartyMember, LearnTitle, GetTitle, SetCharacterCostume, SetCharacterName,
                ConfigureExGem, EquipItem, GetEquippedItem, UnequipItem, LearnTechnique,
                ForgetRecipe, HasRecipe, LearnRecipe, AdjustPartyVitals, SetRingTimer,
                GetRingTimer, GetFieldTicks, SetFieldCountdown, GetFieldCountdown, AddGald,
                AddGrade, HasTechnique, ForgetTechnique, ForgetTitle, SetEquippedTitle,
                ResetFieldTicks, ResetScenarioTicks, GetScenarioTicks, RecipeProficiency,
                ConfigureSorcerersRing, SnapshotParty, AdjustCharacterAffinity,
                RankCharacterAffinity, IsSkitViewed, RaisePartyMemberLevel;
            field_values [values] => SelectPartyMember, PlayWorldCinematic, ChangeField,
                PreloadField, FieldSystem, GetCurrentField;
            create_trigger [with TriggerKind::Touch] => CreateTouchLineTrigger,
                CreateCircleTrigger, CreateTriangleTrigger, CreateAreaTrigger;
            create_trigger [with TriggerKind::Automatic] => CreateAutomaticLineTrigger,
                CreateAutomaticCircleTrigger;
            create_trigger [with TriggerKind::Confirmed] => CreateConfirmedCircleTrigger,
                CreateConfirmedLineTrigger, CreateConfirmedTriangleTrigger,
                CreateConfirmedAreaTrigger;
            media [values] => AudioCommand, SetAudioFade, PlaySoundSimple, SetActorAmbientSound,
                PlayMovieBlocking, PlayVoice, PlaySound, PlayActorSound, ConfigureSound,
                SelectAudioBank;
            skit_values [values] => CreatePortrait, LoadPortrait;
            skit [simple] => WaitMediaPosition, ScalePortrait, SetPortraitTalking,
                SetSkitSubtitle;
            request_skit [values] => PlaySkit, PreviewSkit;
            yield_values [values] => YieldCommand;
            request_menu [values] => OpenMenu;
            request_battle [values] => StartBattle, StartBattleSimple;
            party_settings [values] => ConfigureFigurine, ConfigureMonsterKnowledge,
                ConfigureSession, ConfigureBattleRules, ConfigureBattleControl;
            resource_values [values] => ResolveScriptResource;
            attach_actor_to_member [values] => AttachActorToMember;
            request_enemy_battle [values] => StartEnemyBattle;
        }
        api.register_values(
            crate::battle_party::BATTLE_PARTY_CHECK,
            1,
            true,
            Self::battle_party_check,
        )
        .register_values(super::SET_FROM_SHADE, 3, true, Self::set_from_shade)
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use symphonia_script::{NativeCall::Native17, vm::Host};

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
