use super::*;

#[test]
#[ignore = "requires current Regal and encounter publications; CPU only"]
fn learned_mirage_moves_and_completes() -> Result<()> {
    let (mut battle, owner, files) = encounter(8, &[], false)?;
    let action = battle.record_technique_acquisition(owner, technique_id(&files, 201)?)?;
    let before = battle.actors()[owner.index()].clone();
    let handle = start(&mut battle, owner, action)?;
    let mut completed = false;
    for _ in 0..120 {
        let frame = battle.step(BattleInput::default())?;
        completed |= frame.cues.contains(&Cue::Completed { action: handle });
        if completed {
            break;
        }
    }
    assert!(completed);
    assert_ne!(battle.actors()[owner.index()].position, before.position);
    assert_eq!(battle.actors()[owner.index()].tp, before.tp - 12);
    assert_eq!(
        battle.technique_uses(owner, technique_id(&files, 201)?),
        Some(1)
    );
    assert!(!battle.is_diagnostic());
    Ok(())
}
