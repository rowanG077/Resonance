//! Battle preparation, simulation and settlement. [`Entry`] prepares a playable
//! encounter before the host publishes its files or allocates GPU resources.
use crate::prelude::*;
pub mod appearance;
pub mod audio;
pub mod authored;
pub mod command;
pub mod companion;
mod conditions;
pub mod contact_audio;
pub mod control;
mod death;
mod defense_system;
pub mod effect_program;
pub mod encounter;
pub mod enemy;
mod enemy_stage;
pub mod entry;
pub mod escape;
pub mod event;
pub mod event_models;
mod simulation;
pub use simulation::{
    Entry, Graphics, Headless, Media, Output, PredictedMenu, Prediction, Presentation, Ready,
    Recordings, Simulation,
};
pub mod feedback;
#[cfg(test)]
mod fixtures;
mod hit;
pub mod items;
pub mod learning;
pub mod lifecycle;
pub mod martial;
pub mod model;
pub mod normal;
pub mod party;
mod pattern_spells;
pub mod profile;
mod projectile;
pub mod resident_spells;
pub mod results;
pub mod rewards;
pub mod stage;
mod stored_recovery;
pub mod stored_spells;
pub mod summons;
mod support_spells;
pub(crate) mod unison;
pub mod victory;
pub mod voice;
pub mod weapon;
pub use resonance_battle::{ActionDefinition, ActionDefinitions, ActionKey};

use resonance_battle::{EffectAppearance, PreparedEffectModel, ResourceId};
use resonance_content::battle_effect::{SourceBank, Tints, declaration::Declaration};

/// One descriptor per encounter resource. Simulation and presentation resolve
/// the same member closure even if several actions reference the bank.
#[derive(Clone, Debug, Default)]
pub(crate) struct EffectSelection {
    pub source: Option<Arc<SourceBank>>,
    pub members: Vec<u16>,
    slots: BTreeSet<u8>,
    pub models: BTreeMap<u8, PreparedEffectModel>,
    weapons:
        BTreeMap<(resonance_battle::ActorId, u8), Arc<BTreeMap<ResourceId, PreparedEffectModel>>>,
}

#[cfg_attr(test, derive(Clone))]
#[derive(Default)]
pub struct EffectBanks(BTreeMap<ResourceId, EffectSelection>);

impl EffectBanks {
    /// Reserve a slot even if an optional effect document was unavailable.
    pub fn bind(&mut self, resource: ResourceId, source: Option<Arc<SourceBank>>) -> Result<()> {
        (!self.0.contains_key(&resource))
            .require_with(|| format!("duplicate effect resource {resource}"))?;
        self.0.insert(
            resource,
            EffectSelection {
                source,
                ..Default::default()
            },
        );
        Ok(())
    }

    #[cfg(test)]
    fn mock(ids: impl IntoIterator<Item = u32>) -> Self {
        let mut banks = Self::default();
        for id in ids {
            banks.bind(ResourceId(id), None).unwrap();
        }
        banks
    }

    pub fn members(&self, resource: ResourceId) -> &[u16] {
        &self.0[&resource].members
    }

    /// The worklist handles recursive effects. A member is visited exactly once
    /// per bank and enumeration stays ordered for deterministic sound binding.
    pub fn effect_member(&mut self, resource: ResourceId, member: u16) -> Result<EffectAppearance> {
        let selection = self
            .0
            .get_mut(&resource)
            .with_context(|| format!("unbound effect resource {resource}"))?;
        let mut pending = Vec::new();
        let mut root = Some(member);
        while let Some(slot) = root.take().or_else(|| pending.pop()) {
            let Err(index) = selection.members.binary_search(&slot) else {
                continue;
            };
            selection.members.insert(index, slot);
            let Some(source) = &selection.source else {
                continue;
            };
            let Some(events) = source.programs.get(usize::from(slot)) else {
                continue;
            };
            for (actor, birth) in effect_program::spawns(source, events) {
                if let Declaration::ModelParticle { binding, .. } = actor {
                    selection.slots.insert(binding.slot);
                    if let Some(range) = birth.model {
                        selection.slots.extend(range.min as u8..=range.max as u8);
                    }
                }
                if let Ok(template) = actor.template() {
                    pending.extend(template.children());
                }
            }
        }
        Ok(resource.effect(member))
    }

    /// Publish sound, simulation and presentation from the same closed set.
    /// Only the two resident banks admit elemental palette overrides.
    pub(crate) fn prepare_effects(
        self,
        cache: &resonance_battle::EffectLibrary,
        sound: &mut impl FnMut(u16) -> Result<Option<resonance_battle::Sound>>,
        diagnostics: &resonance_content::diagnostics::Diagnostics,
        tinted: Option<([ResourceId; 2], &Tints)>,
    ) -> Result<(
        Vec<resonance_battle::EffectBank>,
        Vec<encounter::RenderEffect>,
    )> {
        let mut prepared = Vec::new();
        let mut render = Vec::new();
        for (id, selection) in self.0 {
            let Some(source) = selection.source.filter(|_| !selection.members.is_empty()) else {
                continue;
            };
            let mut bank = cache
                .prepare(
                    &source,
                    id,
                    &selection.members,
                    selection.models,
                    sound,
                    diagnostics,
                )
                .with_context(|| format!("prepare effect bank {id}"))?;
            for ((owner, slot), variants) in selection.weapons {
                bank.bind_weapon_models(slot, owner, resonance_battle::WeaponSlot(0), variants);
            }
            let tints = tinted.and_then(|(ids, tints)| ids.contains(&id).then_some(tints));
            render.push(encounter::render_effects(
                id,
                &source,
                selection.members,
                |member| bank.member(member),
                tints,
                diagnostics,
            )?);
            prepared.push(bank);
        }
        Ok((prepared, render))
    }
}
