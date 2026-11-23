//! Bind prepared normal attacks and player movement before battle entry.
use super::model::MotionRole;
use anyhow::{Result, ensure};
use resonance_battle::{
    ArteFamily, ControlDefinition, ControlMotions, PreparedTechnique, TechniqueCapabilities,
    TechniqueId, TechniqueTarget,
};
use resonance_content::{battle_profile::ProfileBody, characters::Key as CharacterKey};

/// Bind player locomotion, using the walk clip when a rig has no separate run clip.
pub fn motions(model: Option<&resonance_battle::ModelDefinition>) -> Option<ControlMotions> {
    let motion = |clip| super::model::common_motion(model, clip);
    Some(ControlMotions {
        walk: motion(MotionRole::Walk)?,
        run: motion(MotionRole::Run)?,
        stop: motion(MotionRole::Stop)?,
        landing: motion(MotionRole::Landing)?,
    })
}

pub fn party(
    profile: &ProfileBody,
    normals: [resonance_battle::NormalControl; 7],
    motions: Option<ControlMotions>,
) -> ControlDefinition {
    ControlDefinition {
        normals,
        walk_speed: profile.walk_speed,
        run_speed: profile.run_speed,
        turn_ticks: profile.turn_ticks,
        motions,
    }
}

/// Technique metadata shared by player control, companion policy, learning and commands.
pub fn techniques(
    catalogue: &resonance_content::arte::Catalogue,
    character: &CharacterKey,
    guard: Option<&resonance_content::arte::document::Key>,
    actions: &std::collections::BTreeMap<u16, resonance_battle::ActionKey>,
) -> Result<Vec<PreparedTechnique>> {
    let entries = catalogue.entries();
    let mut techniques = Vec::with_capacity(actions.len());
    for key in catalogue.battle_candidates(character)? {
        let id = u16::try_from(entries.resolve(key)?)?;
        let Some(&action) = actions.get(&id) else {
            continue;
        };
        let descriptor = catalogue.definition(key)?;
        let mut capabilities = descriptor.capabilities;
        ensure!(
            capabilities.target != TechniqueTarget::Unavailable,
            "technique target is unavailable"
        );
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
            ensure!(
                maximum.is_finite() && maximum > 0.,
                "invalid technique range"
            );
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
            catalogue: TechniqueId(id),
            player_range: [0., maximum],
            ai_range,
            capabilities,
            element: descriptor.element,
        });
    }
    ensure!(
        techniques.len() == actions.len(),
        "prepared technique has no character catalogue entry"
    );
    Ok(techniques)
}
