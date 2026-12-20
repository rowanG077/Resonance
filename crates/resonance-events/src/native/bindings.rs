//! Opcode declarations install the actual handler in the VM table. Registration
//! checks the reviewed ABI and duplicate opcodes at compile time. No second
//! dispatch table or per-domain opcode match is needed.
use super::{NativeCall, NativeHost, Reply};
use crate::world::TriggerKind;
use symphonia_script::vm::{Memory, NativeBindings, NativeValue};

type Handler<H> = fn(&mut H, &[NativeValue], &mut Memory) -> Reply;

pub(super) const fn register<H>(
    api: NativeBindings<H>,
    call: NativeCall,
    run: Handler<H>,
) -> NativeBindings<H> {
    let procedure = call.procedure();
    api.register_values(
        call as u8,
        procedure.arguments.len(),
        procedure
            .returns_value
            .expect("registered call must have a known return shape"),
        run,
    )
}

// A scalar handler receives the host and decoded words. It can also request
// original typed operands, the shared opcode, or VM memory (in that order).
// A query resolves one optional party actor without acquiring field control.
macro_rules! commands {
    (@controlled) => { None };
    (@controlled controlled($slot:literal)) => { Some($slot) };
    // A named actor on a void command explicitly ignores absent targets.
    (@run $id:expr, [scalar controlled($slot:literal, $actor:ident)], ($h:ident, $a:ident $(, $rest:tt)*), $body:expr) => {
        commands!(@run $id, [scalar controlled($slot)], ($h, $a $(, $rest)*), {
            let Some($actor) = $h.world.actors.get_mut(&$a[$slot]) else {
                return crate::native::DONE;
            };
            $body
        })
    };
    (@run $id:expr, [scalar query], ($h:tt, $id_arg:tt), $body:expr) => {
        |$h, args, _| {
            let Some($id_arg) = $h.query_actor($id, &args[0])? else {
                return crate::native::answer(0);
            };
            $body
        }
    };
    (@run $id:expr, [typed], ($h:tt, $args:tt $(, $op:tt $(, $mem:tt)?)?), $body:expr) => {
        |$h, $args, _memory| {
            $(let $op = $id; $(let $mem = _memory;)?)?
            $body
        }
    };
    (@run $id:expr, [party], ($h:tt, $party:tt, $args:tt $(, $op:tt $(, $mem:tt)?)?), $body:expr) => {
        |$h, values, _memory| {
            let $args = $h.party_args(values)?;
            let $party = $h.world.story.party.as_mut().ok_or("party is not initialized")?;
            $(let $op = $id; $(let $mem = _memory;)?)?
            $body
        }
    };
    (@run $id:expr, [scalar $($mode:tt)*], ($h:tt, $a:tt $(, $raw:tt $(, $op:tt $(, $mem:tt)?)?)?), $body:expr) => {
        |host, args, _memory| host.decode($id, args, commands!(@controlled $($mode)*), |$h, $a| {
            $(let $raw = args; $(let $op = $id; $(let $mem = _memory;)?)?)?
            $body
        })
    };
    (@add $api:ident, $mode:tt, $params:tt, $body:expr, $($call:ident)|+) => {
        $($api = crate::native::bindings::register(
            $api, NativeCall::$call, commands!(@run NativeCall::$call, $mode, $params, $body),
        );)+
    };
    // A block without an arrow is a void command. A result expression
    // returns a value, a resource, or a scheduler suspension explicitly.
    (@body $action:block) => {{ $action crate::native::DONE }};
    (@body => $reply:expr) => { $reply };
    ($register:ident: $kind:ident;
     $($(#[$($mode:tt)*])? $($call:ident)|+ ($($params:tt)*)
         $($action:block)? $(=> $body:expr;)? )*) => {
        pub(super) const fn $register(
            mut api: symphonia_script::vm::NativeBindings<Self>,
        ) -> symphonia_script::vm::NativeBindings<Self> {
            $(commands!(@add api, [$kind $($($mode)*)?], ($($params)*),
                commands!(@body $($action)? $(=> $body)?), $($call)|+);)*
            api
        }
    };
}

impl NativeHost<'_> {
    commands! { register_services: typed;
        SpawnActor | SpawnCollisionActor | SpawnSceneryActor(h, args, op) => h.spawn_actor(op, args);
        GetActorProperty | SetActorProperty(h, args, op) => h.actor_property(op, args, false);
        FindPartyMember(h, args) => h.find_party_member(&args[0]);
        SetCharacterName(h, args, _, m) => h.name_character(args, m);
        YieldCommand(h, args) => h.yield_values(args);
        OpenMenu(h, args) => h.request_menu(&args[0]);
        StartBattle | StartBattleSimple(h, args, op) => h.request_battle(op, args);
        ResolveScriptResource(h, args) => h.resource_values(&args[0]);
        AttachActorToMember(h, args) => h.attach_actor_to_member(args);
        StartEnemyBattle(h, args) => h.request_enemy_battle(args);
    }

    commands! { register_triggers: scalar;
        ConfigureBattleCamera | StageOpcode148 | StageOpcode206(h, a, _, op) => h.stage(op, a);
        WaitMediaPosition | ScalePortrait | SetPortraitTalking(h, a, _, op) => h.skit(op, a);
        CreateTouchLineTrigger | CreateCircleTrigger |
            CreateTriangleTrigger | CreateAreaTrigger(h, a) => h.create_trigger(TriggerKind::Touch, a);
        CreateAutomaticLineTrigger | CreateAutomaticCircleTrigger(h, a) =>
            h.create_trigger(TriggerKind::Automatic, a);
        CreateConfirmedCircleTrigger | CreateConfirmedLineTrigger |
            CreateConfirmedTriangleTrigger | CreateConfirmedAreaTrigger(h, a) =>
            h.create_trigger(TriggerKind::Confirmed, a);
    }

    pub(crate) const SCENARIO_NATIVES: NativeBindings<Self> = {
        let api = Self::register_services(NativeBindings::new());
        let api = Self::register_media(api);
        let api = Self::register_skits(api);
        let api = Self::register_dialogue(api);
        let api = Self::register_actor(api);
        let api = Self::register_system(api);
        let api = Self::register_triggers(api);
        let api = Self::register_travel(api);
        let api = Self::register_field(api);
        let api = Self::register_party(api);
        let api = Self::register_scenery(api);
        let api = Self::register_camera(api);
        let api = Self::register_effects(api);
        api.register_values(
            crate::battle_party::BATTLE_PARTY_CHECK,
            1,
            true,
            Self::battle_party_check,
        )
        .register_values(super::SET_FROM_SHADE, 3, true, |host, args, _| {
            host.actor_property(NativeCall::SetActorProperty, args, true)
        })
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
        resonance_content::observe!(calls.count() => 211, bindings.get(Native17 as u8).is_none());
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
