use super::{
    Character,
    test_support::{Fixture, release},
};
use anyhow::{Context, Result, ensure};
use resonance_battle::{BattleInput, Cue};
use resonance_content::library::Library;

#[test]
#[ignore = "requires cooked Steam assets with Falcon's Crest, optionally via RESONANCE_TEST_OVERLAY"]
fn steam_falcon_authored_action_keeps_native_projectile_clock_and_presentation() -> Result<()> {
    let library = Library::open_paths(
        &std::path::PathBuf::from(
            std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?,
        ),
        &std::env::var_os("RESONANCE_TEST_OVERLAY")
            .map(std::path::PathBuf::from)
            .into_iter()
            .collect::<Vec<_>>(),
    )?;
    let Fixture {
        mut core,
        action,
        owner,
        diagnostics,
    } = release(&library, Character::Lloyd, 99, 228)?;
    let mut started = None;
    let mut hits = 0;
    let mut portrait = false;
    let mut held = 0;
    let mut ages = Vec::new();
    for _ in 0..600 {
        let mut frame = core.step(BattleInput::default())?;
        held += usize::from(frame.clock == resonance_battle::BattleClock::TimedHold);
        for cue in &frame.cues {
            match cue {
                Cue::Started {
                    definition: Some(definition),
                    action: id,
                    ..
                } if *definition == action => started = Some(*id),
                Cue::ProjectileStarted { action: id, .. } if Some(*id) == started => {
                    hits += 1;
                    ages.push(
                        core.action_age(*id)
                            .context("projectile action lost its clock")?,
                    );
                }
                Cue::Cutin {
                    action: id,
                    scene: resonance_battle::ArteScene::Skill(catalogue),
                    duration: 44,
                    ..
                } if Some(*id) == started => {
                    let technique = core
                        .prepared_technique(owner, resonance_battle::TechniqueId(*catalogue))
                        .context("Falcon's Crest portrait has no matching arte")?;
                    assert_eq!(technique.action, action);
                    portrait = true;
                }
                _ => {}
            }
        }
        let clock = frame.clock;
        core.advance_models(&mut frame, clock, true)?;
        if hits == 4 && portrait {
            break;
        }
    }
    ensure!(
        started.is_some() && portrait && hits == 4,
        "Steam Falcon release missing: started{started:?}, portrait{portrait}, hits{hits}, pending{:?}, owner{:?}, target{:?}, projectile ages{ages:?}",
        core.pending_technique(owner),
        core.actors()[0].position,
        core.actors()[1].position
    );
    // Later launches can wait for contact hitstop in this live target fixture.
    // The source owner test checks all four authored timestamps exactly.
    assert_eq!(&ages[..2], &[32, 106]);
    assert_eq!(held, 30);
    ensure!(
        !diagnostics.has_errors(),
        "Steam Falcon produced diagnostics"
    );
    Ok(())
}
