use super::*;

#[test]
#[ignore = "requires current Presea, projectile and encounter publications; CPU only"]
fn destruction_releases_four_rocks_and_finishes() -> Result<()> {
    let (mut battle, owner, files) = encounter(7, &[154], false)?;
    let action = battle
        .prepared_technique(owner, technique_id(&files, 154)?)
        .unwrap()
        .action;
    let tp = battle.actors()[owner.index()].tp;
    let handle = start(&mut battle, owner, action)?;
    let mut emitted = 0;
    let mut ended = false;
    for _ in 0..300 {
        let frame = battle.step(BattleInput::default())?;
        emitted += frame
            .cues
            .iter()
            .filter(|cue| matches!(cue, Cue::ProjectileStarted { action, .. } if *action == handle))
            .count();
        ended |= frame.cues.contains(&Cue::Completed { action: handle });
        if ended && frame.projectiles.iter().all(|p| p.owner != owner) {
            break;
        }
    }
    assert!(ended);
    assert_eq!(emitted, 4);
    assert!(
        battle
            .snapshot()
            .projectiles
            .iter()
            .all(|p| p.owner != owner)
    );
    assert_eq!(battle.actors()[owner.index()].tp, tp - 6);
    assert_eq!(
        battle.technique_uses(owner, technique_id(&files, 154)?),
        Some(1)
    );
    assert!(!battle.is_diagnostic());
    Ok(())
}
