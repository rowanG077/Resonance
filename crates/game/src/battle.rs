//! Battle sequence preparation. Filesystem integrity and rendering resource
//! preparation belong to the caller, before this batch can be activated.
pub mod ai;
pub mod audio;
pub mod authored;
pub mod command;
pub mod companion;
mod conditions;
pub mod contact_audio;
pub mod contact_feedback;
pub mod control;
pub mod death;
mod defense_system;
pub mod effect_program;
pub mod encounter;
pub mod enemy;
mod enemy_stage;
pub mod entry;
pub mod escape;
pub mod event;
pub mod feedback;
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
pub mod recoil;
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
use anyhow::{Context, Result, ensure};
pub use resonance_battle::{ActionDefinition, ActionDefinitions, ActionExecution, ActionKey};
use std::sync::Arc;

/// Asset members needed by the encounter and their ready presentation
/// resource generation.
#[derive(Debug, Clone)]
pub struct EffectResource {
    pub bank: Option<Arc<resonance_content::battle_effect::SourceBank>>,
    pub resource: resonance_battle::ResourceId,
    pub members: Vec<u16>,
    /// Verified model templates. Each particle owns its playback.
    pub models: std::collections::BTreeMap<u8, resonance_battle::PreparedEffectModel>,
}

#[cfg(test)]
impl EffectResource {
    fn empty(id: u32) -> Self {
        Self {
            bank: None,
            resource: resonance_battle::ResourceId(id),
            members: Vec::new(),
            models: Default::default(),
        }
    }
}

/// Effect banks collected while resolving native action resources.
#[derive(Default)]
pub struct ActionResources {
    pub effects: std::collections::BTreeMap<resonance_battle::ResourceId, EffectResource>,
}

impl EffectResource {
    fn model_ids(&self) -> impl Iterator<Item = (u8, resonance_battle::ResourceId)> + '_ {
        self.models
            .iter()
            .map(|(&slot, model)| (slot, model.resource()))
    }

    /// Discover child effects in the requesting bank before merging appearances.
    /// A member can spawn itself, so the pending list also records visited slots.
    fn expand(&self, members: &mut Vec<u16>) {
        if let Some(bank) = &self.bank {
            let mut next = 0;
            while let Some(&member) = members.get(next) {
                next += 1;
                for event in bank.programs.get(usize::from(member)).into_iter().flatten() {
                    if let resonance_content::battle_effect::EffectOperation::Spawn {
                        particle, ..
                    } = event.operation
                        && let Some(template) = bank
                            .actors
                            .get(usize::from(particle))
                            .and_then(|actor| actor.template().ok())
                    {
                        for child in [
                            template.bounce_effect,
                            template.floor_effect,
                            template.periodic_effect.map(|effect| effect.member),
                        ]
                        .into_iter()
                        .flatten()
                        {
                            if !members.contains(&child) {
                                members.push(child);
                            }
                        }
                    }
                }
            }
        }
    }
}

impl ActionResources {
    pub fn effect(&mut self, mut request: EffectResource) -> Result<()> {
        let members = std::mem::take(&mut request.members);
        self.register(std::borrow::Cow::Owned(request), members)
    }

    fn register(
        &mut self,
        request: std::borrow::Cow<'_, EffectResource>,
        mut members: Vec<u16>,
    ) -> Result<()> {
        use std::collections::btree_map::Entry;
        request.expand(&mut members);
        let bank = match self.effects.entry(request.resource) {
            Entry::Occupied(entry) => {
                let previous = entry.into_mut();
                ensure!(
                    previous.model_ids().eq(request.model_ids()),
                    "inconsistent effect resource {}",
                    request.resource
                );
                previous.members.append(&mut members);
                previous
            }
            Entry::Vacant(entry) => {
                let mut bank = request.into_owned();
                bank.members = members;
                entry.insert(bank)
            }
        };
        bank.members.sort_unstable();
        bank.members.dedup();
        Ok(())
    }

    /// Register one effect and return the matching runtime appearance.
    pub fn effect_member(
        &mut self,
        bank: &EffectResource,
        member: u16,
    ) -> Result<resonance_battle::EffectAppearance> {
        self.register(std::borrow::Cow::Borrowed(bank), vec![member])?;
        Ok(resonance_battle::EffectAppearance {
            resource: bank.resource,
            member,
        })
    }

    pub(crate) fn prepare_effects(
        &self,
        cache: &effect_program::cache::Cache,
        sound: &mut impl FnMut(u16) -> Result<Option<resonance_battle::Sound>>,
        diagnostics: &resonance_content::diagnostics::Diagnostics,
    ) -> Result<Vec<resonance_battle::EffectBank>> {
        self.effects
            .values()
            .filter_map(|request| request.bank.as_ref().map(|bank| (request, bank)))
            .map(|(request, source)| {
                cache
                    .prepare(
                        source,
                        request.resource,
                        &request.members,
                        request.models.clone(),
                        sound,
                        diagnostics,
                    )
                    .with_context(|| format!("prepare effect bank {}", request.resource))
            })
            .collect()
    }
}
