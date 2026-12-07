use crate::{ActorId, Battle, Cue, conditions::Condition::*};

impl Battle {
    pub(crate) fn recover_after_kill(&mut self, owner: ActorId, cues: &mut Vec<Cue>) {
        let actor = &mut self.actors[owner];
        let conditions = actor.conditions.effective();
        let hp = conditions.contains(KillHpRecovery).then_some(10);
        let tp = conditions.contains(KillTpRecovery).then_some(5);
        actor.recover_percentages(owner, [hp, tp], false, cues);
    }
}
