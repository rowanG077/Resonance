use super::*;

#[test]
fn casting_payment_release_and_recovery_are_independent_of_artwork() -> Result<()> {
    let mut prepared = prepared_cast(Manual, 3, CASTER_TP);
    let cast = casting_definition(&mut prepared);
    cast.recovery = 6;
    let mut battle = prepared.trained(CASTER, &[66], &[(66, 49)])?.finish()?;
    battle.play(BEGIN)?;
    let mut releases = 0;
    let mut projectiles = 0;
    battle.visit([Wait(48)], |_, frame| {
        let count = frame.release_count();
        if count > 0 {
            assert_eq!(frame.actors[CASTER].activity, Recovering);
        }
        releases += count;
        projectiles += count_cues!(frame.cues, Cue::ProjectileStarted { .. });
    })?;
    assert_eq!((releases, projectiles), (1, 3));
    assert_eq!(battle.spell_account(), (40, 50));
    assert_eq!(battle.activity(CASTER), Idle);
    assert!(!battle.is_diagnostic());
    Ok(())
}
