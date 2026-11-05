//! CPU fixture for releasing a native technique through the public Tech command.
use crate::battle::{
    party::Character,
    results::test_support::{Source, fixture_options, native_key},
};
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    ActionId, ActionKey, ActorId, ArteScene, Battle, BattleClock, BattleInput, BattlePhase,
    ContactSource, Cue, TechniqueId,
};
use resonance_content::{arte, diagnostics::Diagnostics, library::Library};

fn assets() -> Result<std::path::PathBuf> {
    Ok(std::env::var_os("RESONANCE_TEST_ASSETS")
        .context("set RESONANCE_TEST_ASSETS")?
        .into())
}

struct Fixture {
    core: Battle,
    action: ActionKey,
    owner: ActorId,
    diagnostics: Diagnostics,
    started: Option<ActionId>,
    held: usize,
}

fn release(library: &Library, character: Character, level: u8, catalogue: u16) -> Result<Fixture> {
    let diagnostics = Diagnostics::new(true);
    let source = Source::load(library, &diagnostics)?;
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
                .arte_scenes
                .contains_key(&resonance_battle::ArteScene::Skill(handle)),
            "skill artwork {catalogue} was not captured"
        );
    }
    let mut core = inputs
        .prepare(&source.menus, fixture_options(library, 1234)?, |request| {
            Ok(Some(request))
        })?
        .core;
    let owner = ActorId::from_index(0)?;
    let target = ActorId::from_index(1)?;
    core.suppress_automatic_decisions();
    for _ in 0..600 {
        if core.phase() == BattlePhase::Combat && !core.is_paused() {
            break;
        }
        let mut frame = core.step(BattleInput::default())?;
        let clock = frame.clock;
        core.advance_models(&mut frame, clock, true)?;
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
    Ok(Fixture {
        core,
        action,
        owner,
        diagnostics,
        started: None,
        held: 0,
    })
}

impl Fixture {
    // Observe cues in order. Decide whether the observation is complete at the end
    // of the frame so an extra projectile on the last tick still counts.
    fn watch(&mut self, mut complete: impl FnMut(&Self, &Cue) -> Result<bool>) -> Result<()> {
        for _ in 0..600 {
            let mut frame = self.core.step(BattleInput::default())?;
            let clock = frame.clock;
            self.held += usize::from(clock == BattleClock::TimedHold);
            let mut done = false;
            for cue in &frame.cues {
                if let Cue::Started {
                    definition: Some(definition),
                    action,
                    ..
                } = cue
                    && *definition == self.action
                {
                    self.started = Some(*action);
                }
                done = complete(self, cue)?;
            }
            self.core.advance_models(&mut frame, clock, true)?;
            if self.started.is_some() && done {
                ensure!(
                    !self.diagnostics.has_errors(),
                    "release produced diagnostics"
                );
                return Ok(());
            }
        }
        anyhow::bail!(
            "release missing: started {:?}, pending {:?}, owner {:?}, target {:?}",
            self.started,
            self.core.pending_technique(self.owner),
            self.core.actors()[0].position,
            self.core.actors()[1].position
        )
    }
}

#[test]
#[ignore = "requires cooked Steam assets for Sword Rain Tempest"]
fn sword_rain_tempest_uses_source_action_and_releases_through_public_commands() -> Result<()> {
    let library = Library::open(&assets()?, &[])?;
    let (mut startup, mut hit) = (false, false);
    release(&library, Character::Lloyd, 53, 30)?
        .watch(|f, cue| {
            match cue {
                Cue::ActionEffect { action, request }
                    if Some(*action) == f.started && request.appearance.member == 141 =>
                {
                    startup = true
                }
                Cue::Hit {
                    source: ContactSource::Melee { action, .. },
                    ..
                } if Some(*action) == f.started => hit = true,
                _ => {}
            }
            Ok(hit && startup)
        })
        .with_context(|| format!("Sword Rain Tempest: startup {startup}, hit {hit}"))
}

#[test]
#[ignore = "requires cooked Steam assets with Grand Fall"]
fn steam_grand_fall_prepares_and_releases_its_falling_skill_projectile() -> Result<()> {
    let library = Library::open(&assets()?, &[])?;
    let (mut projectile, mut birth) = (false, false);
    release(&library, Character::Colette, 60, 51)?
        .watch(|f, cue| {
            match cue {
                Cue::ProjectileStarted { action, .. } if Some(*action) == f.started => {
                    projectile = true
                }
                Cue::InitializedEffect(request) | Cue::Effect(request)
                    if request.owner == f.owner
                        && request.appearance.member == 2
                        && request.origin[1] == 450. =>
                {
                    birth = true
                }
                _ => {}
            }
            Ok(projectile && birth)
        })
        .with_context(|| format!("Grand Fall: projectile {projectile}, birth {birth}"))
}

#[test]
#[ignore = "requires cooked Steam assets with Falcon's Crest, optionally via RESONANCE_TEST_OVERLAY"]
fn steam_falcon_authored_action_keeps_native_projectile_clock_and_presentation() -> Result<()> {
    let overlays = std::env::var_os("RESONANCE_TEST_OVERLAY").map(std::path::PathBuf::from);
    let library = Library::open_paths(&assets()?, overlays.as_slice())?;
    let mut fixture = release(&library, Character::Lloyd, 99, 228)?;
    let mut portrait = false;
    let mut ages = Vec::new();
    fixture
        .watch(|f, cue| {
            match cue {
                Cue::ProjectileStarted { action, .. } if Some(*action) == f.started => {
                    ages.push(
                        f.core
                            .action_age(*action)
                            .context("projectile action lost its clock")?,
                    );
                }
                Cue::Cutin {
                    action,
                    scene: ArteScene::Skill(catalogue),
                    duration: 44,
                    ..
                } if Some(*action) == f.started => {
                    let technique = f
                        .core
                        .prepared_technique(f.owner, TechniqueId(*catalogue))
                        .context("Falcon's Crest portrait has no matching arte")?;
                    assert_eq!(technique.action, f.action);
                    portrait = true;
                }
                _ => {}
            }
            Ok(ages.len() == 4 && portrait)
        })
        .with_context(|| {
            format!("Falcon's Crest: portrait {portrait}, projectile ages {ages:?}")
        })?;
    // Later launches can wait for contact hitstop in this live target fixture.
    // The source owner test checks all four authored timestamps exactly.
    assert_eq!(&ages[..2], &[32, 106]);
    assert_eq!(fixture.held, 30);
    Ok(())
}
