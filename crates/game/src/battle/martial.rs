//! Prepare party techniques with resolved action and feedback resources.
#[cfg(all(test, feature = "test-support"))]
use super::party::Character;
use super::{ActionDefinition, projectile::stationary_contact, voice::Sound};
use resonance_battle::{AttackEvent, AttackPose, PreparedAttack};
/// An explicit notice schedule replaces the ordinary arte name at startup.
pub(super) fn default_notice(events: &mut Vec<(u16, AttackEvent)>) {
    if !events.iter().any(|(_, event)| {
        matches!(
            event,
            AttackEvent::Notice { .. } | AttackEvent::EffectNotice { .. }
        )
    }) {
        events.insert(0, (0, AttackEvent::Notice { duration: 90 }));
    }
}

mod attack;
pub(crate) mod authored;
#[cfg(all(test, feature = "test-support"))]
mod falcon_tests;
#[cfg(all(test, feature = "test-support"))]
mod grand_fall_tests;
mod guard;
mod hammer;
mod landing;
#[cfg(all(test, feature = "test-support"))]
mod ordinary_tests;
mod presentation;
mod projectile;
mod seals;
mod shots;
mod steal;
#[cfg(all(test, feature = "test-support"))]
mod test_support;
pub(super) use guard::Guard;
pub(crate) use projectile::projectile_with_local;

/// The selected arte supplies the skill bank. The action owns all its tracks.
#[derive(Debug, Clone, Copy)]
pub(super) struct Technique<'a> {
    pub(super) owner: &'a resonance_content::characters::Key,
    pub(super) alternates:
        &'a std::collections::BTreeMap<u8, resonance_content::battle_martial::Attack>,
    pub(super) catalogue: u16,
}

impl Technique<'_> {
    fn alternate(self, index: u8) -> anyhow::Result<resonance_content::battle_martial::Attack> {
        self.alternates
            .get(&index)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("missing alternate track {index}"))
    }
}

fn attack_definition(attack: PreparedAttack, tp_cost: u16) -> ActionDefinition {
    ActionDefinition {
        normal: None,
        tp_cost,
        execution: super::ActionExecution::Attack(attack),
    }
}

fn recovery_pose(attack: &PreparedAttack) -> Option<AttackPose> {
    attack.events.iter().find_map(|(at, event)| match event {
        AttackEvent::Pose(pose) if *at == attack.end_at => Some(*pose),
        _ => None,
    })
}
