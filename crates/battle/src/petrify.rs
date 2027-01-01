use crate::{Activity, ActorAvailability, ActorId, Battle, conditions::Cure};

impl Battle {
    pub(crate) fn enter_petrified(&mut self, target: ActorId) {
        if let crate::state::ActorTask::Action(sequence) = self.runtime[target].task()
            && sequence.traversal.is_some()
        {
            // Petrifying contacts skip recoil, so stop the interrupted pass's
            // movement here without changing ordinary hit impulses or falling.
            let movement = &mut self.actors[target].movement;
            movement.forward = 0.;
            movement.acceleration = 0.;
        }
        self.disable_actor(target, ActorAvailability::Petrified);
    }

    pub(crate) fn apply_cure(&mut self, target: ActorId, cure: Cure) {
        if self.actors[target].is_petrified() && cure.thaws_petrify() {
            self.interrupt_actor(target);
            let actor = &mut self.actors[target];
            actor.availability = ActorAvailability::Active;
        }
        if cure == Cure::All {
            self.set_haste(target, Default::default());
        }
        let actor = &mut self.actors[target];
        if actor.conditions.cure(cure) {
            actor.elements.enchantment = None;
        }
    }

    pub(crate) fn advance_petrified(&mut self, id: ActorId) {
        let actor = &mut self.actors[id];
        actor
            .movement
            .integrate_along(&mut actor.position, actor.reaction.direction);
        actor.movement.brake(actor.position[1], Activity::Idle);
    }
}
