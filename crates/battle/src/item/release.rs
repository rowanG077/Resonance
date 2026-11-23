use super::*;
use crate::{ActorAvailability, RecoveryKind, conditions::Condition};
use Effect::*;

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
        ensure!(
            actor.side == Side::Party && actor.available(),
            "item user is unavailable"
        );
        let Some(policy) = self.item_for_target(request.item, request.target)? else {
            return Ok(());
        };

        // All fallible validation precedes acquisition. From here through
        // consumption there is one synchronous, infallible gameplay write.
        let (mut loan, discovered) = if policy.effect == Scan {
            let mut scan = provider.acquire_scan(request)?;
            let learned = scan.scan();
            (scan.item, learned)
        } else {
            (provider.acquire_item(request)?, false)
        };
        if policy.records_gel_use {
            loan.record_gel_use();
        }
        self.commit_item_effect(request, policy.effect, policy.records_potion_use, cues);
        loan.consume();
        self.ledger.item_consumed(user);
        self.ledger.item_effect();
        self.items.cooldown = ITEM_COOLDOWN_TICKS;
        cues.push(Cue::ItemNotice {
            actor: request.user,
            item: request.item,
            duration: 90,
        });
        cues.push(Cue::ItemReleased {
            user,
            target: request.target,
            effect: policy.effect,
            discovered,
        });
        Ok(())
    }

    pub(crate) fn release_enemy_item(
        &mut self,
        user: ActorId,
        target: ActorId,
        item: u16,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        ensure!(
            self.actor(user)?.side == Side::Enemy,
            "enemy item has a party user"
        );
        if !self.actors[user.index()].available() {
            return Ok(());
        }
        let policy = *self.item_policy(item).context("unprepared enemy item")?;
        let recipient = self.actor(target)?;
        let eligible = match policy.effect {
            Revive => recipient.hp <= 0 && recipient.availability == ActorAvailability::Dead,
            Recover { .. } | Buff(_) => recipient.available(),
            Hourglass => true,
            _ => anyhow::bail!("unsupported enemy item benefit"),
        };
        if !eligible || (policy.effect != Hourglass && recipient.side != Side::Enemy) {
            return Ok(());
        }
        self.commit_item_effect(Release { user, target, item }, policy.effect, false, cues);
        cues.push(Cue::ItemReleased {
            user,
            target,
            effect: policy.effect,
            discovered: false,
        });
        Ok(())
    }

    fn commit_item_effect(
        &mut self,
        request: Release,
        effect: Effect,
        record_potion: bool,
        cues: &mut Vec<Cue>,
    ) {
        let Release { user, target, .. } = request;
        if effect == Revive {
            self.enter_revival(target, cues);
        }
        let mut credit = |id: ActorId| {
            if record_potion {
                let count = &mut self.ledger.achievements[id.index()].potions;
                *count = count.saturating_add(1);
            }
        };
        // Battle-wide effects have no individual recipient. Only party
        // recovery changes both the source of the modifiers and the recipients.
        if effect != Scan && !effect.targets_user() {
            credit(target);
        }
        match effect {
            Recover { .. } | PartyRecover { .. } | FullRecovery | Revive => {
                let group = matches!(effect, PartyRecover { .. });
                let source = if group { user } else { target };
                let conditions = &self.actors[source.index()].conditions;
                let compound = conditions.traits().extended_duration;
                let sealed = conditions.effective().contains(Condition::ReduceItemEffect);
                let (hp, tp) = match effect {
                    Recover { hp, tp } | PartyRecover { hp, tp } => (hp, tp),
                    FullRecovery => (100, 100),
                    _ => (30, 15),
                };

                for (index, actor) in self.actors.iter_mut().enumerate() {
                    let id = ActorId(index as u8);
                    if group {
                        if actor.side != Side::Party || !actor.available() {
                            continue;
                        }
                        credit(id);
                    } else if id != target {
                        continue;
                    }
                    for (kind, base) in [(RecoveryKind::Hp, hp), (RecoveryKind::Tp, tp)] {
                        if base == 0 {
                            continue;
                        }
                        let amount = if effect == FullRecovery {
                            100
                        } else {
                            percentage(i16::from(base), compound, sealed)
                        };
                        cues.push(actor.recover_percent(id, kind, i32::from(amount), true));
                    }
                    // Credit and feedback use exactly the same recipients. The user does not answer.
                    if group && id != user {
                        cues.push(Cue::AidReceived { actor: id });
                    }
                }
            }
            Cure(cure) => self.apply_cure(target, cure, cues),
            Buff(buff) => {
                let actor = &mut self.actors[target.index()];
                if let Some(kind) = actor.conditions.prepare_buff(buff, false).commit(actor) {
                    cues.push(actor.condition_label(target, kind));
                }
            }
            Scan => self.reveal_enemy(target, cues),
            AllDivide => self.items.all_divide = true,
            AllMultiply => self.items.all_multiply = true,
            Haste { percent, updates } => {
                self.set_haste(target, crate::ActionRate::new(percent, updates))
            }
            UnisonGauge => {
                if self.prepared.unison_available {
                    self.unison_gauge = crate::MAX_UNISON_GAUGE
                }
            }
            Overlimit => self.grant_overlimit(target, cues),
            Hourglass => {
                let side = self.actors[user.index()].side;
                for actor in &mut self.actors {
                    if actor.side != side && actor.available() {
                        actor.time_stop = HOURGLASS_TICKS;
                    }
                }
            }
        }
    }
}
