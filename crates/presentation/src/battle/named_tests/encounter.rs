//! Persistent native fixture publication is separate from repeated encounter
//! checks, so a playback failure never requires rendering the soundtrack again.
use super::*;
use resonance_content::{menu_data::MenuData, session::SessionData};
use resonance_events::{
    battle::{DefeatPolicy, Setup},
    party::Party,
};
use resonance_game::battle::encounter::{Assets, PrepareOptions, fixtures::native_formation};
use std::path::PathBuf;

fn directory(variable: &str) -> Result<PathBuf> {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .with_context(|| format!("set {variable}"))
}

#[test]
#[ignore = "publishes title fields to a new RESONANCE_NAMED_TITLE_FIELDS mod directory; uses shared resources from the named battle fixture"]
fn publish_named_title_fields_fixture() -> Result<()> {
    let source = directory("RESONANCE_TEST_ASSETS")?;
    let output = directory("RESONANCE_NAMED_TITLE_FIELDS")?;
    fs::create_dir(&output).context("title fixture destination must be new")?;
    resonance_content::library::init_mod(&output)?;
    let mut snapshot = resonance_content::library::Library::open(&source, &[])?.snapshot();
    for id in [474, 531] {
        let field = snapshot.field(id)?;
        let folder = field
            .strip_suffix("/field.jsonc")
            .context("field document path")?;
        // This is a runtime fixture: reuse field-owned files and inherit shared
        // character/audio/UI resources from the base library, without recooking.
        for path in snapshot.files_under(folder)? {
            let target = output.join(&path);
            fs::create_dir_all(target.parent().context("fixture parent")?)?;
            fs::write(target, snapshot.read(&path, 128 * 1024 * 1024)?)?;
        }
    }
    eprintln!(
        "Published title fields for layered runtime checks to {}",
        output.display()
    );
    Ok(())
}

fn options(library: &Library, formation: u16) -> Result<PrepareOptions> {
    Ok(PrepareOptions {
        hunting_symbol: None,
        event_flags: if formation == 2 {
            [19, 24, 29].into()
        } else {
            Default::default()
        },
        devils_arms_unlocked: false,
        victory_story_flags: [false; 2],
        random_seed: 0x2345,
        field: Some(library.native_key::<resonance_content::field::document::Definition>(332)?),
        world_music: 0,
        story: 2500,
        colette_state: if formation == 2 { 1000 } else { 0 },
        overlimit_boost: false,
    })
}

#[test]
#[ignore = "requires installed assets; prepares event actors using shared field settings without PCM"]
fn named_event_actors_capture_shared_field_settings() -> Result<()> {
    let library = named_library()?;
    let diagnostics = Diagnostics::new(true);
    let mut snapshot = library.snapshot();
    resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
    let files = Files::from_snapshot(snapshot, || false, diagnostics.clone())?;
    let data = SessionData::load(&files)?;
    let menus = MenuData::load(&files)?;
    let mut party = Party::new(&data, Default::default()).map_err(anyhow::Error::msg)?;
    party.formation = [1, 2, 3, 9]
        .map(|id| library.native_key::<resonance_content::characters::Entry>(id))
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    party.field_leader = party.formation.first().cloned();
    let mut snapshot = library.snapshot();
    let catalogue =
        resonance_content::battle_audio::document::Catalogue::capture(&mut snapshot, &|| false)?;
    let inputs = Assets::capture(
        &mut snapshot,
        &menus,
        &data,
        &party,
        Setup {
            route: [2, 3, 600, 0, 3],
            music: Some(library.native_key::<resonance_content::music::Definition>(91)?),
            ..native_formation(&library, 4, 26, DefeatPolicy::GameOver)?
        },
        diagnostics.clone(),
        &|| false,
    )?;
    let (assets, mut prepared, _) =
        inputs.prepare_named(&menus, options(&library, 4)?, &catalogue)?;
    assert!(
        assets
            .files
            .contains_key(resonance_content::field::settings::PATH)
    );
    let mut actors = crate::battle::event_models::State::new(&assets.files, &mut prepared)?;
    let scene = prepared
        .lifecycle
        .event_scenes()
        .iter()
        .find(|s| s.script.contains("rescue"))
        .unwrap()
        .clone();
    let mut playback =
        resonance_game::battle::event::Prepared::load(&assets.files, scene)?.enter(&party)?;
    let mut checked_controllers = false;
    for _ in 0..1500 {
        playback.events.step()?;
        for request in playback.events.world.dialogue.values() {
            if request.operation.is_pending() {
                request
                    .operation
                    .complete(None)
                    .map_err(anyhow::Error::msg)?;
            }
        }
        playback.events.world.voice = None;
        let mut frame = prepared.core.snapshot();
        actors.apply(&playback, &mut frame)?;
        if !checked_controllers
            && let Some(kratos) = playback.events.world.actors.get(&9)
            && kratos.appearance.bone_adjustments.contains_key(&2)
            && kratos.appearance.bone_adjustments[&2].sample(playback.events.tick()) != [0.; 3]
        {
            let adjusted = frame
                .models
                .iter()
                .find(|m| m.actor.index() == 3)
                .unwrap()
                .bones
                .clone();
            let controllers = std::mem::take(
                &mut playback
                    .events
                    .world
                    .actors
                    .get_mut(&9)
                    .unwrap()
                    .appearance
                    .bone_adjustments,
            );
            actors.apply(&playback, &mut frame)?;
            let unadjusted = &frame
                .models
                .iter()
                .find(|m| m.actor.index() == 3)
                .unwrap()
                .bones;
            assert_ne!(
                &adjusted, unadjusted,
                "Kratos's head/neck gesture must reach the displayed skeleton"
            );
            playback
                .events
                .world
                .actors
                .get_mut(&9)
                .unwrap()
                .appearance
                .bone_adjustments = controllers;
            checked_controllers = true;
        }
        if playback.events.main_finished() {
            break;
        }
    }
    assert!(playback.events.main_finished());
    assert!(checked_controllers);
    assert!(!diagnostics.has_errors());
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; prepares a battle from a cold overworld checkpoint without a prior field"]
fn named_world_battle_worker_prepares_its_own_toon_ramp() -> Result<()> {
    use crate::{battle::Entry, loading};
    use resonance_content::model_preview::document::TOON_RAMP;

    let root = directory("RESONANCE_TEST_ASSETS")?;
    let work = tempfile::tempdir()?;
    let save = work.path().join("world.json");
    crate::prepare_overworld_test_fixture(&root, &[], &save)?;
    let resident = loading::Resident::default();
    let task = loading::Pending::start(root.clone(), Some(fs::read(save)?), None, &resident)?;
    let mut session = crate::test_support::await_preparation(&task)?;
    assert!(session.overworld().is_some());
    assert!(!session.files().contains_key(TOON_RAMP));
    *resident.files.write().unwrap() = Some(session.files());
    let library = session
        .files()
        .library()
        .context("world namespace absent")?
        .clone();
    session
        .events_mut()
        .world
        .request_battle(native_formation(&library, 501, 1, DefeatPolicy::GameOver)?)
        .map_err(anyhow::Error::msg)?;
    let request = session.events_mut().world.battle_request.take().unwrap();
    let task =
        loading::BattlePending::battle(Entry::capture(&session, &request, &resident)?, &resident)?;
    let package = crate::test_support::await_preparation(&task)?;

    assert_eq!(
        package.assets.files.read(TOON_RAMP)?.as_ref(),
        fs::read(root.join(TOON_RAMP))?
    );
    assert!(!resident.diagnostics.has_errors());
    Ok(())
}

#[test]
#[ignore = "requires complete RESONANCE_TEST_ASSETS; exercises the production battle worker with a mod-owned recording"]
fn named_battle_worker_retains_mod_selection_and_rechecks_edits() -> Result<()> {
    use crate::{battle::Entry, loading, new_game};
    let root = directory("RESONANCE_TEST_ASSETS")?;
    let modification = tempfile::tempdir()?;
    resonance_content::library::init_mod(modification.path())?;
    let owner = modification.path().join("audio/music");
    fs::create_dir_all(&owner)?;
    let base = Library::open(&root, &[])?;
    let song = base.native_key::<resonance_content::music::Definition>(91)?;
    let mut definition = base
        .catalogue::<resonance_content::music::Definition>()?
        .get(&song)?
        .clone();
    definition.file = "audio/music/replacement.flac".into();
    let path = modification.path().join(song.entry_path());
    fs::create_dir_all(path.parent().context("song owner parent")?)?;
    fs::write(path, serde_json::to_vec(&definition)?)?;
    let pcm: Vec<_> = (0..8i16)
        .flat_map(|frame| [frame * 100, -frame * 100])
        .collect();
    fs::write(
        owner.join("replacement.flac"),
        resonance_asset_writer::flac::encode(2, 32000, &pcm, Some(0..8))?,
    )?;
    let library = Library::open_paths(&root, &[modification.path().into()])?;
    let field = new_game::FieldPackage::capture(
        &library,
        &library.native_key::<resonance_content::field::document::Definition>(332)?,
        &mut Default::default(),
        || false,
        Diagnostics::new(true),
    )?;
    let checkpoint = crate::test_support::field_checkpoint(&field.files)?;
    let mut session = new_game::Session::load_prepared(Arc::new(field), Some(checkpoint), None)?;
    session
        .field_mut()
        .events
        .world
        .request_battle(Setup {
            music: Some(library.native_key::<resonance_content::music::Definition>(91)?),
            ..native_formation(&library, 1, 13, DefeatPolicy::GameOver)?
        })
        .map_err(anyhow::Error::msg)?;
    let request = session
        .field_mut()
        .events
        .world
        .battle_request
        .take()
        .unwrap();
    let before = serde_json::to_value(&session.events().world.party)?;
    let resident = loading::Resident::default();
    *resident.files.write().unwrap() = Some(session.files());
    let task =
        loading::BattlePending::battle(Entry::capture(&session, &request, &resident)?, &resident)?;
    let package = crate::test_support::await_preparation(&task)?;
    assert_eq!(package.prepared.music, song);
    let selected =
        resonance_audio::recording::Prepared::from_source(resonance_content::music::capture(
            &mut library.snapshot(),
            "audio/music/replacement.flac",
            &|| false,
        )?)?;
    assert_eq!(selected.repeat(), Some(0..8));
    let mut expected = selected.start(resonance_audio::SOURCE_RATE)?;
    let mut actual = package.audio.recording(&song)?.start()?;
    for _ in 0..20 {
        assert_eq!(actual.next_frame()?, expected.next_frame()?);
    }
    assert_eq!(package.assets.files.resource(&song)?.file, definition.file);
    assert!(
        package
            .assets
            .files
            .overrides()
            .iter()
            .any(|choice| choice.path == song.entry_path())
    );
    assert!(!package.prepared.models.is_empty());
    assert_eq!(serde_json::to_value(&session.events().world.party)?, before);
    assert!(!resident.diagnostics.has_errors());

    // A new preparation must validate current mod bytes even though the same
    // logical song was successfully prepared above and still has a live owner.
    fs::write(owner.join("new.flac"), b"invalid current recording")?;
    fs::rename(owner.join("new.flac"), owner.join("replacement.flac"))?;
    let task =
        loading::BattlePending::battle(Entry::capture(&session, &request, &resident)?, &resident)?;
    let error = crate::test_support::await_preparation(&task)
        .err()
        .context("invalid mod recording silently used the base or old cache")?;
    ensure!(
        format!("{error:#}").contains(&format!("music resource {song}")),
        "unexpected recording failure: {error:#}"
    );
    assert_eq!(serde_json::to_value(&session.events().world.party)?, before);
    Ok(())
}

#[test]
#[ignore = "requires complete RESONANCE_TEST_ASSETS; prepares native encounters and their FLAC audio"]
fn named_complete_encounters_prepare_from_current_library() -> Result<()> {
    let root = directory("RESONANCE_TEST_ASSETS")?;
    verify_encounters(Library::open(&root, &[])?, true)
}

#[test]
#[ignore = "requires complete RESONANCE_TEST_ASSETS; CPU preparation without PCM"]
fn named_encounter_models_and_simulation_prepare_all_costumes() -> Result<()> {
    let root = directory("RESONANCE_TEST_ASSETS")?;
    verify_encounters(Library::open(&root, &[])?, false)
}

fn verify_encounters(library: Library, with_audio: bool) -> Result<()> {
    let diagnostics = Diagnostics::new(true);
    let mut snapshot = library.snapshot();
    resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
    let mut cache = crate::loading::Cache::default();
    let files = Files::from_snapshot(snapshot, || false, diagnostics.clone())?;
    let data = Arc::new(SessionData::load(&files)?);
    let menus = Arc::new(MenuData::load(&files)?);
    let mut cases = vec![(1, vec![1, 2, 3], 0), (2, vec![1, 2, 3], 0)];
    for costume in 0..5 {
        for members in [vec![1, 2, 3, 4], vec![5, 6, 7, 8], vec![9]] {
            if costume == 4 && members == [9] {
                continue;
            }
            cases.push((2, members, costume));
        }
    }
    cases.push((43, vec![1, 2, 3], 0));
    cases.push((4, vec![1, 2, 3, 9], 0));
    for (formation, members, costume) in cases {
        let started = std::time::Instant::now();
        let mut party = Party::new(&data, Default::default()).map_err(anyhow::Error::msg)?;
        party.formation = members
            .iter()
            .map(|&id| library.native_key::<resonance_content::characters::Entry>(id))
            .collect::<Result<Vec<_>>>()?;
        party.field_leader = party.formation.first().cloned();
        for owner in &party.formation {
            let member = party
                .members
                .iter_mut()
                .find(|member| &member.character == owner)
                .context("missing selected member")?;
            member.costume = owned_key::<resonance_content::costumes::Entry>(
                &library,
                "bindings/costumes.jsonc",
                owner,
                costume,
            )?;
            if let Some((title, _)) = menus.titles.iter().find(|(_, title)| {
                title.character == *owner && title.costume.as_ref() == Some(&member.costume)
            }) {
                member.title = title.clone();
                member.titles.insert(title.clone());
            }
        }
        for (index, level) in [(0, 3), (1, 1), (2, 2)] {
            party
                .raise_level(&data, index, level, None, || 7)
                .map_err(anyhow::Error::msg)?;
        }
        let event = formation == 4;
        let mut snapshot = library.snapshot();
        let catalogue =
            resonance_content::battle_audio::document::Catalogue::capture(&mut snapshot, &|| {
                false
            })?;
        let inputs = Assets::capture(
            &mut snapshot,
            &menus,
            &data,
            &party,
            Setup {
                route: if event { [2, 3, 600, 0, 3] } else { [0; 5] },
                music: event
                    .then(|| library.native_key::<resonance_content::music::Definition>(91))
                    .transpose()?,
                ..native_formation(
                    &library,
                    u32::from(formation),
                    if event { 26 } else { 13 },
                    DefeatPolicy::GameOver,
                )?
            },
            diagnostics.clone(),
            &|| false,
        )?;
        let (assets, mut prepared, selected) =
            inputs.prepare_named(&menus, options(&library, formation)?, &catalogue)?;
        let audio = if with_audio {
            Some(crate::battle_audio::Assets::capture_named(
                &catalogue,
                &selected,
                &mut snapshot,
                diagnostics.clone(),
                &mut cache.audio,
                &|| false,
            )?)
        } else {
            None
        };
        assert_eq!(prepared.characters, party.formation);
        assert_eq!(
            prepared.results.formation,
            library
                .native_key::<resonance_content::battle_rules::Formation>(u32::from(formation))?
        );
        let scenery = stage::Model::load(&assets.files, &assets.stage)?;
        assert!(!scenery.is_empty());
        assert!(!prepared.models.is_empty());
        let mut combat = false;
        for _ in 0..600 {
            let current = prepared.core.step(Default::default())?;
            combat |= current.combat_active;
        }
        assert!(event || combat, "ordinary encounter never entered combat");
        // Capturing the selected stream proves current FLAC bounds and ownership;
        // the field/battle audio tests exercise its mixer and handoff clocks.
        drop(audio);
        assert!(!diagnostics.has_errors());
        eprintln!(
            "Named formation {formation}, party {members:?}, costume {costume} (recorded audio={with_audio}): 600 simulation frames advanced, {} render models, {} effect banks, {} songs, {} cues, {} voices, checked in {:.2}s",
            prepared.models.len(),
            prepared.effect_banks.len(),
            selected.music.len(),
            selected.sounds.len(),
            selected.streams.len() + selected.voices.len(),
            started.elapsed().as_secs_f64()
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires installed battle assets; CPU simulation without audio devices"]
fn normal_attacks_activate_the_authored_weapon_ribbon() -> Result<()> {
    use resonance_battle::{
        ActorId, BattleInput, BattlePhase, ButtonInput, Control, ControlInput, Cue, WeaponSlot,
        WeaponTrailDuration,
    };
    let library = named_library()?;
    let diagnostics = Diagnostics::new(true);
    let mut snapshot = library.snapshot();
    resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
    let files = Files::from_snapshot(snapshot, || false, diagnostics.clone())?;
    let data = SessionData::load(&files)?;
    let menus = MenuData::load(&files)?;
    let mut party = Party::new(&data, Default::default()).map_err(anyhow::Error::msg)?;
    party.formation = vec![library.native_key::<resonance_content::characters::Entry>(1)?];
    party.field_leader = party.formation.first().cloned();
    let mut snapshot = library.snapshot();
    let catalogue =
        resonance_content::battle_audio::document::Catalogue::capture(&mut snapshot, &|| false)?;
    let inputs = Assets::capture(
        &mut snapshot,
        &menus,
        &data,
        &party,
        native_formation(&library, 1, 13, DefeatPolicy::GameOver)?,
        diagnostics.clone(),
        &|| false,
    )?;
    let (_, mut prepared, _) = inputs.prepare_named(&menus, options(&library, 1)?, &catalogue)?;
    let owner = ActorId::from_index(0)?;
    // Learning Demon Fang on the first swing would replace the normal attack.
    let demon_fang =
        crate::battle::native_technique(&files, symphonia_constants::TechniqueId::DemonFangLloyd)?;
    prepared
        .core
        .record_technique_acquisition(owner, demon_fang)?;
    let mut ready = false;
    for _ in 0..600 {
        let mut frame = prepared.core.step(Default::default())?;
        let clock = frame.clock;
        prepared.core.advance_models(&mut frame, clock, false)?;
        ready = prepared.core.phase() == BattlePhase::Combat && !clock.paused();
        if ready {
            break;
        }
    }
    assert!(ready, "encounter did not reach active combat");
    prepared.core.set_control_mode(owner, Control::Manual)?;

    // Press attack once, then observe the complete swing and its recovery.
    let mut trails = Vec::new();
    for tick in 0..100 {
        let mut input = ControlInput::neutral(owner);
        input.attack = ButtonInput {
            pressed: tick == 0,
            held: tick == 0,
            released: tick == 1,
        };
        let mut frame = prepared.core.step(BattleInput::from(input))?;
        let clock = frame.clock;
        prepared.core.advance_models(&mut frame, clock, false)?;
        for cue in &frame.cues {
            if let Cue::WeaponTrail {
                actor,
                slot,
                duration,
            } = *cue
            {
                assert_eq!(actor, owner);
                assert!(
                    !frame.highlighted_weapon_trails.contains(actor),
                    "normal attacks keep their weapon's ordinary palette"
                );
                assert!(
                    frame.weapons.iter().any(|weapon| weapon.owner == owner
                        && weapon.slot == Some(slot)
                        && weapon.visible),
                    "ribbon must target a visible weapon"
                );
                trails.push((slot, duration));
            }
        }
    }
    // The contact requests its full duration before presentation counts down the first update.
    assert_eq!(trails, [(WeaponSlot(0), WeaponTrailDuration::AtLeast(40))]);
    assert!(!diagnostics.has_errors());
    Ok(())
}

#[test]
#[ignore = "requires a complete cooked library at RESONANCE_TEST_ASSETS"]
fn named_boss_defeat_voices_finish_before_victory() -> Result<()> {
    check_boss_defeat_voices("english")?;
    check_boss_defeat_voices("japanese")
}

fn check_boss_defeat_voices(dub: &str) -> Result<()> {
    use resonance_battle::{
        ActionRequest, ActorId, BattleInput, BattlePhase, BattleResult, Cue, VoicePriority,
    };
    let root = directory("RESONANCE_TEST_ASSETS")?;
    let library = Library::open_with_languages(&root, &[], "english", dub)?;
    assert_eq!(library.audio_language(), dub);
    let diagnostics = Diagnostics::new(true);
    let mut snapshot = library.snapshot();
    resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
    let files = Files::from_snapshot(snapshot, || false, diagnostics.clone())?;
    let demon_fang =
        crate::battle::native_technique(&files, symphonia_constants::TechniqueId::DemonFangLloyd)?;
    let data = SessionData::load(&files)?;
    let menus = MenuData::load(&files)?;
    let mut party = Party::new(&data, Default::default()).map_err(anyhow::Error::msg)?;

    let mut snapshot = library.snapshot();
    let catalogue =
        resonance_content::battle_audio::document::Catalogue::capture(&mut snapshot, &|| false)?;
    let mut cache = crate::loading::Cache::default();
    // Steam BTLSTR rows and elapsed updates from the fatal hit to full cover.
    for (formation, stream, english, japanese) in [
        (19, Some(813), 292, 292), // Kilia
        (34, Some(907), 0, 0),     // Yggdrasill retreats without his defeat cry
        (66, Some(907), 0, 0),
        (76, None, 76, 76), // Silent guardians
        (77, None, 76, 76),
        (78, None, 76, 76),
        (73, Some(907), 389, 251), // Yggdrasill
        (79, Some(894), 335, 310), // Mithos
        (81, Some(921), 134, 116), // Final Mithos
        (4, Some(798), 289, 206),  // Vidarr
    ] {
        let ticks = if dub == "japanese" { japanese } else { english };
        let event = formation == 4;
        let members: &[u32] = if event { &[1, 2, 3, 9] } else { &[1] };
        party.formation = members
            .iter()
            .map(|&id| library.native_key(id))
            .collect::<Result<_>>()?;
        party.field_leader = party.formation.first().cloned();
        let inputs = Assets::capture(
            &mut snapshot,
            &menus,
            &data,
            &party,
            Setup {
                route: if event { [2, 3, 600, 0, 3] } else { [0; 5] },
                music: event
                    .then(|| library.native_key::<resonance_content::music::Definition>(91))
                    .transpose()?,
                ..native_formation(
                    &library,
                    u32::from(formation),
                    if event { 26 } else { 13 },
                    DefeatPolicy::GameOver,
                )?
            },
            diagnostics.clone(),
            &|| false,
        )?;
        let (_, mut prepared, selected) =
            inputs.prepare_named(&menus, options(&library, formation)?, &catalogue)?;
        let audio = crate::battle_audio::Assets::capture_named(
            &catalogue,
            &selected,
            &mut snapshot,
            diagnostics.clone(),
            &mut cache.audio,
            &|| false,
        )?;
        audio.install_defeat_voice_clocks(&mut prepared);
        let mut battle = prepared.core;
        let mut feedback = crate::battle::feedback::Feedback::new(prepared.feedback, 1);
        let owner = ActorId::from_index(0)?;
        let enemy = ActorId::from_index(party.formation.len())?;
        let retreat = matches!(formation, 34 | 66);
        if retreat {
            let hp = battle.actors()[enemy.index()].equipment.max_hp;
            battle.set_actor_vitals(enemy, hp / 2, hp, 0, 0)?;
        }
        battle.suppress_automatic_decisions();
        battle.set_instant_kill(true);
        let attack = battle.record_technique_acquisition(owner, demon_fang)?;
        let mut defeat = None;
        let defeat_cry = stream
            .map(|id| {
                catalogue.bind(
                    catalogue.bindings.voices.target(id)?,
                    resonance_content::sound::Role::RecordedVoice,
                )
            })
            .transpose()?;
        let mut defeat_requests = Vec::new();
        let mut channel = Vec::new();
        let mut finished = false;
        for update in 0_u32..1800 {
            let result = battle.recognize_result();
            if retreat && result.is_some() {
                assert_eq!(result, Some(BattleResult::Escaped));
                assert!(defeat.is_none());
                assert!(defeat_requests.is_empty());
                finished = true;
                break;
            }
            let victory_fade = battle.victory_pending() || result == Some(BattleResult::Victory);
            let start_fade = victory_fade && battle.transition().is_none();
            if start_fade {
                battle.begin_transition(resonance_battle::TransitionKind::FadeOut, [255; 3], 6)?;
            }
            let mut input = BattleInput::default();
            if !retreat
                && defeat.is_none()
                && battle.phase() == BattlePhase::Combat
                && !battle.is_paused()
                && battle.activity(owner) == resonance_battle::Activity::Idle
            {
                let [x, _, z] = battle.actors()[enemy.index()].position;
                battle.restore_fixture_placement(owner, [x - 180., 0., z], Some(90.))?;
                battle.restore_fixture_target(owner, enemy)?;
                input.actions.push(ActionRequest {
                    actor: owner,
                    target: enemy,
                    action: attack,
                });
            }
            let mut frame = battle.step(input)?;
            let fade_complete = victory_fade && !start_fade && battle.advance_victory_fade()?;
            let clock = frame.clock;
            let settle = clock == resonance_battle::BattleClock::Running
                && matches!(battle.phase(), BattlePhase::Entry | BattlePhase::Combat);
            feedback.resolve(&mut frame, |_| {});
            battle.advance_models(&mut frame, clock, settle)?;
            if frame
                .cues
                .iter()
                .any(|cue| matches!(cue, Cue::Defeated { actor } if *actor == enemy))
            {
                assert!(
                    defeat.replace(update).is_none(),
                    "duplicate defeat in formation {formation}"
                );
            }
            defeat_requests.extend(frame.cues.iter().filter_map(|cue| match *cue {
                Cue::Voice {
                    actor,
                    sound,
                    priority,
                    ..
                } if actor == enemy
                    && (Some(sound) == defeat_cry
                        || (defeat.is_some() && priority == VoicePriority::Announcement)) =>
                {
                    Some((update, sound, priority))
                }
                _ => None,
            }));
            if defeat.is_some() {
                channel.push(frame.cues.into_iter().filter(|cue| matches!(cue,
                    Cue::Voice { actor, .. } | Cue::StopVoice { actor, .. } |
                    Cue::VoiceVolume { actor, .. } | Cue::Defeated { actor } if *actor == enemy
                )).collect());
            }
            if fade_complete {
                let elapsed = update - defeat.context("victory without a defeat cue")?;
                assert_eq!(elapsed, ticks, "{dub} formation {formation}");
                let expected = defeat
                    .zip(defeat_cry)
                    .map(|(update, sound)| (update, sound, VoicePriority::Announcement));
                assert_eq!(
                    defeat_requests,
                    expected.as_slice(),
                    "formation {formation}"
                );
                audio.check_defeat_voice_pcm(&channel, defeat_cry.is_some())?;
                finished = true;
                break;
            }
        }
        ensure!(
            finished,
            "formation {formation} failed to resolve, defeat at {defeat:?}"
        );
    }
    Ok(())
}
