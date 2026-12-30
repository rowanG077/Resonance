//! Prepare immutable battle artwork for scene-owned playback.
#[cfg(test)]
mod body_tests;
use anyhow::{Context, Result, ensure};
use resonance_battle::{Actor, ModelDefinition, Playback, ReactionMotions, Side};
use resonance_content::{animation::Motion, battle_model, media::Reader, prepared::Files};
use std::{collections::BTreeMap, sync::Arc};
mod effects;
pub(crate) use effects::{EffectCache, EffectModels};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelSource {
    Party(resonance_content::characters::Key),
    Enemy(u8),
    /// Equipment or a battle-only weapon resource ID.
    Weapon(u16),
    /// Independent models and textures owned by a stored spell scene.
    Scene(u16),
}

/// Prepared presentation ID, entry playback and controller root-axis policy.
#[derive(Debug, Clone)]
pub struct ModelSetup {
    pub resource: resonance_battle::ResourceId,
    pub initial: Playback,
    pub suppress_root_translation: [bool; 3],
}

/// Named roles in battle animation catalogues. Resolve these only at preparation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MotionRole {
    Idle = 0,
    Walk = 1,
    Hurt = 3,
    Defeated = 7,
    Revival = 9,
    Chant = 11,
    Cast = 12,
    Jump = 14,
    Fall = 15,
    Landing = 16,
    Breakfall = 17,
    Stop = 18,
    Run = 19,
    Item = 20,
    EnemyVictory = 23,
    Entry = 24,
    WeakIdle = 26,
    Taunt = 27,
    Backstep = 28,
    Acquisition = 29,
}

impl MotionRole {
    pub fn id(self) -> u16 {
        self as u16
    }
}

pub(super) fn common_motion(
    model: Option<&ModelDefinition>,
    role: MotionRole,
) -> Option<resonance_battle::MotionBinding> {
    motion(model, role.id()).or_else(|| {
        (role == MotionRole::Run)
            .then(|| motion(model, MotionRole::Walk.id()))
            .flatten()
    })
}

/// Resolve a visual pose only when the actor has that artwork.
pub fn motion(
    model: Option<&ModelDefinition>,
    clip: u16,
) -> Option<resonance_battle::MotionBinding> {
    let model = model?;
    model
        .motions
        .contains_key(&clip)
        .then_some(resonance_battle::MotionBinding {
            model: model.resource,
            clip,
        })
}

/// Bind an authored pose without changing its playback settings.
pub(super) fn action_pose(
    model: Option<&ModelDefinition>,
    pose: resonance_content::battle_action::ActionPose,
) -> Result<resonance_battle::AttackPose> {
    model
        .context("action pose has no owner model")?
        .action_pose(pose)
}

/// Only an explicitly empty slot can keep the current animation running.
pub(super) fn action_pose_or_hold(
    model: &ModelDefinition,
    pose: resonance_content::battle_action::ActionPose,
    empty: bool,
) -> Result<Option<resonance_battle::AttackPose>> {
    if empty {
        ensure!(
            !model.motions.contains_key(&pose.clip),
            "motion {} is both present and authored empty",
            pose.clip
        );
        return Ok(None);
    }
    model
        .action_pose(pose)
        .map(Some)
        .with_context(|| format!("invalid action motion {}", pose.clip))
}

/// Admit clips independently; the initial pose is required when the model is constructed.
pub(super) fn motions(
    files: &Files,
    scene: &resonance_content::ScenePart,
    skeleton: &resonance_content::animation::Skeleton,
) -> Result<BTreeMap<u16, Arc<Motion>>> {
    skeleton.validate()?;
    let mut motions = BTreeMap::new();
    for (index, clip) in scene.clips.iter().enumerate() {
        let decoded = scene.motion_for_skeleton(index, files, skeleton);
        if let Some(motion) = files.diagnostics().attempt(
            "battle motion",
            decoded.with_context(|| format!("clip {} ({})", clip.resource_slot, clip.motion)),
        )? {
            ensure!(
                motions.insert(clip.resource_slot, motion).is_none(),
                "duplicate battle motion slot"
            );
        }
    }
    Ok(motions)
}

pub(super) fn validate_aerial_guard(motions: &BTreeMap<u16, Arc<Motion>>, clip: u16) -> Result<()> {
    let motion = motions
        .get(&clip)
        .with_context(|| format!("missing aerial guard motion {clip}"))?;
    ensure!(
        Playback::valid_duration(motion.duration_frames),
        "invalid duration for aerial guard motion {clip}"
    );
    Ok(())
}

/// Prepare artwork against an immutable actor; gameplay traits are already installed.
pub(super) fn body(
    files: &Files,
    rig: &battle_model::Rig,
    scene: &resonance_content::ScenePart,
    profile: &resonance_content::battle_profile::ProfileBody,
    motions: BTreeMap<u16, Arc<Motion>>,
    actor: &Actor,
    setup: ModelSetup,
) -> Result<Arc<ModelDefinition>> {
    rig.skeleton.validate()?;
    ensure!(
        rig.skeleton
            .bones
            .iter()
            .map(|bone| &bone.name)
            .eq(scene.bone_names.iter()),
        "battle body bindings differ from the shared model"
    );
    let clip = |id| motions.contains_key(&id).then_some(id);
    if let Some(id) = profile.aerial_guard_motion {
        validate_aerial_guard(&motions, id)?;
    }
    let hurt = if !profile.traits.suppress_hurt_motion {
        clip(MotionRole::Hurt.id())
    } else {
        None
    };
    let alternate = if !profile.traits.suppress_hurt_motion {
        clip(4).or(hurt)
    } else {
        None
    };
    let blend_from_current_pose = profile.traits.blend_from_current_pose;
    let reactions = if profile.traits.body_motion_disabled {
        ReactionMotions {
            blend_from_current_pose,
            ..Default::default()
        }
    } else {
        ReactionMotions {
            blend_from_current_pose,
            walk: clip(MotionRole::Walk.id()),
            run: clip(MotionRole::Run.id()),
            chant: clip(MotionRole::Chant.id()).or_else(|| clip(MotionRole::Cast.id())),
            chant_once: profile.casting.chant_once,
            chant_rate: profile.casting.release_rate,
            chant_loop_start: profile.casting.chant_loop_start,
            cast: clip(MotionRole::Cast.id()),
            cast_recovery: profile
                .casting
                .recovery_motion
                .and_then(|id| clip(u16::from(id))),
            jump: clip(MotionRole::Jump.id()),
            backstep: clip(MotionRole::Backstep.id()),
            taunt: clip(MotionRole::Taunt.id()),
            returning: clip(if actor.side == Side::Enemy {
                MotionRole::Walk.id()
            } else {
                MotionRole::Run.id()
            }),
            stopping: clip(MotionRole::Stop.id()),
            hurt: [hurt, alternate],
            guard: [clip(2), clip(profile.aerial_guard_motion.unwrap_or(4))],
            stunned: clip(21),
            breakfall: clip(MotionRole::Breakfall.id()),
            airborne: clip(MotionRole::Fall.id()),
            landing: clip(MotionRole::Landing.id()),
            rising: clip(5),
            rising_blend: 4,
            falling: clip(6),
            falling_blend: if matches!(
                profile.recoil_weight,
                resonance_content::battle_profile::RecoilWeight::Heavy
                    | resonance_content::battle_profile::RecoilWeight::Grounded
            ) {
                12
            } else {
                16
            },
            stagger_down: clip(MotionRole::Defeated.id()),
            stagger_get_up: clip(MotionRole::Revival.id()),
            down: clip(8),
            get_up: clip(10).or_else(|| clip(9)),
            defeated: (profile.death_motion != 0)
                .then(|| clip(u16::from(profile.death_motion)))
                .flatten()
                .or_else(|| {
                    clip(if profile.traits.retain_defeated_body {
                        MotionRole::Defeated.id()
                    } else {
                        MotionRole::Hurt.id()
                    })
                }),
        }
    };
    let blinks = files
        .diagnostics()
        .attempt("battle blink", profile.blinks())?
        .unwrap_or_default();
    let mut sole_points = Vec::new();
    for (name, points) in &profile.sole_points {
        let bone = rig
            .skeleton
            .bone(name)
            .with_context(|| format!("missing sole joint {name:?}"))?;
        sole_points.extend(points.iter().map(|&point| (bone, point)));
    }
    let mut model = ModelDefinition {
        sole_points: (!sole_points.is_empty()).then(|| Arc::from(sole_points)),
        pose_attractions: ModelDefinition::prepare_pose_attractions(&scene.secondary_motion),
        tint: [64, 64, 64, profile.body_alpha],
        defeat_appearance: match (profile.death_motion, profile.traits.retain_defeated_body) {
            (0, false) => resonance_battle::DefeatAppearance::Fade,
            (0, true) if actor.side == Side::Enemy => resonance_battle::DefeatAppearance::Darken,
            _ => resonance_battle::DefeatAppearance::Retain,
        },
        secondary_motion: scene.secondary_motion.prepare(&scene.bone_names)?,
        resource: setup.resource,
        initial: setup.initial,
        suppress_root_translation: setup.suppress_root_translation,
        reactions,
        idle_motions: if profile.traits.body_motion_disabled {
            [None; 2]
        } else {
            [
                clip(MotionRole::Idle.id()),
                if actor.side == Side::Party {
                    clip(MotionRole::WeakIdle.id())
                } else {
                    None
                },
            ]
        },
        idle_expression: profile.expression_frames(|e| e.idle),
        active_expression: profile.expression_frames(|e| e.active),
        forced_eye_frame: None,
        blinks,
        shadow: profile
            .shadow
            .map(|shadow| resonance_battle::ShadowDefinition {
                scale: shadow.scale,
                color: shadow.color,
            }),
        weapon_motion_slots: Default::default(),
        weapon_fallbacks: Default::default(),
        weapons: vec![],
        skeleton: rig.skeleton.clone(),
        body_spheres: marker_spheres(
            &rig.skeleton,
            &profile.marker_radii,
            actor.body.scale,
            &[b"mo"],
        )?,
        reception_spheres: Some(marker_spheres(
            &rig.skeleton,
            &profile.marker_radii,
            actor.body.scale,
            &[b"mo", b"dm"],
        )?),
        motions,
    };
    for clip in &scene.clips {
        if model.motions.contains_key(&clip.resource_slot) {
            model.bind_pose_attractions(
                clip.resource_slot,
                &clip.pose_chains,
                &scene.secondary_motion,
            )?;
        }
    }
    Ok(Arc::new(model))
}

fn marker_spheres(
    skeleton: &resonance_content::animation::Skeleton,
    radii: &BTreeMap<String, f32>,
    scale: f32,
    prefixes: &[&[u8; 2]],
) -> Result<Vec<resonance_battle::BodySphere>> {
    let mut spheres = Vec::new();
    for (bone, definition) in skeleton.bones.iter().enumerate() {
        let name = &definition.name;
        let Some(units) = resonance_content::battle_profile::marker_units(name, prefixes)? else {
            continue;
        };
        let radius = radii.get(name).copied().unwrap_or(f32::from(units) * 10.);
        spheres.push(resonance_battle::BodySphere {
            bone: bone.try_into().context("too many battle body bones")?,
            radius: radius * scale,
        });
    }
    Ok(spheres)
}

/// Prepare one verified ordinary or stored model, sharing its presentation resource.
pub fn effect(
    files: &Files,
    part: &resonance_content::battle_model::ModelPart,
    resource: resonance_battle::ResourceId,
    animate_layers: bool,
) -> Result<resonance_battle::PreparedEffectModel> {
    effect_from(part, resource, animate_layers, files)
}

fn effect_from(
    part: &resonance_content::battle_model::ModelPart,
    resource: resonance_battle::ResourceId,
    animate_layers: bool,
    mut read: impl Reader,
) -> Result<resonance_battle::PreparedEffectModel> {
    let primary = &part
        .layers
        .first()
        .context("missing effect model layer")?
        .scene;
    let prepare = |layer: &resonance_content::model_preview::PreviewPart,
                   skeleton: &resonance_content::animation::Skeleton,
                   read: &mut dyn Reader|
     -> Result<_> {
        let scene = &layer.scene;
        let mut motions = BTreeMap::new();
        for (index, clip) in scene.clips.iter().enumerate() {
            ensure!(
                motions
                    .insert(
                        clip.resource_slot,
                        scene.motion_for_skeleton(index, &mut *read, skeleton)?
                    )
                    .is_none(),
                "duplicate effect motion slot"
            );
        }
        let model = resonance_battle::PreparedEffectModel::new(Arc::new(
            resonance_battle::EffectModelDefinition {
                resource,
                skeleton: skeleton.clone(),
                motions,
                secondary_motion: scene.secondary_motion.prepare(&scene.bone_names)?,
            },
        ))?;
        if animate_layers && let Some((_, clip)) = layer.selected_clip()? {
            model.with_playback(Playback {
                clip: clip.resource_slot,
                frame: 0.,
                rate: 1.,
                repeat: true,
            })
        } else {
            Ok(model)
        }
    };
    let mut independent = Vec::new();
    for layer in &part.layers {
        let declared = part.layer_skeletons.get(&layer.scene.resource);
        let expected = declared.unwrap_or(&part.rig.skeleton);
        let skeleton =
            resonance_content::animation::Skeleton::from_glb(&read.read(&layer.scene.mesh)?)?;
        ensure!(
            skeleton
                .bones
                .iter()
                .map(|bone| &bone.name)
                .eq(layer.scene.bone_names.iter())
                && shares_indexed_pose(expected, &skeleton),
            "effect model layer bindings differ"
        );
        if declared.is_some() {
            ensure!(
                layer.attached_to.is_none(),
                "independent effect layer has an attachment"
            );
            independent.push(prepare(layer, expected, &mut read)?);
        } else {
            // Shared layers consume the primary indexed pose. Their GLBs can
            // differ because body and outline rigs use different joint names;
            // the playback slots and timing must still agree.
            ensure!(
                primary
                    .clips
                    .iter()
                    .map(|clip| (clip.resource_slot, clip.duration_ticks()))
                    .eq(layer
                        .scene
                        .clips
                        .iter()
                        .map(|clip| (clip.resource_slot, clip.duration_ticks()))),
                "shared effect layer playback differs"
            );
        }
    }
    prepare(&part.layers[0], &part.rig.skeleton, &mut read)?.with_layers(independent)
}

/// Effect layers consume indexed poses. Labels may differ between the body and
/// outline, but every index must represent the same rest transform and parent.
fn shares_indexed_pose(
    primary: &resonance_content::animation::Skeleton,
    layer: &resonance_content::animation::Skeleton,
) -> bool {
    // Independently exported body/outline matrices acquire small differences
    // when decomposed into TRS. Compare their pose, not float serialization.
    const REST_POSE_TOLERANCE: f32 = 0.0001;
    primary.bones.len() == layer.bones.len()
        && primary.bones.iter().zip(&layer.bones).all(|(a, b)| {
            a.parent == b.parent
                && a.bind
                    .translation
                    .iter()
                    .chain(&a.bind.rotation)
                    .chain(&a.bind.scale)
                    .zip(
                        b.bind
                            .translation
                            .iter()
                            .chain(&b.bind.rotation)
                            .chain(&b.bind.scale),
                    )
                    .all(|(a, b)| (a - b).abs() <= REST_POSE_TOLERANCE)
        })
}
