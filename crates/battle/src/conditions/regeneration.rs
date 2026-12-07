use super::{POISON, RegenerateHp, RegenerateTp};
use crate::{ActorId, Battle, Cue};

impl Battle {
    pub(crate) fn advance_condition_callbacks(
        &mut self,
        index: usize,
        combat: bool,
        cues: &mut Vec<Cue>,
    ) {
        let id = ActorId(index as u8);
        let actor = &mut self.actors[index];
        let tick = actor.tick_conditions(combat);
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
        actor.recover_percentages(id, [hp, tp], false, cues);
        if tick.intersects(POISON) {
            cues.push(Cue::PoisonPulse { actor: id });
        }
    }
}
