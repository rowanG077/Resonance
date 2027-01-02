//! Queued item use and the Magic Lens panel.
//! The caller lends inventory and knowledge for one synchronous release.
use crate::PreparedBattle;
use crate::prelude::*;
use std::collections::btree_map::OccupiedEntry;

/// Shared delay between successful item releases, in simulation ticks.
pub const ITEM_COOLDOWN_TICKS: u16 = 120;

mod release;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Release {
    pub user: ActorId,
    pub target: ActorId,
    pub item: u16,
}

#[derive(Clone, Copy, Debug)]
pub struct StealRequest {
    pub user: ActorId,
    pub target: ActorId,
    pub adjusted_roll: u16,
    pub guaranteed: bool,
    /// Item Rover also takes one tenth of the enemy's ordinary Gald reward.
    pub gald: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stolen {
    Item(String),
    Gald(u32),
    ItemAndGald(String, u32),
}

/// Inventory transactions remain synchronous with their gameplay release.
pub trait Provider {
    fn steal(&mut self, _: StealRequest) -> Result<Option<Stolen>> {
        anyhow::bail!("battle stealing storage is not available")
    }
    fn acquire_item(&mut self, _: Release, scan: bool) -> Result<ItemLoan<'_>> {
        let kind = if scan { "scan" } else { "item" };
        anyhow::bail!("battle {kind} storage is not available")
    }
}

pub struct Unavailable;
impl Provider for Unavailable {}

/// Dropping a preflight must leave inventory, species knowledge and gel history
/// untouched. Consuming it performs all three writes and reports new discoveries.
#[must_use = "a validated release must consume its inventory loan"]
pub struct ItemLoan<'a>(Box<dyn FnOnce(bool) -> bool + 'a>);

impl<'a> ItemLoan<'a> {
    pub fn new<K: Ord + 'a>(
        mut stack: OccupiedEntry<'a, K, u8>,
        gel_history: &'a mut bool,
        discover: impl FnOnce() -> bool + 'a,
    ) -> Result<Self> {
        let remaining = stack
            .get()
            .checked_sub(1)
            .context("empty battle item stack")?;
        Ok(Self(Box::new(move |record_gel| {
            let learned = discover();
            *gel_history |= record_gel;
            if remaining == 0 {
                stack.remove();
            } else {
                *stack.get_mut() = remaining;
            }
            learned
        })))
    }

    pub fn consume(self, record_gel: bool) -> bool {
        (self.0)(record_gel)
    }
}

/// A first scan or a first location learned by Raine triggers the discovery notice.
pub fn record_scan(scanned: &mut bool, location: Option<&mut bool>) -> bool {
    let mut learned = !*scanned;
    *scanned = true;
    if let Some(location) = location {
        learned |= !*location;
        *location = true;
    }
    learned
}

#[derive(Clone, Copy, Debug)]
pub struct User {
    /// Requested visual pose; item timing and release do not depend on it.
    pub motion: Option<crate::MotionBinding>,
    pub quick: bool,
}

/// Inventory and notices keep their handles. Targeting, simulation, and
/// presentation share the effect and flags prepared by the content layer.
pub use resonance_content::items::{BattlePolicy as Policy, BattleUse as Effect};

pub type Policies = Arc<BTreeMap<u16, Policy>>;

#[derive(Clone, Copy)]
pub(crate) struct Use {
    pub action: crate::ActionId,
    pub elapsed: u32,
    duration: u32,
}

const RELEASE_TICKS: u32 = 20;
const USE_TICKS: u32 = 60;
const QUICK_USE_TICKS: u32 = 30;
const HOURGLASS_TICKS: u16 = 300;

#[derive(Default, Clone)]
pub(crate) struct State {
    pub pending: Option<Release>,
    pub cooldown: u16,
    /// All-Divide remains active until the battle ends.
    pub damage: crate::damage::BattleDamageScale,
}

impl PreparedBattle {
    pub fn with_items(mut self, policies: Policies) -> Result<Self> {
        self.resources
            .items
            .is_none()
            .require("duplicate item preparation")?;
        for (actor, setup) in self.actors.iter().zip(&self.resources.actor_setup) {
            (setup.item_user.is_none() || actor.side == Side::Party)
                .require("enemy cannot use the party item inventory")?;
        }
        self.resources.items = Some(policies);
        Ok(self)
    }
}

impl Battle {
    /// A spell can reveal the location here. Raine's lens records it through the item loan.
    pub(crate) fn reveal_enemy(&mut self, target: ActorId, location: bool) {
        self.actors[target].weakness_known = true;
        self.actors[target].resistance_known = true;
        let facts = &mut self.ledger.achievements[target];
        facts.scanned = true;
        facts.discovered_location |= location;
        self.cues.push(Cue::EnemyScanned { actor: target });
    }
    pub fn item_policy(&self, item: u16) -> Option<&Policy> {
        self.prepared.items.as_ref()?.get(&item)
    }
    pub fn pending_item(&self) -> Option<Release> {
        self.items.pending
    }
    pub fn item_cooldown(&self) -> u16 {
        self.items.cooldown
    }
    pub fn all_divide_active(&self) -> bool {
        self.items.damage.divide
    }
    pub fn all_multiply_active(&self) -> bool {
        self.items.damage.multiply
    }
    /// Longest remaining actor freeze; no separate shared clock.
    pub fn hourglass_remaining(&self) -> u16 {
        self.actors
            .iter()
            .map(|actor| actor.time_stop)
            .max()
            .unwrap_or(0)
    }
    pub fn enemy_scanned(&self, actor: ActorId) -> Result<bool> {
        (self.actor(actor)?.side == Side::Enemy).require("scan reveal needs an enemy")?;
        Ok(self.ledger.achievements[actor].scanned)
    }
    pub fn can_queue_item(&self, user: ActorId) -> Result<bool> {
        let actor = self.actor(user)?;
        Ok(!self.action_scene_blocks(user)
            && self.phase() == crate::BattlePhase::Combat
            && actor.side == Side::Party
            && actor.available()
            && self.items.cooldown == 0
            && self.items.pending.is_none()
            && self.prepared.items.is_some()
            && self.prepared.actor_setup[user].item_user.is_some())
    }
    pub fn item_target_eligible(&self, item: u16, target: ActorId) -> Result<bool> {
        Ok(self.item_for_target(item, target)?.is_some())
    }

    fn item_for_target(&self, item: u16, target: ActorId) -> Result<Option<Policy>> {
        let actor = self.actor(target)?;
        let policy = *self.item_policy(item).context("unprepared battle item")?;
        let valid = match policy.effect {
            Effect::Scan => {
                let flags = &self.prepared.actor_setup[target];
                actor.side == Side::Enemy
                    && !self.runtime[target].item_target_excluded
                    && (actor.available() || flags.inactive_item_target)
            }
            _ if actor.side != Side::Party => false,
            Effect::Revive => actor.availability == crate::ActorAvailability::Dead,
            Effect::OverLimit => actor.available() && !actor.overlimit.is_active(),
            Effect::Cure { scope } => {
                (actor.available() || actor.is_petrified())
                    && (actor.conditions.needs_cure(scope)
                        || scope == crate::conditions::Cure::All && actor.haste.remaining() > 0)
            }
            _ => actor.available(),
        };
        Ok(valid.then_some(policy))
    }

    pub fn queue_item(&mut self, request: Release) -> Result<()> {
        self.can_queue_item(request.user)?
            .require("battle item user or reservation is unavailable")?;
        self.item_target_eligible(request.item, request.target)?
            .require("battle item target is ineligible")?;
        self.items.pending = Some(request);
        Ok(())
    }
    pub fn cycle_item_target(
        &self,
        item: u16,
        user: ActorId,
        current: ActorId,
        step: i8,
    ) -> Result<Option<ActorId>> {
        matches!(step, -1 | 1).require("item target step must be -1 or 1")?;
        (self.actor(user)?.side == Side::Party).require("item selector needs a party user")?;
        self.actor(current)?;
        for offset in 1..=self.actors.len() {
            let index = (current.index() as isize + offset as isize * isize::from(step))
                .rem_euclid(self.actors.len() as isize) as usize;
            let target = ActorId(index as u8);
            if self.item_target_eligible(item, target)? {
                return Ok(Some(target));
            }
        }
        Ok(None)
    }
    pub(crate) fn has_pending_item(&self, actor: ActorId) -> bool {
        self.items
            .pending
            .is_some_and(|pending| pending.user == actor)
    }
    pub(crate) fn cancel_pending_item(&mut self, actor: ActorId) {
        if self.has_pending_item(actor) {
            self.items.pending = None;
        }
    }
    pub(crate) fn start_pending_item(&mut self, actor: ActorId) -> Result<()> {
        if !self.has_pending_item(actor)
            || self.action_scene_blocks(actor)
            || self.phase() != crate::BattlePhase::Combat
            || !self.actors[actor].available()
            || self.activity(actor) != crate::Activity::Idle
            || !matches!(self.runtime[actor].task(), ActorTask::None)
        {
            return Ok(());
        }
        let binding = self.prepared.actor_setup[actor]
            .item_user
            .context("missing item user binding")?;
        let action = self.allocate_action_id()?;
        self.stop_free_run(actor);
        self.finish_selector_turn(actor);
        self.interrupt_actor(actor);
        let owner = &mut self.actors[actor];
        owner.reaction.protection.item();
        owner.movement.gravity = -f32::from(u8::from(!owner.movement.flying));
        owner.movement.locomotion = crate::Locomotion::Action;
        let duration = if binding.quick {
            QUICK_USE_TICKS
        } else {
            USE_TICKS
        };
        self.set_task(
            actor,
            ActorTask::Item(Use {
                action,
                elapsed: 0,
                duration,
            }),
        );
        self.cues.push(Cue::Started {
            action,
            actor,
            definition: None,
        });
        self.request_pose(actor, binding.motion, crate::Pose::default());
        Ok(())
    }

    pub(crate) fn advance_item(
        &mut self,
        actor: ActorId,
        mut item: Use,
        provider: &mut dyn Provider,
    ) -> Result<()> {
        if !self.actors[actor].available() {
            self.interrupt_actor(actor);
            return Ok(());
        }
        item.elapsed += 1;
        self.set_task(actor, ActorTask::Item(item));
        if item.elapsed == RELEASE_TICKS
            && let Err(error) = self.release_item(actor, provider)
        {
            self.interrupt_actor(actor);
            self.enter_idle(actor);
            self.diagnostic = true;
            self.diagnostics.report("battle item", error)?;
            return Ok(());
        }
        if item.elapsed >= item.duration {
            self.enter_idle(actor);
            self.cues.push(Cue::Completed {
                action: item.action,
            });
        }
        Ok(())
    }

    /// Clear frozen actors when leaving combat.
    pub(crate) fn clear_hourglass(&mut self) {
        for actor in &mut self.actors {
            actor.time_stop = 0;
        }
    }
}

#[cfg(test)]
mod tests;
