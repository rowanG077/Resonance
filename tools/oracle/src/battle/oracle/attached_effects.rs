//! Attachment matrices and their root placements publish in separate phases.
use super::{
    Observation, Trace, Witness,
    observation::{model_world, row_major},
};
use anyhow::{Context as ContextExt, Result};
use glam::{DMat3, DMat4, DVec3};
use resonance_content::Required;
use serde_json::Value;

/// Compare attachments in the current root frame. Source roots use the fixed
/// preceding publication, never a searched-for match. Missing actor admission
/// roots stay strict; retained model caches have separately verified validity.
pub(super) fn canonicalize(
    source: &Trace,
    frame: usize,
    source_side: bool,
    model: &mut Value,
) -> Result<()> {
    if model["attachment"]["kind"] != "bone" {
        return retained_parent(source, frame, source_side, model);
    }
    if !source_side {
        return Ok(());
    }
    let current_observation = source
        .frames
        .get(frame)
        .context("missing attachment publication frame")?;
    let previous_observation = if frame == 0 {
        let Some(previous) = source.setup.get("pre_admission_actors") else {
            return Ok(());
        };
        (previous["presentation_tick"]
            .as_u64()
            .and_then(|tick| tick.checked_add(1))
            == Some(current_observation.uint("presentation_tick")?))
        .require("attachment admission root is not the preceding observation")?;
        previous
    } else {
        &source.frames[frame - 1]
    };
    let actor = model["attachment"].uint("actor")?;
    let root = |observation: &Value| -> Result<([f64; 3], f64)> {
        let parent = observation
            .actor(actor)
            .context("bone attachment actor was not observed")?;
        let position = parent.vector("position")?;
        let heading = parent.number("heading")?;
        heading
            .is_finite()
            .require("invalid attachment actor heading")?;
        Ok((position, heading))
    };
    let (previous, previous_heading) = root(previous_observation)?;
    let (current, current_heading) = root(current_observation)?;
    let mut world = model_world(model)?;
    world.is_finite().require("invalid attached model matrix")?;
    let rotation = DMat3::from_rotation_y((current_heading - previous_heading).to_radians());
    world.matrix3 = rotation * world.matrix3;
    world.translation =
        rotation * (world.translation - DVec3::from_array(previous)) + DVec3::from_array(current);
    model["model"]["world"] = serde_json::to_value(row_major(world))?;
    Ok(())
}

const MODEL_KEY: &[&str] = &["owner", "bank", "member", "ordinal"];

/// A retained model joint has the current animation and preceding parent root.
/// Only translation is qualified here; changing parent bases remain strict.
fn retained_parent(
    source: &Trace,
    frame: usize,
    source_side: bool,
    model: &mut Value,
) -> Result<()> {
    let Some(relation) = source
        .setup
        .optional_rows("effect_model_parents")?
        .iter()
        .filter(|relation| relation["child"].agrees(model, MODEL_KEY))
        .unique()
        .context("ambiguous retained model parent")?
    else {
        return Ok(());
    };
    relation.uint("joint")?;
    let parent = |index: usize| {
        source.frames[index]
            .rows("effect_models")?
            .iter()
            .filter(|value| relation["parent"].agrees(value, MODEL_KEY))
            .unique()
            .context("ambiguous retained model observation")
    };
    let current = parent(frame)?.context("retained model parent was not observed")?;
    let previous = frame.checked_sub(1).map(parent).transpose()?.flatten();
    if previous.is_none() && unpublished_birth(source, frame, relation)? {
        // The first render has not populated this generation's joint cache.
        // Presence, animation identity and the parent's transform remain compared.
        model["model"]
            .as_object_mut()
            .context("invalid retained model")?
            .remove("world");
        return Ok(());
    }
    let Some(previous) = previous.filter(|_| source_side) else {
        return Ok(());
    };
    let mut world = model_world(model)?;
    let pose = model_world(current)?;
    let past = model_world(previous)?;
    (pose.is_finite() && past.is_finite() && world.is_finite())
        .require("invalid retained model matrix")?;
    if pose.matrix3 != past.matrix3 {
        return Ok(());
    }
    world.translation += pose.translation - past.translation;
    let world = transitioned_joint(source, frame, relation, current, previous, row_major(world))?;
    model["model"]["world"] = serde_json::to_value(world)?;
    Ok(())
}

/// A controller replacement can precede publication of its joint cache. Verify
/// the observed outgoing pose before comparing the newly selected authored pose.
fn transitioned_joint(
    source: &Trace,
    frame: usize,
    relation: &Value,
    current: &Value,
    previous: &Value,
    world: [f64; 12],
) -> Result<[f64; 12]> {
    use super::content_evidence::Evidence;
    use resonance_content::animation::multiply;
    let transitions = source.frames[frame].optional_rows("model_parent_transitions")?;
    let Some(entry) = select!(transitions, child = relation["child"])
        .unique()
        .context("ambiguous joint publication transition")?
    else {
        return Ok(world);
    };
    let root = DMat4::from(model_world(current)?)
        .as_mat4()
        .to_cols_array_2d();
    let current = &current["model"];
    let previous = &previous["model"];
    (current["clip"] != previous["clip"] && entry["outgoing"]["clip"] == previous["clip"])
        .require("joint publication lacks its outgoing controller transition")?;
    let plans = source.setup["observer"].rows("model_joints")?;
    let plan = select!(plans, bank = relation["child"]["bank"])
        .witness("missing unique bound joint scene")?;
    let scene_evidence = Evidence::parse(&plan["scene"])?;
    let effects_evidence = Evidence::parse(&plan["effects"])?;
    let (_, effects) = scene_evidence.scene_bank(&effects_evidence, plan.read("effects_range")?)?;
    let bank = effects_evidence.source_digest()?;
    (plan["bank"] == bank && relation["parent"]["bank"] == bank)
        .require("joint controller effect bank changed")?;
    let model: u8 = entry.read("model")?;
    let definition = effects
        .art
        .as_ref()
        .and_then(|art| art.models.get(&model))
        .context("missing joint model slot")?;
    let bone = select!(plan.rows("joints")?, model, joint = relation["joint"])
        .witness("missing unique bound joint")?
        .read("bone")?;
    let clips = &definition
        .layers
        .first()
        .context("missing joint controller model")?
        .scene
        .clips;
    let skeleton = &definition.rig.skeleton;
    let pose = |controller: &Value| -> Result<[f64; 12]> {
        let clip = controller.uint("clip")?;
        // Gameplay attachments consume the primary contact rig. Outline clips
        // may use a different GLB to bind their differently named joints.
        let clip = clips
            .iter()
            .find(|candidate| u64::from(candidate.resource_slot) == clip)
            .context("missing joint controller motion")?;
        let motion = clip.read_for_skeleton(&scene_evidence, skeleton)?;
        let frame = controller.number("frame")? as f32;
        let matrix = multiply(root, skeleton.sample_matrix(&motion, frame, bone)?);
        Ok(super::affine(matrix).map(f64::from))
    };
    let outgoing = pose(&entry["outgoing"])?;
    super::compare::axes(world, outgoing, "outgoing retained joint pose")?;
    // A blend starts at the outgoing pose. Both observations already contain
    // that pose, so replacing it with the incoming clip would introduce a jump.
    let parent_age = select!(
        source.frames[frame].rows("particles")?,
        id = relation["parent_particle"]
    )
    .next()
    .context("missing joint parent")?
    .uint("age")?;
    use resonance_content::battle_effect::EffectOperation;
    let mut blended = Vec::new();
    for program in &effects.programs {
        let mut births = Vec::new();
        for event in program {
            let (previous_spawn, motion) = match &event.operation {
                EffectOperation::Spawn { particle, .. } => {
                    births.push((event.at, *particle));
                    continue;
                }
                EffectOperation::SetMotion {
                    previous_spawn,
                    motion,
                } => (*previous_spawn, motion),
                _ => continue,
            };
            let Some(animation) = motion.animation else {
                continue;
            };
            if animation.model != model
                || current["clip"] != u64::from(animation.clip)
                || animation.blend_ticks == 0
            {
                continue;
            }
            let &(born, particle) = births
                .get(births.len() - previous_spawn)
                .context("missing retained motion birth")?;
            if relation["parent"]["member"] == u64::from(particle)
                && event.at.checked_sub(born).map(|age| u64::from(age) + 1) == Some(parent_age)
            {
                blended.push(animation);
            }
        }
    }
    if let Some(animation) = blended.first() {
        (blended.len() == 1 && current["frame"] == f64::from(animation.frame))
            .require("ambiguous or advanced retained model blend")?;
        return Ok(world);
    }
    pose(current)
}

fn unpublished_birth(source: &Trace, frame: usize, relation: &Value) -> Result<bool> {
    if frame == 0 {
        return Ok(false);
    }
    let observation = &source.frames[frame];
    let Some(child_id) = relation["child_particle"].as_u64() else {
        return Ok(false);
    };
    let Some(parent_id) = relation["parent_particle"].as_u64() else {
        return Ok(false);
    };
    let particles = observation.rows("particles")?;
    let mut child_world = None;
    for (id, key) in [
        (child_id, &relation["child"]),
        (parent_id, &relation["parent"]),
    ] {
        let particle = select!(particles, id).witness("missing unique retained birth particle")?;
        particle
            .agrees(key, &["owner", "bank", "member"])
            .require("retained birth particle identity changed")?;
        if particle["age"] != 1 || particle["initialized"] != true {
            return Ok(false);
        }
        if source.frames[frame - 1]["particles"]
            .as_array()
            .context("missing preceding retained birth particles")?
            .iter()
            .any(|previous| observes!(previous, id, initialized = true))
        {
            return Ok(false);
        }
        if id == child_id {
            let child = observation
                .rows("effect_models")?
                .iter()
                .find(|child| child.agrees(key, MODEL_KEY))
                .context("retained child was not observed")?;
            (child["model"] == particle["model"])
                .require("retained birth cache observations disagree")?;
            child_world = Some(&particle["model"]["world"]);
        }
    }
    let world: [f64; 12] =
        serde_json::from_value(child_world.context("missing retained birth cache")?.clone())?;
    Ok(world == [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn observations() -> Trace {
        Trace {
            frames: vec![
                json!({"actors":[{"actor":2,"position":[10.,2.,20.],"heading":0.}]}),
                json!({"actors":[{"actor":2,"position":[30.,5.,40.],"heading":90.}]}),
            ],
            ..Trace::default()
        }
    }

    fn attachment() -> Value {
        json!({"owner":2,"bank":"bank","member":4,"ordinal":7,
            "attachment":{"kind":"bone","actor":2,"bone":10},
            "model":{"clip":3,"frame":12.,"world":[
                2.,0.,0.,15., 0.,3.,0.,7., 0.,0.,4.,23.]}})
    }

    #[test]
    fn prior_root_changes_without_changing_bone_pose_scale_or_identity() -> Result<()> {
        let original = attachment();
        let mut actual = original.clone();
        canonicalize(&observations(), 1, true, &mut actual)?;
        let mut expected = original;
        expected["model"]["world"] = json!([0., 0., 4., 33., 0., 3., 0., 10., -2., 0., 0., 35.]);
        super::super::compare::equal(&actual, &expected, "attached model")?;

        // A wrong bone offset or scale must still disagree after root conversion.
        for (element, value) in [(3, 16.), (0, 2.5)] {
            let mut wrong = attachment();
            wrong["model"]["world"][element] = json!(value);
            canonicalize(&observations(), 1, true, &mut wrong)?;
            assert!(super::super::compare::equal(&wrong, &expected, "wrong bone").is_err());
        }
        Ok(())
    }

    #[test]
    fn admission_and_unattached_models_stay_strict_and_missing_parents_fail() -> Result<()> {
        let original = attachment();
        let mut admission = original.clone();
        canonicalize(&observations(), 0, true, &mut admission)?;
        assert_eq!(admission, original);
        let mut detached = original.clone();
        detached["attachment"] = Value::Null;
        let unchanged = detached.clone();
        canonicalize(&observations(), 1, true, &mut detached)?;
        assert_eq!(detached, unchanged);
        let mut missing = original;
        missing["attachment"]["actor"] = json!(9);
        assert!(canonicalize(&observations(), 1, true, &mut missing).is_err());
        Ok(())
    }

    resonance_content::scenarios! {
        setup { let mut source = observations(); }
        admission_accepts_only_an_immediately_preceding_root_observation {
            let mut previous = source.frames.remove(0);
            previous["presentation_tick"] = json!(10);
            source.frames[0]["presentation_tick"] = json!(11);
            source.setup = json!({"pre_admission_actors":previous});
            let mut actual = attachment();
            canonicalize(&source, 0, true, &mut actual)?;
            let mut expected = attachment();
            canonicalize(&observations(), 1, true, &mut expected)?;
            assert_eq!(actual, expected);
            source.setup["pre_admission_actors"]["presentation_tick"] = json!(9);
            assert!(canonicalize(&source, 0, true, &mut attachment()).is_err());
        }

        retained_joint_rebases_only_observed_parent_translation {
            let key = json!({"owner":2,"bank":"bank","member":8,"ordinal":1});
            let mut child = key.clone();
            child["attachment"] = Value::Null;
            child["model"] = json!({"clip":null,"frame":null,
                "world":[2.,0.,0.,15.,0.,3.,0.,7.,0.,0.,4.,23.]});
            let mut parent_key = key.clone();
            parent_key["member"] = json!(7);
            let mut parent = parent_key.clone();
            parent["model"] = json!({"world":[1.,0.,0.,10.,0.,1.,0.,2.,0.,0.,1.,20.]});
            source.setup =
                json!({"effect_model_parents":[{"child":key,"parent":parent_key,"joint":0}]});
            source.frames[0]["effect_models"] = json!([parent]);
            parent["model"]["world"][3] = json!(30.);
            parent["model"]["world"][7] = json!(5.);
            source.frames[1]["effect_models"] = json!([parent]);
            let mut actual = child.clone();
            canonicalize(&source, 1, true, &mut actual)?;
            let mut expected = child.clone();
            expected["model"]["world"][3] = json!(35.);
            expected["model"]["world"][7] = json!(10.);
            assert_eq!(actual, expected);
            child["model"]["world"][0] = json!(2.5);
            canonicalize(&source, 1, true, &mut child)?;
            assert_ne!(child, expected);
            source.frames[1]["effect_models"] = json!([]);
            assert!(canonicalize(&source, 1, true, &mut expected).is_err());
        }

        only_verified_unpublished_birth_caches_are_excluded {
            let child_key = json!({"owner":2,"bank":"bank","member":8,"ordinal":1});
            let parent_key = json!({"owner":2,"bank":"bank","member":7,"ordinal":1});
            let identity = json!([1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.]);
            let mut child = child_key.clone();
            child["model"] = json!({"clip":null,"frame":null,"world":identity});
            let mut parent = parent_key.clone();
            parent["model"] =
                json!({"clip":0,"frame":0.,"world":[1.,0.,0.,10.,0.,1.,0.,20.,0.,0.,1.,30.]});
            let particle = |id: u64, value: &Value| {
                let mut value = value.clone();
                value["id"] = json!(id);
                value["age"] = json!(1);
                value["initialized"] = json!(true);
                value
            };
            source.setup = json!({"effect_model_parents":[{"child":child_key,"parent":parent_key,
                "joint":0,"child_particle":10,"parent_particle":11}]});
            source.frames[0]["effect_models"] = json!([]);
            source.frames[0]["particles"] = json!([]);
            source.frames[1]["effect_models"] = json!([child, parent]);
            source.frames[1]["particles"] = json!([particle(10, &child), particle(11, &parent)]);
            for side in [true, false] {
                let mut observed = child.clone();
                canonicalize(&source, 1, side, &mut observed)?;
                assert!(observed["model"].get("world").is_none());
                assert_eq!(observed["member"], child["member"]);
            }
            source.frames[1]["particles"][0]["age"] = json!(2);
            let mut observed = child.clone();
            canonicalize(&source, 1, true, &mut observed)?;
            assert_eq!(observed, child);
            source.frames[1]["particles"][0]["age"] = json!(1);
            source.frames[1]["particles"][0]["model"]["world"][3] = json!(1.);
            assert!(canonicalize(&source, 1, true, &mut child).is_err());
        }
    }
}
