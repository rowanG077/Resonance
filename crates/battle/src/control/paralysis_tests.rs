use super::*;
use crate::tests::scenario::Step::Start;
use crate::{
    Activity::{Action, Approaching, Hurt, Idle},
    TechniqueId,
    conditions::Condition,
};

fn paralyzed(mut b: Battle) -> Battle {
    let a = &mut b.actors[PLAYER];
    a.equipment.luck = 0;
    a.conditions
        .apply_hit(crate::damage::certain_condition(Condition::Paralysis));
    b
}

fn enemy_hit(lethal: bool) -> Result<Battle> {
    let mut p = shortcuts_prepared(Manual);
    let mut rule = crate::tests::hit();
    rule.power = crate::Power::Fixed(if lethal { 100 } else { 5 });
    rule.bypass_guard = true;
    rule.hitstun = 5;
    let contact = crate::tests::fixed_melee(rule, 200., 200.);
    let mut attack = crate::tests::action(2);
    crate::tests::attack_mut(&mut attack).events =
        vec![(0, crate::AttackEvent::strike(contact, 1))];
    let action = p.resources.actions.insert(attack);
    crate::tests::assign_action(&mut p, 1, action);
    p.actors[PLAYER].body.collider = Some(crate::Collider::sphere(1.));
    p.finish().map(paralyzed)
}

commands! {
    paralysis_blocks_commands_without_payment_and_recovers_without_artwork(
        b[PLAYER] = paralyzed(usage_shortcuts_battle());
        (guard, technique, first_step) in [(false, false, 3.), (false, true, 3.), (true, true, -3.)]
    ) {
        {
            if guard {
                b.step(guard_input())?;
                assert_eq!(b.activity(PLAYER), Activity::Guarding);
            }
            let tp = b.actors[PLAYER].tp;
            let uses = b.technique_uses(PLAYER, TechniqueId(1));
            let x = b.actors[PLAYER].position[0];
        } player_buttons(!technique, technique, guard, [0; 2]) [owner] -> f[a] => [
            a.position[0] => x + first_step, a.activity => Hurt, f.actions.is_empty(),
            owner.tp => tp, b.technique_uses(PLAYER, TechniqueId(1)) => uses,
        ];
        Tick [owner] -> f[a] => [a.activity => Hurt, f.actions.is_empty()];
        {
            let held = repeat_n((Pause, (Hurt, owner.position)), 120);
            b.trace_actor(PLAYER, held, |a| (a.activity, a.position))?;
            b.idle_until(120, |b, f| {
                assert!(f.actions.is_empty());
                b.actor_command_ready(PLAYER)
            })?;
        } [owner] => [
            b.actor_command_ready(PLAYER), owner.tp => tp,
            b.technique_uses(PLAYER, TechniqueId(1)) => uses,
            owner.conditions.effective().contains(Condition::Paralysis),
        ];
    }
    paralysis_checks_action_admission_after_approaching_the_target(
        b[PLAYER] = paralyzed(usage_shortcuts_battle())
    ) {
        {
            b.actors[PLAYER].control = SemiAuto;
            let mut discount = b.clone();
            b.actors[FIRST].position[0] = 400.;
        } strike() -> f[a] => [
            a.activity => Approaching, f.actions.is_empty(), b.target(PLAYER) => Some(FIRST),
        ];
        {
            b.actors[FIRST].position[0] = 100.;
            let mut admitted = b.clone();
            admitted.actors[PLAYER].equipment.luck = 400;
            let mut expected = admitted.random;
            expected.next_u16();
        } Tick -> f[a] => [a.activity => Hurt, f.actions.is_empty()];
        { let arrival = admitted.idle()?; } => [
            arrival.actors[PLAYER].activity => Approaching, arrival.actions.is_empty(),
            admitted.random_state() => expected.state(),
        ];
        {
            // The target leaves reach after selection and before the pose binds.
            admitted.actors[FIRST].position[0] = -900.;
        } => [
            admitted.idle()?.actors[PLAYER].activity => Action,
            admitted.random_state() => expected.state(),
        ];
        {
            // Removing the discount makes the arte ineligible before the paralysis roll.
            let owner = &mut discount.actors[PLAYER];
            let ordinary = owner.conditions.layers();
            owner.conditions.reload_layers(crate::conditions::Layers {
                intrinsic: Condition::TpHalf.into(), ..ordinary
            });
            owner.tp = 3;
            discount.actors[FIRST].position[0] = 1000.;
        } => [discount.step(arte_input(1))?.actors[PLAYER].activity => Approaching];
        {
            discount.actors[PLAYER].conditions.reload_layers(ordinary);
            discount.actors[FIRST].position[0] = 100.;
            let mut expected = discount.random;
            expected.next_u16(); // Idle refreshes the automatic guard chance.
            let f = discount.idle()?;
            let reason = crate::Rejection::InsufficientTp;
        } => [
            f.cues.contains(&Cue::Rejected { actor: PLAYER, reason }),
            !f.cues.contains(&Cue::Paralyzed { actor: PLAYER }), f.actors[PLAYER].activity => Idle,
            discount.random_state() => expected.state(), discount.actors[PLAYER].tp => 3,
            discount.technique_uses(PLAYER, TechniqueId(1)) => Some(49),
        ];
    }
    new_contact_or_death_replaces_the_paralysis_task(
        b[PLAYER] = enemy_hit(lethal)?; lethal in [false, true]
    ) {
        strike() -> f[a] => [a.activity => Hurt, a.paralysis_recoil, f.actions.is_empty()];
        Start(1, 11, 0) -> f[a] => [f.hits_on(PLAYER).next().is_some(), !a.paralysis_recoil];
        {
            if lethal {
                assert_eq!(a.availability, crate::ActorAvailability::Dead);
                assert_eq!(a.activity, Activity::Defeated);
                continue;
            }
            assert!(a.hp < 50);
            b.idle_until(12, |b, _| b.actor_command_ready(PLAYER))?;
        } => [b.actor_command_ready(PLAYER)];
    }
}
