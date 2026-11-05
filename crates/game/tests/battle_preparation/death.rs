use super::*;
use resonance_battle::ResourceId;

#[test]
fn death_feedback_uses_affinity_and_configured_pairs() -> Result<()> {
    use battle::{model::ModelSource, voice::Sound};
    use resonance_content::battle_voice;
    let (files, mut table) = voice::snapshot(true)?;
    for (id, lines, gain) in [(1, [531, 532], 15), (2, [50, 51], 11), (3, [571, 572], 12)] {
        let member = table.members.get_mut(&voice::character(id)).unwrap();
        member.profile = profile::profile();
        member.profile.voices = Some(battle_voice::Voices {
            ally_defeated: lines.map(|line| Some(voice::sound(line))),
            ..Default::default()
        });
        member.profile.overlimit_gain = gain;
    }
    table.common.death_voice_pairs = [[1, 2], [1, 3], [2, 3]]
        .map(|ids| ids.map(voice::character))
        .into();
    table.common.affinity_voice = Some(resonance_content::battle_rules::AffinityVoice {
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
    let feedback = battle::death::feedback(&resolver, &actors, &party, ResourceId(3), resolve)?;
    assert_eq!(
        (feedback.appearance.resource, feedback.appearance.member),
        (ResourceId(3), 14)
    );
    assert_eq!(feedback.sound, resolve(Sound::Cue(73))?);
    let expected = [(0, 1, [50, 51]), (1, 0, [531, 532]), (1, 2, [571, 572])];
    assert_eq!(feedback.allies.len(), expected.len());
    for (row, (victim, recipient, [first, second])) in feedback.allies.iter().zip(expected) {
        assert_eq!(
            (row.victim.index(), row.recipient.index()),
            (victim, recipient)
        );
        let voices = [
            Some(voice::selected(&files, first)?),
            Some(voice::selected(&files, second)?),
        ];
        assert_eq!(row.voices, voices, "victim {victim}, recipient {recipient}");
    }
    let raine = party
        .member_index(&voice::character(4))
        .map_err(anyhow::Error::msg)?;
    party.members[raine].affinity = 100; // Absent Raine outranks every combat participant.
    let absent = battle::death::feedback(&resolver, &actors, &party, ResourceId(3), resolve)?;
    assert_eq!(
        absent
            .allies
            .iter()
            .map(|r| (r.victim.index(), r.recipient.index()))
            .collect::<Vec<_>>(),
        [(1, 2)]
    );
    Ok(())
}
