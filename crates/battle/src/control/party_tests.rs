use super::*;

const ALLY: ActorId = ActorId(1);
const QUEUED: Cue = Cue::TechniqueQueued { actor: ALLY };
const REJECTED: Cue = Cue::Rejected {
    actor: ALLY,
    reason: crate::Rejection::InsufficientTp,
};

fn assist(actor: ActorId, technique: TechniqueId) -> BattleInput {
    let mut input = ControlInput::neutral(PLAYER);
    input.assigned_assist = Some((actor, technique));
    input.into()
}

fn fixture() -> Result<Battle> {
    party_fixture(&[Manual, Auto], 1)
}

fn party_fixture(controls: &[Control], enemies: usize) -> Result<Battle> {
    let prepared = companion_prepared(false);
    let mut actors = controls
        .iter()
        .enumerate()
        .map(|(slot, &mode)| {
            let mut actor = prepared.actors[0].clone();
            actor.control = mode;
            actor.control_slot = ControllerPort::from_index(slot)?;
            actor.position[0] = -200. * slot as f32;
            Ok((actor, prepared.resources.actor_setup[0].clone()))
        })
        .collect::<Result<Vec<_>>>()?;
    for slot in 0..enemies {
        let mut enemy = prepared.actors[1].clone();
        enemy.position[0] += 100. * slot as f32;
        actors.push((enemy, Default::default()));
    }
    PreparedBattle::new(actors, prepared.resources.actions, 1)?
        .with_camera(crate::CameraDefinition::fixture(true))?
        .finish()
}

commands! {
    assist_and_direct_orders_validate_the_recipient_and_warn_once_per_press(
        b[ALLY] = party_fixture(&[mode, Auto, Manual], 1)?;
        (mode, assists) in [(Manual, 0), (Manual, 1), (SemiAuto, 1)]
    ) {
        {
            let arte = TechniqueId(1);
            // Another player, a stale action index and opponents cannot accept this order.
            for (recipient, skill) in [
                (SECOND, arte), (ALLY, TechniqueId(7)), (ActorId(3), arte), (ActorId(u8::MAX), arte),
            ] {
                let frame = b.step(assist(recipient, skill))?;
                assert_cue!(not frame.cues, Cue::TechniqueQueued { .. });
                assert_eq!(b.ledger.achievements[PLAYER].assist_commands, 0);
            }
            b.actors[ALLY].tp = 0;
            let press = if assists == 0 {
                let direct = ControlInput { actor: ALLY, ..assigned(arte) };
                b.actors[ALLY].conditions = crate::tests::base_condition(crate::conditions::Condition::Curse);
                let frame = b.play(direct)?;
                observe!(frame.cues.is_empty(), b.pending_technique(ALLY) => None);
                b.actors[ALLY].conditions = Default::default();
                direct.into()
            } else {
                assist(ALLY, arte)
            };
            let first = press.clone();
        } first -> rejected[recipient] => [
            rejected.cues => [REJECTED], recipient.tp => 0, b.pending_technique(ALLY) => None,
            b.ledger.achievements[PLAYER].assist_commands => 0,
        ];
        neutral() -> quiet => [!quiet.cues.contains(&REJECTED)];
        { b.actors[ALLY].tp = 5; } press -> admitted => [
            admitted.cues.contains(&QUEUED), !admitted.cues.contains(&REJECTED),
            b.ledger.achievements[PLAYER].assist_commands => assists,
        ];
    }

    assist_callout_precedes_the_recipients_projectile_kill_in_the_same_update(
        b = party_fixture(&[Manual, Auto], 3)?
    ) {
        {
            let victim = ActorId(2);
            b.actors[victim].hp = 1;
            b.emit(Arc::new(crate::tests::contact_projectile(false, false)),
                crate::ActionId(99), ALLY, victim, b.actors[victim].position)?;
        } Tick -> birth => [!birth.projectiles[0].contact_active];
        assist(ALLY, TechniqueId(1)) -> kill => [kill.cues.contains(&Cue::Defeated { actor: victim })];
        {
            let ordinal = |cue| kill.cues.iter().position(|event| *event == cue).unwrap();
        } => [ordinal(QUEUED) < ordinal(Cue::EnemyDefeatedReaction { actor: ALLY })];
    }
}

scenarios! {
    party_reorder_reframes_the_paused_camera_without_interrupting_combat(b = fixture()?) {
        { b.actors[1].position[2] = 400.; } =>
            [b.start_actor_command(action_request(0, ActionKey(0), 2))?];
        {
            let action = b.actor_sequence(ActorId(0)).unwrap().id;
            let opening = b.snapshot().camera.unwrap();
            b.frame_command_menu()?;
            let before = b.snapshot();
            let previous = before.camera.unwrap();
            assert_ne!(previous.eye, opening.eye);
            let age = b.action_age(action);
            let random = b.random_state();
            b.reorder_party(&[ActorId(1), PLAYER])?;
        } => [
            b.actors[0].control => Auto, b.actors[0].control_slot => ControllerPort::Two,
            b.actors[1].control => Manual, b.actors[1].control_slot => ControllerPort::One,
            b.camera.as_ref().unwrap().definition.leader => ActorId(1),
            b.snapshot().camera => Some(previous),
        ];
        {
            b.frame_command_menu()?;
            let moving = b.snapshot().camera.unwrap();
            for _ in 0..90 {
                b.frame_command_menu()?;
            }
            let settled = b.snapshot().camera.unwrap();
        } => [
            settled.focus[0] < moving.focus[0] && moving.focus[0] < previous.focus[0],
            settled.focus => [-50., 120., 200.], settled.yaw => previous.yaw,
            settled.radius > previous.radius, settled.eye != moving.eye,
            b.action_age(action) => age,
            b.random_state() => random,
        ];
        {
            for (after, before) in b.actors.iter().zip(&before.actors) {
                assert_eq!(after.target, before.target);
                assert_eq!(after.position, before.position);
                assert_eq!(after.hp, before.hp);
                assert_eq!(after.tp, before.tp);
            }
            for (slot, id) in [ActorId(1), PLAYER].into_iter().enumerate() {
                assert_eq!(
                    b.actors[id].movement.steering.home_offset,
                    before.actors[slot].movement.steering.home_offset
                );
            }
        } => [b.actors[1].movement.steering.home => b.actors[1].position];
        {
            b.actors[1].position = [300., 0., 100.];
            b.remember_idle_home(crate::ActorId(1));
            b.remember_idle_home(crate::ActorId(0));
        } => [b.formation_home(PLAYER)? => [100., 0., 100.]];
    }
    party_reorder_keeps_multiplayer_leadership_and_escape_in_slot_order(
        b = party_fixture(&[SemiAuto, Manual, Auto], 1)?; automatic in [false, true]
    ) {
        { b.reorder_party(&[ActorId(2), ActorId(1), PLAYER])?; } => [
            b.actors[1].control_slot => ControllerPort::Two, b.actors[1].control => Manual,
            b.suppress_recoil(ActorId(1), ActorId(3), 1000.),
        ];
        {
            if automatic {
                b.set_control_mode(ActorId(1), Auto)?;
                b.set_control_mode(ActorId(2), Auto)?;
                assert!(!b.suppress_recoil(ActorId(1), ActorId(3), 1000.));
            }
        } => [b.preferred_party_leader() => Some(ActorId(2))];
        {
            b.recognize_escape(false)?;
            b.enter_escape();
        } => [b.ledger().ordinary_escape => Some(ActorId(2))];
    }
    party_reorder_grade_follows_current_slots(
        b = fixture()?; (victim, death_grade, result_grade) in [(PLAYER, -50, -75), (ALLY, -100, -150)]
    ) {
        {
            let order = [ALLY, PLAYER];
            b.reorder_party(&order)?;
            for actor in &mut b.actors[..2] {
                actor.conditions = crate::tests::base_condition(crate::conditions::Condition::PoisonMild);
            }
            b.actors[victim].hp = 0;
            b.defeat_actor(victim);
        } => [b.ledger().grade() => death_grade];
        {
            b.actors[2].hp = 0;
            b.defeat_actor(ActorId(2));
        } => [b.recognize_result() => Some(crate::BattleResult::Victory)];
        {
            b.retire_combat()?;
            b.ledger.elapsed_ticks = 901;
            let conditions = order.map(|id| b.actors[id].conditions.effective());
        } => [b.finalize_grade(&conditions, &[], 0)? => result_grade];
    }

    invalid_party_reorder_leaves_ownership_unchanged(b = fixture()?) {
        {
            let before = b.actors.clone();
            for order in [
                vec![],
                vec![PLAYER],
                vec![ActorId(1), ActorId(1)],
                vec![ActorId(2), PLAYER],
            ] {
                assert!(b.reorder_party(&order).is_err());
                assert_eq!(b.actors, before);
            }
            b.rules_mut().actor_setup[0].companion = None;
        } => [b.reorder_party(&[ActorId(1), PLAYER]).is_err(), b.actors => before];
    }
}
