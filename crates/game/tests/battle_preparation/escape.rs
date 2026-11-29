//! Escape voice bindings for every playable character.
use super::*;
use battle::model::ModelSource;
use resonance_content::battle_profile;
use resonance_events::party::Party;

#[test]
#[ignore = "requires current party profiles and escape voices; CPU only"]
fn all_party_escape_voices_are_prepared() -> Result<()> {
    let (files, data, menus) = super::installed_session()?;
    let mut party = Party::new(&data, Default::default())?;
    for member in &mut party.members {
        member.ex_skills = Default::default();
        member.compound_ex_skills.clear();
        member.recent_compound_ex_skills.clear();
    }
    let owners = native_members(&files, &[1, 2, 3, 4, 5, 6, 7, 8, 9])?;
    let sources: Vec<_> = owners.iter().cloned().map(ModelSource::Party).collect();

    let profiles: battle_profile::Table = resonance_content::battle_rules::party(&files)?;
    let prepared = resonance_battle::PreparedBattle::new(
        vec![(actor(), Default::default())],
        Default::default(),
        1,
    )?;
    let actor_id = prepared.actor_ids().next().unwrap();
    let resolve = |sound| Ok(Some(sound));
    let resolver = battle::voice::Resolver::new(&files, &profiles, [])?;
    for (index, source) in sources.iter().cloned().enumerate() {
        let roster = [(actor_id, source)];
        for allowed in [false, true] {
            let definition = battle::escape::prepare(
                &resolver,
                roster.iter().cloned(),
                &party,
                &menus,
                allowed,
                -8,
                resolve,
            )?;
            assert_eq!(definition.allowed, allowed);
            assert_eq!(definition.level_difference, -8);
            assert_eq!(definition.actors.len(), 1);
            let binding = &definition.actors[0];
            assert_eq!(binding.actor, actor_id);
            let voices = profiles
                .member(&owners[index])?
                .profile
                .voices
                .as_ref()
                .unwrap();
            for (sound, binding) in [
                (voices.escape_request.as_ref(), binding.request),
                (voices.escape_success.as_ref(), binding.success),
                (voices.escape_cancel.as_ref(), binding.cancel),
            ] {
                assert_eq!(
                    binding,
                    Some(resolver.sound(
                        sound.context("missing Escape voice")?,
                        resonance_content::sound::Role::ActionVoice
                    )?)
                );
            }
        }
    }
    assert!(!files.diagnostics().has_errors());
    let roster = [(
        actor_id,
        ModelSource::Party(native_key::<resonance_content::characters::Entry>(
            &files, 9,
        )?),
    )];
    for bad_level in [-9, 9] {
        assert!(
            battle::escape::prepare(
                &resolver,
                roster.iter().cloned(),
                &party,
                &menus,
                true,
                bad_level,
                resolve
            )
            .is_err()
        );
    }
    let kratos = party.member_index(&owners[8]).map_err(anyhow::Error::msg)?;
    party.members[kratos].ex_skills[0] = Some(native_key::<resonance_content::ex_skills::Skill>(
        &files, 6,
    )?);
    assert!(
        battle::escape::prepare(
            &resolver,
            roster.iter().cloned(),
            &party,
            &menus,
            true,
            0,
            resolve
        )
        .is_ok()
    );
    Ok(())
}
