//! CPU fixture for releasing a native technique through the public Tech command.
use crate::battle::{
    fixtures::{Source, fixture_options, native_key},
    party::Character,
};
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    ActorId, ArteScene, BattleClock, BattleInput, BattlePhase, ContactSource, Cue, TechniqueId,
};
use resonance_content::{arte, diagnostics::Diagnostics, library::Library};

#[derive(Debug, Default)]
struct Release {
    startup: bool,
    melee: bool,
    projectile: bool,
    birth: bool,
    portrait: bool,
    ages: Vec<u32>,
    held: usize,
}

/// Queue Tech through the public controller and retain the observations on
/// the selected action. Falcon's Crest is also run against published overlays.
fn release(character: Character, level: u8, catalogue: u16) -> Result<Release> {
    let overlay = std::env::var_os("RESONANCE_TEST_OVERLAY").map(std::path::PathBuf::from);
    let library = if catalogue == 228
        && let Some(path) = overlay
    {
        Library::open_paths(&crate::common::required_root()?, &[path])?
    } else {
        crate::battle::fixtures::installed_assets()?
    };
    let diagnostics = Diagnostics::new(true);
    let source = Source::open(&library, diagnostics.clone())?;
    let data = &source.session;
    let mut party = source.party(&[character.raw()])?;
    let index = party
        .member_index(&party.formation[0])
        .map_err(anyhow::Error::msg)?;
    let mut growth = resonance_battle::Random::new(0x3053);
    party
        .raise_level(data, index, level, None, || growth.next_u32())
        .map_err(anyhow::Error::msg)?;
    let arte = native_key::<arte::document::Entry>(data, u32::from(catalogue))?;
    let artes = data.catalogue::<arte::document::Entry>()?;
    let (handle, entry) = artes.lookup(&arte)?;
    let handle = u16::try_from(handle)?;
    let has_skill = entry.skill.is_some();
    let member = &mut party.members[index];
    member.techniques = [arte.clone()].into();
    member.disabled_techniques.clear();
    member.set_active_shortcuts([Some(arte), None, None, None]);
    let inputs = source.capture(&party, 1)?;
    if has_skill {
        ensure!(
            inputs
                .scenes
                .artes
                .contains_key(&resonance_battle::ArteScene::Skill(handle)),
            "skill artwork {catalogue} was not captured"
        );
    }
    let options = fixture_options(&library, 1234)?;
    let mut core = inputs.prepare(options, |request| Ok(Some(request)))?.core;
    let owner = ActorId::from_index(0)?;
    let target = ActorId::from_index(1)?;
    core.suppress_automatic_decisions();
    for _ in 0..600 {
        if core.phase() == BattlePhase::Combat && !core.is_paused() {
            break;
        }
        crate::common::battle::step_and_animate(&mut core, BattleInput::default(), true)?;
    }
    ensure!(
        core.phase() == BattlePhase::Combat && !core.is_paused(),
        "battle entry never finished"
    );
    let action = core
        .prepared_technique(owner, TechniqueId(handle))
        .context("technique has no executable action")?
        .action;
    core.set_control_mode(owner, resonance_battle::Control::Auto)?;
    ensure!(
        core.queue_technique_target(owner, action, target)?,
        "public Tech command rejected"
    );
    let mut started = None;
    let mut seen = Release::default();
    for _ in 0..600 {
        let mut frame = core.step(BattleInput::default())?;
        let clock = frame.clock;
        seen.held += usize::from(clock == BattleClock::TimedHold);
        for cue in &frame.cues {
            match cue {
                Cue::Started {
                    definition: Some(key),
                    action: id,
                    ..
                } if *key == action => {
                    started = Some(*id);
                }
                Cue::ActionEffect { action, request } if Some(*action) == started => {
                    seen.startup |= request.appearance.member == 141;
                }
                Cue::Hit {
                    source: ContactSource::Melee { action, .. },
                    ..
                } if Some(*action) == started => seen.melee = true,
                Cue::InitializedEffect(request) | Cue::Effect(request)
                    if request.owner == owner =>
                {
                    seen.birth |= request.appearance.member == 2 && request.origin[1] == 450.;
                }
                Cue::ProjectileStarted { action, .. } if Some(*action) == started => {
                    seen.projectile = true;
                    if catalogue == 228 {
                        seen.ages.push(
                            core.action_age(*action)
                                .context("projectile action lost its clock")?,
                        );
                    }
                }
                Cue::Cutin {
                    action: id,
                    scene: ArteScene::Skill(arte),
                    duration: 44,
                    ..
                } if catalogue == 228 && Some(*id) == started => {
                    let technique = core
                        .prepared_technique(owner, TechniqueId(*arte))
                        .context("Falcon's Crest portrait has no matching arte")?;
                    assert_eq!(technique.action, action);
                    seen.portrait = true;
                }
                _ => {}
            }
        }
        core.advance_models(&mut frame, clock, true)?;
        // Include all same-frame emissions before accepting exactly four shots.
        let complete = match catalogue {
            30 => seen.startup && seen.melee,
            51 => seen.projectile && seen.birth,
            228 => seen.ages.len() == 4 && seen.portrait,
            _ => unreachable!(),
        };
        if started.is_some() && complete {
            ensure!(!diagnostics.has_errors(), "release produced diagnostics");
            return Ok(seen);
        }
    }
    anyhow::bail!(
        "arte {catalogue}: {seen:?}, started {started:?}, pending {:?}, owner {:?}, target {:?}",
        core.pending_technique(owner),
        core.actors()[0].position,
        core.actors()[1].position
    )
}

resonance_content::scenarios! {
    #[ignore = "requires cooked Steam assets for Sword Rain Tempest"]
    sword_rain_tempest_uses_source_action_and_releases_through_public_commands(
        seen = release(Character::Lloyd, 53, 30)?
    ) {
        {} => [seen.startup, seen.melee];
    }
    #[ignore = "requires cooked Steam assets with Grand Fall"]
    steam_grand_fall_prepares_and_releases_its_falling_skill_projectile(
        seen = release(Character::Colette, 60, 51)?
    ) {
        {} => [seen.projectile, seen.birth];
    }
    #[ignore = "requires cooked Steam assets with Falcon's Crest, optionally via RESONANCE_TEST_OVERLAY"]
    steam_falcon_authored_action_keeps_native_projectile_clock_and_presentation(
        seen = release(Character::Lloyd, 99, 228)?
    ) {
        // Contact hitstop can delay later launches. The source test checks all four ages.
        {} => [seen.portrait, seen.ages.len() => 4, &seen.ages[..2] => &[32, 106], seen.held => 30];
    }
}
