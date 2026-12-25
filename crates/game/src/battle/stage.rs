//! Verify a selected arena's complete dependency closure before activation.
use anyhow::{Result, ensure};
use resonance_content::{
    battle_stage::{self, Stage},
    prepared::Files,
};
use std::collections::BTreeMap;

/// Prepare a named arena independently. Its capture operation also accepts a
/// caller-owned snapshot for the full encounter preparation boundary.
pub fn prepare_named(
    library: &resonance_content::library::Library,
    arena: &battle_stage::document::Key,

    diagnostics: resonance_content::diagnostics::Diagnostics,
    cancelled: impl Fn() -> bool,
) -> Result<(Files, Stage)> {
    let mut snapshot = library.snapshot();
    let stage = battle_stage::document::capture(&mut snapshot, arena, &diagnostics, &cancelled)?;
    if let Some(reason) = &stage.unsupported_reason {
        anyhow::bail!("battle stage {arena} presentation is not prepared: {reason}");
    }
    let files = Files::from_snapshot(snapshot, cancelled, diagnostics)?;
    Model::load(&files, &stage)?;
    Ok((files, stage))
}

/// Scene-owned animation uses the same indexed, affine-capable poses as actors.
pub struct Model {
    pub skeleton: resonance_content::animation::Skeleton,
    motion: Option<resonance_content::animation::Motion>,
    rate: f32,
}
impl Model {
    pub fn load(files: &Files, stage: &Stage) -> Result<BTreeMap<u8, Self>> {
        stage
            .layers
            .iter()
            .enumerate()
            .map(|(index, layer)| {
                let slot = u8::try_from(index)?;
                let skeleton = resonance_content::animation::Skeleton::from_glb(
                    &files.read(&layer.model.scene.mesh)?,
                )?;
                ensure!(
                    skeleton
                        .bones
                        .iter()
                        .map(|b| &b.name)
                        .eq(layer.model.scene.bone_names.iter()),
                    "stage bone indices differ from its mesh"
                );
                let motion = layer
                    .model
                    .selected_clip()?
                    .map(|(_, clip)| {
                        let motion =
                            clip.decode_for_skeleton(&files.read(&clip.motion)?, &skeleton)?;
                        motion.validate(&skeleton)?;
                        Ok::<_, anyhow::Error>(motion)
                    })
                    .transpose()?;
                Ok((
                    slot,
                    Self {
                        skeleton,
                        motion,
                        rate: layer.animation_rate.unwrap_or(0.5),
                    },
                ))
            })
            .collect()
    }
    pub fn pose(&self, tick: u64) -> Result<resonance_content::animation::pose::Palette> {
        let Some(motion) = &self.motion else {
            return resonance_content::animation::pose::Palette::bind(&self.skeleton);
        };
        let time = if motion.duration_frames > 0. {
            (tick as f32 * self.rate).rem_euclid(motion.duration_frames)
        } else {
            0.
        };
        let local = resonance_content::animation::pose::sample(&self.skeleton, motion, time)?
            .into_iter()
            .map(|bone| bone.value())
            .collect();
        resonance_content::animation::pose::Palette::new(&self.skeleton, local)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; samples existing arena GLBs on the CPU"]
    fn installed_arenas_sample_every_named_layer_and_attachment() -> Result<()> {
        let root =
            std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?;
        let library = resonance_content::library::Library::open(std::path::Path::new(&root), &[])?;
        let mappings = library.document::<resonance_content::resources::NativeBindings<
            battle_stage::document::Definition,
        >>(battle_stage::document::MAPPINGS)?;
        let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
        let mut count = 0;
        let mut joints = 0;
        let mut thoda_foreground = Vec::new();
        for (id, key) in mappings.iter() {
            let mut snapshot = library.snapshot();
            let stage =
                battle_stage::document::capture(&mut snapshot, key, &diagnostics, &|| false)?;
            let files = Files::from_snapshot(snapshot, || false, diagnostics.clone())?;
            let models = Model::load(&files, &stage)?;
            for tick in [0, 1, 120] {
                let poses = models
                    .iter()
                    .map(|(&slot, model)| Ok((slot, model.pose(tick)?)))
                    .collect::<Result<BTreeMap<_, _>>>()?;
                for (&slot, pose) in &poses {
                    ensure!(
                        pose.iter().flatten().flatten().all(|v| v.is_finite()),
                        "nonfinite arena pose"
                    );
                    assert_eq!(
                        pose.len(),
                        stage.layers[usize::from(slot)].model.scene.bone_names.len()
                    );
                }
                for (slot, layer) in stage.layers.iter().enumerate() {
                    if id == symphonia_constants::ArenaId::ThodaGeyser2 as u32
                        && layer.foreground
                        && matches!(tick, 0 | 120)
                    {
                        thoda_foreground.push(poses[&u8::try_from(slot)?][0]);
                    }
                    if let Some(joint) = layer.joint {
                        assert!(poses.contains_key(&u8::try_from(slot)?));
                        assert!(poses[&0].get(usize::from(joint)).is_some());
                    }
                }
            }
            count += models.len();
            joints += stage
                .layers
                .iter()
                .filter(|layer| layer.joint.is_some())
                .count();
        }
        assert_eq!(thoda_foreground.len(), 2);
        assert_ne!(
            thoda_foreground[0], thoda_foreground[1],
            "Thoda Geyser 2's foreground circle must rotate"
        );
        let totals = (mappings.iter().count(), count, joints);
        assert!(
            matches!(totals, (86, 415, 305) | (84, 412, 304)),
            "unexpected arena, layer and attachment counts {totals:?}"
        );
        eprintln!(
            "Sampled all {count} arena layers and {joints} attachments at three playback times."
        );
        Ok(())
    }
}
