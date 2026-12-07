//! Prepare immutable battle artwork for scene-owned playback.
#[cfg(test)]
mod body_tests;
use anyhow::{Context, Result, ensure};
use resonance_battle::{Actor, ModelDefinition, Playback, Side};
use resonance_content::{
    ScenePart,
    animation::{Motion, Skeleton},
    battle_model,
    diagnostics::Diagnostics,
    media::Reader,
    prepared::Files,
};
use std::{collections::BTreeMap, sync::Arc};
mod effects;
pub(crate) use effects::{EffectCache, EffectModels};
#[cfg(test)]
pub(super) use effects::{fixture as effect_fixture, root_mesh};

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

impl ModelSetup {
    pub(super) fn new(resource: resonance_battle::ResourceId, initial: Playback) -> Self {
        Self {
            resource,
            initial,
            suppress_root_translation: [false; 3],
        }
    }
}

pub(super) fn looping(clip: u16, rate: f32) -> Playback {
    Playback::new(clip, 0., rate, true)
}

pub(super) fn idle(clip: u16) -> Playback {
    looping(
        clip,
        resonance_content::animation::FRAME_HZ / resonance_content::ANIMATION_HZ,
    )
}

pub(super) use resonance_content::battle_motion::MotionRole;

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
        .then_some(model.binding(clip))
}

/// Bind an effect to a joint on this actor, independent of carried slots.
pub(super) fn bone_effect(
    model: &ModelDefinition,
    bone: u16,
    appearance: resonance_battle::EffectAppearance,
    scale: Option<f32>,
) -> resonance_battle::AttackEvent {
    use resonance_battle::{AttackEvent, AttackOrigin};
    AttackEvent::EffectAt {
        appearance,
        origin: AttackOrigin::Bone(model.body_anchor(bone)),
        heading: None,
        scale,
        follow: false,
    }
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

/// Clip keys are local to the model that owns them.
pub type Motions = BTreeMap<u16, Arc<Motion>>;

pub(super) fn party_motions(
    files: &Files,
    source: &battle_model::Party,
    missing: &'static str,
) -> Result<Motions> {
    motions(
        files,
        source.parts.first().context(missing)?,
        &source.body.skeleton,
    )
}

/// Admit clips independently; the initial pose is required when the model is constructed.
pub(super) fn motions(files: &Files, scene: &ScenePart, skeleton: &Skeleton) -> Result<Motions> {
    skeleton.validate()?;
    read_motions(files, scene, skeleton, "battle", Some(files.diagnostics()))
}

/// Body clips are independently optional. Weapon and effect layers need every
/// declared clip because their schedules can select any one during playback.
pub(super) fn read_motions(
    mut reader: impl Reader,
    scene: &ScenePart,
    skeleton: &Skeleton,
    kind: &str,
    diagnostics: Option<&Diagnostics>,
) -> Result<Motions> {
    let mut motions = BTreeMap::new();
    for (index, clip) in scene.clips.iter().enumerate() {
        let slot = clip.resource_slot;
        let decoded = scene.motion_for_skeleton(index, &mut reader, skeleton);
        let motion = if let Some(log) = diagnostics {
            let decoded = decoded.with_context(|| format!("clip {slot} ({})", clip.motion));
            let Some(motion) = log.attempt("battle motion", decoded)? else {
                continue;
            };
            motion
        } else {
            decoded?
        };
        ensure!(
            motions.insert(slot, motion).is_none(),
            "duplicate {kind} motion slot"
        );
    }
    Ok(motions)
}

pub(super) fn validate_aerial_guard(motions: &Motions, clip: u16) -> Result<()> {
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
    scene: &ScenePart,
    profile: &resonance_content::battle_profile::ProfileBody,
    motions: Motions,
    actor: &Actor,
    setup: ModelSetup,
) -> Result<ModelDefinition> {
    rig.skeleton.validate()?;
    ensure!(
        scene.matches_skeleton(&rig.skeleton),
        "battle body bindings differ from the shared model"
    );
    if let Some(id) = profile.aerial_guard_motion {
        validate_aerial_guard(&motions, id)?;
    }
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
    let spheres = |prefixes| {
        marker_spheres(
            &rig.skeleton,
            &profile.marker_radii,
            actor.body.scale,
            prefixes,
        )
    };
    let mut model = ModelDefinition {
        sole_points: (!sole_points.is_empty()).then(|| Arc::from(sole_points)),
        tint: [64, 64, 64, profile.body_alpha],
        defeat_appearance: match (profile.death_motion, profile.traits.retain_defeated_body) {
            (0, false) => resonance_battle::DefeatAppearance::Fade,
            (0, true) if actor.side == Side::Enemy => resonance_battle::DefeatAppearance::Darken,
            _ => resonance_battle::DefeatAppearance::Retain,
        },
        secondary_motion: scene.secondary_motion.prepare(&scene.bone_names)?,
        suppress_root_translation: setup.suppress_root_translation,
        idle_expression: profile.expression_frames(|e| e.idle),
        active_expression: profile.expression_frames(|e| e.active),
        blinks,
        shadow: profile.shadow,
        body_spheres: spheres(&[b"mo"])?,
        reception_spheres: Some(spheres(&[b"mo", b"dm"])?),
        motions,
        ..ModelDefinition::new(setup.resource, rig.skeleton.clone(), setup.initial)
    };
    model.bind_reactions(profile, actor.side);
    for clip in &scene.clips {
        if model.motions.contains_key(&clip.resource_slot) {
            model.bind_pose_attractions(
                clip.resource_slot,
                &clip.pose_chains,
                &scene.secondary_motion,
            )?;
        }
    }
    Ok(model)
}

fn marker_spheres(
    skeleton: &Skeleton,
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
                   skeleton: &Skeleton,
                   read: &mut dyn Reader|
     -> Result<_> {
        let scene = &layer.scene;
        let motions = read_motions(read, scene, skeleton, "effect", None)?;
        let model = resonance_battle::PreparedEffectModel::new(Arc::new(
            resonance_battle::EffectModelDefinition {
                resource,
                skeleton: skeleton.clone(),
                motions,
                secondary_motion: scene.secondary_motion.prepare(&scene.bone_names)?,
            },
        ))?;
        if animate_layers && let Some((_, clip)) = layer.selected_clip()? {
            model.with_playback(looping(clip.resource_slot, 1.))
        } else {
            Ok(model)
        }
    };
    let mut independent = Vec::new();
    for layer in &part.layers {
        let declared = part.layer_skeletons.get(&layer.scene.resource);
        let expected = declared.unwrap_or(&part.rig.skeleton);
        let skeleton = Skeleton::from_glb(&read.read(&layer.scene.mesh)?)?;
        ensure!(
            layer.scene.matches_skeleton(&skeleton) && shares_indexed_pose(expected, &skeleton),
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
            let timing =
                |clip: &resonance_content::SceneClip| (clip.resource_slot, clip.duration_ticks());
            ensure!(
                primary
                    .clips
                    .iter()
                    .map(timing)
                    .eq(layer.scene.clips.iter().map(timing)),
                "shared effect layer playback differs"
            );
        }
    }
    prepare(&part.layers[0], &part.rig.skeleton, &mut read)?.with_layers(independent)
}

/// Effect layers consume indexed poses. Labels may differ between the body and
/// outline, but every index must represent the same rest transform and parent.
fn shares_indexed_pose(primary: &Skeleton, layer: &Skeleton) -> bool {
    // Independently exported body/outline matrices acquire small differences
    // when decomposed into TRS. Compare their pose, not float serialization.
    const REST_POSE_TOLERANCE: f32 = 0.0001;
    let channels = |pose: resonance_content::animation::Transform| {
        pose.translation
            .into_iter()
            .chain(pose.rotation)
            .chain(pose.scale)
    };
    primary.bones.len() == layer.bones.len()
        && primary.bones.iter().zip(&layer.bones).all(|(a, b)| {
            a.parent == b.parent
                && channels(a.bind)
                    .zip(channels(b.bind))
                    .all(|(a, b)| (a - b).abs() <= REST_POSE_TOLERANCE)
        })
}
