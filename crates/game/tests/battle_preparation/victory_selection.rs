use super::*;
use resonance_battle::{ActorAvailability, ActorSet, BattleResult, Cue};
use resonance_content::{arte, diagnostics::Diagnostics};
use resonance_events::{battle::DefeatPolicy, party::Party};
use resonance_game::battle::{
    encounter::PrepareOptions,
    lifecycle::{self, victory_selection},
    party::Character,
    results,
};

struct Display;
impl results::Presentation for Display {
    fn request(
        &mut self,
        _: lifecycle::Request,
        _: Option<&results::Results>,
        _: &Battle,
    ) -> Result<()> {
        Ok(())
    }
}

#[test]
#[ignore = "requires prepared battle and audio assets; no devices"]
fn fallen_companion_results_place_speak_and_preserve_party_state() -> Result<()> {
    let (retained, data, menus) = super::installed_session()?;
    let data = Arc::new(data);
    let catalogue: Arc<arte::Catalogue> = Arc::new(arte::Catalogue::load(&retained)?);
    let mut party = Party::new(&data, Default::default())?;
    let raine_key =
        native_key::<resonance_content::characters::Entry>(&retained, Character::Raine as u32)?;
    party.formation = vec![
        raine_key.clone(),
        native_key::<resonance_content::characters::Entry>(&retained, Character::Sheena as u32)?,
    ];
    party.field_leader = Some(raine_key.clone());
    party.settings.battle_controls = [2; 4];
    for member in &mut party.members {
        member.disabled_techniques = member.techniques.clone();
    }
    let raine = party
        .members
        .iter()
        .position(|member| member.character == raine_key)
        .context("missing Raine")?;
    party.members[raine].hp = 0;
    party.validate(&data)?;
    let (_assets, prepared) = prepare_encounter(
        &retained,
        &menus,
        &data,
        &party,
        opening_setup(&retained, 1, DefeatPolicy::GameOver)?,
        PrepareOptions {
            victory_story_flags: [true, true],
            ..opening_options(&retained, 4)?
        },
    )?;

    let group = victory_selection::VictoryGroupId(2); // Raine's fallen-companion dialogue.
    let expected = prepared
        .results
        .groups
        .iter()
        .find(|row| row.id == group)
        .unwrap();
    let expected_actor = prepared
        .results
        .actors
        .iter()
        .find(|(_, character)| *character == expected.leader)
        .unwrap()
        .0;
    let expected_voice = expected.voice;
    let mut actors = prepared.core.actors().to_vec();
    for actor in &mut actors {
        if actor.side == Side::Enemy {
            actor.hp = 0;
        }
    }
    let mut live = resonance_battle::PreparedBattle::new(
        (actors)
            .into_iter()
            .map(|actor| (actor, Default::default()))
            .collect(),
        Default::default(),
        1,
    )?
    .finish()?;
    let diagnostics = Diagnostics::new(true);
    live.set_diagnostics(diagnostics.clone());
    assert_eq!(live.recognize_result(), Some(BattleResult::Victory));
    let mut candidate = results::Candidate::new(
        prepared.results.clone(),
        live.actors(),
        party.clone(),
        Default::default(),
        data.clone(),
        menus.clone(),
        catalogue.clone(),
    )?;
    let context = candidate.victory_context(&live)?;
    assert!(
        context
            .party
            .iter()
            .any(|member| member.character == raine_key && member.dead)
    );
    let mut draws = [0, 1].into_iter();
    let selection = victory_selection::select(&context, || draws.next().unwrap());
    assert_eq!(selection, victory_selection::Selection::Group(group));
    candidate.select_victory(&live, selection)?;
    assert_eq!(candidate.selection().unwrap().actor, expected_actor);
    assert_eq!(
        live.actors()[expected_actor.index()].availability,
        ActorAvailability::Dead
    );
    let mut speaker_busy = ActorSet::default();
    speaker_busy.insert(expected_actor);
    // Seed 3 selects Raine's exchange with Sheena in this formation.
    for (heard_before, voiceover, volume, busy, wait_for_voice) in [
        (false, true, 100, Some(speaker_busy), true),
        (true, true, 100, Some(speaker_busy), false),
        (false, false, 100, Some(speaker_busy), false),
        (false, true, 0, Some(speaker_busy), false),
        (false, true, 100, None, false),
    ] {
        let diagnostics = Diagnostics::new(true);
        let mut live = live.clone();
        live.set_diagnostics(diagnostics.clone());
        let mut party = party.clone();
        if heard_before {
            party.battles.victory_groups |= 1 << group.0;
        }
        party.settings.preferences.battle_voiceover = voiceover;
        party.settings.preferences.volumes.battle_voice = volume;
        let mut candidate = results::Candidate::new(
            prepared.results.clone(),
            live.actors(),
            party,
            resonance_events::GameplayRandom::new(3),
            data.clone(),
            menus.clone(),
            catalogue.clone(),
        )?;
        let mut lifecycle = lifecycle::Lifecycle::new(None);
        let mut outcome = None;
        const FIRST_CONFIRM: u16 = 167;
        let expected_confirm = FIRST_CONFIRM + u16::from(wait_for_voice);
        for visit in 0..400 {
            // Release the channel one visit after the first eligible confirmation.
            let input = lifecycle::Input {
                battle: BattleInput {
                    voice_busy: if visit <= FIRST_CONFIRM {
                        busy
                    } else {
                        Some(ActorSet::default())
                    },
                    ..Default::default()
                },
                confirm: true,
                ..Default::default()
            };
            let frame = lifecycle.step(&mut live, input, &mut candidate, &mut Display)?;
            if visit == 86 {
                assert!(frame.cues.iter().any(|cue| {
                    matches!(cue, Cue::Voice { actor, sound, .. }
                        if *actor == expected_actor && *sound == expected_voice)
                }));
                assert_eq!(candidate.selection().unwrap().group, Some(group));
                assert_eq!(live.actors()[0].position, [70., 0., 0.]);
                assert_eq!(live.actors()[1].position, [-70., 0., 0.]);
                let speaker = &live.actors()[expected_actor.index()];
                assert_eq!(
                    (speaker.hp, speaker.availability),
                    (0, ActorAvailability::Active)
                );
            }
            if let Some(pending) = candidate.pending_results() {
                assert_eq!(pending.accepted, visit >= expected_confirm, "visit {visit}");
            }
            if frame.outcome.is_some() {
                outcome = frame.outcome;
                break;
            }
        }
        let completed = candidate.finish(&live, &outcome.context("missing victory outcome")?)?;
        assert_eq!(completed.result, BattleResult::Victory);
        assert_ne!(completed.party.battles.victory_groups & (1 << group.0), 0);
        assert_eq!(completed.party.members[raine].hp, 0);
        assert!(!diagnostics.has_errors());
    }
    Ok(())
}
