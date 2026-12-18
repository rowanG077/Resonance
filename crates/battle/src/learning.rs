//! Learning rules evaluated after a technique use. Only prepared actions can be published.
use crate::TechniqueId;
use anyhow::{Context, Result, ensure};
use resonance_content::{
    arte::{Catalogue, LearningRoute, LearningRules, document::Key},
    characters::Key as CharacterKey,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

const BASE_LEARNING_ODDS: u32 = 8;
const MIN_SUCCESSOR_CHANCE_PERCENT: u32 = 5;

#[derive(Debug, Clone)]
pub struct LearningCatalogue {
    data: Arc<LearningData>,
    elemental: BTreeSet<TechniqueId>,
    learn_elemental_artes: bool,
    learn_both_arte_paths: bool,
}
#[derive(Debug)]
struct LearningData {
    entries: resonance_content::resources::Catalogue<resonance_content::arte::document::Entry>,
    definitions: Vec<LearningRow>,
    learning: BTreeMap<CharacterKey, Vec<TechniqueId>>,
}
#[derive(Debug)]
struct LearningRow {
    learning: LearningRules<TechniqueId>,
    required_level: u16,
    capabilities: resonance_content::arte::TechniqueCapabilities,
}

impl LearningCatalogue {
    pub fn new(catalogue: Arc<Catalogue>) -> Result<Self> {
        // Every prepared arte handle must fit, including entries no rule references.
        ensure!(
            catalogue.entries().len() <= usize::from(u16::MAX) + 1,
            "too many techniques"
        );
        let id = |key: &Key| -> Result<TechniqueId> {
            Ok(TechniqueId(u16::try_from(
                catalogue.entries().resolve(key)?,
            )?))
        };
        let definitions = catalogue
            .entries()
            .values()
            .map(|entry| {
                let source = &entry.rules;
                let rule = &source.learning;
                Ok(LearningRow {
                    required_level: source.required_level,
                    capabilities: source.capabilities,
                    learning: LearningRules {
                        route: rule.route,
                        parent: rule.parent.as_ref().map(id).transpose()?,
                        technical_successor: rule
                            .technical_successor
                            .as_ref()
                            .map(id)
                            .transpose()?,
                        strike_successor: rule.strike_successor.as_ref().map(id).transpose()?,
                        parent_uses: rule.parent_uses,
                        prerequisites: rule
                            .prerequisites
                            .iter()
                            .map(|group| {
                                Ok(resonance_content::arte::LearningPrerequisite {
                                    any_of: group.any_of.iter().map(id).collect::<Result<_>>()?,
                                    minimum_uses: group.minimum_uses,
                                })
                            })
                            .collect::<Result<_>>()?,
                        excludes: rule.excludes.iter().map(id).collect::<Result<_>>()?,
                        requires_story_unlock: rule.requires_story_unlock,
                    },
                })
            })
            .collect::<Result<_>>()?;
        let learning = catalogue
            .learning()
            .keys()
            .map(|owner| {
                Ok((
                    owner.clone(),
                    catalogue
                        .battle_candidates(owner)?
                        .into_iter()
                        .map(id)
                        .collect::<Result<_>>()?,
                ))
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            data: Arc::new(LearningData {
                entries: catalogue.entries().clone(),
                definitions,
                learning,
            }),
            elemental: BTreeSet::new(),
            learn_elemental_artes: false,
            learn_both_arte_paths: false,
        })
    }
    pub fn technique_id(&self, key: &Key) -> Result<TechniqueId> {
        Ok(TechniqueId(u16::try_from(
            self.data
                .entries
                .resolve(key)
                .with_context(|| format!("unknown learning arte {key}"))?,
        )?))
    }
    pub fn with_elemental_artes(mut self, keys: impl IntoIterator<Item = Key>) -> Result<Self> {
        self.elemental = keys
            .into_iter()
            .map(|key| self.technique_id(&key))
            .collect::<Result<_>>()?;
        Ok(self)
    }

    pub fn with_elemental_learning(mut self, enabled: bool) -> Self {
        self.learn_elemental_artes = enabled;
        self
    }

    pub fn with_both_arte_paths(mut self, enabled: bool) -> Self {
        self.learn_both_arte_paths = enabled;
        self
    }

    pub fn prepare_member(&self, mut entry: LearningEntry) -> Result<LearningMember> {
        let allowed: BTreeSet<TechniqueId> = self
            .data
            .learning
            .get(&entry.character)
            .context("missing character learning list")?
            .iter()
            .copied()
            .collect();
        ensure!(
            entry.level != 0 && entry.current.is_subset(&allowed),
            "invalid learning member"
        );
        // Saved usage can outlive an arte's place on this character's learning list.
        entry.counts.retain(|id, _| allowed.contains(id));
        ensure!(
            entry
                .counts
                .values()
                .all(|count| *count <= resonance_content::arte::MAX_USES),
            "invalid technique usage history"
        );
        for &id in &entry.current {
            entry.counts.entry(id).or_insert(0);
        }
        Ok(LearningMember {
            catalogue: self.clone(),
            entry,
            allowed,
        })
    }

    fn row(&self, id: TechniqueId) -> &LearningRow {
        &self.data.definitions[id.index()]
    }
}

#[derive(Debug, Clone)]
pub struct LearningEntry {
    pub character: CharacterKey,
    pub level: u8,
    pub balance: i8,
    pub story_unlocked: bool,
    pub current: BTreeSet<TechniqueId>,
    pub counts: BTreeMap<TechniqueId, u16>,
}

#[derive(Debug, Clone)]
pub struct LearningMember {
    catalogue: LearningCatalogue,
    entry: LearningEntry,
    allowed: BTreeSet<TechniqueId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LearningMode {
    Martial,
    Casting,
}

#[derive(Debug, Clone, Copy)]
pub struct LearningAttempt {
    pub mode: LearningMode,
    pub current: Option<TechniqueId>,
    pub airborne: bool,
}

impl LearningMember {
    pub fn current(&self) -> &BTreeSet<TechniqueId> {
        &self.entry.current
    }
    pub fn counts(&self) -> &BTreeMap<TechniqueId, u16> {
        &self.entry.counts
    }
    pub(crate) fn record_use(&mut self, id: TechniqueId) -> Option<()> {
        if !self.allowed.contains(&id) {
            return None;
        }
        let count = self.entry.counts.entry(id).or_default();
        *count = count
            .saturating_add(1)
            .min(resonance_content::arte::MAX_USES);
        Some(())
    }
    pub(crate) fn mark_acquired(&mut self, id: TechniqueId) -> Result<bool> {
        ensure!(
            self.allowed.contains(&id),
            "acquired technique is outside learning list"
        );
        self.entry.counts.entry(id).or_insert(0);
        Ok(self.entry.current.insert(id))
    }
    pub(crate) fn forget(&mut self, id: TechniqueId) -> Result<bool> {
        ensure!(
            self.allowed.contains(&id),
            "forgotten technique is outside learning list"
        );
        Ok(self.entry.current.remove(&id))
    }
    fn learned(&self, id: TechniqueId) -> bool {
        self.entry.current.contains(&id)
    }
    fn count(&self, id: TechniqueId) -> u16 {
        self.entry.counts.get(&id).copied().unwrap_or(0)
    }
    fn eligible(&self, id: TechniqueId, attempt: LearningAttempt) -> bool {
        let row = self.catalogue.row(id);
        let capabilities = row.capabilities;
        self.allowed.contains(&id)
            && !self.entry.current.contains(&id)
            && (!row.learning.requires_story_unlock || self.entry.story_unlocked)
            && row.required_level != 0
            && u16::from(self.entry.level) >= row.required_level
            && capabilities.spell == (attempt.mode == LearningMode::Casting)
            && (capabilities.regal_family == Some(crate::RegalArteFamily::Aerial))
                == attempt.airborne
    }

    /// Visit candidates in battle priority order, consuming a roll for each eligible rule.
    pub fn select_after_count(
        &self,
        attempt: LearningAttempt,
        available: impl Fn(TechniqueId) -> bool,
        mut random: impl FnMut() -> u32,
    ) -> Result<Option<TechniqueId>> {
        if let Some(current) = attempt.current {
            ensure!(self.allowed.contains(&current), "unknown current technique");
            let row = self.catalogue.row(current);
            let spell = row.capabilities.spell;
            if spell != (attempt.mode == LearningMode::Casting) {
                return Ok(None);
            }
            if self.catalogue.learn_elemental_artes
                && self.catalogue.elemental.contains(&current)
                && !self.learned(current)
                && self.count(current) >= resonance_content::arte::elemental::LEARNING_USES
                && available(current)
            {
                return Ok(Some(current));
            }
            let (next, opposite) = if self.entry.balance <= 0 {
                (
                    row.learning.technical_successor,
                    row.learning.strike_successor,
                )
            } else {
                (
                    row.learning.strike_successor,
                    row.learning.technical_successor,
                )
            };
            let both_paths = self.catalogue.learn_both_arte_paths;
            for next in [next, opposite.filter(|_| both_paths)]
                .into_iter()
                .flatten()
            {
                let requirements = &self.catalogue.row(next).learning;
                if !available(next)
                    || !self.eligible(next, attempt)
                    || self.count(current) < requirements.parent_uses
                    || (!both_paths && opposite.is_some_and(|id| self.learned(id)))
                    || !self.meets_arte_requirements(requirements)
                {
                    continue;
                }
                let chance = (u32::from(self.entry.balance.unsigned_abs()) / 2)
                    .max(MIN_SUCCESSOR_CHANCE_PERCENT);
                if both_paths || random() % 100 < chance {
                    return Ok(Some(next));
                }
            }
            if attempt.mode == LearningMode::Martial {
                return Ok(None);
            }
        }
        for &id in &self.catalogue.data.learning[&self.entry.character] {
            let row = self.catalogue.row(id);
            if available(id)
                && row.learning.parent.is_none()
                && self.eligible(id, attempt)
                && self.base_eligible(&row.learning)
                && (self.catalogue.learn_both_arte_paths
                    || random().is_multiple_of(BASE_LEARNING_ODDS))
            {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    fn base_eligible(&self, rule: &LearningRules<TechniqueId>) -> bool {
        let route_matches = match rule.route {
            Some(LearningRoute::Technical) => self.entry.balance <= 0,
            Some(LearningRoute::Strike) => self.entry.balance > 0,
            None => true,
        };
        (route_matches || self.catalogue.learn_both_arte_paths)
            && self.meets_arte_requirements(rule)
    }

    fn meets_arte_requirements(&self, rule: &LearningRules<TechniqueId>) -> bool {
        !rule.excludes.iter().any(|&id| {
            let opposite_path = rule
                .route
                .zip(self.catalogue.row(id).learning.route)
                .is_some_and(|(candidate, excluded)| candidate != excluded);
            self.learned(id) && !(self.catalogue.learn_both_arte_paths && opposite_path)
        }) && rule.prerequisites.iter().all(|group| {
            group
                .any_of
                .iter()
                .any(|&id| self.learned(id) && self.count(id) >= group.minimum_uses)
        })
    }
}

/// Learned membership and learning operands for one actor. Prepared action
/// capacity is separate; catalogue metadata alone does not make an action usable.
#[derive(Debug, Clone)]
pub struct TechniqueLearningMember {
    pub actor: crate::ActorId,
    pub member: LearningMember,
}

/// A successful acquisition published by the battle owner. The action handle
/// names the existing actor-owned prepared technique; the event creates no executable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TechniqueAcquisition {
    pub actor: crate::ActorId,
    pub catalogue: TechniqueId,
    pub action: crate::ActionKey,
}

impl crate::PreparedBattle {
    /// Join saved-party learning parameters. Acquisitions update the battle-local copy and are
    /// persisted with results.
    pub fn with_technique_learning_members(
        mut self,
        rows: Vec<TechniqueLearningMember>,
    ) -> Result<Self> {
        let mut actors = BTreeSet::new();
        for row in &rows {
            ensure!(
                self.actors
                    .get(row.actor.index())
                    .is_some_and(|actor| actor.side == crate::Side::Party),
                "technique learning member needs a prepared party actor"
            );
            ensure!(
                actors.insert(row.actor),
                "duplicate technique learning member"
            );
        }
        self.technique_learning_members = rows;
        Ok(self)
    }
}

impl crate::Battle {
    /// Read the current live membership for a prepared usage identity. A
    /// missing owner means this encounter has no learning projection for it.
    /// Historical ledger rows remain valid after the live member forgets one.
    pub fn current_techniques(&self, actor: crate::ActorId) -> Option<&BTreeSet<TechniqueId>> {
        self.learning_members
            .iter()
            .find(|row| row.actor == actor)
            .map(|row| row.member.current())
    }

    pub(crate) fn is_direct_arte_upgrade(
        &self,
        actor: crate::ActorId,
        arte: TechniqueId,
        next: TechniqueId,
    ) -> bool {
        self.learning_members
            .iter()
            .find(|row| row.actor == actor)
            .and_then(|row| row.member.catalogue.data.definitions.get(arte.index()))
            .is_some_and(|row| {
                row.learning.technical_successor == Some(next)
                    || row.learning.strike_successor == Some(next)
            })
    }

    pub fn technique_is_current(
        &self,
        actor: crate::ActorId,
        catalogue: TechniqueId,
    ) -> Option<bool> {
        self.learning_members
            .iter()
            .find(|row| row.actor == actor)
            .map(|row| row.member.current().contains(&catalogue))
    }

    /// Publish one selected acquisition only when its complete action body was
    /// prepared in this encounter. Learning selection filters to this capacity;
    /// direct callers cannot publish an unavailable action.
    pub fn record_technique_acquisition(
        &mut self,
        actor: crate::ActorId,
        catalogue: TechniqueId,
    ) -> Result<crate::ActionKey> {
        ensure!(!self.ended, "technique acquisition after battle completion");
        let action = self
            .prepared
            .actor_setup
            .get(actor.index())
            .and_then(|setup| {
                setup
                    .techniques
                    .iter()
                    .find(|row| row.catalogue == catalogue)
            })
            .map(|row| row.action)
            .with_context(|| {
                format!(
                    "unprepared learning action for actor {} technique {}",
                    actor.index(),
                    catalogue
                )
            })?;
        let row = self
            .learning_members
            .iter_mut()
            .find(|row| row.actor == actor)
            .context("technique acquisition needs a learning member")?;
        if !row.member.mark_acquired(catalogue)? {
            return Ok(action);
        }
        if let Some(control) = self
            .runtime
            .get_mut(actor.index())
            .and_then(|state| state.control.as_mut())
        {
            control.disabled_techniques.remove(&action);
            if let Some(slot) = control.shortcuts.iter_mut().find(|id| id.is_none()) {
                *slot = Some(catalogue);
            }
        }
        self.ledger
            .technique_acquisitions
            .push(TechniqueAcquisition {
                actor,
                catalogue,
                action,
            });
        self.pending_cues.push(crate::Cue::TechniqueAcquired {
            actor,
            action,
            spell: matches!(
                &self.prepared.actions[action].execution,
                crate::ActionExecution::Casting(_)
            ),
        });
        Ok(action)
    }

    /// Ordered successful acquisition events for notices and observations.
    pub fn technique_acquisitions(&self) -> &[TechniqueAcquisition] {
        &self.ledger.technique_acquisitions
    }
}

#[cfg(test)]
mod tests;
