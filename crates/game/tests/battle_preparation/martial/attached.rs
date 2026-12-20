use super::*;
use resonance_battle::{ContactSource, GuardResult, conditions::Condition};

#[test]
#[ignore = "requires current martial and encounter publications; CPU only"]
fn prepared_melee_techniques_make_contact_and_complete() -> Result<()> {
    let fixture = ColdEncounter::load()?;
    for (name, character, catalogue) in [
        ("Pyre Seal", 5, 125),
        ("Power Seal", 5, 126),
        ("Power Seal Absolute", 5, 128),
        ("Infliction", 7, 163),
        ("Beast", 7, 172),
        ("Crescent Moon", 8, 176),
        ("Spin Kick", 8, 177),
    ] {
        // Saved OverLimit lets long windups finish against the live enemy AI.
        let (mut battle, owner) = prepare_martial(&fixture, character, &[catalogue], true)?;
        assert!(battle.actors()[owner].overlimit.is_active());
        battle.set_control_mode(owner, resonance_battle::Control::SemiAuto)?;
        let technique = technique_id(&fixture.files, catalogue)?;
        let action = battle.prepared_technique(owner, technique).unwrap().action;
        let mut contact = false;
        let mut victim = None;
        trace_arte(
            &mut battle,
            owner,
            technique,
            action,
            900,
            Battle::step,
            |handle, _, cue| {
                if let Cue::Hit {
                    source: ContactSource::Melee { action, .. },
                    actor,
                    result,
                    ..
                } = cue
                    && Some(action) == handle
                {
                    contact = true;
                    if !matches!(result.guard, GuardResult::Blocked { .. }) {
                        victim = Some(actor);
                    }
                }
            },
        )
        .with_context(|| format!("{name}, contact={contact}"))?;
        assert!(contact, "{name} completed without contact");
        if catalogue == 128 {
            let victim = victim.context("absolute seal did not land an unguarded hit")?;
            let conditions = battle.actors()[victim].conditions.effective();
            assert!(conditions.contains(Condition::DefenseDown));
        }
        assert_eq!(battle.technique_uses(owner, technique), Some(1));
        assert!(!battle.is_diagnostic());
    }
    Ok(())
}
