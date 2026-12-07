//! Learning rules evaluated after a technique use. Only prepared actions can be published.
use crate::{ActionKey, ActorId, Battle, Cue, TechniqueId};
use anyhow::{Context, Result, ensure};
use resonance_content::requirements;
use resonance_content::{
    arte::{
        Catalogue, LearningRoute, LearningRules, MAX_USES,
        document::{Entry, Key},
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

/// Resolved once per encounter and shared by every member.
#[derive(Debug)]
pub struct LearningCatalogue {
    entries: resonance_content::resources::Catalogue<Entry>,
    rules: Vec<LearningRules<TechniqueId>>,
    slots: BTreeMap<CharacterKey, Arc<[TechniqueId]>>,
}

impl LearningCatalogue {
    pub fn new(catalogue: &Catalogue) -> Result<Arc<Self>> {
        // Check the full catalogue, including entries no rule references.
        let entries = catalogue.entries();
        requirements!("too many techniques" => entries.len() <= usize::from(u16::MAX) + 1);
        let id =
            |key: &Key| -> Result<_> { Ok(TechniqueId(u16::try_from(entries.resolve(key)?)?)) };
        // Only the links need compiling. Capabilities and learning levels belong
        // to the immutable entries shared with the rest of the catalogue.
        let rules = entries
            .values()
            .map(|entry| entry.rules.learning.clone().try_map(|key| id(&key)))
            .collect::<Result<_>>()?;
        let mut slots = BTreeMap::new();
        for (actor, keys) in catalogue.learning() {
            slots.insert(actor.clone(), keys.iter().map(id).collect::<Result<_>>()?);
        }
        Ok(Arc::new(Self {
            entries: entries.clone(),
            rules,
            slots,
        }))
    }

    pub fn technique_id(&self, key: &Key) -> Result<TechniqueId> {
        let i = self
            .entries
            .resolve(key)
            .with_context(|| format!("unknown learning arte {key}"))?;
        Ok(TechniqueId(u16::try_from(i)?))
    }

    pub fn prepare_member(
        self: &Arc<Self>,
        actor: ActorId,
        mut entry: LearningEntry,
    ) -> Result<LearningMember> {
        let slots = self
            .slots
            .get(&entry.character)
            .context("missing character learning list")?;
        requirements!("invalid learning member" =>
            entry.level != 0, entry.current.iter().all(|id| slots.contains(id))
        );
        // Saved usage can outlive an arte's place on this character's learning list.
        entry.counts.retain(|id, _| slots.contains(id));
        requirements!("invalid technique usage history" =>
            entry.counts.values().all(|count| *count <= MAX_USES)
        );
        for &id in &entry.current {
            entry.counts.entry(id).or_insert(0);
        }
        Ok(LearningMember {
            actor,
            catalogue: Arc::clone(self),
            entry,
            slots: slots.clone(),
        })
    }

    fn rules(&self, id: TechniqueId) -> &LearningRules<TechniqueId> {
        &self.rules[id.index()]
    }
}

#[derive(Debug, Clone)]
pub struct LearningEntry {
    pub character: CharacterKey,
    pub level: u8,
    pub balance: i8,
    pub angel_progress: u32,
    pub learn_elemental_artes: bool,
    pub learn_both_arte_paths: bool,
    pub current: BTreeSet<TechniqueId>,
    pub counts: BTreeMap<TechniqueId, u16>,
}

#[derive(Debug, Clone)]
pub struct LearningMember {
    pub actor: ActorId,
    catalogue: Arc<LearningCatalogue>,
    entry: LearningEntry,
    slots: Arc<[TechniqueId]>,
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
        if !self.slots.contains(&id) {
            return None;
        }
        let count = self.entry.counts.entry(id).or_default();
        *count = count.saturating_add(1).min(MAX_USES);
        Some(())
    }
    pub(crate) fn mark_acquired(&mut self, id: TechniqueId) -> Result<bool> {
        ensure!(
            self.slots.contains(&id),
            "acquired technique is outside learning list"
        );
        self.entry.counts.entry(id).or_insert(0);
        Ok(self.entry.current.insert(id))
    }
    pub(crate) fn forget(&mut self, id: TechniqueId) -> Result<bool> {
        ensure!(
            self.slots.contains(&id),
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
    /// Visit base artes in learning slot order, consuming a roll for each eligible rule.
    pub fn select_after_count(
        &self,
        attempt: LearningAttempt,
        available: impl Fn(TechniqueId) -> bool,
        mut random: impl FnMut() -> u32,
    ) -> Result<Option<TechniqueId>> {
        let catalogue = &self.catalogue;
        let both = self.entry.learn_both_arte_paths;
        let casting = attempt.mode == LearningMode::Casting;
        let rules = |id| catalogue.rules(id);
        let eligible = |id: TechniqueId| {
            let (_, entry) = catalogue
                .entries
                .entry(id.index())
                .expect("validated learning slot");
            let capabilities = entry.rules.capabilities;
            !self.learned(id)
                && self.entry.angel_progress >= rules(id).minimum_angel_progress
                && entry
                    .learning_level()
                    .is_some_and(|level| self.entry.level >= level)
                && capabilities.spell == casting
                && (capabilities.regal_family == Some(crate::RegalArteFamily::Aerial))
                    == attempt.airborne
                && self.meets_arte_requirements(rules(id))
        };
        if let Some(current) = attempt.current {
            ensure!(self.slots.contains(&current), "unknown current technique");
            let (_, entry) = catalogue.entries.entry(current.index())?;
            if entry.rules.capabilities.spell != casting {
                return Ok(None);
            }
            let count = self.count(current);
            if self.entry.learn_elemental_artes
                && entry.menu.elemental_base.is_some()
                && !self.learned(current)
                && count >= LEARNING_USES
                && available(current)
            {
                return Ok(Some(current));
            }
            let links = rules(current);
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
                if available(next)
                    && self.slots.contains(&next)
                    && count >= rules(next).parent_uses
                    && (both || opposite.is_none_or(|id| !self.learned(id)))
                    && eligible(next)
                    && (both || random() % 100 < chance)
                {
                    return Ok(Some(next));
                }
            }
            if !casting {
                return Ok(None);
            }
        }
        // Steam rolls for base artes in the character's learning slot order.
        let route = if self.entry.balance > 0 {
            LearningRoute::Strike
        } else {
            LearningRoute::Technical
        };
        Ok(self.slots.iter().copied().find(|&id| {
            let rule = rules(id);
            available(id)
                && rule.parent.is_none()
                && (both || rule.route.is_none_or(|path| path == route))
                && eligible(id)
                && (both || random().is_multiple_of(BASE_LEARNING_ODDS))
        }))
    }

    fn meets_arte_requirements(&self, rule: &LearningRules<TechniqueId>) -> bool {
        !rule.excludes.iter().any(|&id| {
            let opposite_path = rule
                .route
                .zip(self.catalogue.rules(id).route)
                .is_some_and(|(candidate, excluded)| candidate != excluded);
            self.learned(id) && !(self.entry.learn_both_arte_paths && opposite_path)
        }) && rule.prerequisites.iter().all(|group| {
            group
                .any_of
                .iter()
                .any(|&id| self.learned(id) && self.count(id) >= group.minimum_uses)
        })
    }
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
    pub fn with_technique_learning_members(mut self, rows: Vec<LearningMember>) -> Result<Self> {
        let mut actors = crate::ActorSet::default();
        for row in &rows {
            requirements! {
                "technique learning member needs a prepared party actor" =>
                    self.actors
                        .get(row.actor.index())
                        .is_some_and(|actor| actor.side == crate::Side::Party);
                "duplicate technique learning member" => actors.insert(row.actor);
            }
        }
        self.technique_learning_members = rows;
        Ok(self)
    }
}

impl Battle {
    pub(crate) fn learning_member(&self, id: ActorId) -> Option<&LearningMember> {
        self.learning_members.iter().find(|r| r.actor == id)
    }
    pub(crate) fn learning_member_mut(&mut self, id: ActorId) -> Option<&mut LearningMember> {
        self.learning_members.iter_mut().find(|r| r.actor == id)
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
        self.learning_member(actor)
            .and_then(|member| member.catalogue.rules.get(arte.index()))
            .is_some_and(|links| {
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
        let action = self
            .prepared_technique(actor, catalogue)
            .with_context(|| {
                format!(
                    "unprepared learning action for actor {} technique {catalogue}",
                    actor.index()
                )
            })?
            .action;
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
