//! Escape voice bindings for every playable character.
use super::*;
use battle::model::ModelSource;
use resonance_content::battle_profile;

#[test]
#[ignore = "requires current party profiles and escape voices; CPU only"]
fn all_party_escape_voices_are_prepared() -> Result<()> {
    let fixture = ColdEncounter::load()?;
    let mut party = Party::new(&fixture.session, Default::default())?;
    for member in &mut party.members {
        member.training.ex_skills = Default::default();
        member.training.compound_ex_skills.clear();
        member.training.recent_compound_ex_skills.clear();
    }
    let owners = source::formation_keys(&fixture.session, &[1, 2, 3, 4, 5, 6, 7, 8, 9])?;

    let profiles: battle_profile::Table = resonance_content::battle_rules::party(&fixture.files)?;
    let prepared = stage([actor()])?;
    let actor_id = prepared.actor_ids().next().unwrap();
    let resolve = |sound| Ok(Some(sound));
    let resolver = battle::voice::Resolver::new(&fixture.files, &profiles, [])?;
    let prepare = |party: &Party, owner, allowed, level| {
        battle::escape::prepare(
            &resolver,
            std::iter::once((actor_id, &ModelSource::Party(owner))),
            party,
            &fixture.session.rules,
            allowed,
            level,
            resolve,
        )
    };
    for owner in &owners {
        for allowed in [false, true] {
            let definition = prepare(&party, owner.clone(), allowed, -8)?;
            assert_eq!(definition.allowed, allowed);
            assert_eq!(definition.level_difference, -8);
            assert_eq!(definition.actors.len(), 1);
            let binding = &definition.actors[0];
            assert_eq!(binding.actor, actor_id);
            let voices = profiles.member(owner)?.profile.voices.as_ref().unwrap();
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
    assert!(!fixture.files.diagnostics().has_errors());
    let kratos = &owners[8];
    for bad_level in [-9, 9] {
        assert!(
            prepare(&party, kratos.clone(), true, bad_level).is_err(),
            "level {bad_level}"
        );
    }
    let index = party.member_index(kratos).map_err(anyhow::Error::msg)?;
    party.members[index].training.ex_skills[0] = Some(native_key(&fixture.files, 6)?);
    assert!(prepare(&party, kratos.clone(), true, 0).is_ok());
    Ok(())
}
