//! Bind prepared normal attacks and player movement before battle entry.
use super::model::MotionRole;
use anyhow::Result;
use resonance_battle::{
    ArteFamily, ControlDefinition, ControlMotions, PreparedTechnique, TechniqueCapabilities,
    TechniqueId, TechniqueTarget,
};
use resonance_content::requirements;
use resonance_content::{
    battle_rules::{Character, Normal},
    characters::Key as CharacterKey,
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
        requirements!("technique target is unavailable" =>
            capabilities.target != TechniqueTarget::Unavailable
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
            requirements!("invalid technique range" => maximum.is_finite(), maximum > 0.);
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
    requirements!("prepared technique has no character catalogue entry" =>
        techniques.len() == actions.len()
    );
    Ok(techniques)
}
