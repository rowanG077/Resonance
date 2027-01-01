//! Learning rules evaluated after a technique use. Only prepared actions can be published.
use crate::prelude::*;
use crate::{PreparedTechnique, TechniqueId};
use resonance_content::arte::{
    Catalogue, LearningRoute, LearningRules, MAX_USES,
    document::{Entry, Key},
    elemental::LEARNING_USES,
};

const BASE_LEARNING_ODDS: u32 = 8;
const MIN_SUCCESSOR_CHANCE_PERCENT: u32 = 5;

impl Training {
    /// A form selects its own ordered slots while sharing the admitted learning links.
    pub fn new(
        catalogue: &Arc<Catalogue>,
        repertoire: &[Key],
        mut entry: LearningEntry,
    ) -> Result<Self> {
        let slots = repertoire
            .iter()
            .map(|key| catalogue.technique_id(key))
            .collect::<Result<Arc<[_]>>>()?;
        (entry.level != 0 && entry.current.iter().all(|id| slots.contains(id)))
            .require("invalid learning member")?;
        // Saved usage can outlive an arte's place on this character's learning list.
        entry.counts.retain(|id, _| slots.contains(id));
        entry
            .counts
            .values()
            .all(|count| *count <= MAX_USES)
            .require("invalid technique usage history")?;
        for &id in &entry.current {
            entry.counts.entry(id).or_insert(0);
        }
        Ok(Training {
            acquired: Vec::new(),
            forgotten: BTreeSet::new(),
            theft: Vec::new(),
            catalogue: Arc::clone(catalogue),
            entry,
            slots,
        })
    }
}

#[derive(Debug, Clone)]
pub struct LearningEntry {
    pub level: u8,
    pub balance: i8,
    pub angel_progress: u32,
    pub learn_elemental_artes: bool,
    pub learn_both_arte_paths: bool,
    pub current: BTreeSet<TechniqueId>,
    pub counts: BTreeMap<TechniqueId, u16>,
}

/// Live policy and progress of one fighter. Some encounters provide actions
/// without a learning list. They can still restrict autonomous use.
#[derive(Debug, Default, Clone)]
pub struct Repertoire {
    pub(crate) training: Option<Box<Training>>,
    disabled: BTreeSet<ActionKey>,
}

impl Repertoire {
    pub fn new(training: Training) -> Self {
        Self {
            training: Some(Box::new(training)),
            ..Self::default()
        }
    }

    pub fn training(&self) -> Option<&Training> {
        self.training.as_deref()
    }

    pub(crate) fn activate(
        setup: &mut crate::ActorSetup,
        actions: &crate::ActionDefinitions,
        balance: i8,
    ) -> Self {
        let mut repertoire = std::mem::take(&mut setup.repertoire);
        if let Some(training) = &mut repertoire.training {
            // The final loadout is authoritative, including any entry overrides.
            training.entry.balance = balance;
            // Title credit counts only the theft actions bound to this fighter.
            training.theft.clear();
            for row in &setup.techniques {
                if let crate::ActionDefinition::Attack(attack) = &actions[row.action]
                    && attack
                        .events
                        .iter()
                        .any(|(_, event)| matches!(event, crate::AttackEvent::Steal(_)))
                {
                    training.theft.push(row.catalogue);
                }
            }
        }
        repertoire
    }

    pub(crate) fn validate(
        &self,
        party: bool,
        controlled: bool,
        actions: &BTreeSet<ActionKey>,
    ) -> Result<()> {
        (party || self.training.is_none()).require("technique learning needs a party actor")?;
        (controlled || self.disabled.is_empty())
            .require("disabled techniques require a controller")?;
        self.disabled
            .is_subset(actions)
            .require("disabled technique is outside the actor's prepared capacity")
    }

    pub(crate) fn enabled(&self, action: ActionKey) -> bool {
        !self.disabled.contains(&action)
    }

    pub fn set_enabled(&mut self, action: ActionKey, enabled: bool) -> bool {
        if enabled {
            self.disabled.remove(&action)
        } else {
            self.disabled.insert(action)
        }
    }

    fn acquire(&mut self, technique: PreparedTechnique) -> Result<bool> {
        let training = self
            .training
            .as_mut()
            .context("technique acquisition needs a learning member")?;
        if !training.mark_acquired(technique.catalogue)? {
            return Ok(false);
        }
        self.set_enabled(technique.action, true);
        Ok(true)
    }

    pub(crate) fn forget(&mut self, technique: PreparedTechnique) -> Result<()> {
        self.training
            .as_mut()
            .context("Tech forget needs a learning member")?
            .forget(technique.catalogue)?;
        self.set_enabled(technique.action, false);
        Ok(())
    }
}

/// The catalogue and slot order are shared. Counts survive forgetting, and
/// an arte can accumulate uses before it is permanently learned.
#[derive(Debug, Clone)]
pub struct Training {
    catalogue: Arc<Catalogue>,
    entry: LearningEntry,
    slots: Arc<[TechniqueId]>,
    theft: Vec<TechniqueId>,
    // Bounded by the learning list even when the same arte is relearned.
    acquired: Vec<TechniqueId>,
    forgotten: BTreeSet<TechniqueId>,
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

impl Training {
    pub fn current(&self) -> &BTreeSet<TechniqueId> {
        &self.entry.current
    }
    pub fn counts(&self) -> &BTreeMap<TechniqueId, u16> {
        &self.entry.counts
    }
    fn slot(&self, id: TechniqueId) -> (&Key, &Entry) {
        self.catalogue
            .entries()
            .entry(id.index())
            .expect("validated learning slot")
    }

    /// Bind every available action in learning order, including unlearned
    /// artes. Companion priority is applied only after action IDs are bound.
    pub fn slots(&self) -> impl ExactSizeIterator<Item = (TechniqueId, &Key, &Entry)> {
        self.slots.iter().map(|&id| {
            let (key, entry) = self.slot(id);
            (id, key, entry)
        })
    }

    pub fn battle_priority(&self, id: TechniqueId) -> u64 {
        self.catalogue.battle_priority(id.0)
    }

    /// Final membership changes are idempotent on a party snapshot. Release
    /// bindings before assigning newly learned artes in first-acquisition order.
    pub fn forgotten(&self) -> impl Iterator<Item = &Key> {
        self.forgotten.iter().map(|&id| self.slot(id).0)
    }
    pub fn acquired(&self) -> impl Iterator<Item = &Key> {
        self.acquired
            .iter()
            .filter(|&&id| self.learned(id))
            .map(|&id| self.slot(id).0)
    }
    pub fn uses(&self) -> impl Iterator<Item = (&Key, u16)> {
        self.counts()
            .iter()
            .map(|(&id, &uses)| (self.slot(id).0, uses))
    }

    pub(crate) fn theft_uses(&self, id: TechniqueId) -> Option<u16> {
        self.theft.contains(&id).then(|| {
            self.theft
                .iter()
                .map(|&technique| self.count(technique))
                .fold(0, u16::saturating_add)
        })
    }

    pub(crate) fn record_use(&mut self, id: TechniqueId) -> Option<()> {
        if !self.slots.contains(&id) {
            return None;
        }
        let count = self.entry.counts.entry(id).or_default();
        *count = count.saturating_add(1).min(MAX_USES);
        Some(())
    }
    fn mark_acquired(&mut self, id: TechniqueId) -> Result<bool> {
        self.slots
            .contains(&id)
            .require("acquired technique is outside learning list")?;
        if !self.entry.current.insert(id) {
            return Ok(false);
        }
        self.entry.counts.entry(id).or_insert(0);
        self.forgotten.remove(&id);
        if !self.acquired.contains(&id) {
            self.acquired.push(id);
        }
        Ok(true)
    }
    pub(crate) fn forget(&mut self, id: TechniqueId) -> Result<bool> {
        self.slots
            .contains(&id)
            .require("forgotten technique is outside learning list")?;
        let removed = self.entry.current.remove(&id);
        if removed {
            self.forgotten.insert(id);
        }
        Ok(removed)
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
        let route = LearningRoute::from_balance(self.entry.balance);
        let casting = attempt.mode == LearningMode::Casting;
        let rules = |id: TechniqueId| &catalogue.links()[id.index()];
        let eligible = |id: TechniqueId| {
            let (_, entry) = self.slot(id);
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
            self.slots
                .contains(&current)
                .require("unknown current technique")?;
            let (_, entry) = self.slot(current);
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
            if route == LearningRoute::Strike {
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
                .zip(self.catalogue.links()[id.index()].route)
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

impl Battle {
    pub fn training(&self, actor: ActorId) -> Option<&Training> {
        self.runtime.get(actor.index())?.repertoire.training()
    }

    /// Read the current live membership for a prepared usage identity. A
    /// missing owner means this encounter has no learning projection for it.
    /// Historical ledger rows remain valid after the live member forgets one.
    pub fn current_techniques(&self, actor: ActorId) -> Option<&BTreeSet<TechniqueId>> {
        Some(self.training(actor)?.current())
    }

    pub(crate) fn is_direct_arte_upgrade(
        &self,
        actor: ActorId,
        arte: TechniqueId,
        next: TechniqueId,
    ) -> bool {
        self.training(actor)
            .and_then(|member| member.catalogue.links().get(arte.index()))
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
        (!self.ended).require("technique acquisition after battle completion")?;
        let technique = *self.prepared_technique(actor, catalogue).with_context(|| {
            format!(
                "unprepared learning action for actor {} technique {catalogue}",
                actor.index()
            )
        })?;
        let action = technique.action;
        if self.runtime[actor].repertoire.acquire(technique)? {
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
