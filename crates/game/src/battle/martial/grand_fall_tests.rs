use super::{
    Character,
    test_support::{Fixture, release},
};
use anyhow::{Context, Result, ensure};
use resonance_battle::{BattleInput, Cue};
use resonance_content::library::Library;

#[test]
#[ignore = "requires cooked Steam assets with Grand Fall"]
fn steam_grand_fall_prepares_and_releases_its_falling_skill_projectile() -> Result<()> {
    let library = Library::open(
        &std::path::PathBuf::from(
            std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?,
        ),
        &[],
    )?;
    let Fixture {
        mut core,
        action,
        owner,
        diagnostics,
    } = release(&library, Character::Colette, 60, 51)?;
    let mut started = None;
    let mut hits = 0;
    let mut birth = false;
    for _ in 0..600 {
        let mut frame = core.step(BattleInput::default())?;
        for cue in &frame.cues {
            match cue {
                Cue::Started {
                    definition: Some(definition),
                    action: id,
                    ..
                } if *definition == action => started = Some(*id),
                Cue::ProjectileStarted { action: id, .. } if Some(*id) == started => hits += 1,
                Cue::InitializedEffect(request) | Cue::Effect(request)
                    if request.owner == owner
                        && request.appearance.member == 2
                        && request.origin[1] == 450. =>
                {
                    birth = true
                }
                _ => {}
            }
        }
        let clock = frame.clock;
        core.advance_models(&mut frame, clock, true)?;
        if hits > 0 && birth {
            break;
        }
    }
    ensure!(
        started.is_some() && birth && hits > 0,
        "Steam Grand Fall release missing: started{started:?}, birth{birth}, hits{hits}, pending{:?}, owner{:?}, target{:?}",
        core.pending_technique(owner),
        core.actors()[0].position,
        core.actors()[1].position
    );
    ensure!(
        !diagnostics.has_errors(),
        "Steam Grand Fall produced diagnostics"
    );
    Ok(())
}
