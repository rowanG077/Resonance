//! Prepare party techniques with resolved action and feedback resources.
use super::{ActionDefinition, projectile::stationary_contact, voice::Sound};
use resonance_battle::{AttackEvent, PreparedAttack};
use resonance_content::action::TechniqueTrack;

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
mod guard;
mod hammer;
mod landing;
mod presentation;
mod projectile;
mod seals;
mod shots;
mod steal;
#[cfg(all(test, feature = "test-support"))]
mod tests;
pub(super) use guard::Guard;

pub(super) type SkillWeapons =
    std::collections::BTreeMap<u16, Vec<std::sync::Arc<resonance_battle::WeaponDefinition>>>;

/// The menu and the live actor supply exactly the same presentation bindings.
#[derive(Clone, Copy)]
pub(super) struct Performer<'a> {
    pub source: &'a super::model::ModelSource,
    pub profile: &'a resonance_content::battle_rules::ProfileKey,
    pub guard: Option<&'a resonance_content::battle_rules::SpecialGuard>,
    pub form: Option<(usize, &'a resonance_content::menu_data::BattleForm)>,
    pub costume: &'a resonance_content::costumes::Key,
    pub null_motions: &'a std::collections::BTreeSet<u16>,
    pub skills: &'a SkillWeapons,
}
/// The selected arte supplies the skill bank. The action owns all its tracks.
#[derive(Clone, Copy)]
pub(super) struct Technique<'a> {
    pub(super) performer: Performer<'a>,
    pub(super) model: &'a resonance_battle::ModelDefinition,
    pub(super) alternate: Option<&'a TechniqueTrack>,
    pub(super) catalogue: u16,
    pub(super) motions: &'a std::collections::BTreeMap<u16, u16>,
}

impl Technique<'_> {
    fn alternate(self) -> anyhow::Result<TechniqueTrack> {
        self.alternate
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("missing alternate track"))
    }
}
