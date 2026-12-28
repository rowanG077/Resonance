//! Exercise edited copies of imported actions through an independent mod layer.
#![cfg(feature = "test-support")]

use anyhow::{Context, Result, bail};
use resonance_battle::{ActionRequest, ActorId, BattlePhase, Cue, TechniqueId};
use resonance_content::{
    action::{self, Execution, Release},
    arte::document as arte,
    characters,
    diagnostics::Diagnostics,
    preparation,
    resources::Key,
};
use resonance_events::{battle::DefeatPolicy, party::Party};
use resonance_game::battle::encounter::{Assets, PrepareOptions, fixtures::native_formation};
use std::path::Path;

mod common;

fn copy_arte(
    root: &Path,
    owner: &characters::Key,
    original: u32,
    name: &str,
    edit: impl FnOnce(&mut Execution) -> Result<()>,
) -> Result<[arte::Key; 2]> {
    let mut base = common::library().snapshot();
    let source = base.library().native_key::<arte::Entry>(original)?;
    let copy = arte::Key::new(format!("battle/artes/{name}"))?;
    let mut entry = base.capture_resource(&source)?;
    let mut action = base.capture_resource(&entry.action)?;
    entry.action = action::Key::new(copy.as_str())?;
    edit(&mut action.execution)?;
    common::write_mod(root, &copy.entry_path(), &entry)?;
    common::write_mod(root, &entry.action.entry_path(), &action)?;

    let sheet = Key::<characters::Learning>::new(owner.as_str())?;
    let mut learning = base.capture_resource(&sheet)?;
    learning.insert(copy.clone(), i32::MAX);
    common::write_mod(root, &sheet.entry_path(), &learning)?;
    Ok([source, copy])
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS from the current importer; CPU only"]
fn copied_artes_run_their_own_recovery_and_projectile_schedules() -> Result<()> {
    let edits = tempfile::tempdir()?;
    let root = edits.path();
    let lloyd = common::original::<characters::Entry>(1);
    let genis = common::original::<characters::Entry>(3);
    // Keep the character's model and loadout, but remove the original role selector.
    let mut fighter = common::library().snapshot().capture_resource(&lloyd)?;
    fighter.native_role = None;
    common::write_mod(root, &lloyd.entry_path(), &fighter)?;

    const EXTRA_RECOVERY: u16 = 17;
    let [fang, slow_fang] = copy_arte(root, &lloyd, 1, "slow-fang", |execution| {
        let Execution::Technique {
            track, variants, ..
        } = execution
        else {
            bail!("expected a Demon Fang technique track");
        };
        variants.get_mut(&lloyd).unwrap_or(track).recovery += EXTRA_RECOVERY;
        Ok(())
    })?;
    let [fire_ball, burst] = copy_arte(root, &genis, 66, "fire-burst", |execution| {
        let Execution::Cast { release } = execution else {
            bail!("expected a Fire Ball cast");
        };
        let Release::Resident { spell } = release.as_mut() else {
            bail!("expected a resident projectile pattern");
        };
        let first = spell
            .contacts
            .first()
            .context("missing Fire Ball launch")?
            .tick;
        for contact in &mut spell.contacts {
            contact.tick = first;
        }
        Ok(())
    })?;

    // Redirect Fire Ball to the edited release, leaving the original release
    // on a second arte. Phantom should follow the same redirection as Genis.
    let mut original = common::library().snapshot().capture_resource(&fire_ball)?;
    common::write_mod(root, &burst.entry_path(), &original)?;
    original.action = action::Key::new(burst.as_str())?;
    common::write_mod(root, &fire_ball.entry_path(), &original)?;

    let library = common::mod_library("copied artes", root)?;
    let diagnostics = Diagnostics::new(true);
    let resources = common::menu_resources(preparation::capture(
        &library,
        &[],
        || false,
        diagnostics.clone(),
    )?)?;
    let mut party = Party::new(&resources.session, Default::default())?;
    party.formation = vec![lloyd, genis];
    party.settings.battle_controls.fill(0);
    let assets = Assets::capture(
        &mut library.snapshot_with(&resources.files)?,
        &resources.data,
        &resources.session,
        &party,
        native_formation(&library, 266, 13, DefeatPolicy::ResumeEvent)?,
        diagnostics,
        &|| false,
    )?;
    let prepared = assets.prepare(&resources.data, PrepareOptions::default(), |sound| {
        Ok(Some(sound))
    })?;
    let mut battle = prepared.core;
    battle.suppress_automatic_decisions();
    for _ in 0..600 {
        let frame = battle.step(Default::default())?;
        if frame.combat_active
            && !frame.clock.paused()
            && !battle.is_paused()
            && battle
                .actors()
                .iter()
                .all(|actor| actor.movement.hover_ready())
        {
            break;
        }
    }
    assert_eq!(battle.phase(), BattlePhase::Combat);

    // Start each command from the same battle state, including the original actions.
    let catalogue = library.catalogue::<arte::Entry>()?;
    let start = |actor: ActorId, key: &arte::Key| -> Result<_> {
        let mut battle = battle.clone();
        let id = TechniqueId(u16::try_from(catalogue.resolve(key)?)?);
        let action = if let Some(choices) = battle.enemy_choices(actor) {
            choices
                .iter()
                .find(|choice| {
                    prepared
                        .feedback
                        .casting
                        .get(&choice.action)
                        .is_some_and(|cast| cast.catalogue == id)
                })
                .context("missing enemy Fire Ball")?
                .action
        } else {
            battle.record_technique_acquisition(actor, id)?
        };
        let target = if battle.enemy_choices(actor).is_some() {
            prepared.results.actors[0].0
        } else {
            battle.target(actor).context("missing battle target")?
        };
        let frame = battle.step(
            ActionRequest {
                actor,
                action,
                target,
            }
            .into(),
        )?;
        let handle = frame
            .actions
            .iter()
            .find(|(id, owner, _)| *owner == actor && battle.action_definition(*id) == Some(action))
            .with_context(|| format!("{key} did not start"))?
            .0;
        Ok((battle, handle))
    };
    let recovery = |key: &arte::Key| -> Result<u32> {
        let (mut battle, handle) = start(prepared.results.actors[0].0, key)?;
        for _ in 0..600 {
            if let Some(ticks) = battle.action_recovery_remaining(handle) {
                return Ok(ticks);
            }
            battle.step(Default::default())?;
        }
        bail!("{key} never recovered")
    };
    assert_eq!(
        recovery(&slow_fang)?,
        recovery(&fang)? + u32::from(EXTRA_RECOVERY)
    );

    let first_volley = |actor, key: &arte::Key| -> Result<usize> {
        let (mut battle, handle) = start(actor, key)?;
        let mut release = None;
        for _ in 0..600 {
            let frame = battle.step(Default::default())?;
            let mut shots = 0;
            for cue in frame.cues {
                match cue {
                    Cue::Released {
                        parent: Some(parent),
                        action,
                        ..
                    } if parent == handle => release = Some(action),
                    Cue::ProjectileStarted { action, .. } if Some(action) == release => shots += 1,
                    _ => {}
                }
            }
            if shots > 0 {
                return Ok(shots);
            }
        }
        bail!(
            "{actor:?} never launched a projectile for {key} (release {release:?}, remaining {:?}, phase {:?})",
            battle.casting_remaining(actor),
            battle.phase()
        )
    };
    let genis = prepared.results.actors[1].0;
    let phantom = common::original::<resonance_content::monster::Monster>(50);
    let enemy = prepared
        .results
        .enemies
        .iter()
        .find(|enemy| enemy.reward.monster == phantom)
        .context("missing Phantom")?;
    assert_eq!(first_volley(genis, &burst)?, 1);
    assert_eq!(first_volley(genis, &fire_ball)?, 3);
    assert_eq!(first_volley(enemy.actor, &fire_ball)?, 3);
    Ok(())
}
