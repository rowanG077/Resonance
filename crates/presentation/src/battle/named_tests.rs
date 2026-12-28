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
    let root = std::env::var_os("RESONANCE_TEST_ASSETS")
        .map(std::path::PathBuf::from)
        .context("set RESONANCE_TEST_ASSETS to a current named library")?;
    Library::open(&root, &[])
}

#[test]
#[ignore = "requires a complete named library at RESONANCE_TEST_ASSETS; compares all formation bindings and shared battle rule consumers"]
fn named_shared_battle_rules_bind_original_encounters_and_controls() -> Result<()> {
    use resonance_content::{battle_rules, battle_ui, menu_data::MenuData};
    use resonance_game::battle::{encounter, recoil};
    let library = named_library()?;
    let mut snapshot = library.snapshot();
    let rules = battle_rules::capture(&mut snapshot, &|| false)?;
    let formations = snapshot.capture_catalogue::<battle_rules::Formation>(&|| false)?;
    ensure!(formations.len() == 1000, "incomplete formation fixture");
    battle_ui::document::capture(&mut snapshot, &Diagnostics::new(true), &|| false)?;
    // Menu data reads the gameplay catalogues as well as its own resources.
    resonance_content::preparation::gameplay(&mut snapshot, &Diagnostics::new(true), &|| false)?;
    resonance_content::preparation::menu_resources(
        &mut snapshot,
        &Diagnostics::new(true),
        &|| false,
    )?;
    let files = Files::from_snapshot(snapshot, || false, Diagnostics::new(true))?;
    let menu = MenuData::load(&files)?;
    let mut spawns = 0;
    let mut resources = 0;
    let mut unavailable = Vec::new();
    for id in 0..u16::try_from(formations.len())? {
        let key = library.native_key::<battle_rules::Formation>(u32::from(id))?;
        let current = encounter::enemies(&files, menu.monsters()?, std::slice::from_ref(&key));
        let current = match current {
            Err(error) => {
                assert_eq!(
                    format!("{error:#}"),
                    format!(
                        "formation {} requires missing enemy {} variant 3",
                        library.native_key::<battle_rules::Formation>(90)?,
                        library
                            .native_key::<resonance_content::battle_enemy::document::Entry>(191)?
                    )
                );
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
        let keys = ids
            .map(|id| library.native_key::<battle_rules::Formation>(id))
            .into_iter()
            .collect::<Result<Vec<_>>>()?;
        let combined = encounter::enemies(&files, menu.monsters()?, &keys)?;
        assert!(!combined.spawns.is_empty());
    }
    let current = recoil::Parameters::load(&files)?;
    for character in 1..=9 {
        let character = library.native_key::<resonance_content::characters::Entry>(character)?;
        for position in 0..=3 {
            current.guard_recovery_bonus(position, &character)?;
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
            current.profile(weight, &profile.traits);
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
        battle_event::document as events,
        battle_scene::document::{self as scenes, Kind},
        resources::NativeBindings,
    };
    let library = named_library()?;
    let mut readers = 0;
    let mut models = 0;
    for kind in [Kind::Technique, Kind::Skill] {
        let bindings = library.document::<NativeBindings<scenes::Definition>>(kind.mapping())?;
        ensure!(!bindings.is_empty(), "missing {kind:?} scenes");
        for (id, _) in bindings.iter() {
            let id = u16::try_from(id)?;
            let diagnostics = Diagnostics::new(true);
            let mut snapshot = library.snapshot();
            scenes::capture(&mut snapshot, kind, id, &diagnostics, &|| false)?;
            let files = Files::from_snapshot(snapshot, || false, diagnostics)?;
            let scene = scenes::load(&files, kind, id)?;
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
                    .with_context(|| format!("named {kind:?} {id} model {slot}"))?;
                models += 1;
            }
            // All source paths used above belong to the captured view, including
            // the merged mapping. Later disk edits cannot alter runtime loading.
            let mapping = files.document::<NativeBindings<scenes::Definition>>(kind.mapping())?;
            assert!(files.contains_key(&mapping.target(u32::from(id))?.entry_path()));
            assert!(!files.diagnostics().has_errors());
            readers += 1;
        }
    }
    let mut snapshot = library.snapshot();
    let diagnostics = Diagnostics::new(true);
    resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
    let files = Files::from_snapshot(snapshot, || false, diagnostics)?;
    let session = resonance_content::session::SessionData::load(&files)?;
    let party = resonance_events::party::Party::new(&session, Default::default())?;
    let mut poses = 0;
    for id in [2, 3] {
        let diagnostics = Diagnostics::new(true);
        let mut snapshot = library.snapshot();
        let scene = Arc::new(events::capture(
            &mut snapshot,
            &library.native_key::<events::Definition>(id)?,
            &diagnostics,
            &|| false,
        )?);
        let files = Files::from_snapshot(snapshot, || false, diagnostics)?;
        let prepared = resonance_game::battle::event::Prepared::load(&files, scene)?;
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
            for pose in model.attachments.clips.values() {
                for name in [model.names.first(), model.names.last()]
                    .into_iter()
                    .flatten()
                {
                    for tick in [0., 1., 30., 300.] {
                        pose.sample_matrix(name, tick)?;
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
    let selections = (1..=9)
        .flat_map(|character| {
            (0..=4)
                .filter(move |&costume| character != 9 || costume != 4)
                .map(move |costume| (character, costume))
        })
        .collect::<Vec<_>>();

    let mut total = 0;
    for (character, costume) in selections {
        let diagnostics = Diagnostics::new(true);
        let mut snapshot = library.snapshot();
        let owner = library.native_key::<resonance_content::characters::Entry>(character.into())?;
        let selected_costume = owned_key::<resonance_content::costumes::Entry>(
            &library,
            "bindings/costumes.jsonc",
            &owner,
            costume,
        )?;
        let model_key = library
            .catalogue::<resonance_content::costumes::Entry>()?
            .get(&selected_costume)?
            .battle
            .as_ref()
            .context("native costume has no battle model")?;
        let (selection, body) =
            models::capture_party(&mut snapshot, model_key, &diagnostics, &|| false)?;
        let performances = victories::capture(
            &mut snapshot,
            [(owner.clone(), selected_costume.clone(), &selection)],
            &diagnostics,
            &|| false,
        )?;
        let files = Files::from_snapshot(snapshot, || false, diagnostics)?;
        let model = victory_model(&files, &body, character)?;
        let selected_character = owner;
        let unselected_costume = owned_key::<resonance_content::costumes::Entry>(
            &library,
            "bindings/costumes.jsonc",
            &selected_character,
            if costume == 0 { 1 } else { 0 },
        )?;
        let (prepared, selected) = victory::prepare(
            &files,
            &performances,
            selected_character.clone(),
            selected_costume,
            &model,
        )?;
        assert_eq!(selected.len(), 5);
        assert!(
            victory::prepare(
                &files,
                &performances,
                selected_character,
                unselected_costume,
                &model
            )?
            .1
            .is_empty()
        );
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
    resonance_battle::ModelDefinition {
        tint: [64, 64, 64, 255],
        defeat_appearance: resonance_battle::DefeatAppearance::Retain,
        resource: resonance_battle::ResourceId(u32::from(character)),
        skeleton,
        body_spheres: vec![],
        reception_spheres: None,
        motions,
        secondary_motion: vec![],
        pose_attractions: Default::default(),
        initial: resonance_battle::Playback {
            clip: 0,
            frame: 0.,
            rate: 1.,
            repeat: true,
        },
        reactions: Default::default(),
        idle_motions: [Some(0), None],
        idle_expression: [0; 4],
        active_expression: [0; 4],
        forced_eye_frame: None,
        blinks: vec![],
        weapon_motion_slots: Default::default(),
        weapon_fallbacks: Default::default(),
        weapons: vec![],
        shadow: None,
        suppress_root_translation: [false; 3],
    }
}

#[test]
fn named_victory_keeps_character_costume_scope_and_current_clip_bytes() -> Result<()> {
    use resonance_content::{
        animation::{Bone, Motion, Skeleton},
        battle_victory::document as victories,
    };
    use resonance_game::battle::victory;
    let work = tempfile::tempdir()?;
    fs::write(
        work.path().join(resonance_content::library::DESCRIPTOR),
        &serde_json::to_vec(&resonance_content::library::Descriptor {
            version: resonance_content::library::VERSION,
            game: resonance_content::library::GAME.into(),
        })?,
    )?;
    let character = |id| resonance_content::characters::Key::new(format!("characters/test-{id}"));
    let costume_key =
        |owner, id| resonance_content::costumes::Key::new(format!("costumes/test-{owner}/{id}"));
    for id in [1, 2] {
        let key = character(id)?;
        let path = work.path().join(key.entry_path());
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(
            path,
            serde_json::to_vec(&serde_json::json!({"name":format!("Owner {id}")}))?,
        )?;
    }
    for (owner, id) in [(1, 0), (1, 1), (1, 2), (2, 0)] {
        let path = work.path().join(costume_key(owner, id)?.entry_path());
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(
            path,
            serde_json::to_vec(&serde_json::json!({"character":character(owner)?}))?,
        )?;
    }
    fs::create_dir_all(work.path().join("battle/victory"))?;
    fs::write(work.path().join(victories::GROUPS), br#"[]"#)?;
    for (name, frames) in [("default", 30.), ("costume", 60.), ("other", 90.)] {
        fs::create_dir_all(work.path().join(format!("battle/party/{name}")))?;
        let definition = serde_json::json!({
            "costumes":{"test":{"healthy-party":{"motion":format!("battle/party/{name}/victory.glb"),"timeline":"celebration"}}},
            "timelines":{"celebration":{}}
        });
        fs::write(
            work.path()
                .join(format!("battle/party/{name}/victory.jsonc")),
            serde_json::to_vec(&definition)?,
        )?;
        fs::write(
            work.path().join(format!("battle/party/{name}/victory.glb")),
            Motion {
                duration_frames: frames,
                tracks: vec![],
            }
            .encode(&Skeleton::single("root"))?,
        )?;
    }
    let library = Library::open(work.path(), &[])?;
    let skeleton = Skeleton {
        bones: vec![Bone {
            name: "root".into(),
            parent: None,
            parent_transform: None,
            shadow_bounds: true,
            bind: Default::default(),
        }],
    };
    let model = victory_definition(
        skeleton,
        [(
            0,
            Arc::new(Motion {
                duration_frames: 30.,
                tracks: vec![],
            }),
        )]
        .into(),
        1,
    );
    let selection = |name: &str| victories::Selection {
        file: format!("battle/party/{name}/victory.jsonc"),
        costume: "test".into(),
    };
    let default = selection("default");
    let costume = selection("costume");
    let other = selection("other");
    let capture = || -> Result<_> {
        let mut snapshot = library.snapshot();
        let diagnostics = Diagnostics::new(true);
        let performances = victories::capture(
            &mut snapshot,
            [
                (character(1)?, costume_key(1, 0)?, &default),
                (character(1)?, costume_key(1, 1)?, &costume),
                (character(2)?, costume_key(2, 0)?, &other),
            ],
            &diagnostics,
            &|| false,
        )?;
        let files = Files::from_snapshot(snapshot, || false, diagnostics)?;
        Ok((files, performances))
    };
    let (files, performances) = capture()?;
    for (owner, costume, duration) in [(1, 0, 30.), (1, 1, 60.), (2, 0, 90.)] {
        let (prepared, selected) = victory::prepare(
            &files,
            &performances,
            character(owner)?,
            costume_key(owner, costume)?,
            &model,
        )?;
        assert_eq!(selected.len(), 1);
        assert_eq!(
            prepared.motions[&selected[0].motion.clip].duration_frames,
            duration
        );
    }
    assert!(
        victory::prepare(
            &files,
            &performances,
            character(1)?,
            costume_key(1, 2)?,
            &model
        )?
        .1
        .is_empty()
    );
    fs::write(
        work.path().join("battle/party/costume/victory.glb"),
        Motion {
            duration_frames: 120.,
            tracks: vec![],
        }
        .encode(&Skeleton::single("root"))?,
    )?;
    let (fresh, changed) = capture()?;
    let (prepared, selected) =
        victory::prepare(&fresh, &changed, character(1)?, costume_key(1, 1)?, &model)?;
    assert_eq!(
        prepared.motions[&selected[0].motion.clip].duration_frames,
        120.
    );
    let (prepared, selected) = victory::prepare(
        &files,
        &performances,
        character(1)?,
        costume_key(1, 1)?,
        &model,
    )?;
    assert_eq!(
        prepared.motions[&selected[0].motion.clip].duration_frames,
        60.
    );
    assert!(
        victories::capture(
            &mut library.snapshot(),
            [
                (character(1)?, costume_key(1, 0)?, &default),
                (character(1)?, costume_key(1, 0)?, &costume)
            ],
            &Diagnostics::default(),
            &|| false
        )
        .is_err()
    );
    assert!(
        victories::capture(
            &mut library.snapshot(),
            [(character(1)?, costume_key(1, 0)?, &default)],
            &Diagnostics::default(),
            &|| true
        )
        .is_err()
    );
    let mut definition: serde_json::Value = serde_json::from_slice(&fs::read(
        work.path().join("battle/party/default/victory.jsonc"),
    )?)?;
    definition["costumes"]["test"]["injured-leader"] =
        serde_json::json!("malformed optional performance");
    fs::write(
        work.path().join("battle/party/default/victory.jsonc"),
        serde_json::to_vec(&definition)?,
    )?;
    let error = Library::open(work.path(), &[])
        .err()
        .context("malformed unused victory was admitted")?;
    assert!(format!("{error:#}").contains("battle/party/default/victory.jsonc"));
    // Existing generations retain their validated metadata even after source edits.
    let diagnostics = Diagnostics::default();
    let selected = victories::capture(
        &mut library.snapshot(),
        [
            (character(1)?, costume_key(1, 0)?, &default),
            (character(1)?, costume_key(1, 1)?, &costume),
        ],
        &diagnostics,
        &|| false,
    )?;
    assert_eq!(selected.ordinary.len(), 2);
    assert!(selected.groups.is_empty());
    assert!(diagnostics.entries().is_empty());
    definition["costumes"]["test"]
        .as_object_mut()
        .unwrap()
        .remove("injured-leader");
    fs::write(
        work.path().join("battle/party/default/victory.jsonc"),
        serde_json::to_vec(&definition)?,
    )?;
    fs::write(work.path().join(victories::GROUPS), br#"[false]"#)?;
    let error = Library::open(work.path(), &[])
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

    for path in [
        resonance_content::battle_effect::document::COMMON,
        resonance_content::battle_effect::document::TECHNIQUES,
    ] {
        let mut snapshot = library.snapshot();
        let diagnostics = Diagnostics::new(true);
        resonance_content::battle_effect::document::capture(
            &mut snapshot,
            path,
            &diagnostics,
            &|| false,
        )?;
        let files = Files::from_snapshot(snapshot, || false, diagnostics)?;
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
                effect_program::prepare(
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
