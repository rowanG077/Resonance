use super::{POISON, RegenerateHp, RegenerateTp};
use crate::{ActorId, Battle, Cue};

impl Battle {
    pub(crate) fn advance_condition_callbacks(&mut self, id: ActorId, combat: bool) {
        let actor = &mut self.actors[id];
        let hp_before = actor.hp;
        let tick = actor.tick_conditions(combat);
        let amount = hp_before - actor.hp;
        if tick.is_empty() {
            return;
        }
        let gear = actor.conditions.gear_regeneration();
        let hp = tick
            .contains(RegenerateHp)
            .then_some(i32::from(gear.hp_percent));
        let tp = tick
            .contains(RegenerateTp)
            .then_some(i32::from(gear.tp_percent));
        actor.recover_percentages(id, [hp, tp], false, &mut self.cues);
        if tick.intersects(POISON) {
            self.cues.push(Cue::PoisonPulse { actor: id, amount });
        }
    }
}
