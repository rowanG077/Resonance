//! Shared contact and action-exit skill effects.
use crate::{ActorId, Battle, Cue, RecoveryKind, Side};
use anyhow::{Context, Result};
use std::sync::Arc;

ex_traits! {
    pub struct ContactEx {
        pub follow_up: bool = FOLLOW_UP,
        pub combo_hp: bool = COMBO_HP,
        pub combo_tp: bool = COMBO_TP,
        pub down_tp: bool = DOWN_TP,
        pub damage_tp: bool = DAMAGE_TP,
        pub reflect_damage: bool = REFLECT_DAMAGE,
        pub hammer_revenge: bool = HAMMER_REVENGE,
        pub aid_revenge: bool = AID_REVENGE,
    }
}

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
    pub(crate) fn finish_combo_recovery(&mut self, victim: ActorId, cues: &mut Vec<Cue>) {
        let target = &mut self.actors[victim];
        let enemy = target.side == Side::Enemy;
        if target.equipment.reaction_ex.damage_tp {
            let amount = (i64::from(target.reaction.combo_damage) * 3 / 100)
                .clamp(1, i64::from(i32::MAX)) as i32;
            cues.push(target.recover_flat(victim, RecoveryKind::Tp, amount, false));
            cues.push(target.ex_skill_label(victim));
        }
        if !enemy {
            return;
        }
        // Only active party contributors receive their equipped combo recovery.
        for id in self.actor_ids() {
            let hits = self.actors[victim].reaction.contributor_hits[id.index()];
            let percent = i32::from(hits >> 1);
            let actor = &mut self.actors[id];
            let traits = actor.equipment.reaction_ex;
            if actor.side != Side::Party
                || !actor.available()
                || percent == 0
                || !(traits.combo_hp || traits.combo_tp)
            {
                continue;
            }
            let hp = traits.combo_hp.then_some(percent);
            let tp = traits.combo_tp.then_some(percent);
            actor.recover_percentages(id, [hp, tp], false, cues);
            cues.push(actor.ex_skill_label(id));
        }
    }

    /// Initialize the bounded knockdown window and apply its recovery bonus once.
    pub(crate) fn initialize_knockdown_window(&mut self, id: ActorId, cues: &mut Vec<Cue>) {
        let actor = &mut self.actors[id];
        let stagger = &mut actor.reaction.stagger;
        if stagger.initialized {
            return;
        }
        let window = (60 - actor.reaction.combo_hits.max(0) / 2).clamp(1, 60) as u8;
        // Follow-up extends the wearer's own down window after the minimum applies.
        stagger.window = window + 5 * u8::from(actor.equipment.reaction_ex.follow_up);
        stagger.initialized = true;
        if actor.equipment.reaction_ex.down_tp
            && self.random.next_u16() % 100 < actor.equipment.luck / 10 + 10
        {
            cues.push(actor.ex_skill_label(id));
            cues.push(actor.recover_percent(id, RecoveryKind::Tp, 5, false));
        }
    }

    /// Unblocked damage credits its contributor. Living recipients may retaliate.
    pub(crate) fn contact_retaliation(
        &mut self,
        owner: ActorId,
        victim: ActorId,
        hit: crate::HitResult,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        if !hit.is_unblocked_damage() {
            return Ok(());
        }
        let actor = &mut self.actors[victim];
        let hits = &mut actor.reaction.contributor_hits[owner.index()];
        *hits = hits.saturating_add(1);
        if actor.hp == 0 {
            return Ok(());
        }
        let traits = actor.equipment.reaction_ex;
        let luck = actor.equipment.luck / 25;
        if traits.hammer_revenge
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
            cues.push(Cue::HammerRevenge { projectile });
            cues.push(self.actors[victim].ex_skill_label(victim));
        }
        if traits.aid_revenge && self.random.next_u16() % 100 < luck + 2 {
            const FIRST_AID_PERCENT: i16 = 20;
            self.recover(victim, FIRST_AID_PERCENT, true, cues)?;

            cues.push(self.actors[victim].ex_skill_label(victim));
        }
        if traits.reflect_damage
            && self.actors[owner].hp > 1
            && self.random.next_u16() % 100 < luck + 5
        {
            cues.push(self.actors[victim].ex_skill_label(victim));
            let actor = &mut self.actors[owner];
            // Reflect actual damage taken, leaving a living attacker with at least one HP.
            let amount = hit.hp_change.saturating_neg().min(actor.hp - 1);
            actor.hp -= amount;
            self.runtime[owner].recovery.record_hit(amount);
            cues.push(Cue::IncidentalDamage {
                actor: owner,
                amount,
            });
            const REFLECTION_HITSTUN: u32 = 15;
            self.hurt_with_pose(owner, REFLECTION_HITSTUN, true, cues);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
