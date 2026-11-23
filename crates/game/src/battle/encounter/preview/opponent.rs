//! A menu opponent uses the enemy's body, attachments and reaction motions.
//! Its AI, attacks, entrance sequence and private effect banks stay unloaded.
use super::{Artwork, Common};
use crate::battle::{self, encounter::preparation::EnemyArt};
use anyhow::{Context, Result};
use resonance_battle::{Actor, Difficulty, ModelDefinition};
use resonance_content::{
    battle_enemy::document as enemy, battle_model::document::enemy as artwork,
    diagnostics::Diagnostics, library::Snapshot,
};
use std::sync::Arc;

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
        output: &mut Artwork<'_>,
        common: &Common,
    ) -> Result<(Actor, Arc<ModelDefinition>)> {
        let entry = output.files.resource(&self.key)?;
        let monster = output.files.resource(&entry.monster)?;
        let stats = monster
            .statistics
            .first()
            .context("missing opponent statistics")?;
        let rules = &entry.rules;
        let actor = battle::enemy::spawn(
            monster,
            rules,
            battle::enemy::statistics(stats, Difficulty::Normal),
            0,
            &battle::recoil::Parameters::from_table(common.rules.recoil.clone()),
        )?;
        let art = EnemyArt {
            captured: &self.artwork,
            rules,
            spawn_index: 0,
            effects: None,
        };
        let model = art.preview(output, &actor)?;
        Ok((actor, model))
    }
}
