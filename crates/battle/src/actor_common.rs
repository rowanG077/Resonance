//! Shared actor timers run during entry and ordinary updates.
use crate::{Battle, Cue};
use anyhow::Result;

impl Battle {
    pub(crate) fn advance_actor_common(&mut self, index: usize, cues: &mut Vec<Cue>) -> Result<()> {
        self.advance_actor_common_after_action(index, false, cues)
    }

    pub(crate) fn advance_actor_common_after_action(
        &mut self,
        index: usize,
        action_advanced: bool,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        self.restore_event_boss_hp(crate::ActorId(index as u8));
        if !self.unison.staged() {
            self.advance_overlimit(index, cues);
        }
        // Condition clocks start with combat.
        let combat = self.phase() == crate::BattlePhase::Combat;
        self.advance_common_flat_recovery(index, combat);
        let actor = &mut self.actors[index];
        actor.secondary_wind.advance(&mut self.random);
        let runtime = &mut self.runtime[index];
        runtime.contact_voices.advance();
        runtime.target_settle_remaining = runtime.target_settle_remaining.saturating_sub(1);
        if runtime.body_bypass_ticks != 0 {
            runtime.body_bypass_ticks -= 1;
            if runtime.body_bypass_ticks == 0 {
                runtime.body_bypass = false;
            }
        }
        actor.control_label_ticks = actor.control_label_ticks.saturating_sub(1);
        actor.hit_stop = actor.hit_stop.saturating_sub(1);
        actor.guard.recent_hurt_ticks = actor.guard.recent_hurt_ticks.saturating_sub(1);
        actor.reaction.advance_contact_feedback();
        actor.reaction.stagger.window = actor.reaction.stagger.window.saturating_sub(1);
        actor.movement.advance_hover_phase();
        self.advance_condition_callbacks(index, combat, cues);
        let actor = &mut self.actors[index];
        actor.reaction.protection.step();
        self.advance_common_ex_recovery(index, combat, cues);
        self.actors[index].control_ex_state.advance_charge();
        self.advance_enemy_behavior(index, action_advanced)?;
        // The independent slot can release a self-buff during an ordinary attack
        // or cast. A busy slot skips this attempt without delaying the next roll.
        if let Some(periodic) = &self.prepared.actor_setup[index].periodic_spell
            && combat
            && self.actors[index].available()
            && self.update != 0
            && self
                .update
                .is_multiple_of(u64::from(periodic.interval_ticks))
        {
            let actor = crate::ActorId(index as u8);
            let choice = usize::from(self.random.next_u16()) % periodic.choices.len();
            let spell = periodic.choices[choice].clone();
            let has_projectiles = !spell.projectiles.is_empty();
            let released =
                self.release_volley(spell, actor, actor, crate::SpellSlot::Secondary, None, cues)?;
            if released.is_some() && has_projectiles {
                self.actors[index].casting_state.power_percent = 100;
            }
        }
        Ok(())
    }
}
