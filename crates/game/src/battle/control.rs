//! Bind prepared normal attacks and player movement before battle entry.
use super::{model::MotionRole, party::Character};
use anyhow::{Context, Result, ensure};
use resonance_battle::{ControlDefinition, ControlMotions};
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
        shortcuts: [None; 4],
        walk_speed: profile.walk_speed,
        run_speed: profile.run_speed,
        turn_ticks: profile.turn_ticks,
        motions,
    }
}

/// Original special-guard recipes belong to the explicitly declared native role.
pub(crate) fn native_guard(
    files: &resonance_content::prepared::Files,
    role: Option<Character>,
) -> Result<Option<resonance_content::arte::document::Key>> {
    role.map(|role| {
        let original = super::martial::special_guard(role).catalogue;
        files
            .library()
            .context("battle namespace missing")?
            .native_key::<resonance_content::arte::document::Entry>(u32::from(original))
    })
    .transpose()
}

/// Technique metadata shared by player control, companion policy, learning and commands.
pub fn techniques(
    files: &resonance_content::prepared::Files,
    catalogue: &resonance_content::arte::Catalogue,
    character: &CharacterKey,
    role: Option<Character>,
    actions: &std::collections::BTreeMap<u16, resonance_battle::ActionKey>,
) -> Result<Vec<resonance_battle::PreparedTechnique>> {
    let entries = files.catalogue::<resonance_content::arte::document::Entry>()?;
    let guard = native_guard(files, role)?;
    let mut techniques = Vec::with_capacity(actions.len());
    for key in catalogue.battle_candidates(character)? {
        let id = u16::try_from(entries.resolve(key)?)?;
        let Some(&action) = actions.get(&id) else {
            continue;
        };
        let descriptor = catalogue.definition(key)?;
        ensure!(
            descriptor.capabilities.target != resonance_battle::TechniqueTarget::Unavailable,
            "technique target is unavailable"
        );
        let special_guard = guard.as_ref() == Some(key);
        if special_guard {
            techniques.push(resonance_battle::PreparedTechnique {
                action,
                catalogue: resonance_battle::TechniqueId(id),
                player_range: [0.; 2],
                ai_range: [0.; 2],
                capabilities: resonance_battle::TechniqueCapabilities {
                    family: Some(resonance_battle::ArteFamily::Arcane),
                    target: resonance_battle::TechniqueTarget::SelfTarget,
                    ..Default::default()
                },
                element: descriptor.element,
            });
            continue;
        }
        let maximum = descriptor.action_range;
        ensure!(
            maximum.is_finite() && maximum > 0.,
            "invalid technique range"
        );
        let capabilities = descriptor.capabilities;
        let ai_minimum = if capabilities.uses_weapon_reach {
            0.
        } else if maximum < 1000. {
            (maximum - 100.).max(0.)
        } else {
            500.
        };
        techniques.push(resonance_battle::PreparedTechnique {
            action,
            catalogue: resonance_battle::TechniqueId(id),
            player_range: [0., maximum],
            ai_range: if !capabilities.spell
                && capabilities.target == resonance_battle::TechniqueTarget::SelfTarget
            {
                [0., f32::MAX]
            } else {
                [ai_minimum, maximum]
            },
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
