use super::{
    Character,
    test_support::{Fixture, release},
};
use anyhow::{Context, Result, ensure};
use resonance_battle::{BattleInput, Cue};
use resonance_content::library::Library;

#[test]
#[ignore = "requires cooked Steam assets for Sword Rain Tempest"]
fn sword_rain_tempest_uses_source_action_and_releases_through_public_commands() -> Result<()> {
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
    } = release(&library, Character::Lloyd, 53, 30)?;
    let mut started = None;
    let mut hits = 0;
    let mut startup = false;
    for _ in 0..600 {
        let mut frame = core.step(BattleInput::default())?;
        for cue in &frame.cues {
            match cue {
                Cue::Started {
                    definition: Some(definition),
                    action: id,
                    ..
                } if *definition == action => started = Some(*id),
                Cue::ActionEffect {
                    action: id,
                    request,
                } if Some(*id) == started && request.appearance.member == 141 => startup = true,
                Cue::Hit {
                    source: resonance_battle::ContactSource::Melee { action: id, .. },
                    ..
                } if Some(*id) == started => hits += 1,
                _ => {}
            }
        }
        let clock = frame.clock;
        core.advance_models(&mut frame, clock, true)?;
        if hits > 0 && startup {
            break;
        }
    }
    ensure!(
        started.is_some() && startup && hits > 0,
        "Steam30 release missing: started{started:?}, startup{startup}, hits{hits}, pending{:?}, owner{:?}, target{:?}",
        core.pending_technique(owner),
        core.actors()[0].position,
        core.actors()[1].position
    );
    ensure!(!diagnostics.has_errors(), "Steam30 produced diagnostics");
    Ok(())
}
