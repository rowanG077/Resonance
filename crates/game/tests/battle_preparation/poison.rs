use super::*;
use resonance_battle::{ActorId, Cue, Effects};
use resonance_content::diagnostics::Diagnostics;
use resonance_events::party::Poison;

#[test]
#[ignore = "requires current opening encounter and poison effect publications; no devices"]
fn saved_poison_emits_scene_feedback_that_expires() -> Result<()> {
    let fixture = ColdEncounter::load()?;
    let mut party = fixture.party(&[1, 2, 3])?;
    let index = formation_index(&party, 0)?;
    party.members[index].ailments.poison = Poison::Mild;
    party.settings.battle_controls = [0; 4];
    let options = opening_options(&fixture.files, 17)?;
    let (_, prepared) = fixture.prepare_with(&party, 1, DefeatPolicy::GameOver, options)?;

    let diagnostics = Diagnostics::new(true);
    let poison = prepared
        .feedback
        .effect(symphonia_constants::CommonEffect::Poison)
        .context("missing poison effect")?;
    let mut effects = Effects::new(
        prepared.programs.banks,
        Some(poison),
        1,
        diagnostics.clone(),
    )?
    .with_head_anchors(prepared.programs.head_anchors);
    let mut battle = prepared.core;
    let owner = ActorId::from_index(0)?;
    let mut pulsed = false;
    let mut emitted = false;
    for _ in 0..1200 {
        let frame = step_and_animate(&mut battle, BattleInput::default(), true)?;
        effects.advance(&frame, false)?;
        pulsed |= frame
            .cues
            .iter()
            .any(|cue| matches!(cue,Cue::PoisonPulse{actor,..} if *actor == owner));
        if pulsed {
            let actor = &frame.actors[0];
            emitted = effects.frames().iter().any(|particle| {
                particle.owner == owner
                    && particle.resource == poison.resource
                    && particle.origin[1] > actor.position[1]
            });
            if emitted {
                break;
            }
        }
    }
    assert!(
        pulsed && emitted,
        "saved poison did not produce visible feedback"
    );
    let mut frame = battle.snapshot();
    let clock = frame.clock;
    battle.advance_models(&mut frame, clock, false)?;
    for _ in 0..120 {
        effects.advance(&frame, false)?;
    }
    assert!(effects.frames().is_empty(), "poison puff did not expire");
    assert!(!diagnostics.has_errors());
    Ok(())
}
