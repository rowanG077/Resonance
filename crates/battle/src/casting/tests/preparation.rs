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
    for _ in 0..48 {
        let frame = battle.idle()?;
        for cue in &frame.cues {
            if matches!(cue, Cue::Released { .. }) {
                releases += 1;
                assert_eq!(frame.actors[0].activity, Recovering);
            }
            projectiles += usize::from(matches!(cue, Cue::ProjectileStarted { .. }));
        }
    }
    assert_eq!((releases, projectiles), (1, 3));
    assert_cast_use(&battle, 40, 50);
    assert_eq!(battle.activity(CASTER), Idle);
    assert!(!battle.is_diagnostic());
    Ok(())
}
