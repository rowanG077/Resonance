//! A menu opponent uses the enemy's body, attachments and reaction motions.
//! Its AI, attacks, entrance sequence and private effect banks stay unloaded.
use super::{Common, RenderModel};
use crate::battle::{
    self,
    encounter::{
        preparation::{EnemyArt, Handles},
        render,
    },
    model,
};
use anyhow::{Context, Result};
use resonance_battle::{Actor, Difficulty, ModelDefinition, Playback};
use resonance_content::{
    ANIMATION_HZ, animation::FRAME_HZ, battle_enemy::document as enemy,
    battle_model::document::enemy as artwork, diagnostics::Diagnostics, library::Snapshot,
    prepared::Files,
};
use std::sync::Arc;

pub(super) struct Opponent {
    pub actor: Actor,
    pub definition: Arc<ModelDefinition>,
    pub models: Vec<RenderModel>,
}

pub(super) struct Input {
    key: enemy::Key,
    artwork: artwork::Captured,
}

impl Input {
    pub(super) fn capture(
        snapshot: &mut Snapshot,
        key: &enemy::Key,
        diagnostics: &Diagnostics,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self> {
        let entry = snapshot.capture_resource(key)?;
        snapshot.resource(&entry.monster)?;
        let mut body = entry
            .artwork
            .with_context(|| format!("missing artwork for {key}"))?;
        body.weapon_variants.clear();
        body.trails.clear();
        let artwork = artwork::capture(
            snapshot,
            &key.entry_path(),
            body,
            &entry.rules.null_motions,
            diagnostics,
            cancelled,
        )?
        .with_context(|| format!("missing menu opponent model for {key}"))?;
        Ok(Self {
            key: key.clone(),
            artwork,
        })
    }

    pub(super) fn prepare(
        self,
        files: &Files,
        handles: &mut Handles,
        common: &Common,
    ) -> Result<Opponent> {
        let entry = files.resource(&self.key)?;
        let rules = &entry.rules;
        let profile = &rules.profile.body;
        let monster = files.resource(&entry.monster)?;
        let stats = monster
            .statistics
            .first()
            .context("missing opponent statistics")?;
        let mut actor = battle::enemy::actor(
            monster,
            profile,
            rules.body_collider,
            rules.guard_recovery_bonus,
            battle::enemy::statistics(stats, Difficulty::Normal),
            &battle::recoil::Parameters::from_table(common.rules.recoil.clone()),
        )?;
        for change in battle::enemy_stage::changes(rules, 0) {
            actor.body.scale += change.scale_delta;
        }
        let source = &self.artwork.source;
        let parts = &self.artwork.preview.parts;
        let scene = &parts.first().context("missing opponent body")?.scene;
        let resource = handles.resource();
        let idle = if profile.initial_motion_override == 0 {
            profile.initial_motion
        } else {
            profile.initial_motion_override
        };
        let mut definition = model::body(
            files,
            &source.body,
            scene,
            profile,
            model::motions(files, scene, &source.body.skeleton)?,
            &actor,
            model::ModelSetup {
                resource,
                initial: Playback {
                    clip: u16::from(idle),
                    frame: 0.,
                    rate: FRAME_HZ / ANIMATION_HZ,
                    repeat: true,
                },
                suppress_root_translation: [false; 3],
            },
        )?;
        let mut body = render::enemy_body_parts(parts, source.body_variant, 0)?;
        if let Some(secondary) = &source.secondary_body {
            body.retain(|part| {
                !secondary
                    .model
                    .layers
                    .iter()
                    .any(|layer| layer.scene.mesh == part.scene.mesh)
            });
        }
        let mut models = vec![RenderModel::body(
            resource,
            &source.body.skeleton,
            body,
            scene,
            profile,
        )?];
        let art = EnemyArt {
            files,
            source,
            rules,
            spawn_index: 0,
        };
        for (&slot, part) in &source.attachments {
            let attachment = art.attachment(
                slot,
                part,
                source.uv_animation.get(&slot),
                handles,
                &mut models,
            )?;
            Arc::make_mut(&mut definition).weapons.push(attachment);
        }
        Ok(Opponent {
            actor,
            definition,
            models,
        })
    }
}
