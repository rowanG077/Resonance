use super::tests::{bind_models, defense, participants};
use super::*;
use crate::{
    ActorAvailability, RecoveryKind, Sound,
    conditions::{Condition, Conditions},
    tests::{
        assert_cue, cue_values, model_definition, prepare_actors,
        scenario::Step::{Pause, Tick},
    },
};

const CORE: ActorId = ActorId(1);
const REPAIR: ActorId = ActorId(6);
const ORBITS: [ActorId; 2] = [ActorId(7), ActorId(8)];

fn prepared() -> (PreparedBattle, DefenseSystemDefinition) {
    let mut participants = participants();
    for (index, actor) in participants.iter_mut().enumerate() {
        actor.equipment.stats.defense = 101;
        actor.position = [index as f32 * 100. - 500., 0., 0.];
    }
    let mut definition = defense();
    definition.core.position = [-400., 0., 0.];
    definition.repair_cycle.self_ticks = 4;
    definition.repair_cycle.repeat_ticks = 2;
    definition.repair_cycle.orbit_ticks = 3;
    definition.deployment.rate = 0.175;
    definition.deployment.blend = 4;
    for arm in &mut definition.parts.arms {
        arm.anchor.bone = 0;
    }
    (prepare_actors(participants, 19), definition)
}

fn battle() -> Result<Battle> {
    let (prepared, definition) = prepared();
    let mut battle = prepared.with_defense_system(definition)?.finish()?;
    bind_models(
        &mut battle,
        model_definition(7, [(0, 30.), (32, 60.)]),
        None,
    )?;
    Ok(battle)
}

fn recovered(cues: &[Cue]) -> Vec<(ActorId, i32)> {
    cue_values!(cues, Cue::Recovered { actor, kind: RecoveryKind::Hp, applied, .. }
        => (*actor, *applied))
    .collect()
}

impl Battle {
    fn destroy(&mut self, actors: &[ActorId]) {
        for &id in actors {
            self.actors[id].hp = 0;
            self.enter_death(id, &mut vec![]);
        }
    }

    fn repair_visit(&mut self) -> Vec<Cue> {
        let mut cues = vec![];
        self.advance_defense_system_on_clock(&mut cues, true);
        cues
    }

    /// The listed revivals occur on the final visit, with no earlier healing.
    #[track_caller]
    fn repairs(&mut self, ticks: u32, expected: &[(ActorId, i32)]) -> Vec<Cue> {
        for tick in 1..ticks {
            assert!(
                recovered(&self.repair_visit()).is_empty(),
                "early repair at {tick}"
            );
        }
        let cues = self.repair_visit();
        assert_eq!(recovered(&cues), expected, "repair on visit {ticks}");
        cues
    }
}

resonance_content::scenarios! {
    independent_orbit_progress_survives_self_repair_and_longer_repeated_delay(b = battle()?) {
        {
            let seed = b.random.state();
            b.destroy(&[ORBITS[0]]);
            b.repairs(1, &[]);
            b.destroy(&[ORBITS[1]]);
            b.repair_visit();
        } => [b.defense_system.orbit_ages => [2, 1]];
        {
            b.destroy(&[REPAIR]);
            for _ in 0..3 {
                b.repairs(1, &[]);
                assert_eq!(b.actors[CORE].equipment.stats.defense, 75);
                assert_eq!(b.defense_system.orbit_ages, [2, 1]);
            }
            let cues = b.repairs(1, &[(REPAIR, 100)]);
            let repair = &b.actors[REPAIR];
        } => [
            matches!(&cues[..2], [
                Cue::Sound { sound: Sound::Cue(104), priority: 2, .. },
                Cue::EffectNotice { actor: REPAIR, text, duration: 90 },
            ] if text == "Auto Repair"),
            repair.availability => ActorAvailability::Active, repair.reaction.protection.remaining => 120,
            // The core updates before the repair actor's revival in this visit.
            b.actors[CORE].equipment.stats.defense => 75,
        ];
        { let cues = b.repairs(1, &[(ORBITS[0], 75)]); } => [
            matches!(&cues[..2], [
                Cue::EffectNotice { actor: REPAIR, text, .. }, Cue::Sound { actor: ActorId(7), .. },
            ] if text == "Repair"),
            b.actors[CORE].equipment.stats.defense => 101,
        ];
        {
            b.repairs(1, &[(ORBITS[1], 75)]);
            b.destroy(&[REPAIR]);
            b.repairs(6, &[(REPAIR, 100)]);
        } => [b.defense_system.repeat_delay => 4, b.random.state() => seed];
    }
    authored_parameters_change_repair_health_delay_sound_text_and_defense(
        @owned (setup, mut d) = prepared()
    ) {
        {
            let cycle = &mut d.repair_cycle;
            cycle.self_ticks = 2;
            cycle.orbit_ticks = 1;
            cycle.self_percent = 25;
            cycle.orbit_percent = 40;
            cycle.defense_divisor = 3;
            cycle.defense_multiplier = 2;
            d.repair_sound = Sound::Cue(77);
            d.repair_sound_priority = 1;
            d.messages.automatic = "Changed repair".into();
            d.messages.duration = 12;
            let mut b = setup.with_defense_system(d)?.finish()?;
            b.destroy(&[REPAIR, ORBITS[0]]);
            b.repair_visit();
        } => [b.actors[CORE].equipment.stats.defense => 66];
        { let cues = b.repairs(1, &[(REPAIR, 25)]); } => [
            matches!(&cues[..2], [
                Cue::Sound { sound: Sound::Cue(77), priority: 1, .. },
                Cue::EffectNotice { text, duration: 12, .. },
            ] if text == "Changed repair"),
            recovered(&b.repair_visit()) => [(ORBITS[0], 40)],
        ];
    }
    unavailable_repair_divides_defense_before_multiplying_and_restores_initial_value(
        @owned (mut setup, d) = prepared(); (base, reduced) in [(101, 75), (102, 75), (103, 75), (104, 78)]
    ) {
        {
            setup.actors[CORE].equipment.stats.defense = base;
            let mut b = setup.with_defense_system(d)?.finish()?;
            b.destroy(&[REPAIR]);
            for _ in 0..2 {
                b.repair_visit();
                assert_eq!(b.actors[CORE].equipment.stats.defense, reduced);
            }
            b.enter_revival(REPAIR, &mut vec![]);
            b.actors[REPAIR].hp = 100;
            b.repair_visit();
        } => [b.actors[CORE].equipment.stats.defense => base];
    }
    repair_clocks_pause_with_the_world_and_owner_but_not_core_hit_stop(b = battle()?) {
        {
            b.destroy(&[ORBITS[0]]);
            for _ in 0..5 {
                b.advance_defense_system_on_clock(&mut vec![], false);
                assert!(recovered(&b.play(Pause)?.cues).is_empty());
            }
        } => [b.defense_system.orbit_ages => [0, 0]];
        {
            b.actors[REPAIR].time_stop = 2;
            b.repair_visit();
        } => [b.defense_system.orbit_ages => [0, 0]];
        {
            b.actors[REPAIR].time_stop = 0;
            b.actors[REPAIR].hit_stop = 8;
            b.actors[CORE].hit_stop = 8;
            b.repairs(2, &[]);
        } => [recovered(&b.repair_visit()) => [(ORBITS[0], 75)]];
    }
    outside_revival_retains_partial_progress_and_recovery_uses_native_caps(b = battle()?) {
        {
            let orbit = ORBITS[0];
            b.destroy(&[orbit]);
            b.repair_visit();
            b.enter_revival(orbit, &mut vec![]);
            b.actors[orbit].hp = 100;
            for _ in 0..4 {
                b.repair_visit();
            }
        } => [b.defense_system.orbit_ages => [1, 0]];
        {
            b.destroy(&[orbit]);
            b.actors[orbit].equipment.recovery.boost = true;
            b.actors[orbit].conditions = Conditions::from_intrinsic(Condition::Weak.into());
            b.repair_visit();
            let cues = b.repair_visit();
            assert_cue!(cues, Cue::Recovered {
                actor: ActorId(7), nominal: 90, applied: 50, floating: true, ..
            });
        } => [b.actors[orbit].hp => 50];
    }
}

#[test]
fn core_cleanup_preempts_due_repairs_and_cannot_restart_them() -> Result<()> {
    let mut b = battle()?;
    b.destroy(&[REPAIR, ORBITS[0]]);
    for _ in 0..3 {
        b.repair_visit();
    }
    b.destroy(&[CORE]);
    for _ in 0..20 {
        let cues = b.repairs(1, &[]);
        assert_cue!(not cues, Cue::Sound { .. } | Cue::EffectNotice { .. });
        assert!(
            b.actors[2..]
                .iter()
                .all(|actor| actor.hp == 0 && !actor.available())
        );
    }
    Ok(())
}

#[test]
fn ordinary_updates_replay_repair_and_core_cleanup_deterministically() -> Result<()> {
    let replay = || -> Result<Vec<crate::BattleFrame>> {
        let mut b = battle()?;
        let mut frames = Vec::new();
        for tick in 0..45 {
            match tick {
                0 => b.destroy(&[ORBITS[0]]),
                1 | 15 => b.destroy(&[REPAIR]),
                7 => b.destroy(&[ORBITS[1]]),
                35 => b.destroy(&[REPAIR, CORE]),
                _ => (),
            }
            let step = if (2..5).contains(&tick) { Pause } else { Tick };
            let frame = b.model_step(step, true)?;
            if tick >= 35 {
                assert!(
                    frame.actors[2..]
                        .iter()
                        .all(|a| a.hp == 0 && !a.available())
                );
                assert!(recovered(&frame.cues).is_empty());
            }
            frames.push(frame);
        }
        assert!(frames.iter().any(|f| !recovered(&f.cues).is_empty()));
        assert!(!b.is_diagnostic());
        Ok(frames)
    };
    assert_eq!(replay()?, replay()?);
    Ok(())
}

#[test]
fn prepared_roles_reject_duplicates_unbound_orbits_and_invalid_parameters() -> Result<()> {
    let changes: &[fn(&mut DefenseSystemDefinition)] = &[
        |d| d.parts.orbits[1] = d.parts.orbits[0],
        |d| d.parts.orbits[0] = d.repair.enemy,
        |d| d.parts.orbits[0] = d.parts.arms[0].actor,
        |d| d.parts.orbits[0] = ActorId(0),
        |d| d.parts.orbits.clear(),
        |d| {
            d.parts.components.pop();
        },
        |d| d.repair_cycle.defense_divisor = 0,
        |d| d.messages.deployment.clear(),
    ];
    for change in changes {
        let (prepared, mut definition) = prepared();
        change(&mut definition);
        assert!(prepared.with_defense_system(definition).is_err());
    }
    Ok(())
}
