use super::owned_key;
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_content::{
    battle_stage, diagnostics::Diagnostics, library::Library, prepared::Files,
};
use resonance_game::battle::{effect_program, stage};
use std::{collections::BTreeSet, fs, sync::Arc};
#[path = "named_tests/encounter.rs"]
mod encounter;

fn named_library() -> Result<Library> {
    Library::open(&crate::test_support::installed_assets()?, &[])
}

#[test]
#[ignore = "requires a complete named library at RESONANCE_TEST_ASSETS; compares all formation bindings and shared battle rule consumers"]
fn named_shared_battle_rules_bind_original_encounters_and_controls() -> Result<()> {
    use resonance_content::{battle_rules, battle_ui, menu_data::MenuData};
    use resonance_game::battle::encounter;
    let library = named_library()?;
    let (files, (rules, formations)) = crate::test_support::capture(&library, |s, d| {
        let rules = battle_rules::capture(s, &|| false)?;
        let formations = s.capture_catalogue::<battle_rules::Formation>(&|| false)?;
        ensure!(formations.len() == 1000, "incomplete formation fixture");
        battle_ui::document::capture(s, d, &|| false)?;
        // Menu data reads the gameplay catalogues as well as its own resources.
        resonance_content::preparation::gameplay(s, d, &|| false)?;
        resonance_content::preparation::menu_resources(s, d, &|| false)?;
        Ok((rules, formations.len()))
    })?;
    let menu = MenuData::load(&files)?;
    let formation = |id| library.native_key::<battle_rules::Formation>(id);
    let enemy = library.native_key::<resonance_content::battle_enemy::document::Entry>(191)?;
    let missing = format!(
        "formation {} requires missing enemy {enemy} variant 3",
        formation(90)?
    );
    let mut spawns = 0;
    let mut resources = 0;
    let mut unavailable = Vec::new();
    for id in 0..u16::try_from(formations)? {
        let key = formation(u32::from(id))?;
        let current = encounter::enemies(&files, menu.monsters()?, std::slice::from_ref(&key));
        let current = match current {
            Err(error) => {
                assert_eq!(format!("{error:#}"), missing);
                unavailable.push(id);
                continue;
            }
            Ok(current) => current,
        };
        resources += current.resources.len();
        spawns += current.spawns.len();
        assert!(
            current
                .spawns
                .iter()
                .all(|spawn| spawn.resource < current.resources.len())
        );
    }
    assert_eq!(unavailable, [90]);
    for ids in [[0, 1, 2], [4, 99, 999]] {
        let keys = ids.map(formation).into_iter().collect::<Result<Vec<_>>>()?;
        let combined = encounter::enemies(&files, menu.monsters()?, &keys)?;
        assert!(!combined.spawns.is_empty());
    }
    let current = battle_rules::recoil(&files)?;
    for character in 1..=9 {
        let character = library.native_key::<resonance_content::characters::Entry>(character)?;
        for position in 0..=3 {
            current.guard_recovery_bonus(position, &character);
        }
    }
    use resonance_content::battle_profile::RecoilWeight;
    for member in rules.party.members.values() {
        let profile = &member.profile;
        for weight in [
            RecoilWeight::Normal,
            RecoilWeight::Light,
            RecoilWeight::Heavy,
            RecoilWeight::Grounded,
        ] {
            resonance_battle::RecoilProfile::resolve(&current, weight, &profile.traits);
        }
    }
    let techniques = resonance_content::arte::Catalogue::load(&files)?;
    assert!(!techniques.entries().is_empty());
    let art = battle_ui::Art::load(&files)?;
    art.validate()?;
    for path in art.files() {
        files.read(path)?;
    }
    eprintln!(
        "verified 999 runtime formations with {resources} declared enemy resources and {spawns} actor spawns, preserved the source failure for formation 90, combined encounters, recoil/strategy controls, {} resolved techniques and {} UI image bindings",
        techniques.entries().len(),
        art.files().count()
    );
    Ok(())
}

#[test]
#[ignore = "requires a complete named library at RESONANCE_TEST_ASSETS; admits every stored scene model and both named event scripts"]
fn named_choreography_prepares_scene_models_and_scoped_event_bindings() -> Result<()> {
    use resonance_content::{
        battle_event::document as events, battle_scene::document as scenes,
        resources::NativeBindings,
    };
    let library = named_library()?;
    let mut readers = 0;
    let mut models = 0;
    for path in [scenes::TECHNIQUES, scenes::SKILLS] {
        let bindings = library.document::<NativeBindings<scenes::Definition>>(path)?;
        ensure!(!bindings.is_empty(), "missing scenes in {path}");
        for (_, key) in bindings.iter() {
            let (files, (scene, _)) = crate::test_support::capture(&library, |s, d| {
                scenes::capture(s, key, d, &|| false)
            })?;
            let bank = effect_program::load(
                &files,
                scene
                    .effects
                    .as_deref()
                    .context("native scene has no effects bank")?,
            )?
            .context("missing named scene bank")?;
            assert!(bank.art.is_some());
            for (&slot, part) in &bank.art.as_ref().unwrap().models {
                let resource = resonance_battle::ResourceId(u32::from(slot));
                resonance_game::battle::model::effect(&files, part, resource, true)
                    .with_context(|| format!("named scene {key} model {slot}"))?;
                models += 1;
            }
            assert!(files.contains_key(&key.entry_path()));
            assert!(!files.contains_key(path));
            assert!(!files.diagnostics().has_errors());
            readers += 1;
        }
    }
    let (_, session) = crate::test_support::gameplay(&library)?;
    let party = resonance_events::party::Party::new(&session, Default::default())?;
    let mut poses = 0;
    for id in [2, 3] {
        let event = library.native_key::<events::Definition>(id)?;
        let (files, scene) = crate::test_support::capture(&library, |s, d| {
            events::capture(s, &event, d, &|| false)
        })?;
        let prepared = resonance_game::battle::event::Prepared::load(&files, Arc::new(scene))?;
        let current = prepared.enter(&party)?;
        let current = current.events.resources();
        assert!(!current.bindings.is_empty());
        assert!(
            !current
                .blink
                .as_ref()
                .context("event blink is absent")?
                .frames
                .is_empty()
        );
        assert!(!current.models.is_empty());
        for model in current.models.values() {
            let rig = model
                .attachments
                .as_ref()
                .context("missing battle actor rig")?;
            for motion in rig.clips.values() {
                for name in [model.names.first(), model.names.last()]
                    .into_iter()
                    .flatten()
                {
                    let bone = rig.skeleton.bone(name).context("missing attachment bone")?;
                    for tick in [0., 1., 30., 300.] {
                        let frame =
                            resonance_content::field::attachments::Inputs::frame(motion, tick);
                        rig.skeleton.sample_matrix(motion, frame, bone)?;
                        poses += 1;
                    }
                }
            }
        }
        assert!(!files.contains_key("data/embedded/field-effects.json"));
        assert!(!files.diagnostics().has_errors());
    }
    eprintln!(
        "verified {readers} stored-scene runtime readers, {models} native effect models, and both event scripts with {poses} sampled attachment poses and scoped actor/motion bindings"
    );
    Ok(())
}

#[test]
#[ignore = "requires a complete named library at RESONANCE_TEST_ASSETS; compares every costume's runtime victory preparation"]
fn named_party_victories_bind_costumes_without_body_hashes() -> Result<()> {
    use resonance_content::{
        battle_model::document as models, battle_victory::document as victories,
    };
    use resonance_game::battle::victory;
    let library = named_library()?;
    let selections = (1..=9).flat_map(|character| {
        (0..=4)
            .filter(move |&costume| character != 9 || costume != 4)
            .map(move |costume| (character, costume))
    });

    let mut total = 0;
    for (character, costume) in selections {
        let owner = library.native_key::<resonance_content::characters::Entry>(character.into())?;
        let costume_key = |i| {
            owned_key::<resonance_content::costumes::Entry>(
                &library,
                "bindings/costumes.jsonc",
                &owner,
                i,
            )
        };
        let selected_costume = costume_key(costume)?;
        let model_key = library
            .catalogue::<resonance_content::costumes::Entry>()?
            .get(&selected_costume)?
            .battle
            .as_ref()
            .context("native costume has no battle model")?;
        let (files, (body, performances)) = crate::test_support::capture(&library, |s, d| {
            let body = models::capture_party(s, model_key, d, &|| false)?;
            let performances = victories::capture(
                s,
                [(owner.clone(), selected_costume.clone(), &body.victory)],
                d,
                &|| false,
            )?;
            Ok((body, performances))
        })?;
        let model = victory_model(&files, &body, character)?;
        let prepare =
            |outfit| victory::prepare(&files, &performances, owner.clone(), outfit, &model);
        let (prepared, selected) = prepare(selected_costume)?;
        assert_eq!(selected.len(), 5);
        assert!(prepare(costume_key(u32::from(costume == 0))?)?.1.is_empty());
        for performance in &selected {
            let motion = &prepared.motions[&performance.motion.clip];
            motion.validate(&prepared.skeleton)?;
            assert!(motion.duration_frames > 0.);
        }
        assert!(!files.diagnostics().has_errors());
        total += selected.len();
    }
    eprintln!(
        "verified runtime victory selection and motion data for 44 costumes and {total} performances"
    );
    Ok(())
}

fn victory_model(
    files: &Files,
    body: &resonance_content::battle_model::Party,
    character: u8,
) -> Result<resonance_battle::ModelDefinition> {
    use resonance_content::animation::Skeleton;
    let mut motions = std::collections::BTreeMap::new();
    for part in body.parts.iter().chain(body.wings.iter()) {
        let skeleton = Skeleton::from_glb(&files.read(&part.mesh)?)?;
        ensure!(
            skeleton
                .bones
                .iter()
                .map(|bone| &bone.name)
                .eq(part.bone_names.iter()),
            "party mesh bone indices differ"
        );
        for index in 0..part.clips.len() {
            let motion = part.motion_for_skeleton(index, files, &skeleton)?;
            motion.validate(&skeleton)?;
        }
    }
    for (index, clip) in body.parts[0].clips.iter().enumerate() {
        let motion = body.parts[0].motion_for_skeleton(index, files, &body.body.skeleton)?;
        motion.validate(&body.body.skeleton)?;
        motions.insert(clip.resource_slot, motion);
    }
    Ok(victory_definition(
        body.body.skeleton.clone(),
        motions,
        character,
    ))
}

fn victory_definition(
    skeleton: resonance_content::animation::Skeleton,
    motions: std::collections::BTreeMap<u16, Arc<resonance_content::animation::Motion>>,
    character: u8,
) -> resonance_battle::ModelDefinition {
    use resonance_battle::{ModelDefinition, Playback, ResourceId};
    let idle = Playback::new(0, 0., 1., true);
    ModelDefinition {
        motions,
        idle_motions: [Some(0), None],
        ..ModelDefinition::new(ResourceId(u32::from(character)), skeleton, idle)
    }
}

#[test]
fn named_victory_keeps_character_costume_scope_and_current_clip_bytes() -> Result<()> {
    use resonance_content::{
        animation::{Motion, Skeleton},
        battle_victory::document as victories,
    };
    use resonance_game::battle::victory;
    use serde_json::json;
    let work = crate::test_support::Overlay::base()?;
    let character = |id| resonance_content::characters::Key::new(format!("characters/test-{id}"));
    let costume_key =
        |owner, id| resonance_content::costumes::Key::new(format!("costumes/test-{owner}/{id}"));
    for id in [1, 2] {
        work.save(
            &character(id)?.entry_path(),
            json!({"name":format!("Owner {id}")}),
        )?;
    }
    for (owner, id) in [(1, 0), (1, 1), (1, 2), (2, 0)] {
        work.save(
            &costume_key(owner, id)?.entry_path(),
            json!({"character":character(owner)?}),
        )?;
    }
    work.save(victories::GROUPS, json!([]))?;
    let motion = |duration_frames| Motion {
        duration_frames,
        tracks: vec![],
    };
    let model = victory_definition(
        Skeleton::single("root"),
        [(0, Arc::new(motion(30.)))].into(),
        1,
    );
    let clip = |name: &str, frames| {
        work.write(
            format!("battle/party/{name}/victory.glb"),
            motion(frames).encode(&model.skeleton)?,
        )
    };
    for (name, frames) in [("default", 30.), ("costume", 60.), ("other", 90.)] {
        work.save(
            &format!("battle/party/{name}/victory.jsonc"),
            json!({
                "costumes":{"test":{"healthy-party":{"motion":format!("battle/party/{name}/victory.glb"),"timeline":"celebration"}}},
                "timelines":{"celebration":{}}
            }),
        )?;
        clip(name, frames)?;
    }
    let library = work.library()?;
    let selection = |name: &str| victories::Selection {
        file: format!("battle/party/{name}/victory.jsonc"),
        costume: "test".into(),
    };
    let sources = ["default", "costume", "other"].map(selection);
    let first = (character(1)?, costume_key(1, 0)?, &sources[0]);
    let second = (character(1)?, costume_key(1, 1)?, &sources[1]);
    let third = (character(2)?, costume_key(2, 0)?, &sources[2]);
    let capture = || {
        crate::test_support::capture(&library, |s, d| {
            victories::capture(
                s,
                [first.clone(), second.clone(), third.clone()],
                d,
                &|| false,
            )
        })
    };
    let duration = |files: &Files, performances: &_, owner, costume| -> Result<Option<f32>> {
        let (prepared, selected) = victory::prepare(
            files,
            performances,
            character(owner)?,
            costume_key(owner, costume)?,
            &model,
        )?;
        assert!(selected.len() <= 1);
        Ok(selected
            .first()
            .map(|p| prepared.motions[&p.motion.clip].duration_frames))
    };
    let (files, performances) = capture()?;
    for (owner, costume, expected) in [
        (1, 0, Some(30.)),
        (1, 1, Some(60.)),
        (2, 0, Some(90.)),
        (1, 2, None),
    ] {
        assert_eq!(duration(&files, &performances, owner, costume)?, expected);
    }
    clip("costume", 120.)?;
    let (fresh, changed) = capture()?;
    assert_eq!(duration(&fresh, &changed, 1, 1)?, Some(120.));
    assert_eq!(duration(&files, &performances, 1, 1)?, Some(60.));
    let diagnostics = Diagnostics::default();
    let capture = |selections, cancel| {
        victories::capture(&mut library.snapshot(), selections, &diagnostics, &|| {
            cancel
        })
    };
    let alias = (first.0.clone(), first.1.clone(), second.2);
    assert!(capture(vec![first.clone(), alias], false).is_err());
    assert!(capture(vec![first.clone()], true).is_err());
    let file = "battle/party/default/victory.jsonc";
    let original = fs::read(work.path().join(file))?;
    let mut definition: serde_json::Value = serde_json::from_slice(&original)?;
    definition["costumes"]["test"]["injured-leader"] = json!("malformed optional performance");
    work.save(file, definition)?;
    let error = work
        .library()
        .err()
        .context("malformed unused victory was admitted")?;
    assert!(format!("{error:#}").contains(file));
    // Existing generations retain their validated metadata even after source edits.
    let diagnostics = Diagnostics::default();
    let selected = victories::capture(
        &mut library.snapshot(),
        [first, second],
        &diagnostics,
        &|| false,
    )?;
    assert_eq!(selected.ordinary.len(), 2);
    assert!(selected.groups.is_empty());
    assert!(diagnostics.entries().is_empty());
    work.write(file, original)?;
    work.save(victories::GROUPS, json!([false]))?;
    let error = work
        .library()
        .err()
        .context("malformed victory group was admitted")?;
    assert!(format!("{error:#}").contains(victories::GROUPS));
    Ok(())
}

#[test]
#[ignore = "requires a complete named library at RESONANCE_TEST_ASSETS; compares all arena rigs and runtime poses"]
fn named_arenas_prepare_native_rigs_and_poses() -> Result<()> {
    let library = named_library()?;
    let ids = library
        .document::<resonance_content::resources::NativeBindings<battle_stage::document::Definition>>(battle_stage::document::MAPPINGS)?
        .iter()
        .map(|(id, _)| u16::try_from(id).map_err(Into::into))
        .collect::<Result<BTreeSet<_>>>()?;
    // The Steam release has 84 packages in the 97 native arena slots.
    let arena_count = ids.len();
    ensure!(
        arena_count == 84,
        "expected 84 Steam arenas, got {arena_count}"
    );

    use resonance_content::battle_effect::document as effects;
    for path in [effects::COMMON, effects::TECHNIQUES] {
        let (files, _) =
            crate::test_support::capture(&library, |s, d| effects::capture(s, path, d, &|| false))?;
        let bank = effect_program::load(&files, path)?.context("named shared effect bank")?;
        for (&slot, model) in &bank.art.as_ref().context("shared effect art")?.models {
            resonance_game::battle::model::effect(
                &files,
                model,
                resonance_battle::ResourceId(u32::from(slot)),
                true,
            )
            .with_context(|| format!("{path} model {slot}"))?;
        }
        assert!(!files.diagnostics().has_errors());
    }
    let mut poses = 0;
    for id in ids {
        let (named, arena) = stage::prepare_named(
            &library,
            &library.native_key::<battle_stage::document::Definition>(u32::from(id))?,
            Diagnostics::new(true),
            || false,
        )?;
        let models = stage::Model::load(&named, &arena)?;
        assert_eq!(models.len(), arena.layers.len());
        for model in models.values() {
            for tick in [0, 1, 30, 300, 3600] {
                assert_eq!(model.pose(tick)?.len(), model.skeleton.bones.len());
                poses += 1;
            }
        }
        if let Some(effects) = &arena.effects {
            let bank = effect_program::load(&named, effects)?.context("named effects")?;
            if arena.recurring_interval.is_some() {
                resonance_battle::EffectLibrary::default().prepare(
                    &bank,
                    resonance_battle::ResourceId(9),
                    &[1],
                    Default::default(),
                    &mut |_| Ok(None),
                    named.diagnostics(),
                )?;
            }
        }
        assert!(!named.diagnostics().has_errors());
    }
    eprintln!("verified {arena_count} named arenas and {poses} native layer poses");
    Ok(())
}
