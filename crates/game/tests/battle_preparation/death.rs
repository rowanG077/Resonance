use super::*;
use resonance_battle::ResourceId;

#[test]
fn death_feedback_uses_affinity_and_configured_pairs() -> Result<()> {
    use battle::{model::ModelSource, voice::Sound};
    use resonance_content::battle_voice;
    let (files, mut table) = voice::snapshot(true)?;
    for (id, lines, gain) in [(1, [531, 532], 15), (2, [50, 51], 11), (3, [571, 572], 12)] {
        let member =
            std::sync::Arc::make_mut(table.members.get_mut(&voice::character(id)).unwrap());
        member.profile = profile::profile();
        member.profile.voices = Some(battle_voice::Voices {
            ally_defeated: lines.map(|line| Some(voice::sound(line))),
            ..Default::default()
        });
        member.profile.overlimit_gain = gain;
    }
    std::sync::Arc::make_mut(&mut table.common).death_voice_pairs = [[1, 2], [1, 3], [2, 3]]
        .map(|ids| ids.map(voice::character))
        .into();
    std::sync::Arc::make_mut(&mut table.common).affinity_voice =
        Some(resonance_content::battle_rules::AffinityVoice {
            center: voice::character(1),
            among: (2..=9).map(voice::character).collect(),
        });
    let data = resonance_content::session::SessionData::load(&files)?;
    let mut party = resonance_events::party::Party::new(&data, Default::default())?;
    for member in &mut party.members {
        member.affinity = 0;
    }
    let actors = [
        ModelSource::Party(voice::character(1)),
        ModelSource::Party(voice::character(2)),
        ModelSource::Party(voice::character(3)),
        ModelSource::Enemy(36),
    ];
    let resolve = |sound| Ok(Some(sound));
    let enemy_profile = profile::profile();
    let resolver = battle::voice::Resolver::new(&files, &table, [(36, &enemy_profile)])?;
    let mut feedback = battle::feedback::Feedback {
        actors: vec![Default::default(); actors.len()],
        common: Some(ResourceId(3)),
        ..Default::default()
    };
    feedback.prepare_defeat(&resolver, &actors, &party, resolve)?;
    let appearance = feedback
        .effect(symphonia_constants::CommonEffect::Defeat)
        .unwrap();
    let pairs = |feedback: &battle::feedback::Feedback| {
        feedback
            .actors
            .iter()
            .enumerate()
            .flat_map(|(victim, profile)| {
                profile
                    .mourners
                    .iter()
                    .map(move |recipient| (victim, recipient.index()))
            })
            .collect::<Vec<_>>()
    };
    observe!("death feedback";
        (appearance.resource, appearance.member) => (ResourceId(3), 14);
        feedback.defeat_sound => resolve(Sound::Cue(73))?;
        pairs(&feedback) => [(0,1),(1,0),(1,2)];
    );
    for (recipient, [first, second]) in [(1, [50, 51]), (0, [531, 532]), (2, [571, 572])] {
        let voices = [
            Some(voice::selected(&files, first)?),
            Some(voice::selected(&files, second)?),
        ];
        assert_eq!(
            feedback.actors[recipient].ally_defeated, voices,
            "recipient {recipient}"
        );
    }
    let raine = party
        .member_index(&voice::character(4))
        .map_err(anyhow::Error::msg)?;
    party.members[raine].affinity = 100; // Absent Raine outranks every combat participant.
    feedback.prepare_defeat(&resolver, &actors, &party, resolve)?;
    assert_eq!(pairs(&feedback), [(1, 2)]);
    Ok(())
}
