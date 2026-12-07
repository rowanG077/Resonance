use super::*;
use crate::RecoilKind::{LandingLaunch, Normal, SettledLaunch};
use resonance_content::observe;

commands! {
    launch_waits_for_hold_then_rises_falls_and_lands(b[PLAYER] = recovery_battle(Manual)) {
        {
            hit_recoil(b, 2, true);
            b.actors[PLAYER].hit_stop = 2;
            let position = b.actors[PLAYER].position;
        }
        Tick [p] => [p.position => position];
        Tick [p] => [p.position => position];
        Tick [p] => [p.position[1] > position[1]];
        {
            let mut fell = false;
            b.idle_until(50, |b, _| {
                fell |= b.actors[PLAYER].movement.vertical < 0.;
                b.activity(PLAYER) == KnockedDown
            })?;
        } [p] => [fell, p.reaction.recoil.kind => LandingLaunch];
    }

    automatic_down_recovery_uses_actor_state_without_a_pose(b[PLAYER] = recovery_battle(Auto)) {
        {
            b.enter_knockdown(PLAYER, &mut vec![]);
            b.actors[PLAYER].reaction.recoil.kind = RecoilKind::Down;
        }
        Tick [p] => [b.activity(PLAYER) => Jumping, p.reaction.recoil.kind => Normal];
    }

    automatic_breakfall_waits_for_descent_and_survives_hit_stop(b[PLAYER] = recovery_battle(Auto)) {
        {
            hit_recoil(b, 0, true);
            let p = &mut b.actors[PLAYER];
            p.position[1] = 100.;
            p.movement.vertical = 2.;
            p.hp = p.equipment.max_hp;
        }
        Tick => [b.activity(PLAYER) => Hurt];
        {
            b.actors[PLAYER].movement.vertical = 0.;
            b.actors[PLAYER].hit_stop = 3;
        }
        Tick => [b.activity(PLAYER) => Hurt];
        { b.until_activity(PLAYER, Jumping, 4)?; } [p] => [p.reaction.recoil.kind => Normal];
    }

    settled_launch_survives_equipment_reload_but_is_rejected_as_initial_state(
        b[PLAYER] = recovery_battle(Manual)
    ) {
        {
            b.actors[PLAYER].reaction.recoil.kind = SettledLaunch;
            let replacement = b.actors[PLAYER].clone();
            crate::tests::equip(b, PLAYER, replacement)?;
        } [p] => [
            p.reaction.recoil.kind => SettledLaunch,
            PreparedBattle::new(vec![(p.clone(), Default::default())], Default::default(), 1).is_err(),
        ];
    }
}

#[test]
fn launch_impact_preserves_landed_bit_for_contact_getup_and_is_once_only() -> Result<()> {
    let mut impact_update = None;
    for replay_guard in [false, true] {
        let mut battle = recovery_battle(Manual);
        battle.actors[0].reaction.stagger.duration = 2;
        let mut model = crate::tests::model_definition(11, (0..=6).map(|clip| (clip, 3.)));
        model.idle_motions[0] = Some(0);
        model.reactions = crate::ReactionMotions {
            hurt: [Some(1); 2],
            down: Some(2),
            get_up: Some(3),
            rising: Some(4),
            rising_blend: 4,
            falling: Some(5),
            falling_blend: 16,
            breakfall: Some(6),
            ..Default::default()
        };
        set_model(&mut battle, model);

        hit_recoil(&mut battle, 0, true);
        let hp = battle.actors[0].hp;
        let nominal = battle.runtime[0].recovery.last_hit_damage;
        let impact = (i64::from(nominal) * 25 / 100) as i32;
        let mut getup = false;
        let mut down_finished = false;
        let mut impacts = 0;
        for update in 0..150 {
            let request_guard = replay_guard && impact_update == Some(update);
            let sample = if request_guard {
                guard(true)
            } else {
                BattleInput::default()
            };
            let frame = battle.model_step(sample, true)?;
            let pose = battle.motion(PLAYER);
            down_finished |= pose.clip == 2 && pose.finished;
            if frame.cues.contains(&Cue::KnockdownImpact { actor: PLAYER }) {
                impacts += 1;
                assert_eq!(
                    (pose.clip, pose.frame),
                    (2, 0.),
                    "impact follows the down transition, before playback advances"
                );
                assert!(!battle.models().unwrap().motion_blending(PLAYER));
                if replay_guard {
                    assert!(request_guard);
                } else {
                    impact_update = Some(update);
                }
            }
            assert!(
                !frame.has_cue(|cue| matches!(cue, Cue::Breakfall { .. })),
                "impact closes the breakfall window before Guard is consumed"
            );
            let kind = battle.actors[0].reaction.recoil.kind;
            if kind == SettledLaunch {
                assert_eq!(battle.actors[0].hp, hp - impact);
                assert_eq!(battle.runtime[0].recovery.last_hit_damage, impact);
            }
            if battle.activity(PLAYER) == Activity::GettingUp {
                getup = true;
                assert!(down_finished, "get-up waits for the down pose to finish");
                assert_eq!(kind, SettledLaunch);
            }
            if impacts > 0 && battle.activity(PLAYER) == Activity::Idle {
                break;
            }
        }
        observe!(getup, impacts => 1);
        let protection = battle.actors[0].reaction.protection;
        let remaining = protection.remaining;
        observe!(remaining > 0, protection.mode => crate::ProtectionMode::Recovery);
        let budget = (
            battle.runtime[0].recovery.last_hit_damage,
            battle.runtime[0].recovery.last_hit_recovery,
        );
        let assert_settled = |battle: &Battle| {
            let actor = &battle.actors[0];
            let recovery = &battle.runtime[0].recovery;
            observe!(
                battle.activity(PLAYER) => Activity::Idle,
                actor.reaction.recoil.kind => SettledLaunch,
                actor.hp => hp - impact,
                (recovery.last_hit_damage, recovery.last_hit_recovery) => budget,
            );
        };
        assert_settled(&battle);
        for expected in (0..remaining).rev() {
            battle.idle().unwrap();
            assert_eq!(battle.actors[0].reaction.protection.remaining, expected);
            assert_settled(&battle);
        }
        assert_eq!(battle.actors[0].reaction.protection, Default::default());
        hit_recoil(&mut battle, 0, false);
        assert_eq!(battle.actors[0].reaction.recoil.kind, RecoilKind::Down);
    }
    Ok(())
}
