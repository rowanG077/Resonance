use super::*;
use crate::{
    Activity, BattleInput, OverLimit, PreparedBattle, RecoilKind,
    conditions::{Buff, Condition, ConditionSet, Conditions, Layers},
    tests::{
        action_request, actor, actor_with_collider, assert_cue, assign_action, prepare_actors,
        revive, step_idle,
    },
};

fn prepared(actors: Vec<Actor>) -> PreparedBattle {
    let mut prepared = prepare_actors(actors, 77);
    for setup in &mut prepared.resources.actor_setup {
        setup.overlimit_gain = 11;
    }
    prepared
}

#[test]
fn unavailable_members_settle_without_admitting_commands() -> Result<()> {
    let mut actors = vec![actor(Side::Party); 4];
    actors.extend(vec![actor(Side::Enemy); 3]);
    for index in [4, 6, 0] {
        actors[index].hp = 0;
    }
    actors[1].availability = ActorAvailability::Petrified;
    actors[1].conditions = Conditions::from_base(Condition::Petrified.into());
    actors[2].availability = ActorAvailability::Absent;
    for (slot, actor) in actors.iter_mut().enumerate() {
        actor.position = [slot as f32 * 100., 10., 0.];
        actor.movement.vertical = -1.;
        actor.movement.gravity = -0.5;
    }
    actors[4].movement.flying = true;
    actors[4].movement.vertical = 0.;
    actors[4].movement.gravity = 0.;
    let absent_position = actors[2].position;
    actors[6].movement.forward = 4.;
    actors[6].reaction.direction = [1., 0., 0.];
    let fading_position = actors[6].position;
    let mut prepared = prepared(actors);
    prepared.resources.actor_setup[6].stationary_defeat = true;
    let action = prepared.resources.actions.insert(crate::ActionDefinition {
        tp_cost: 5,
        ..crate::tests::action(1)
    });
    for index in 0..prepared.actors.len() {
        assign_action(&mut prepared, index, action);
    }
    let mut battle = prepared.finish()?;

    let tp = battle.actors[0].tp;
    let frame = battle.step(BattleInput {
        actions: (0..3).map(|id| action_request(id, action, 4)).collect(),
        ..Default::default()
    })?;
    assert_eq!(
        frame.count_cues(|cue| matches!(cue, Cue::Rejected { .. })),
        3
    );
    step_idle(&mut battle, 20)?;
    assert_eq!(battle.actors[0].availability, ActorAvailability::Dead);
    assert!(battle.actors[1].is_petrified());
    assert_eq!(battle.actors[0].position[1], 0.);
    // A pre-existing dead hover has no recoil gravity to pull it down.
    assert_eq!(battle.actors[4].position[1], 10.);
    assert_eq!(battle.actors[1].position[1], 0.);
    assert_eq!(battle.actors[2].position, absent_position);
    assert_eq!(battle.actors[6].position, fading_position);
    assert!(battle.actors[..3].iter().all(|actor| actor.tp == tp));
    Ok(())
}

#[test]
fn defeated_airborne_motion_preserves_scripted_and_recoil_gravity() -> Result<()> {
    for gravity in [0., crate::movement::GRAVITY] {
        let mut owner = actor(Side::Enemy);
        owner.position = [0., 20., 0.];
        owner.movement.flying = true;
        let mut battle = prepared(vec![actor(Side::Party), owner, actor(Side::Enemy)]).finish()?;
        let id = ActorId(1);
        battle.actors[id.index()].movement.vertical = 0.;
        battle.actors[id.index()].movement.gravity = gravity;
        let hp = battle.actors[id.index()].hp;
        assert!(battle.defeat_actor(id, &mut Vec::new()));
        for visit in 1..=4 {
            battle.idle()?;
            let actor = &battle.actors[id.index()];
            assert_eq!(
                actor.position[1],
                20. + gravity * ((visit - 1) * visit / 2) as f32
            );
            assert_eq!(actor.movement.gravity, gravity);
            assert_eq!(actor.hp, hp);
            assert_eq!(actor.availability, ActorAvailability::Dead);
        }
    }
    Ok(())
}

#[test]
fn revival_opens_availability_before_get_up() -> Result<()> {
    let mut dead = actor(Side::Party);
    dead.hp = 0;
    let mut battle = prepared(vec![dead, actor(Side::Party), actor(Side::Enemy)]).finish()?;
    battle.idle()?;
    battle.actors[0].hp = 1; // a vitals edit alone cannot reactivate an actor
    battle.actors[0].equipment.recovery.lucky = true;
    battle.actors[0].equipment.luck = 255;
    let before_random = battle.random_state();
    assert!(!battle.actors[0].available());
    let mut cues = vec![];
    revive(&mut battle, ActorId(0), 30, &mut cues)?;
    assert!(battle.actors[0].available());
    assert_eq!(battle.actors[0].hp, 31);
    assert_eq!(battle.random_state(), before_random);
    assert_eq!(battle.activity(ActorId(0)), Activity::GettingUp);
    assert_eq!(battle.actors[0].reaction.protection.remaining, 120);
    step_idle(&mut battle, 20)?;
    assert_eq!(battle.activity(ActorId(0)), Activity::Idle);
    Ok(())
}

#[test]
fn ally_death_rewards_survivors_and_publishes_defeat_once() -> Result<()> {
    let mut actors = vec![actor(Side::Party); 4];
    actors.push(actor(Side::Enemy));
    actors[0].overlimit = OverLimit::new(700)?;
    actors[1].overlimit = OverLimit::new(950)?;
    actors[3].hp = 0;
    actors[3].overlimit = OverLimit::new(400)?;
    let mut battle = prepared(actors).finish()?;
    assert_eq!(battle.actors[2].overlimit.charge(), 0);
    let random = battle.random_state();
    let mut cues = vec![];
    battle.actors[0].hp = 0;
    battle.enter_death(ActorId(0), &mut cues);
    battle.enter_death(ActorId(0), &mut cues);
    assert_eq!(battle.overlimit_charges(), [0, 1000, 110, 400, 0]);
    let defeat = Cue::Defeated { actor: ActorId(0) };
    assert_eq!(cues.iter().filter(|cue| **cue == defeat).count(), 1);
    battle.actors[2].overlimit = OverLimit::active(600)?;
    battle.actors[1].hp = 0;
    battle.enter_death(ActorId(1), &mut vec![]);
    assert_eq!(battle.actors[2].overlimit, OverLimit::active(600)?);
    assert_eq!(battle.random_state(), random);
    Ok(())
}

#[test]
fn result_overlimit_reset_distinguishes_active_state_from_full_gauge() -> Result<()> {
    let mut actors = vec![actor(Side::Party); 2];
    actors[0].overlimit = OverLimit::new(1000)?;
    actors[1].overlimit = OverLimit::active(400)?;
    let mut battle = prepared(actors).finish()?;
    battle.end_overlimit(ActorId(0))?;
    battle.end_overlimit(ActorId(1))?;
    assert_eq!(battle.actors[0].overlimit.charge(), 1000);
    assert_eq!(battle.actors[1].overlimit.remaining(), 0);
    assert!(!battle.actors[1].overlimit.is_active());
    Ok(())
}

#[test]
fn death_clears_mutable_effects_and_enchantment_without_removing_equipment_grants() -> Result<()> {
    let mut owner = actor(Side::Party);
    let equipment_overlay = ConditionSet::of(&[Condition::CastingSpeed]);
    owner.conditions = Conditions::new(Layers {
        equipment_overlay,
        ..Default::default()
    });
    for buff in [
        Buff::PhysicalAilmentGuard,
        Buff::Quartz(crate::Element::Ice),
    ] {
        owner.grant(buff);
    }
    assert!(!owner.conditions.active_effects().is_empty());
    let mut battle = prepared(vec![owner, actor(Side::Enemy)]).finish()?;
    battle.actors[0].hp = 0;
    battle.enter_death(ActorId(0), &mut Vec::new());
    let check_grants = |owner: &Actor| {
        assert!(owner.conditions.base().is_empty());
        assert_eq!(owner.conditions.effective(), equipment_overlay);
        assert_eq!(owner.elements.enchantment, None);
    };
    check_grants(&battle.actors[0]);
    assert!(battle.actors[0].conditions.active_effects().is_empty());
    assert!(battle.actors[0].conditions.periodic_effects().is_empty());
    let random = battle.random_state();
    revive(&mut battle, ActorId(0), 30, &mut Vec::new())?;
    assert_eq!(battle.actors[0].availability, ActorAvailability::Active);
    check_grants(&battle.actors[0]);
    assert_eq!(battle.random_state(), random);
    Ok(())
}

#[test]
fn lethal_contact_can_be_revived_without_retaining_its_recoil() -> Result<()> {
    let mut target = actor_with_collider(Side::Party, 2.);
    target.guard.auto_disabled = true;
    let mut battle = prepared(vec![target, actor(Side::Enemy)]).finish()?;
    let mut hit = crate::tests::hit();
    hit.arte = true;
    hit.power = crate::Power::Fixed(999);
    hit.reaction.hitstun = 45;
    hit.reaction.recoil.impulse = [16., 0.];
    hit.reaction.recoil.knock_down = true;
    let mut cues = battle.resolve_test_melee(ActorId(1), crate::ActionId(99), hit, 20.)?;
    assert_cue!(
        cues,
        Cue::Hit {
            actor: ActorId(0),
            ..
        }
    );
    assert_eq!(battle.actors[0].hp, 0);
    assert_eq!(battle.actors[0].availability, ActorAvailability::Dead);
    assert_eq!(battle.actors[0].reaction.recoil.kind, RecoilKind::Down);
    revive(&mut battle, ActorId(0), 30, &mut cues)?;
    assert_eq!(battle.activity(ActorId(0)), Activity::GettingUp);
    battle.idle_until(35, |battle, _| {
        battle.activity(ActorId(0)) == Activity::Idle
    })?;
    assert!(battle.actors[0].available());
    assert_eq!(battle.activity(ActorId(0)), Activity::Idle);
    assert_eq!(battle.actors[0].reaction.recoil.kind, RecoilKind::Normal);
    Ok(())
}
