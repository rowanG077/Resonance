//! Shared contact and action-exit skill effects.
use crate::RecoveryKind;
use crate::prelude::*;

/// A short, single-hit fall above the attacker's contact position. No homing.
fn hammer() -> Arc<crate::ProjectileDefinition> {
    Arc::new(crate::ProjectileDefinition {
        lifetime: Some(30),
        velocity: [0., -6., 0.],
        contact: Some(crate::ProjectileContact {
            hit: crate::HitRule {
                kind: crate::DamageKind::Thrust,
                arte: true,
                power: crate::Power::Percent(50),
                element: crate::HitElement::Neutral,
                hitstun: 20,
                stun_chance: 25,
                ..Default::default()
            },
            repeat_limit: 1,
            radius: 20.,
            ..Default::default()
        }),
        ..Default::default()
    })
}

impl Battle {
    /// Finish after grounded or forced movement exit, before recovery can replace the combo.
    pub(crate) fn finish_combo_recovery(&mut self, victim: ActorId) {
        let target = &mut self.actors[victim];
        let enemy = target.side == Side::Enemy;
        if target.has_ex(Ex::DamageTp) {
            let amount = (i64::from(target.reaction.combo_damage) * 3 / 100)
                .clamp(1, i64::from(i32::MAX)) as i32;
            self.cues
                .push(target.recover_flat(victim, RecoveryKind::Tp, amount, false));
            self.cues.push(target.ex_skill_label(victim));
        }
        if !enemy {
            return;
        }
        // Only active party contributors receive their equipped combo recovery.
        for id in self.actor_ids() {
            let hits = self.contributor_hits(victim)[id.index()];
            let percent = i32::from(hits >> 1);
            let actor = &mut self.actors[id];
            let ex = actor.equipment.ex;
            if actor.side != Side::Party
                || !actor.available()
                || percent == 0
                || !(ex.has(Ex::ComboHp) || ex.has(Ex::ComboTp))
            {
                continue;
            }
            let hp = ex.has(Ex::ComboHp).then_some(percent);
            let tp = ex.has(Ex::ComboTp).then_some(percent);
            actor.recover_percentages(id, [hp, tp], false, &mut self.cues);
            self.cues.push(actor.ex_skill_label(id));
        }
    }

    /// Initialize the bounded knockdown window and apply its recovery bonus once.
    pub(crate) fn initialize_knockdown_window(&mut self, id: ActorId) {
        let actor = &mut self.actors[id];
        let stagger = &mut actor.reaction.stagger;
        if stagger.initialized {
            return;
        }
        let window = (60 - actor.reaction.combo_hits.max(0) / 2).clamp(1, 60) as u8;
        // Follow-up extends the wearer's own down window after the minimum applies.
        stagger.window = window + 5 * u8::from(actor.equipment.ex.has(Ex::FollowUp));
        stagger.initialized = true;
        if actor.has_ex(Ex::DownTp) && self.random.next_u16() % 100 < actor.equipment.luck / 10 + 10
        {
            self.cues.push(actor.ex_skill_label(id));
            self.cues
                .push(actor.recover_percent(id, RecoveryKind::Tp, 5, false));
        }
    }

    /// Unblocked damage credits its contributor. Living recipients may retaliate.
    pub(crate) fn contact_retaliation(
        &mut self,
        owner: ActorId,
        victim: ActorId,
        hit: crate::HitResult,
    ) -> Result<()> {
        if !hit.is_unblocked_damage() {
            return Ok(());
        }
        let hits = &mut self.contributor_hits_mut(victim)[owner.index()];
        *hits = hits.saturating_add(1);
        let actor = &mut self.actors[victim];
        if actor.hp == 0 {
            return Ok(());
        }
        let ex = actor.equipment.ex;
        let luck = actor.equipment.luck / 25;
        if ex.has(Ex::HammerRevenge)
            && self.actors[owner].available()
            && self.random.next_u16() % 100 < luck + 5
        {
            let action = self
                .allocate_action_id()
                .context("retaliation action handle exhausted")?;
            let mut origin = self.actors[owner].effect_origin();
            const DROP_HEIGHT: f32 = 80.;
            origin[1] += DROP_HEIGHT;
            let projectile = self.emit(hammer(), action, victim, owner, origin)?;
            self.cues.push(Cue::HammerRevenge { projectile });
            self.cues.push(self.actors[victim].ex_skill_label(victim));
        }
        if ex.has(Ex::AidRevenge) && self.random.next_u16() % 100 < luck + 2 {
            const FIRST_AID_PERCENT: i16 = 20;
            self.recover(victim, FIRST_AID_PERCENT, true)?;

            self.cues.push(self.actors[victim].ex_skill_label(victim));
        }
        if ex.has(Ex::ReflectDamage)
            && self.actors[owner].hp > 1
            && self.random.next_u16() % 100 < luck + 5
        {
            self.cues.push(self.actors[victim].ex_skill_label(victim));
            let actor = &mut self.actors[owner];
            // Reflect actual damage taken, leaving a living attacker with at least one HP.
            let amount = hit.hp_change.saturating_neg().min(actor.hp - 1);
            actor.hp -= amount;
            self.runtime[owner].recovery.record_hit(amount);
            self.cues.push(Cue::IncidentalDamage {
                actor: owner,
                amount,
            });
            const REFLECTION_HITSTUN: u32 = 15;
            self.hurt_with_pose(owner, REFLECTION_HITSTUN, true);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
