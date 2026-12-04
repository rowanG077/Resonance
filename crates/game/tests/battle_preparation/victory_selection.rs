use super::*;
use resonance_battle::{ActorAvailability, BattleResult, Cue};
use resonance_content::{
    arte, diagnostics::Diagnostics, menu_data::MenuData, session::SessionData,
};
use resonance_events::{battle::DefeatPolicy, party::Party};
use resonance_game::battle::{
    encounter::PrepareOptions, lifecycle::victory_selection, party::Character, results,
};

/// Real result resources exercise selected group playback and persistence with
/// a knocked-out participant. Combat recognition has native lifecycle coverage.
#[test]
#[ignore = "requires prepared battle and audio assets; no devices"]
fn fallen_companion_results_place_speak_and_preserve_party_state() -> Result<()> {
    let root = common::asset_root();

    let retained = resonance_content::preparation::capture(
        &resonance_content::library::Library::open(&root, &[])?,
        &[],
        || false,
        resonance_content::diagnostics::Diagnostics::new(true),
    )?;
    let menus: Arc<MenuData> = Arc::new(resonance_content::menu_data::MenuData::load(&retained)?);
    let mut data: SessionData = resonance_content::session::SessionData::load(&retained)?;
    data.rules = Some(menus.clone());
    let data = Arc::new(data);
    let catalogue: Arc<arte::Catalogue> = Arc::new(arte::Catalogue::load(&retained)?);
    let mut party = Party::new(&data, Default::default())?;
    party.formation = vec![Character::Raine as u8, Character::Sheena as u8];
    party.field_leader = Character::Raine as u8;
    party.settings.battle_controls = [2; 4];
    for member in &mut party.members {
        member.disabled_techniques = member.techniques.clone();
    }
    let raine = usize::from(Character::Raine as u8 - 1);
    party.members[raine].hp = 0;
    party.validate(&data)?;
    let (_assets, prepared) = {
        let mut snapshot = (&retained)
            .library()
            .context("named library is required")?
            .snapshot();
        let catalogue = resonance_content::battle_audio::document::Catalogue::capture(
            &mut snapshot,
            &(|| false),
        )?;
        let inputs = resonance_game::battle::encounter::Assets::capture(
            &mut snapshot,
            &menus,
            &data,
            &party,
            opening_setup(1, DefeatPolicy::GameOver),
            (&retained).diagnostics().clone(),
            &(|| false),
        )?;
        let (assets, prepared, _) = inputs.prepare_named(
            &menus,
            PrepareOptions {
                victory_story_flags: [true, true],
                ..opening_options(4)
            },
            &catalogue,
        )?;
        Ok::<_, anyhow::Error>((assets, prepared))
    }?;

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
        .find(|&&(_, character)| character == expected.leader)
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
        prepared.results,
        live.actors(),
        party,
        Default::default(),
        data,
        menus,
        catalogue,
    )?;
    let context = candidate.victory_context(&live)?;
    assert!(
        context
            .party
            .iter()
            .any(|member| member.character == Character::Raine && member.dead)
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
    live.retire_combat()?;
    candidate.prepare_results(&mut live)?;
    assert_eq!(live.actors()[0].position, [70., 0., 0.]);
    assert_eq!(live.actors()[1].position, [-70., 0., 0.]);
    let leader = &live.actors()[expected_actor.index()];
    assert_eq!(leader.hp, 0);
    assert_eq!(leader.availability, ActorAvailability::Active);
    let mut spoken = false;
    for _ in 0..600 {
        let frame = live.step(BattleInput::default())?;
        for cue in frame.cues {
            if let Cue::Voice { actor, sound, .. } = cue {
                spoken |= actor == expected_actor && sound == expected_voice;
            }
        }
        if spoken {
            break;
        }
    }
    assert!(spoken);
    candidate.accept_victory()?;
    let outcome = live
        .finish_result()?
        .outcome
        .context("missing victory outcome")?;
    let result = candidate.finish(&live, &outcome)?;
    assert_ne!(result.party.battles.victory_groups & (1 << group.0), 0);
    assert_eq!(result.party.members[raine].hp, 0);
    assert!(!diagnostics.has_errors());
    Ok(())
}
