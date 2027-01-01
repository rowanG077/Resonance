use super::*;
use resonance_content::diagnostics::Diagnostics;

#[test]
fn tolerant_projectile_failure_retires_only_that_projectile() -> Result<()> {
    let mut battle = overflowing_contact()?;
    let diagnostics = Diagnostics::new(false);
    battle.set_diagnostics(diagnostics.clone());
    let frame = battle.idle()?;
    assert_eq!(frame.projectiles.len(), 1);
    assert_eq!(frame.projectiles[0].id, ProjectileId(2));
    assert_eq!(frame.projectiles[0].age, 1);
    assert!(frame.cues.contains(&Cue::ProjectileExpired {
        projectile: ProjectileId(1)
    }));
    assert_eq!(diagnostics.entries().len(), 1);
    assert!(battle.is_diagnostic());
    battle.idle()?;
    Ok(())
}
