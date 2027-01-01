use super::*;
use battle::party::Character;
use resonance_battle::{ActorAvailability, BattleResult};

#[test]
#[ignore = "requires current party models and victory packages; no devices"]
fn every_character_can_play_a_prepared_celebration() -> Result<()> {
    let fixture = ColdEncounter::from_library(&common::try_library()?)?;
    for character in Character::ALL {
        let mut party = fixture.party_without_skills(&[character as u8], [0; 4])?;
        let owner = party.formation[0].clone();
        let index = formation_index(&party, 0)?;
        party.members[index].costume = owned_key(&fixture.files, &owner, 0)?;
        // The actual entrance has already bound the outfit's motions and posture.
        let prepared = fixture
            .capture(&party, 2)?
            .prepare(fixture.options()?, |cue| Ok(Some(cue)))?;
        let member = &prepared.core.actors()[0];
        let model = model_for(&prepared.core, 0)?;
        let performances = &prepared.results.performances;
        assert_eq!(performances.len(), 5);
        for selected in performances {
            let timeline = selected
                .timeline
                .as_ref()
                .context("missing victory timeline")?;
            let mut enemy = actor();
            enemy.side = Side::Enemy;
            enemy.hp = 0;
            enemy.availability = ActorAvailability::Dead;
            let staged = stage([member.clone(), enemy])?;
            let actor = staged.actor_ids().next().unwrap();
            let mut live = staged.finish()?;
            let mut models = resonance_battle::Models::new(
                live.actors(),
                vec![Some(model.clone()), None],
                resonance_content::diagnostics::Diagnostics::new(true),
            )?;
            assert_eq!(live.recognize_result(), Some(BattleResult::Victory));
            live.retire_combat()?;
            battle::victory::construct_result_actors(
                &mut live,
                actor,
                &[(actor, owner.clone())],
                &prepared.results.postures,
                battle::lifecycle::victory_selection::ColetteState::Normal,
            )?;
            let mut playing = battle::victory::Playing::start(&mut live, actor, selected)?;
            let mut opening = live.publish(Vec::new());
            models.advance(&mut opening, resonance_battle::BattleClock::Running, false)?;
            let elapsed = timeline.last().context("empty victory timeline")?.0 + 30;
            for _ in 0..elapsed {
                playing.advance(&mut live)?;
                let mut frame = live.step(BattleInput::default())?;
                models.advance(&mut frame, resonance_battle::BattleClock::Running, false)?;
            }
            let pose = models
                .main_motion_observation(actor)
                .context("missing celebration pose")?;
            let idle = matches!(
                timeline.last().unwrap().1,
                resonance_content::battle_victory::Event::Idle { .. }
            );
            assert_eq!(pose.clip, if idle { 0 } else { selected.motion.clip });
            assert!(pose.frame.is_finite());
            assert!(!live.is_diagnostic());
        }
    }
    Ok(())
}
