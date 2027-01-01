use crate::tests::prelude::*;

impl PreparedBattle {
    pub(crate) fn select_targets(&mut self, targets: impl IntoIterator<Item = ActorId>) {
        for (actor, target) in self.actors.iter_mut().zip(targets) {
            actor.target = Some(target);
        }
    }
}

use crate::{
    Side::{Enemy, Party},
    TargetPolicy::*,
};

fn formation(party: &[f32], enemies: &[f32]) -> PreparedBattle {
    fn line(xs: &[f32], side: crate::Side) -> impl Iterator<Item = Actor> {
        xs.iter().map(move |&x| {
            let mut row = crate::tests::actor(side).at([x, 0., 0.]);
            row.control = if side == Party {
                crate::Control::Auto
            } else {
                crate::Control::Enemy
            };
            row
        })
    }
    crate::tests::prepare_actors(line(party, Party).chain(line(enemies, Enemy)), 42)
}

#[test]
fn followers_observe_the_leaders_actual_target() -> Result<()> {
    let mut p = formation(&[0., 200.], &[100., 300.]);
    p.resources.actor_setup[0].entry_target = Some(Farthest);
    p.resources.actor_setup[1].entry_target = Some(Leader);
    let p = p.with_entry_choices()?;
    for (actor, x) in p.initial_actors().iter().zip([1., -1.]) {
        observe!(actor.opponent() => ActorId(2), actor.facing_direction => [x, 0., 0.]);
    }
    Ok(())
}

#[test]
fn enemy_faces_the_party_member_selected_by_its_opening_action() -> Result<()> {
    let mut p = formation(&[-300., -400.], &[350.]);
    p.actors[1].position[2] = 250.;
    p.random_seed = 1;
    let key = p.bind_action(ActorId(0), crate::tests::action(1));
    let mut action = crate::tests::enemy_choice(key);
    action.target_policy = Some(Farthest);
    p.resources.actor_setup[2].enemy_decision = Some(crate::tests::enemy_decision(vec![action]));
    let p = p.with_entry_choices()?;
    assert_eq!(p.actors[2].opponent(), ActorId(0));
    let battle = p.with_entry().finish()?;
    observe!(battle.target(ActorId(2)) => Some(ActorId(1)),
             (battle.actors[2].heading + 71.565).abs() < 0.001);
    Ok(())
}

#[test]
fn entry_spread_uses_distinct_opponents() -> Result<()> {
    let mut p = formation(&[0., 10., 20.], &[100., 200., 300.]);
    p.select_targets([4, 4, 4, 0, 0, 0].map(ActorId));
    for setup in &mut p.resources.actor_setup[1..3] {
        setup.entry_target = Some(Spread);
    }
    let p = p.with_entry_choices()?;
    let mut targets = [0, 1, 2].map(|i| p.actors[i].opponent().index());
    targets.sort();
    assert_eq!(targets, [3, 4, 5]);
    Ok(())
}

#[test]
fn entry_rejects_unavailable_targets_and_party_self_targeting() -> Result<()> {
    let prepare = || formation(&[0.], &[100.]);
    let mut p = prepare();
    p.resources.actor_setup[1].entry_target = Some(SelfTarget);
    let p = p.with_entry_choices()?;
    assert!(p.actors.iter().map(Actor::opponent).eq([ActorId(1); 2]));
    let mut p = prepare();
    p.resources.actor_setup[0].entry_target = Some(SelfTarget);
    assert!(p.with_entry_choices().is_err());
    let mut p = prepare();
    p.actors[1].availability = crate::ActorAvailability::Dead;
    assert!(p.with_entry_choices().is_err());
    Ok(())
}

#[test]
fn activation_preserves_explicit_targets_for_controllers_and_decisions() -> Result<()> {
    let targets = [4, 3, 4, 0, 1];
    let mut prepared = crate::companion::tests::prepared()?;
    prepared.select_targets(targets.map(ActorId));
    let battle = prepared.finish()?;
    for (index, target) in targets.into_iter().enumerate() {
        assert_eq!(battle.target(ActorId(index as u8)), Some(ActorId(target)));
        if let Some(control) = &battle.runtime[index].control {
            assert_eq!(control.attack_target, ActorId(target));
        }
    }
    let mut invalid = crate::companion::tests::prepared()?;
    invalid.select_targets([1, 3, 4, 0, 1].map(ActorId));
    assert!(invalid.finish().is_err());
    Ok(())
}
