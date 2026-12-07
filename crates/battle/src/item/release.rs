use super::*;
use crate::{ActorAvailability, conditions::Condition};
use Effect::*;
use resonance_content::requirements;

pub(super) fn percentage(mut percent: i16, compound: bool, sealed: bool) -> i16 {
    if compound {
        percent = percent.wrapping_add(percent / 4);
    }
    if sealed {
        percent >>= 1;
    }
    percent
}

impl Battle {
    pub(super) fn release_item(
        &mut self,
        user: ActorId,
        provider: &mut dyn Provider,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        // Consume the reservation before preflight so failed releases cannot retry.
        let request = self
            .items
            .pending
            .take_if(|request| request.user == user)
            .context("item release has no pending reservation")?;
        let actor = self.actor(user)?;
        requirements!("item user is unavailable" => actor.side == Side::Party, actor.available());
        let Some(policy) = self.item_for_target(request.item, request.target)? else {
            return Ok(());
        };

        // All fallible validation precedes acquisition. From here through
        // consumption there is one synchronous, infallible gameplay write.
        let loan = provider.acquire_item(request, policy.effect == Scan)?;
        self.commit_item_effect(request, policy, Some(loan), cues);
        Ok(())
    }

    pub(crate) fn release_enemy_item(
        &mut self,
        user: ActorId,
        target: ActorId,
        item: u16,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        requirements!("enemy item has a party user" => self.actor(user)?.side == Side::Enemy);
        if !self.actors[user].available() {
            return Ok(());
        }
        let policy = *self.item_policy(item).context("unprepared enemy item")?;
        let recipient = self.actor(target)?;
        let eligible = match policy.effect {
            Revive => recipient.hp <= 0 && recipient.availability == ActorAvailability::Dead,
            Recover { party: false, .. } | Grant { .. } => recipient.available(),
            Hourglass => true,
            _ => anyhow::bail!("unsupported enemy item benefit"),
        };
        if !eligible || (policy.effect != Hourglass && recipient.side != Side::Enemy) {
            return Ok(());
        }
        self.commit_item_effect(Release { user, target, item }, policy, None, cues);
        Ok(())
    }

    /// Party and enemy releases share effect application and release feedback.
    /// Only an inventory-backed use affects player history and cooldown.
    fn commit_item_effect(
        &mut self,
        Release { user, target, item }: Release,
        policy: Policy,
        loan: Option<ItemLoan<'_>>,
        cues: &mut Vec<Cue>,
    ) {
        let effect = policy.effect;
        let record_potion = loan.is_some() && policy.records_potion_use;
        if effect == Revive {
            self.enter_revival(target, cues);
        }
        let ids = self.actor_ids();
        let mut credit = |id: ActorId| {
            if record_potion {
                let count = &mut self.ledger.achievements[id].potions;
                *count = count.saturating_add(1);
            }
        };
        // Battle-wide effects have no individual recipient. Only party
        // recovery changes both the source of the modifiers and the recipients.
        if effect != Scan && !effect.targets_user() {
            credit(target);
        }
        match effect {
            Recover { .. } | FullRecovery | Revive => {
                let group = matches!(effect, Recover { party: true, .. });
                let source = if group { user } else { target };
                let conditions = &self.actors[source].conditions;
                let compound = conditions.traits().extended_duration;
                let sealed = conditions.effective().contains(Condition::ReduceItemEffect);
                let amounts = match effect {
                    Recover { hp, tp, .. } => [hp, tp],
                    FullRecovery => [100, 100],
                    _ => [30, 15],
                }
                .map(|base| match base {
                    0 => None,
                    _ if effect == FullRecovery => Some(100),
                    _ => Some(i32::from(percentage(i16::from(base), compound, sealed))),
                });
                if group {
                    for (id, actor) in ids.zip(&mut self.actors) {
                        if actor.side == Side::Party && actor.available() {
                            credit(id);
                            actor.recover_percentages(id, amounts, true, cues);
                            if id != user {
                                cues.push(Cue::AidReceived { actor: id });
                            }
                        }
                    }
                } else {
                    self.actors[target].recover_percentages(target, amounts, true, cues);
                }
            }
            Scan => self.reveal_enemy(target, cues),
            AllDivide => self.items.damage.divide = true,
            AllMultiply => self.items.damage.multiply = true,
            Haste { percent, duration } => {
                self.set_haste(target, crate::ActionRate::new(percent, duration))
            }
            UnisonGauge => {
                if self.prepared.unison_available {
                    self.unison_gauge = crate::MAX_UNISON_GAUGE
                }
            }
            OverLimit => self.grant_overlimit(target, cues),
            Hourglass => {
                let side = self.actors[user].side;
                for actor in &mut self.actors {
                    if actor.side != side && actor.available() {
                        actor.time_stop = HOURGLASS_TICKS;
                    }
                }
            }
            Cure { scope } => self.apply_cure(target, scope, cues),
            Grant { buff } => cues.extend(self.actors[target].buff_cue(target, buff, false)),
        }
        let discovered = if let Some(loan) = loan {
            let learned = loan.consume(policy.records_gel_use);
            self.ledger.item_consumed(user);
            self.ledger.item_effect();
            self.items.cooldown = ITEM_COOLDOWN_TICKS;
            cues.push(Cue::ItemNotice {
                actor: user,
                item,
                duration: 90,
            });
            learned
        } else {
            false
        };
        cues.push(Cue::ItemReleased {
            user,
            target,
            effect,
            discovered,
        });
    }
}
