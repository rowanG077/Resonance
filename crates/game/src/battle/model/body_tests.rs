use super::*;
use crate::battle;
use crate::menu_fixture as source;
use resonance_battle::{
    Affinity, Battle, BattleInput, Collider, Difficulty, PreparedBattle, ResourceId,
};
use resonance_content::test_support::enemy_profile_body as profile;
use resonance_content::{
    animation::{Bone, Skeleton, Transform},
    battle_model::Enemy,
    battle_profile,
    monster::{Monster as MonsterRecord, MonsterStats},
};

type Monster = MonsterRecord<resonance_content::model_preview::ModelPreview>;
fn enemy_key() -> resonance_content::battle_enemy::document::Key {
    resonance_content::resources::Key::new("battle/enemies/test-enemy").unwrap()
}
fn rules(files: &Files) -> Result<resonance_content::battle_enemy::document::Rules> {
    Ok(files
        .json::<resonance_content::battle_enemy::document::Entry>(&enemy_key().entry_path())?
        .rules)
}
fn with_diagnostics(files: &Files, paranoid: bool) -> Result<Files> {
    let mut snapshot = files.library().context("fixture namespace")?.snapshot();
    snapshot.reuse(Arc::new(files.clone()))?;
    for (path, _) in files.iter() {
        snapshot.read(path, resonance_content::preparation::ASSET_LIMIT)?;
    }
    Files::from_snapshot(
        snapshot,
        || false,
        resonance_content::diagnostics::Diagnostics::new(paranoid),
    )
}

fn setup(resource: u32) -> ModelSetup {
    ModelSetup {
        resource: ResourceId(resource),
        initial: Playback {
            clip: 0,
            frame: 0.,
            rate: 0.5,
            repeat: true,
        },
        suppress_root_translation: [false; 3],
    }
}

fn prepare_body(
    files: &Files,
    monster: &Monster,
    source: &Enemy,
    definition: &resonance_content::battle_enemy::document::Rules,
    variant: usize,
    setup: ModelSetup,
) -> Result<(Actor, Arc<ModelDefinition>)> {
    let statistics = monster
        .statistics
        .get(variant)
        .context("missing fixture variant")?;
    let actor = battle::enemy::actor(
        monster,
        &definition.profile,
        definition.body_collider,
        definition.guard_recovery_bonus,
        battle::enemy::statistics(statistics, Difficulty::Normal),
        &battle::recoil::Parameters::load(files)?,
    )?;
    let model = body(
        files,
        &source.body,
        &monster.preview.parts[0].scene,
        &definition.profile,
        motions(
            files,
            &monster.preview.parts[0].scene,
            &source.body.skeleton,
        )?,
        &actor,
        setup,
    )?;
    Ok((actor, model))
}

fn snapshot() -> Result<(Files, Monster, Enemy)> {
    let stats = MonsterStats {
        hp: 500,
        initial_hp: 0,
        tp: 90,
        initial_tp: 0,
        attack: 100,
        thrust: 80,
        defense: 30,
        intelligence: 40,
        accuracy: 50,
        evasion: 20,
        luck: 25,
        level: 10,
        experience: 0,
        gald: 0,
    };
    let mut monster = Monster {
        data: resonance_content::monster::Data {
            unseen_count_group: 0,
            number: 49,
            name: "enemy".into(),
            category: String::new(),
            location: String::new(),
            statistics: vec![
                stats.clone(),
                MonsterStats {
                    initial_hp: 120,
                    initial_tp: 20,
                    ..stats
                },
            ],
            drops: [const { None }; 2],
            drop_chances: [0; 2],
            bonus_drops: Default::default(),
            grade: 0,
            steal: None,
            steal_chance: 0,
            attack_element: Some(resonance_battle::Element::Fire),
            affinities: [0, 1, 2, 3, 4, -1, 8, 0, 0],
            weaknesses: vec![],
            resistances: vec![],
        },
        preview: serde_json::from_value(serde_json::json!({
            "scale":1.,"elevation":0.,"hidden_geometry":[],"behavior":null,"parts":[{
                "resource":0,"mesh":"models/previews/test-enemy/mesh.glb","textures":[],"materials":[],
                    "translation":[0.,0.,0.],"clips":[],"autoplay":false,"texture_animations":[],
                    "attached_to":null,"additive":false}]
        }))?,
    };
    let mut files = Files::default();
    let mesh = resonance_asset_writer::gltf::pack_glb(
        &serde_json::json!({
            "asset":{"version":"2.0"},
            "nodes":[
                {"name":"root","extras":{"resonance_bone":0},"children":[1]},
                {"name":"body","extras":{"resonance_bone":1},"translation":[0,10,0]}
            ]
        }),
        &[],
    )?;
    monster.preview.parts[0].scene.prepare_bones(&mesh)?;
    files.insert("models/previews/test-enemy/mesh.glb".into(), mesh.into());
    files.insert(
        resonance_content::battle_recoil::PATH.into(),
        serde_json::to_vec(&resonance_content::battle_rules::Recoil {
            impulses: (0..19)
                .map(|id| {
                    (
                        id,
                        resonance_content::battle_rules::RecoilImpulse {
                            horizontal: 0.,
                            vertical: 0.,
                        },
                    )
                })
                .collect(),
            suppression_distance: 0.,
            guard_speed: 3.,
            light_vertical_scale: 1.15,
            heavy_vertical_scale: 0.75,
            guard_recovery: resonance_content::battle_recoil::GuardRecovery {
                base_chance: 75,
                variation: 4,
                position_bonuses: [0, 0, 5, 25, 10, 10, 10],
            },
            default_guard_recovery_bonuses: [(1, 0), (2, 5), (3, 25), (4, 10)]
                .into_iter()
                .map(|(id, bonus)| (source::character(id), bonus))
                .collect(),
        })?
        .into(),
    );
    for slot in [0, 2, 3, 4, 7, 9, 21, 300, 301] {
        let motion = Motion {
            duration_frames: if slot == 301 { 0. } else { 30. },
            tracks: vec![],
        };
        let path = format!("models/previews/test-enemy/motion/{slot}.glb");
        files.insert(
            path.clone(),
            motion
                .encode(&resonance_content::animation::Skeleton {
                    bones: ["root", "body"]
                        .into_iter()
                        .enumerate()
                        .map(|(index, name)| resonance_content::animation::Bone {
                            name: name.into(),
                            parent: (index == 1).then_some(0),
                            parent_transform: None,
                            shadow_bounds: true,
                            bind: Default::default(),
                        })
                        .collect(),
                })?
                .into(),
        );
        monster.preview.parts[0]
            .scene
            .clips
            .push(resonance_content::SceneClip {
                joints: Default::default(),
                resource_slot: slot,
                motion: path,
                duration_seconds: motion.duration_frames / 30.,
                animation_resource: None,
                pose_chains: vec![],
            });
    }
    let mut profile = profile();
    profile.traits = Default::default();
    let preview_key = resonance_content::model_preview::Key::new("models/previews/test-enemy")?;
    let monster_key = resonance_content::monster::Key::new("monsters/test-enemy")?;
    let entry = resonance_content::battle_enemy::document::Entry {
        monster: monster_key.clone(),
        rules: resonance_content::battle_enemy::document::Rules {
            variant_changes: Vec::new(),
            periodic_spell: None,
            body_collider: battle_profile::StandingCollider {
                radius: 35.,
                height: 160.,
            },
            null_motions: Default::default(),
            profile: battle_profile::Profile {
                body: profile,
                voices: None,
            },
            weapon_visibility: Default::default(),
            actions: Default::default(),
            target_strategy: Some(resonance_battle::TargetPolicy::Nearest),
            entry_row: resonance_content::battle_enemy::EntryRow::Random,
            guard_recovery_bonus: 10,
            presentation: None,
        },
        artwork: Some(serde_json::from_value(
            serde_json::json!({"model":preview_key}),
        )?),
        effects: None,
    };
    let (_root, library) = source::library_with(|root| {
        for (path, bytes) in files.iter() {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::write(path, bytes)?;
        }
        source::write(root, &preview_key.entry_path(), &monster.preview)?;
        source::write(
            root,
            &monster_key.entry_path(),
            &MonsterRecord {
                data: monster.data,
                preview: preview_key,
            },
        )?;
        source::write(root, &enemy_key().entry_path(), &entry)
    })?;
    let mut snapshot = library.snapshot();
    let captured = resonance_content::battle_enemy::document::capture(
        &mut snapshot,
        &enemy_key(),
        &Default::default(),
        &|| false,
    )?;
    snapshot.read(
        resonance_content::battle_recoil::PATH,
        resonance_content::preparation::JSON_LIMIT,
    )?;
    let artwork = captured.artwork.context("fixture enemy artwork")?;
    let monster = Monster {
        data: library
            .catalogue::<MonsterRecord>()?
            .get(&monster_key)?
            .data
            .clone(),
        preview: artwork.preview,
    };
    let files = Files::from_snapshot(snapshot, || false, Default::default())?;
    let source = artwork.source;
    Ok((files, monster, source))
}

#[test]
fn body_spacing_uses_scaled_body_markers_without_hurt_only_bones() -> Result<()> {
    let (_, _, mut source) = snapshot()?;
    source.body.skeleton.bones[0].name = "Mo07one_tail05".into();
    source.body.skeleton.bones[1].name = "dm3_Bone_head".into();
    let mut radii = BTreeMap::new();
    let spheres = marker_spheres(&source.body.skeleton, &radii, 1.5, &[b"mo"])?;
    assert_eq!(spheres.len(), 1);
    assert_eq!(spheres[0].bone, 0);
    assert_eq!(spheres[0].radius, 105.);
    radii.insert("Mo07one_tail05".to_owned(), 90.);
    let reception = marker_spheres(&source.body.skeleton, &radii, 1.5, &[b"mo", b"dm"])?;
    assert_eq!(reception.len(), 2);
    assert_eq!(reception[0].radius, 135.);
    assert_eq!((reception[1].bone, reception[1].radius), (1, 45.));

    source.body.skeleton.bones[0].name = "mon_hair".into();
    assert!(marker_spheres(&source.body.skeleton, &radii, 1.5, &[b"mo"])?.is_empty());
    source.body.skeleton.bones[0].name = "mo16_Bone_body".into();
    assert!(marker_spheres(&source.body.skeleton, &radii, 1.5, &[b"mo"]).is_err());
    Ok(())
}

#[test]
fn pose_start_must_fit_the_bound_clip_even_with_an_extended_end() -> Result<()> {
    let (files, monster, enemy) = snapshot()?;
    let (_, model) = prepare_body(&files, &monster, &enemy, &rules(&files)?, 0, setup(7))?;
    let duration = model.motions[&0].duration_frames;
    let mut pose = resonance_content::battle_action::ActionPose {
        clip: 0,
        start: duration,
        end: Some(duration * 2.),
        rate: 0.5,
        blend: 0,
        repeat: false,
    };
    let bound = action_pose_or_hold(&model, pose, false)?.unwrap();
    assert_eq!(bound.motion.model, model.resource);
    assert_eq!(bound.motion.clip, pose.clip);
    assert_eq!(bound.end, pose.end);
    assert!(action_pose_or_hold(&model, pose, true).is_err());
    pose.start += 1.;
    assert!(action_pose_or_hold(&model, pose, false).is_err());
    Ok(())
}

#[test]
fn normal_attack_and_recovery_only_skip_declared_empty_slots() -> Result<()> {
    let (files, monster, enemy) = snapshot()?;
    let (_, model) = prepare_body(&files, &monster, &enemy, &rules(&files)?, 0, setup(7))?;
    let track = serde_json::from_value(serde_json::json!({
        "duration": 12, "recovery": 3,
        "events": [[0, {"pose": {"clip": "slot-46"}}]],
        "recovery_pose": {"clip": "slot-47"}
    }))?;
    let recoil = battle::recoil::Parameters::load(&files)?;
    let prepare = |null_motions| {
        battle::normal::prepare(
            &battle::normal::Resources {
                voices_enabled: false,
                model: Some(&model),
                null_motions: &null_motions,
                common: &battle::EffectResource::empty(10),
                tints: None,
                recoil: &recoil,
            },
            &track,
            &mut battle::ActionResources::default(),
            &mut |_| Ok(None),
        )
    };
    assert!(prepare([46].into()).is_err());
    assert!(prepare([47].into()).is_err());
    let attack = prepare([46, 47].into())?;
    assert!(attack.events.is_empty());
    assert!(attack.recovery_pose.is_none());
    Ok(())
}

#[test]
fn sole_points_bind_each_local_offset_to_its_named_joint() -> Result<()> {
    let (files, monster, enemy) = snapshot()?;
    let mut source = rules(&files)?;
    let mut profile = serde_json::to_value(&source.profile)?;
    profile["sole_points"] = serde_json::json!({
        "root": [[0, 0, -2]],
        "body": [[1, -3, 0], [4, 5, 6]]
    });
    source.profile = serde_json::from_value(profile)?;
    let (_, model) = prepare_body(&files, &monster, &enemy, &source, 0, setup(7))?;
    let points = model
        .sole_points
        .as_deref()
        .context("missing sole bindings")?;
    for expected in [(0, [0., 0., -2.]), (1, [1., -3., 0.]), (1, [4., 5., 6.])] {
        assert!(points.contains(&expected), "{points:?}");
    }
    source
        .profile
        .sole_points
        .insert("missing-foot".into(), vec![[0.; 3]]);
    let error = prepare_body(&files, &monster, &enemy, &source, 0, setup(7)).unwrap_err();
    assert!(error.to_string().contains("missing-foot"), "{error:#}");
    Ok(())
}

#[test]
fn aerial_guard_override_preserves_alternate_hurt() -> Result<()> {
    let (files, mut monster, enemy) = snapshot()?;
    let mut source = rules(&files)?;
    let (_, model) = prepare_body(&files, &monster, &enemy, &source, 0, setup(7))?;
    assert_eq!(model.reactions.guard, [Some(2), Some(4)]);
    let mut profile = serde_json::to_value(&source.profile)?;
    assert!(profile.get("aerial_guard_motion").is_none());
    profile["aerial_guard_motion"] = "slot-300".into();
    source.profile = serde_json::from_value(profile)?;
    let (_, model) = prepare_body(&files, &monster, &enemy, &source, 0, setup(7))?;
    assert_eq!(model.reactions.guard, [Some(2), Some(300)]);
    assert_eq!(model.reactions.hurt, [Some(3), Some(4)]);

    // A single key at frame zero is a valid GLB, but cannot drive a battle clock.
    source.profile.aerial_guard_motion = Some(301);
    let error = prepare_body(&files, &monster, &enemy, &source, 0, setup(7))
        .err()
        .context("accepted a static guard")?;
    assert!(error.to_string().contains("aerial guard motion 301"));

    source.profile.aerial_guard_motion = None;
    monster.preview.parts[0]
        .scene
        .clips
        .retain(|clip| clip.resource_slot != 4);
    let (_, model) = prepare_body(&files, &monster, &enemy, &source, 0, setup(7))?;
    assert_eq!(model.reactions.guard, [Some(2), None]);
    source.profile.aerial_guard_motion = Some(4);
    assert!(prepare_body(&files, &monster, &enemy, &source, 0, setup(7)).is_err());
    Ok(())
}

#[test]
fn explicit_aerial_guard_requires_a_mapped_clip_on_each_secondary_layer() -> Result<()> {
    let (files, monster, enemy) = snapshot()?;
    let mut secondary = battle_model::SecondaryBody {
        model_slot: 1,
        motion_offset: 1,
        model: battle_model::ModelPart {
            rig: enemy.body,
            layer_skeletons: Default::default(),
            layers: vec![monster.preview.parts[0].clone(); 2],
        },
    };
    let prepare = |body: &battle_model::SecondaryBody, guard| {
        battle::weapon::secondary_body(
            &files,
            body,
            &[ResourceId(8), ResourceId(9)],
            None,
            setup(7).initial,
            guard,
        )
    };
    prepare(&secondary, None)?; // No mapped slot 5 for the implicit guard.
    prepare(&secondary, Some(2))?;
    assert!(prepare(&secondary, Some(300)).is_err()); // Static slot 301.
    secondary.model.layers[1]
        .scene
        .clips
        .retain(|clip| clip.resource_slot != 3);
    assert!(prepare(&secondary, Some(2)).is_err());
    assert!(prepare(&secondary, Some(u16::MAX)).is_err());
    Ok(())
}

#[test]
fn body_motion_disabled_preserves_controller_pose_when_returning_to_idle() -> Result<()> {
    let (files, monster, enemy) = snapshot()?;
    let mut source = rules(&files)?;
    source.profile.traits.blend_from_current_pose = true;
    for disabled in [false, true] {
        source.profile.traits.body_motion_disabled = disabled;
        let (mut actor, model) = prepare_body(&files, &monster, &enemy, &source, 0, setup(7))?;
        assert!(model.reactions.blend_from_current_pose);
        actor.position = [300., 0., 0.];
        let mut party = actor.clone();
        party.side = Side::Party;
        party.control = resonance_battle::Control::Manual;
        party.position[0] = -300.;
        let mut battle = PreparedBattle::new(
            vec![(party, Default::default()), (actor, Default::default())],
            Default::default(),
            1,
        )?
        .finish()?;
        battle.set_models(resonance_battle::Models::new(
            battle.actors(),
            vec![None, Some(model)],
            BTreeMap::new(),
            files.diagnostics().clone(),
        )?);
        let actor = resonance_battle::ActorId::from_index(1)?;
        for (request, expected_clip) in [
            (
                resonance_battle::ModelRequest::Play {
                    actor,
                    motion: resonance_battle::MotionBinding {
                        model: ResourceId(7),
                        clip: 3,
                    },
                    pose: resonance_battle::Pose::default(),
                },
                3,
            ),
            (
                resonance_battle::ModelRequest::Common {
                    actor,
                    pose: resonance_battle::CommonPose::Idle,
                },
                if disabled { 3 } else { 0 },
            ),
        ] {
            let mut frame = battle.step(BattleInput::default())?;
            frame.model_requests.push(request);
            battle.advance_models(&mut frame, resonance_battle::BattleClock::Running, true)?;
            assert_eq!(frame.models[0].clip, expected_clip);
        }
    }
    Ok(())
}

#[test]
fn optional_motion_failures_are_local_until_the_initial_clip_is_used() -> Result<()> {
    let (snapshot, monster, enemy) = snapshot()?;
    let (_actor, model) =
        prepare_body(&snapshot, &monster, &enemy, &rules(&snapshot)?, 0, setup(7))?;
    let mut scene = monster.preview.parts[0].scene.clone();
    let mut clip = scene.clips[0].clone();
    clip.resource_slot = 66;
    clip.motion = "motion/broken.glb".into();
    scene.clips.push(clip);
    let mut later = scene.clips[0].clone();
    later.resource_slot = 71;
    scene.clips.push(later);
    for paranoid in [false, true] {
        let mut files = with_diagnostics(&snapshot, paranoid)?;
        files.insert("motion/broken.glb".into(), vec![0].into());
        let result = motions(&files, &scene, &enemy.body.skeleton);
        if paranoid {
            assert!(format!("{:#}", result.unwrap_err()).contains("clip 66"));
            continue;
        }
        let admitted = result?;
        assert!(!admitted.contains_key(&66));
        assert!(admitted.contains_key(&71));
        assert!(files.diagnostics().entries()[0].message.contains("clip 66"));
        let activate = |motions| {
            let mut model = (*model).clone();
            model.motions = motions;
            model.validate_bindings()
        };
        activate(admitted)?;
        files.remove(&scene.clips[0].motion);
        assert!(activate(motions(&files, &scene, &enemy.body.skeleton)?).is_err());
    }
    Ok(())
}

#[test]
fn low_health_enemy_entry_never_selects_the_party_weak_pose() -> Result<()> {
    let mut motions = BTreeMap::from([(
        0,
        Motion {
            duration_frames: 30.,
            tracks: vec![],
        }
        .into(),
    )]);
    let entry = battle_profile::Entry {
        replacement_motion_rate: 0.5,
        ..Default::default()
    };
    let select = |side, motions: &BTreeMap<u16, Arc<Motion>>| {
        battle::entry::initial_playback(
            &mut resonance_battle::Random::new(1),
            &entry,
            &profile(),
            side,
            motions,
            (1, 100),
            false,
        )
    };
    assert_eq!(select(Side::Enemy, &motions)?.clip, 0);
    motions.insert(MotionRole::WeakIdle.id(), motions[&0].clone());
    assert_eq!(select(Side::Enemy, &motions)?.clip, 0);
    assert_eq!(
        select(Side::Party, &motions)?.clip,
        MotionRole::WeakIdle.id()
    );
    motions.remove(&0);
    assert!(select(Side::Enemy, &motions).is_err());
    Ok(())
}

fn load(
    files: &Files,
    monster: &Monster,
    source: &Enemy,
    definition: &resonance_content::battle_enemy::document::Rules,
    variant: usize,
) -> Result<Battle> {
    let (actor, model) = prepare_body(files, monster, source, definition, variant, setup(7))?;
    model.validate_bindings()?;
    PreparedBattle::new(vec![(actor, Default::default())], Default::default(), 1)?.finish()
}

#[test]
fn enemy_actor_preparation_is_independent_of_body_art() -> Result<()> {
    let (files, mut monster, _) = snapshot()?;
    let mut source = rules(&files)?;
    let recoil = battle::recoil::Parameters::load(&files)?;
    source.profile.initial_overlimit = 999;
    source.guard_recovery_bonus = 25;
    monster.preview.parts.clear();
    for (variant, expected) in [(0, (500, 90)), (1, (120, 20))] {
        let actor = battle::enemy::actor(
            &monster,
            &source.profile,
            source.body_collider,
            source.guard_recovery_bonus,
            battle::enemy::statistics(&monster.statistics[variant], Difficulty::Normal),
            &recoil,
        )?;
        assert_eq!((actor.hp, actor.tp), expected);
        assert_eq!(
            actor.guard.break_pressure,
            source.profile.guard_pressure_limit
        );
        assert_eq!(actor.guard.recovery_bonus, 25);
        assert_eq!(actor.overlimit.charge(), 999);
        assert_eq!(actor.equipment.base_element, monster.attack_element);
        assert_eq!(
            &actor.equipment.affinities[..5],
            &[
                Affinity::Normal,
                Affinity::Weak,
                Affinity::Resistant,
                Affinity::Absorb,
                Affinity::Immune,
            ]
        );
        assert_eq!(actor.body.scale, source.profile.model_scale);
        assert_eq!(actor.body.collider, Some(Collider::standing(35., 160.)));
        let mut active =
            PreparedBattle::new(vec![(actor, Default::default())], Default::default(), 1)?
                .finish()?;
        assert!(active.step(BattleInput::default())?.models.is_empty());
    }
    Ok(())
}

#[test]
fn enemy_art_validates_its_skeleton_and_omits_bad_blink_feedback() -> Result<()> {
    let (files, monster, source) = snapshot()?;
    for paranoid in [false, true] {
        let candidate = with_diagnostics(&files, paranoid)?;
        let mut definition = rules(&candidate)?;
        definition.profile.expressions =
            serde_json::from_str(r#"[{"texture":0,"frames":2,"blink":[1,2]}]"#)?;
        let prepared = prepare_body(&candidate, &monster, &source, &definition, 0, setup(7));
        if paranoid {
            assert!(prepared.is_err());
        } else {
            assert!(prepared?.1.blinks.is_empty());
            load(&candidate, &monster, &source, &definition, 0)?.step(BattleInput::default())?;
        }
        assert!(!candidate.diagnostics().entries().is_empty());
    }
    let definition = rules(&files)?;
    for change in [
        |s: &mut Enemy| s.body.skeleton.bones[1].name = "different".into(),
        |s: &mut Enemy| s.body.skeleton.bones[1].parent = Some(1),
    ] {
        let mut changed = source.clone();
        change(&mut changed);
        assert!(load(&files, &monster, &changed, &definition, 0).is_err());
    }
    let mut duplicate = monster.clone();
    duplicate.preview.parts[0]
        .scene
        .clips
        .push(monster.preview.parts[0].scene.clips[0].clone());
    assert!(load(&files, &duplicate, &source, &definition, 0).is_err());
    assert!(load(&files, &monster, &source, &definition, 2).is_err());
    Ok(())
}

#[test]
fn effect_pose_sharing_uses_indices_without_ignoring_transform_differences() {
    let primary = Skeleton {
        bones: vec![
            Bone {
                name: "root".into(),
                parent: None,
                parent_transform: None,
                shadow_bounds: true,
                bind: Transform::default(),
            },
            Bone {
                name: "body".into(),
                parent: Some(0),
                parent_transform: None,
                shadow_bounds: true,
                bind: Transform::default(),
            },
        ],
    };
    let mut outline = primary.clone();
    outline.bones[1].name = "outline".into();
    assert!(shares_indexed_pose(&primary, &outline));
    outline.bones[1].bind.translation[0] = 0.000001;
    outline.bones[1].bind.scale[1] += f32::EPSILON;
    assert!(shares_indexed_pose(&primary, &outline));
    outline.bones[1].parent = None;
    assert!(!shares_indexed_pose(&primary, &outline));
    outline.bones[1].parent = Some(0);
    outline.bones[1].bind.translation[0] = 1.;
    assert!(!shares_indexed_pose(&primary, &outline));
}

#[test]
#[ignore = "requires current RESONANCE_TEST_ASSETS with enemy 134 effect model"]
fn differently_named_effect_outline_uses_the_verified_indexed_pose() -> Result<()> {
    let root = std::env::var_os("RESONANCE_TEST_ASSETS")
        .map(std::path::PathBuf::from)
        .context("set RESONANCE_TEST_ASSETS")?;
    let library = resonance_content::library::Library::open(&root, &[])?;
    let key = library.native_key::<resonance_content::battle_enemy::document::Entry>(134)?;
    let mut snapshot = library.snapshot();
    let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
    let captured = resonance_content::battle_enemy::document::capture(
        &mut snapshot,
        &key,
        &diagnostics,
        &|| false,
    )?;
    let art = captured
        .effects
        .context("missing effect bank")?
        .1
        .art
        .context("missing effect art")?;
    let files = Files::from_snapshot(snapshot, || false, diagnostics)?;
    for part in art.models.values() {
        effect(&files, part, ResourceId(0), false)?;
        let mut invalid = part.clone();
        invalid.rig.skeleton.bones[0].bind.translation[0] += 1.;
        assert!(effect(&files, &invalid, ResourceId(0), false).is_err());
    }
    Ok(())
}
