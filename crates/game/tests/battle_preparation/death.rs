use super::*;
use resonance_battle::ResourceId;

#[test]
fn death_feedback_uses_affinity_and_configured_pairs() -> Result<()> {
    use battle::{model::ModelSource, voice::Sound};
    use resonance_content::battle_voice;
    let (files, mut table) = voice::snapshot(true)?;
    for (index, id) in [1, 2, 3].into_iter().enumerate() {
        let record = &mut table
            .members
            .get_mut(&voice::character(id))
            .unwrap()
            .profile;
        *record = profile::profile();
        record.voices = Some(battle_voice::Voices {
            ally_defeated: match index {
                0 => [Some(voice::sound(531)), Some(voice::sound(532))],
                1 => [Some(voice::sound(50)), Some(voice::sound(51))],
                _ => [Some(voice::sound(571)), Some(voice::sound(572))],
            },
            ..Default::default()
        });
        record.overlimit_gain = [15, 11, 12][index];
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
    let selected: Vec<_> = feedback
        .allies
        .iter()
        .map(|r| (r.victim.index(), r.recipient.index(), r.voices))
        .collect();
    assert_eq!(
        selected,
        vec![
            (
                0,
                1,
                [
                    Some(voice::selected(&files, 50)?),
                    Some(voice::selected(&files, 51)?)
                ]
            ),
            (
                1,
                0,
                [
                    Some(voice::selected(&files, 531)?),
                    Some(voice::selected(&files, 532)?)
                ]
            ),
            (
                1,
                2,
                [
                    Some(voice::selected(&files, 571)?),
                    Some(voice::selected(&files, 572)?)
                ]
            ),
        ]
    );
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
