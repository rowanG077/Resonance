//! Learning rules evaluated after a technique use. Only prepared actions can be published.
use crate::{ActionKey, ActorId, Battle, Cue, TechniqueId};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    arte::{
        Catalogue, LearningRoute, LearningRules, MAX_USES, TechniqueCapabilities, document::Key,
        elemental::LEARNING_USES,
    },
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
    elemental: bool,
    learning_level: Option<u8>,
    capabilities: TechniqueCapabilities,
}

impl LearningCatalogue {
    pub fn new(catalogue: Arc<Catalogue>) -> Result<Self> {
        // Check the full catalogue, including entries no rule references.
        let entries = catalogue.entries();
        ensure!(
            entries.len() <= usize::from(u16::MAX) + 1,
            "too many techniques"
        );
        let id =
            |key: &Key| -> Result<_> { Ok(TechniqueId(u16::try_from(entries.resolve(key)?)?)) };
        let mut definitions = Vec::with_capacity(entries.len());
        for entry in entries.values() {
            let rules = &entry.rules;
            definitions.push(LearningRow {
                elemental: entry.menu.elemental_base.is_some(),
                learning_level: entry.learning_level(),
                capabilities: rules.capabilities,
                learning: rules.learning.clone().try_map(|key| id(&key))?,
            });
        }
        // Steam rolls for base artes in the character's learning slot order.
        let mut learning = BTreeMap::new();
        for (actor, keys) in catalogue.learning() {
            let slots = keys.iter().map(id).collect::<Result<_>>()?;
            learning.insert(actor.clone(), slots);
        }
        Ok(Self {
            data: Arc::new(LearningData {
                entries: catalogue.entries().clone(),
                definitions,
                learning,
            }),
            learn_elemental_artes: false,
            learn_both_arte_paths: false,
        })
    }
    pub fn technique_id(&self, key: &Key) -> Result<TechniqueId> {
        let i = self
            .data
            .entries
            .resolve(key)
            .with_context(|| format!("unknown learning arte {key}"))?;
        Ok(TechniqueId(u16::try_from(i)?))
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
        let slots = self
            .data
            .learning
            .get(&entry.character)
            .context("missing character learning list")?;
        let allowed: BTreeSet<_> = slots.iter().copied().collect();
        ensure!(
            entry.level != 0 && entry.current.is_subset(&allowed),
            "invalid learning member"
        );
        // Saved usage can outlive an arte's place on this character's learning list.
        entry.counts.retain(|id, _| allowed.contains(id));
        ensure!(
            entry.counts.values().all(|count| *count <= MAX_USES),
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
    pub angel_progress: u32,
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
        *count = count.saturating_add(1).min(MAX_USES);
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
            && self.entry.angel_progress >= row.learning.minimum_angel_progress
            && row
                .learning_level
                .is_some_and(|level| self.entry.level >= level)
            && capabilities.spell == (attempt.mode == LearningMode::Casting)
            && (capabilities.regal_family == Some(crate::RegalArteFamily::Aerial))
                == attempt.airborne
    }

    /// Visit base artes in learning slot order, consuming a roll for each eligible rule.
    pub fn select_after_count(
        &self,
        attempt: LearningAttempt,
        available: impl Fn(TechniqueId) -> bool,
        mut random: impl FnMut() -> u32,
    ) -> Result<Option<TechniqueId>> {
        let data = &self.catalogue;
        let both = data.learn_both_arte_paths;
        let casting = attempt.mode == LearningMode::Casting;
        if let Some(current) = attempt.current {
            ensure!(self.allowed.contains(&current), "unknown current technique");
            let row = data.row(current);
            if row.capabilities.spell != casting {
                return Ok(None);
            }
            let count = self.count(current);
            if data.learn_elemental_artes
                && row.elemental
                && !self.learned(current)
                && count >= LEARNING_USES
                && available(current)
            {
                return Ok(Some(current));
            }
            let links = &row.learning;
            let mut paths = [links.technical_successor, links.strike_successor];
            if self.entry.balance > 0 {
                paths.reverse();
            }
            let opposite = paths[1];
            if !both {
                paths[1] = None;
            }
            let chance = (u32::from(self.entry.balance.unsigned_abs()) / 2)
                .max(MIN_SUCCESSOR_CHANCE_PERCENT);
            for next in paths.into_iter().flatten() {
                let rule = &data.row(next).learning;
                if available(next)
                    && self.eligible(next, attempt)
                    && count >= rule.parent_uses
                    && (both || opposite.is_none_or(|id| !self.learned(id)))
                    && self.meets_arte_requirements(rule)
                    && (both || random() % 100 < chance)
                {
                    return Ok(Some(next));
                }
            }
            if !casting {
                return Ok(None);
            }
        }
        let slots = &self.catalogue.data.learning[&self.entry.character];
        Ok(slots.iter().copied().find(|&id| {
            let rule = &data.row(id).learning;
            available(id)
                && rule.parent.is_none()
                && self.eligible(id, attempt)
                && self.base_eligible(rule)
                && (both || random().is_multiple_of(BASE_LEARNING_ODDS))
        }))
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
    pub actor: ActorId,
    pub member: LearningMember,
}

/// A successful acquisition published by the battle owner. The action handle
/// names the existing actor-owned prepared technique; the event creates no executable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TechniqueAcquisition {
    pub actor: ActorId,
    pub catalogue: TechniqueId,
    pub action: ActionKey,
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

impl Battle {
    pub(crate) fn learning_member(&self, id: ActorId) -> Option<&LearningMember> {
        Some(&self.learning_members.iter().find(|r| r.actor == id)?.member)
    }
    pub(crate) fn learning_member_mut(&mut self, id: ActorId) -> Option<&mut LearningMember> {
        let row = self.learning_members.iter_mut().find(|r| r.actor == id)?;
        Some(&mut row.member)
    }

    /// Read the current live membership for a prepared usage identity. A
    /// missing owner means this encounter has no learning projection for it.
    /// Historical ledger rows remain valid after the live member forgets one.
    pub fn current_techniques(&self, actor: ActorId) -> Option<&BTreeSet<TechniqueId>> {
        Some(self.learning_member(actor)?.current())
    }

    pub(crate) fn is_direct_arte_upgrade(
        &self,
        actor: ActorId,
        arte: TechniqueId,
        next: TechniqueId,
    ) -> bool {
        let Some(member) = self.learning_member(actor) else {
            return false;
        };
        let definitions = &member.catalogue.data.definitions;
        definitions.get(arte.index()).is_some_and(|row| {
            let links = &row.learning;
            [links.technical_successor, links.strike_successor].contains(&Some(next))
        })
    }

    pub fn technique_is_current(&self, actor: ActorId, catalogue: TechniqueId) -> Option<bool> {
        Some(self.current_techniques(actor)?.contains(&catalogue))
    }

    /// Publish one selected acquisition only when its complete action body was
    /// prepared in this encounter. Learning selection filters to this capacity;
    /// direct callers cannot publish an unavailable action.
    pub fn record_technique_acquisition(
        &mut self,
        actor: ActorId,
        catalogue: TechniqueId,
    ) -> Result<ActionKey> {
        ensure!(!self.ended, "technique acquisition after battle completion");
        let binding = self.prepared_technique(actor, catalogue).with_context(|| {
            format!(
                "unprepared learning action for actor {} technique {}",
                actor.index(),
                catalogue
            )
        })?;
        let action = binding.action;
        let member = self
            .learning_member_mut(actor)
            .context("technique acquisition needs a learning member")?;
        if member.mark_acquired(catalogue)? {
            if let Some(control) = self.controller_mut(actor) {
                control.disabled_techniques.remove(&action);
            }
            let event = TechniqueAcquisition {
                actor,
                catalogue,
                action,
            };
            self.ledger.technique_acquisitions.push(event);
            let spell = self.prepared.casting(action).is_some();
            self.pending_cues.push(Cue::TechniqueAcquired {
                actor,
                action,
                spell,
            });
        }
        Ok(action)
    }

    /// Ordered successful acquisition events for notices and observations.
    pub fn technique_acquisitions(&self) -> &[TechniqueAcquisition] {
        &self.ledger.technique_acquisitions
    }
}

#[cfg(test)]
mod tests;
