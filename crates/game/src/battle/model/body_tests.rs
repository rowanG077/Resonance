use super::*;
use crate::battle::{self, fixtures::native_battle};
use crate::menu_fixture as source;
use resonance_battle::{Actor, Affinity, Battle, BattleInput, Collider, Difficulty, ResourceId};
use resonance_content::animation::fixture::clip as animation;
use resonance_content::test_support::enemy_profile_body as profile;
use resonance_content::{
    animation::{Bone, Skeleton},
    battle_enemy::document::{self as enemy, Rules},
    battle_model::document::enemy::Captured,
    battle_profile,
    diagnostics::Diagnostics,
    monster::{Monster, MonsterStats},
};

fn enemy_key() -> enemy::Key {
    resonance_content::resources::Key::new("battle/enemies/test-enemy").unwrap()
}
fn body_skeleton() -> Skeleton {
    let mut skeleton = Skeleton::roots(["root", "body"]);
    skeleton.bones_mut()[1].parent = Some(0);
    skeleton
}

#[derive(Clone)]
struct Opponent {
    files: Files,
    monster: Monster,
    art: Captured,
    rules: Rules,
}

impl Opponent {
    fn actor(&self, variant: usize) -> Result<Actor> {
        battle::enemy::spawn(
            &self.monster,
            &self.rules,
            variant,
            Difficulty::Normal,
            None,
            &resonance_content::battle_rules::recoil(&self.files)?,
        )
    }

    fn prepare(&self) -> Result<(Actor, Arc<ModelDefinition>)> {
        let actor = self.actor(0)?;
        let rig = &self.art.body;
        let scene = &self.art.preview.parts[0].scene;
        let model = body(
            &self.files,
            rig,
            scene,
            &self.rules.profile,
            Some(motions(&self.files, scene, &rig.skeleton)?),
            (actor.side, actor.body.scale),
            (ResourceId(7), looping(0, 0.5)),
        )?;
        Ok((actor, Arc::new(model)))
    }

    fn load(&self) -> Result<Battle> {
        let (actor, model) = self.prepare()?;
        model.validate_bindings()?;
        native_battle(vec![actor])
    }
}

fn snapshot() -> Opponent {
    static SOURCE: std::sync::LazyLock<Opponent> =
        std::sync::LazyLock::new(|| capture_opponent().expect("capture enemy model fixture"));
    let mut fixture = SOURCE.clone();
    fixture.files = fixture.files.with_diagnostics(Diagnostics::default());
    fixture
}

fn capture_opponent() -> Result<Opponent> {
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
    let wounded = MonsterStats {
        initial_hp: 120,
        initial_tp: 20,
        ..stats.clone()
    };
    let recoil = resonance_content::battle_recoil::Table::fixture(source::character);
    let mesh = resonance_formats::gltf::pack_glb(
        &serde_json::json!({
            "asset":{"version":"2.0"},
            "nodes":[
                {"name":"root","extras":{"resonance_bone":0},"children":[1]},
                {"name":"body","extras":{"resonance_bone":1},"translation":[0,10,0]}
            ]
        }),
        &[],
    )?;
    // Publish one ordinary mod namespace and let capture bind the actual
    // model, motion slots and rules. The two HP variants share that artwork.
    use resonance_content::{
        battle_enemy::EntryRow,
        model_preview::{Key, ModelPreview},
    };
    use serde_json::json;
    let model = Key::new("models/previews/test-enemy")?;
    let monster = resonance_content::monster::Key::new("monsters/test-enemy")?;
    let mut profile = profile();
    profile.traits = Default::default();
    let (_root, library) = source::library_with(|root| {
        let mesh_path = format!("{model}/mesh.glb");
        std::fs::create_dir_all(root.join(format!("{model}/motion")))?;
        std::fs::write(root.join(&mesh_path), &mesh)?;
        let mut preview: ModelPreview = serde_json::from_value(json!({
            "scale":1., "elevation":0., "parts":[{"mesh":mesh_path}]
        }))?;
        let scene = &mut preview.parts[0].scene;
        scene.prepare_bones(mesh.clone().into())?;
        let skeleton = body_skeleton();
        for resource_slot in [0, 2, 3, 4, 7, 9, 21, 300, 301] {
            let motion = animation(if resource_slot == 301 { 0. } else { 30. }, []);
            let path = format!("{model}/motion/{resource_slot}.glb");
            std::fs::write(root.join(&path), motion.encode(&skeleton)?)?;
            scene.clips.push(resonance_content::SceneClip {
                resource_slot,
                motion: path,
                duration_seconds: motion.duration_frames / 30.,
                ..Default::default()
            });
        }
        source::publish(
            root,
            json!({
                (resonance_content::battle_recoil::PATH): recoil,
                (model.entry_path()): preview,
                (monster.entry_path()): {
                    "number":49, "name":"enemy", "location":"", "category":"", "unseen_count_group":0,
                    "statistics":[stats,wounded], "grade":0, "attack_element":resonance_battle::Element::Fire,
                    "affinities":{"neutral":"immune","water":"weak","wind":"resistant",
                        "fire":"absorb","earth":"immune","darkness":"weak"}, "preview":model,
                },
                (enemy_key().entry_path()): {
                    "monster":monster, "artwork":{"model":model},
                    "rules":{
                        "body_collider":{"radius":35., "height":160.}, "profile":profile,
                        "actions":{"rows":[]}, "target_strategy":resonance_battle::TargetPolicy::Nearest,
                        "entry_row":EntryRow::Random, "guard_recovery_bonus":10,
                    }
                },
            }),
        )
    })?;
    let mut snapshot = library.snapshot();
    let captured = enemy::capture(&mut snapshot, &enemy_key(), &mut Default::default())?;
    snapshot.read(
        resonance_content::battle_recoil::PATH,
        resonance_content::preparation::JSON_LIMIT,
    )?;
    Ok(Opponent {
        files: Files::from_snapshot(snapshot)?,
        monster: library.catalogue()?.get(&captured.monster)?.clone(),
        art: captured.artwork.context("fixture enemy artwork")?,
        rules: captured.definition,
    })
}

#[test]
fn body_spacing_uses_scaled_body_markers_without_hurt_only_bones() -> Result<()> {
    let mut source = snapshot().art.body.skeleton;
    source.bones_mut()[0].name = "Mo07one_tail05".into();
    source.bones_mut()[1].name = "dm3_Bone_head".into();
    let mut radii = BTreeMap::new();
    let spheres = marker_spheres(&source, &radii, 1.5, &[b"mo"])?;
    assert_eq!(spheres.len(), 1);
    assert_eq!(spheres[0].bone, 0);
    assert_eq!(spheres[0].radius, 105.);
    radii.insert("Mo07one_tail05".to_owned(), 90.);
    let reception = marker_spheres(&source, &radii, 1.5, &[b"mo", b"dm"])?;
    assert_eq!(reception.len(), 2);
    assert_eq!(reception[0].radius, 135.);
    assert_eq!((reception[1].bone, reception[1].radius), (1, 45.));

    source.bones_mut()[0].name = "mon_hair".into();
    assert!(marker_spheres(&source, &radii, 1.5, &[b"mo"])?.is_empty());
    source.bones_mut()[0].name = "mo16_Bone_body".into();
    assert!(marker_spheres(&source, &radii, 1.5, &[b"mo"]).is_err());
    Ok(())
}

#[test]
fn pose_start_must_fit_the_bound_clip_even_with_an_extended_end() -> Result<()> {
    let (_, model) = snapshot().prepare()?;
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
    assert_eq!(bound.clip.model, model.resource);
    assert_eq!(bound.clip.clip, pose.clip);
    assert_eq!(bound.end, pose.end);
    assert!(action_pose_or_hold(&model, pose, true).is_err());
    pose.start += 1.;
    assert!(action_pose_or_hold(&model, pose, false).is_err());
    Ok(())
}

#[test]
fn normal_attack_and_recovery_only_skip_declared_empty_slots() -> Result<()> {
    let fixture = snapshot();
    let (_, model) = fixture.prepare()?;
    let track = serde_json::from_value(serde_json::json!({
        "duration": 12, "recovery": 3,
        "events": [[0, {"pose": {"clip": "slot-46"}}]],
        "recovery_pose": {"clip": "slot-47"}
    }))?;
    let recoil = resonance_content::battle_rules::recoil(&fixture.files)?;
    let prepare = |null_motions: std::collections::BTreeSet<u16>| {
        battle::normal::prepare(
            &battle::normal::Track {
                voices: false,
                manual_trails: false,
                model: Some(&model),
                empty: &|pose| null_motions.contains(&pose.clip),
            },
            &track,
            &mut battle::EffectBanks::mock([10]),
            &mut |_| Ok(None),
            resonance_battle::ResourceId(10),
            &recoil,
            None,
        )
    };
    assert!(prepare([46].into()).is_err());
    assert!(prepare([47].into()).is_err());
    let attack = prepare([46, 47].into())?;
    assert!(attack.events.is_empty());
    assert!(attack.recovery_pose.is_none());
    Ok(())
}

resonance_content::scenarios! {
    setup { let mut fixture = snapshot(); }
    sole_points_bind_each_local_offset_to_its_named_joint {
        let mut profile = serde_json::to_value(&fixture.rules.profile)?;
        profile["sole_points"] = serde_json::json!({
            "root": [[0, 0, -2]],
            "body": [[1, -3, 0], [4, 5, 6]]
        });
        fixture.rules.profile = serde_json::from_value(profile)?;
        let (_, model) = fixture.prepare()?;
        let points = model
            .sole_points
            .as_deref()
            .context("missing sole bindings")?;
        for expected in [(0, [0., 0., -2.]), (1, [1., -3., 0.]), (1, [4., 5., 6.])] {
            assert!(points.contains(&expected), "{points:?}");
        }
        fixture
            .rules
            .profile
            .sole_points
            .insert("missing-foot".into(), vec![[0.; 3]]);
        let error = fixture.prepare().unwrap_err();
        assert!(error.to_string().contains("missing-foot"), "{error:#}");
    }

    aerial_guard_override_preserves_alternate_hurt {
        let (_, model) = fixture.prepare()?;
        assert_eq!(model.reactions.guard, [Some(2), Some(4)]);
        let mut profile = serde_json::to_value(&fixture.rules.profile)?;
        assert!(profile.get("aerial_guard_motion").is_none());
        profile["aerial_guard_motion"] = "slot-300".into();
        fixture.rules.profile = serde_json::from_value(profile)?;
        let (_, model) = fixture.prepare()?;
        assert_eq!(model.reactions.guard, [Some(2), Some(300)]);
        assert_eq!(model.reactions.hurt, [Some(3), Some(4)]);

        // A single key at frame zero is a valid GLB, but cannot drive a battle clock.
        fixture.rules.profile.aerial_guard_motion = Some(301);
        let error = fixture.prepare().err().context("accepted a static guard")?;
        assert!(error.to_string().contains("aerial guard motion 301"));

        fixture.rules.profile.aerial_guard_motion = None;
        fixture.art.preview.parts[0]
            .scene
            .clips
            .retain(|clip| clip.resource_slot != 4);
        let (_, model) = fixture.prepare()?;
        assert_eq!(model.reactions.guard, [Some(2), None]);
        fixture.rules.profile.aerial_guard_motion = Some(4);
        assert!(fixture.prepare().is_err());
    }
}

#[test]
fn explicit_aerial_guard_requires_a_mapped_clip_on_each_secondary_layer() -> Result<()> {
    let Opponent { files, art, .. } = snapshot();
    let mut profile = profile();
    let mut secondary = battle_model::SecondaryBody {
        model_slot: 1,
        motion_offset: 1,
        model: battle_model::ModelPart {
            rig: art.body,
            layer_skeletons: Default::default(),
            layers: vec![art.preview.parts[0].clone(); 2],
        },
    };
    let mut prepare = |body: &battle_model::SecondaryBody, guard| {
        profile.aerial_guard_motion = guard;
        let mut ids = [ResourceId(8), ResourceId(9)].into_iter();
        battle::weapon::secondary_body(
            &files,
            body,
            |_, _| ids.next().unwrap(),
            None,
            looping(0, 0.5),
            &profile,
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
    let mut fixture = snapshot();
    fixture.rules.profile.traits.blend_from_current_pose = true;
    for disabled in [false, true] {
        fixture.rules.profile.traits.body_motion_disabled = disabled;
        let (mut actor, model) = fixture.prepare()?;
        assert!(model.reactions.blend_from_current_pose);
        actor.position = [300., 0., 0.];
        let mut party = actor.clone();
        party.side = Side::Party;
        party.control = resonance_battle::Control::Manual;
        party.position[0] = -300.;
        let mut battle = native_battle(vec![party, actor])?;
        battle.set_models(resonance_battle::Models::new(
            battle.actors(),
            vec![None, Some(model)],
            fixture.files.diagnostics().clone(),
        )?);
        use resonance_battle::{ActorId, CommonPose, ModelRequest::*, MotionBinding, Pose};
        let actor = ActorId::from_index(1)?;
        let motion = MotionBinding {
            model: ResourceId(7),
            clip: 3,
        };
        let play = Play {
            actor,
            motion,
            pose: Pose::default(),
        };
        let idle = Common {
            actor,
            pose: CommonPose::Idle,
        };
        for (request, expected_clip) in [(play, 3), (idle, if disabled { 3 } else { 0 })] {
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
    let fixture = snapshot();
    let (_, model) = fixture.prepare()?;
    let mut scene = fixture.art.preview.parts[0].scene.clone();
    let skeleton = &fixture.art.body.skeleton;
    let mut clip = scene.clips[0].clone();
    clip.resource_slot = 66;
    clip.motion = "motion/broken.glb".into();
    scene.clips.push(clip);
    let mut later = scene.clips[0].clone();
    later.resource_slot = 71;
    scene.clips.push(later);
    for paranoid in [false, true] {
        let mut files = fixture
            .files
            .clone()
            .with_diagnostics(Diagnostics::new(paranoid));
        files.insert("motion/broken.glb".into(), vec![0].into());
        let result = motions(&files, &scene, skeleton);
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
        assert!(activate(motions(&files, &scene, skeleton)?).is_err());
    }
    Ok(())
}

#[test]
fn low_health_enemy_entry_never_selects_the_party_weak_pose() -> Result<()> {
    let mut motions = BTreeMap::from([(0, animation(30., []).into())]);
    let entry = battle_profile::Entry {
        replacement_motion_rate: 0.5,
        ..Default::default()
    };
    let select = |side, motions: &Motions| {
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
    observe!("entry pose";
        select(Side::Enemy, &motions)?.clip => 0;
        select(Side::Party, &motions)?.clip => MotionRole::WeakIdle.id();
    );
    motions.remove(&0);
    assert!(select(Side::Enemy, &motions).is_err());
    Ok(())
}

#[test]
fn enemy_actor_preparation_is_independent_of_body_art() -> Result<()> {
    use Affinity::*;
    use resonance_battle::Element::*;
    let mut fixture = snapshot();
    fixture.rules.profile.initial_overlimit = 999;
    fixture.rules.guard_recovery_bonus = 25;
    fixture.art.preview.parts.clear();
    let profile = &fixture.rules.profile;
    let affinities = fixture.monster.affinities;
    let book = |weak| affinities.book_elements(weak).collect::<Vec<_>>();
    assert_eq!(book(true), [Water, Darkness]);
    assert_eq!(book(false), [Wind, Fire, Earth]);
    for (variant, expected) in [(0, (500, 90)), (1, (120, 20))] {
        let actor = fixture.actor(variant)?;
        observe!(format_args!("enemy variant {variant}");
            (actor.hp, actor.tp) => expected;
            actor.guard.break_pressure => profile.guard_pressure_limit;
            actor.guard.recovery_bonus => 25;
            actor.overlimit.charge() => 999;
            actor.equipment.base_element => fixture.monster.attack_element;
            actor.equipment.affinities => [Immune, Weak, Resistant, Absorb, Immune, Normal, Normal, Normal, Weak];
            actor.body.scale => profile.model_scale;
            actor.body.collider => Some(Collider::standing(35.,160.));
        );
        let mut active = native_battle(vec![actor])?;
        assert!(active.step(BattleInput::default())?.models.is_empty());
    }
    Ok(())
}

#[test]
fn enemy_art_validates_its_skeleton_and_omits_bad_blink_feedback() -> Result<()> {
    for paranoid in [false, true] {
        let mut fixture = snapshot();
        fixture.files = fixture.files.with_diagnostics(Diagnostics::new(paranoid));
        fixture.rules.profile.expressions =
            serde_json::from_str(r#"[{"texture":0,"frames":2,"blink":[1,2]}]"#)?;
        let prepared = fixture.prepare();
        if paranoid {
            assert!(prepared.is_err());
        } else {
            assert!(prepared?.1.blinks.is_empty());
            fixture.load()?.step(BattleInput::default())?;
        }
        assert!(!fixture.files.diagnostics().entries().is_empty());
    }

    for change in [
        |bone: &mut Bone| bone.name = "different".into(),
        |bone: &mut Bone| bone.parent = Some(1),
    ] {
        let mut fixture = snapshot();
        change(&mut fixture.art.body.skeleton.bones_mut()[1]);
        assert!(fixture.load().is_err());
    }
    let mut fixture = snapshot();
    assert!(fixture.actor(2).is_err());
    let clips = &mut fixture.art.preview.parts[0].scene.clips;
    clips.push(clips[0].clone());
    assert!(fixture.load().is_err());
    Ok(())
}

#[test]
fn effect_pose_sharing_uses_indices_without_ignoring_transform_differences() {
    let primary = body_skeleton();
    let mut outline = primary.clone();
    outline.bones_mut()[1].name = "outline".into();
    assert!(shares_indexed_pose(&primary, &outline));
    outline.bones_mut()[1].bind.translation[0] = 0.000001;
    outline.bones_mut()[1].bind.scale[1] += f32::EPSILON;
    assert!(shares_indexed_pose(&primary, &outline));
    outline.bones_mut()[1].parent = None;
    assert!(!shares_indexed_pose(&primary, &outline));
    outline.bones_mut()[1].parent = Some(0);
    outline.bones_mut()[1].bind.translation[0] = 1.;
    assert!(!shares_indexed_pose(&primary, &outline));
}

#[test]
#[ignore = "requires current RESONANCE_TEST_ASSETS with enemy 134 effect model"]
fn differently_named_effect_outline_uses_the_verified_indexed_pose() -> Result<()> {
    let library = crate::battle::fixtures::installed_assets()?;
    let key = library.native_key::<enemy::Entry>(134)?;
    let mut snapshot = library.prepare(
        resonance_content::diagnostics::Diagnostics::new(true),
        &|| false,
    );
    let captured = enemy::capture(&mut snapshot, &key, &mut Default::default())?;
    let art = captured
        .effects
        .as_ref()
        .context("missing effect bank")?
        .art
        .as_ref()
        .context("missing effect art")?;
    let files = Files::from_snapshot(snapshot)?;
    for part in art.models.values() {
        effect(&files, part, ResourceId(0), false)?;
        let mut invalid = part.as_ref().clone();
        invalid.rig.skeleton.bones_mut()[0].bind.translation[0] += 1.;
        assert!(effect(&files, &invalid, ResourceId(0), false).is_err());
    }
    Ok(())
}
