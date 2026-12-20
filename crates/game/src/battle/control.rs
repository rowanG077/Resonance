//! Bind prepared normal attacks and player movement before battle entry.
use super::model::MotionRole;
use crate::prelude::*;
use resonance_battle::{
    ArteFamily, ControlDefinition, ControlMotions, PreparedTechnique, TechniqueCapabilities,
    TechniqueTarget, learning::Training,
};
use resonance_content::{
    arte::{
        Catalogue,
        document::{Entry, Key as ArteKey},
    },
    battle_rules::{Character, Normal},
};

/// Bind player locomotion, using the walk clip when a rig has no separate run clip.
fn motions(model: Option<&resonance_battle::ModelDefinition>) -> Option<ControlMotions> {
    let motion = |clip| super::model::common_motion(model, clip);
    Some(ControlMotions {
        walk: motion(MotionRole::Walk)?,
        run: motion(MotionRole::Run)?,
        stop: motion(MotionRole::Stop)?,
        landing: motion(MotionRole::Landing)?,
    })
}

/// Bind directions in native role order so continuations and selectors share a table.
pub fn party(
    member: &Character,
    model: Option<&resonance_battle::ModelDefinition>,
    mut bind: impl FnMut(&Normal, resonance_battle::NormalAttack) -> Result<resonance_battle::ActionKey>,
) -> Result<std::sync::Arc<ControlDefinition>> {
    let mut normals = Vec::with_capacity(resonance_battle::NormalAttack::ALL.len());
    for role in resonance_battle::NormalAttack::ALL {
        let normal = &member.normal_attacks[&role];
        normals.push(resonance_battle::NormalControl::bind(
            normal,
            bind(normal, role)?,
        ));
    }
    let profile = &member.profile.body;
    Ok(std::sync::Arc::new(ControlDefinition {
        normals: normals
            .try_into()
            .map_err(|_| anyhow::anyhow!("invalid normal count"))?,
        walk_speed: profile.walk_speed,
        run_speed: profile.run_speed,
        turn_ticks: profile.turn_ticks,
        motions: motions(model),
    }))
}

/// A named arte, its catalogue handle and rules are resolved together.
/// Actor binding, spell caches and feedback all consume this same selection.
#[derive(Clone, Copy)]
pub struct Arte<'a> {
    pub id: u16,
    pub key: &'a ArteKey,
    pub entry: &'a Entry,
}

impl<'a> Arte<'a> {
    pub fn resolve(catalogue: &'a Catalogue, key: &'a ArteKey) -> Result<Self> {
        let (id, entry) = catalogue.entries().lookup(key)?;
        Ok(Self {
            id: id.try_into()?,
            key,
            entry,
        })
    }
}

/// Bind in learning order to keep action identities stable, then publish
/// the same rows to both the player and companion controllers.
pub fn techniques(
    training: &Training,
    guard: Option<&ArteKey>,
    mut bind: impl FnMut(Arte<'_>) -> Result<Option<resonance_battle::ActionKey>>,
) -> Result<Vec<PreparedTechnique>> {
    let mut techniques = Vec::with_capacity(training.slots().len());
    for (id, key, entry) in training.slots() {
        let arte = Arte {
            id: id.0,
            key,
            entry,
        };
        let Some(action) = bind(arte)? else {
            continue;
        };
        let descriptor = &arte.entry.rules;
        let mut capabilities = descriptor.capabilities;
        (capabilities.target != TechniqueTarget::Unavailable)
            .require("technique target is unavailable")?;
        let (maximum, ai_range) = if guard == Some(key) {
            capabilities = TechniqueCapabilities {
                family: Some(ArteFamily::Arcane),
                target: TechniqueTarget::SelfTarget,
                requires_overlimit: capabilities.requires_overlimit,
                hp_below_percent: capabilities.hp_below_percent,
                ..Default::default()
            };
            (0., [0.; 2])
        } else {
            let maximum = descriptor.action_range;
            (maximum.is_finite() && maximum > 0.).require("invalid technique range")?;
            let ai = match capabilities {
                TechniqueCapabilities {
                    spell: false,
                    target: TechniqueTarget::SelfTarget,
                    ..
                } => [0., f32::MAX],
                _ if capabilities.uses_weapon_reach => [0., maximum],
                _ if maximum < 1000. => [(maximum - 100.).max(0.), maximum],
                _ => [500., maximum],
            };
            (maximum, ai)
        };
        techniques.push(PreparedTechnique {
            action,
            catalogue: id,
            player_range: [0., maximum],
            ai_range,
            capabilities,
            element: descriptor.element,
        });
    }
    techniques.sort_by_key(|row| training.battle_priority(row.catalogue));
    Ok(techniques)
}
