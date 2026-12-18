use super::*;
use resonance_battle::{ActorId, Cue, Effects};
use resonance_content::diagnostics::Diagnostics;
use resonance_events::{
    battle::DefeatPolicy,
    party::{Party, Poison},
};

#[test]
#[ignore = "requires current opening encounter and poison effect publications; no devices"]
fn saved_poison_emits_scene_feedback_that_expires() -> Result<()> {
    let (retained, data, menus) = super::installed_session()?;
    let mut party = Party::new(&data, Default::default())?;
    party.formation = [1, 2, 3]
        .map(|id| native_key::<resonance_content::characters::Entry>(&retained, id))
        .into_iter()
        .collect::<Result<_>>()?;
    let index = party
        .member_index(&party.formation[0])
        .map_err(anyhow::Error::msg)?;
    party.members[index].ailments.poison = Poison::Mild;
    party.settings.battle_controls = [0; 4];
    let (_, prepared) = prepare_encounter(
        &retained,
        &menus,
        &data,
        &party,
        opening_setup(&retained, 1, DefeatPolicy::GameOver)?,
        opening_options(&retained, 17)?,
    )?;

    let diagnostics = Diagnostics::new(true);
    let mut effects = Effects::new(
        prepared.effect_banks,
        Some(prepared.poison_effect),
        1,
        diagnostics.clone(),
    )?
    .with_head_anchors(prepared.head_anchors);
    let mut battle = prepared.core;
    let owner = ActorId::from_index(0)?;
    let pulse = Cue::PoisonPulse { actor: owner };
    let mut pulsed = false;
    let mut emitted = false;
    for _ in 0..1200 {
        let mut frame = battle.step(BattleInput::default())?;
        let clock = frame.clock;
        battle.advance_models(&mut frame, clock, true)?;
        effects.advance(&frame, false)?;
        pulsed |= frame.cues.contains(&pulse);
        if pulsed {
            let actor = &frame.actors[0];
            emitted = effects.frames().iter().any(|particle| {
                particle.owner == owner
                    && particle.resource == prepared.poison_effect.resource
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
