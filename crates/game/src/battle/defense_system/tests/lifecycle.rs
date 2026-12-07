//! Repeated real contact deaths exercise prepared models and shared revival ownership.
use super::*;
use crate::battle::encounter::{Assets, PrepareOptions};
use crate::battle::fixtures::{Source, technique};
use resonance_battle::{
    ActionRequest, Activity, BattleClock, BattleFrame, BattleInput, BattlePhase, Cue,
};

pub(super) fn check_repeated_contact_deaths(
    assets: &Assets,
    source: &Source,
    options: impl Fn() -> Result<PrepareOptions>,
    roles: &DefenseSystemDefinition,
) -> Result<()> {
    let leader = ActorId::from_index(0)?;
    let id = technique(&source.session, 1)?;
    let prepare = || -> Result<_> {
        let mut selected = resonance_content::battle_audio::Selection::default();
        let mut battle = assets
            .prepare_fixture(
                options()?,
                |sound| {
                    assets
                        .audio
                        .collect(&mut selected, assets.files.diagnostics(), sound)
                },
                |actors| {
                    actors[leader.index()].0.equipment.max_tp = 999;
                    actors[leader.index()].0.tp = 999;
                    Ok(())
                },
            )?
            .core;
        battle.suppress_automatic_decisions();
        let fades_on_defeat = battle
            .models()
            .context("models missing")?
            .definition(roles.repair.enemy)
            .context("repair model missing")?
            .defeat_appearance
            == resonance_battle::DefeatAppearance::Fade;
        let attack = battle.record_technique_acquisition(leader, id)?;
        // Keep the original attack geometry and death flow, shortening only damage.
        battle.set_instant_kill(true);
        Ok((battle, attack, fades_on_defeat))
    };

    // Prepare twice and drive both replays independently. Matching every published
    // frame also checks the death and recovery timeline without retaining it.
    let (mut original, attack, fades_on_defeat) = prepare()?;
    let (mut replay, repeated_attack, repeated_fade) = prepare()?;
    assert_eq!(fades_on_defeat, repeated_fade);
    let mut running = false;
    let mut combat_ticks = 0;
    let mut paused = 0;
    let mut attacks = 0;
    let mut deaths = Vec::new();
    let mut revivals = Vec::new();
    let mut core_dead = None;
    let mut fully_faded = false;
    let mut retained_dead_body = false;
    let mut contacts = Vec::new();
    for index in 0..1800 {
        let pause = deaths.len() == 1 && revivals.is_empty() && paused < 5;
        paused += u32::from(pause);
        let next_attack = match attacks {
            0 => Some(roles.repair.enemy),
            1 | 2 if revivals.len() == attacks && combat_ticks > revivals[attacks - 1] + 140 => {
                Some(if attacks == 1 {
                    roles.repair.enemy
                } else {
                    roles.core.enemy
                })
            }
            _ => None,
        };
        let advance =
            |battle: &mut resonance_battle::Battle, attack| -> Result<(BattleFrame, bool)> {
                let request = if !pause
                    && battle.phase() == BattlePhase::Combat
                    && !battle.is_paused()
                    && running
                    && battle.activity(leader) == Activity::Idle
                    && let Some(target) = next_attack
                {
                    let position = battle.actors()[target].position;
                    battle.restore_fixture_placement(
                        leader,
                        [position[0] - 180., position[1], position[2]],
                        Some(90.),
                    )?;
                    battle.restore_fixture_target(leader, target)?;
                    Some(ActionRequest {
                        actor: leader,
                        target,
                        action: attack,
                    })
                } else {
                    None
                };
                let fired = request.is_some();
                let mut frame = battle.step(BattleInput {
                    paused: pause,
                    actions: request.into_iter().collect(),
                    ..Default::default()
                })?;
                let clock = frame.clock;
                battle.advance_models(&mut frame, clock, true)?;
                Ok((frame, fired))
            };
        let (frame, fired) = advance(&mut original, attack)?;
        let (copy, repeated) = advance(&mut replay, repeated_attack)?;
        assert!(
            fired == repeated && frame == copy,
            "prepared lifecycle replay diverged at frame {index}"
        );
        attacks += usize::from(fired);
        running = frame.combat_active && frame.clock == BattleClock::Running;
        combat_ticks += u32::from(running);
        let model = frame
            .models
            .iter()
            .find(|m| m.actor == roles.repair.enemy)
            .context("repair model missing")?;
        fully_faded |= !model.visible && model.tint[3] == 0;
        retained_dead_body |= frame.actors[roles.repair.enemy].availability
            == resonance_battle::ActorAvailability::Dead
            && model.visible
            && model.tint[3] != 0;
        for cue in &frame.cues {
            if matches!(cue, Cue::Hit { .. } | Cue::Rejected { .. }) {
                contacts.push((combat_ticks, cue.clone()));
            }
            match cue {
                Cue::Defeated { actor } if *actor == roles.repair.enemy => {
                    deaths.push(combat_ticks)
                }
                Cue::Defeated { actor } if *actor == roles.core.enemy => {
                    core_dead = Some(frame.update)
                }
                Cue::Recovered { actor, .. } if *actor == roles.repair.enemy => {
                    assert!(model.visible && model.tint[3] != 0 && model.depth_write);
                    revivals.push(combat_ticks);
                }
                _ => (),
            }
        }
        if core_dead.is_some_and(|update| frame.update > update) {
            assert!(roles.parts.components.iter().all(|id| {
                let actor = &frame.actors[id];
                actor.hp == 0 && !actor.available()
            }));
            assert!(
                !frame
                    .cues
                    .iter()
                    .any(|cue| matches!(cue, Cue::Recovered { .. }))
            );
        }
        if core_dead.is_some_and(|update| frame.update >= update + 90) {
            break;
        }
    }
    assert_eq!(
        attacks, 3,
        "contact lifecycle did not reach core defeat: deaths={deaths:?}, revivals={revivals:?}, contacts={contacts:?}"
    );
    assert_eq!(deaths.len(), 2, "both attacks must defeat the repair unit");
    assert_eq!(revivals.len(), 2, "both contact deaths must revive");
    assert_eq!(revivals[0] - deaths[0], 60);
    assert_eq!(revivals[1] - deaths[1], 80);
    assert!(
        core_dead.is_some(),
        "third attack must defeat the core: {contacts:?}"
    );
    if fades_on_defeat {
        assert!(
            fully_faded,
            "repair body must finish its declared death fade"
        );
    } else {
        assert!(
            retained_dead_body,
            "declared retained body must stay visible while dead"
        );
    }
    assert_eq!(paused, 5);
    assert!(!assets.files.diagnostics().has_errors());
    assert!(!original.is_diagnostic() && !replay.is_diagnostic());
    Ok(())
}
