use super::*;
use crate::tests::scenario::Step::Wait;
use crate::{
    Activity, BattleInput, OverLimit, PreparedBattle, RecoilKind,
    conditions::{Buff, Condition, ConditionSet, Conditions},
    tests::{
        action_request, actor, actor_with_collider, assert_cue, assign_action, count_cues,
        prepare_actors, revive,
    },
};

use Side::{Enemy, Party};
use resonance_content::{observe, scenarios};

const OWNER: ActorId = ActorId(0);

fn prepared(actors: impl IntoIterator<Item = Actor>) -> PreparedBattle {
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
    assert_eq!(count_cues!(frame.cues, Cue::Rejected { .. }), 3);
    battle.play(Wait(20))?;
    let actors = &battle.actors;
    observe!("settled unavailable members";
        actors[0].availability => ActorAvailability::Dead;
        actors[1].is_petrified();
        actors[0].position[1] => 0.;
        actors[1].position[1] => 0.;
        actors[4].position[1] => 10., "hover has no recoil gravity";
        actors[2].position => absent_position;
        actors[6].position => fading_position;
        actors[..3].iter().all(|actor| actor.tp == tp);
    );
    Ok(())
}

#[test]
fn defeated_airborne_motion_preserves_scripted_and_recoil_gravity() -> Result<()> {
    for gravity in [0., crate::movement::GRAVITY] {
        let mut owner = actor(Enemy).at([0., 20., 0.]);
        owner.movement.flying = true;
        let mut b = prepared([actor(Party), owner, actor(Enemy)]).finish()?;
        let victim = ActorId(1);
        let owner = &mut b.actors[victim];
        owner.movement.vertical = 0.;
        owner.movement.gravity = gravity;
        let hp = owner.hp;
        assert!(b.defeat_actor(victim, &mut vec![]));
        let visits = (1..=4).map(|visit| {
            let height = 20. + gravity * ((visit - 1) * visit / 2) as f32;
            (
                crate::tests::scenario::Step::Tick,
                (height, gravity, hp, ActorAvailability::Dead),
            )
        });
        b.trace(visits, |b, _| {
            let owner = &b.actors[victim];
            (
                owner.position[1],
                owner.movement.gravity,
                owner.hp,
                owner.availability,
            )
        })?;
    }
    Ok(())
}

fn dead_ally() -> Result<Battle> {
    let mut dead = actor(Party);
    dead.hp = 0;
    prepared([dead, actor(Party), actor(Enemy)]).finish()
}

scenarios! {
    revival_opens_availability_before_get_up(b = dead_ally()?) {
        {
            b.idle()?;
            let owner = &mut b.actors[OWNER];
            owner.hp = 1; // Editing vitals alone cannot reactivate a defeated member.
            owner.equipment.recovery.lucky = true;
            owner.equipment.luck = 255;
            let seed = b.random_state();
        } => [!b.actors[OWNER].available()];
        { revive(b, OWNER, 30, &mut vec![])?; } => [
            b.actors[OWNER].available(), b.actors[OWNER].hp => 31, b.random_state() => seed,
            b.activity(OWNER) => Activity::GettingUp, b.actors[OWNER].reaction.protection.remaining => 120,
        ];
        { b.play(Wait(20))?; } => [b.activity(OWNER) => Activity::Idle];
    }
    ally_death_rewards_survivors_and_publishes_defeat_once(@owned mut actors = vec![actor(Party); 4]) {
        {
            actors.push(actor(Enemy));
            actors[0].overlimit = OverLimit::new(700)?;
            actors[1].overlimit = OverLimit::new(950)?;
            actors[3].hp = 0;
            actors[3].overlimit = OverLimit::new(400)?;
            let mut b = prepared(actors).finish()?;
        } => [b.actors[2].overlimit.charge() => 0];
        {
            let random = b.random_state();
            let mut cues = vec![];
            b.actors[0].hp = 0;
            for _ in 0..2 {
                b.enter_death(OWNER, &mut cues);
            }
        } => [b.overlimit_charges() => [0, 1000, 110, 400, 0],
              count_cues!(cues, Cue::Defeated { actor: OWNER }) => 1];
        {
            let active = OverLimit::active(600)?;
            b.actors[2].overlimit = active;
            b.actors[1].hp = 0;
            b.enter_death(ActorId(1), &mut vec![]);
        } => [b.actors[2].overlimit => active, b.random_state() => random];
    }
    result_overlimit_reset_distinguishes_active_state_from_full_gauge(
        @owned mut actors = [actor(Party), actor(Party)]
    ) {
        {
            actors[0].overlimit = OverLimit::new(1000)?;
            actors[1].overlimit = OverLimit::active(400)?;
            let mut b = prepared(actors).finish()?;
            b.end_overlimit(OWNER)?;
            b.end_overlimit(ActorId(1))?;
        } => [b.actors[0].overlimit.charge() => 1000, b.actors[1].overlimit.remaining() => 0,
              !b.actors[1].overlimit.is_active()];
    }
    death_clears_mutable_effects_and_enchantment_without_removing_equipment_grants(
        @owned mut owner = actor(Party)
    ) {
        {
            let overlay = ConditionSet::from(Condition::CastingSpeed);
            owner.conditions = Conditions::equipped(overlay);
            owner.grant(Buff::PhysicalAilmentGuard);
            owner.grant(Buff::Quartz(crate::Element::Ice));
        } => [!owner.conditions.active_effects().is_empty()];
        {
            let mut b = prepared([owner, actor(Enemy)]).finish()?;
            b.actors[0].hp = 0;
            b.enter_death(OWNER, &mut vec![]);
            let grants = |a: &Actor| (a.conditions.base(), a.conditions.effective(), a.elements.enchantment);
            let expected = (ConditionSet::EMPTY, overlay, None);
        } => [grants(&b.actors[0]) => expected, b.actors[0].conditions.active_effects().is_empty(),
              b.actors[0].conditions.periodic_effects().is_empty()];
        {
            let seed = b.random_state();
            revive(&mut b, OWNER, 30, &mut vec![])?;
        } => [b.actors[0].availability => ActorAvailability::Active,
              grants(&b.actors[0]) => expected, b.random_state() => seed];
    }
    lethal_contact_can_be_revived_without_retaining_its_recoil(
        @owned mut target = actor_with_collider(Party, 2.)
    ) {
        {
            target.guard.auto_disabled = true;
            let mut b = prepared([target, actor(Enemy)]).finish()?;
            let mut hit = crate::tests::hit();
            hit.arte = true;
            hit.power = crate::Power::Fixed(999);
            hit.hitstun = 45;
            hit.recoil.impulse = [16., 0.];
            hit.knock_down = true;
            let mut cues = b.resolve_test_melee(ActorId(1), crate::ActionId(99), hit, 20.)?;
            assert_cue!(cues, Cue::Hit { actor: OWNER, .. });
        } => [b.actors[0].hp => 0, b.actors[0].availability => ActorAvailability::Dead,
              b.actors[0].reaction.recoil.kind => RecoilKind::Down];
        { revive(&mut b, OWNER, 30, &mut cues)?; } => [b.activity(OWNER) => Activity::GettingUp];
        { b.until_activity(OWNER, Activity::Idle, 35)?; }
            => [b.actors[0].available(), b.activity(OWNER) => Activity::Idle,
                b.actors[0].reaction.recoil.kind => RecoilKind::Normal];
    }
}
