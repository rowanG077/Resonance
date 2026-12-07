use super::*;
use crate::conditions::{ConditionLabel, ConditionSet, Conditions, Traits};
use crate::damage::certain_condition;
use crate::tests::{
    actor, actor_with_collider, assert_cue, assert_vector_close, contact_projectile, count_cues,
    cue_values, fixed_melee, prepare_actors, prepared,
};
use resonance_content::battle_action::Condition as HitAilment;
#[path = "all_divide_tests.rs"]
mod all_divide_tests;
#[path = "damage_modifier_tests.rs"]
mod damage_modifier_tests;
#[path = "kill_recovery_tests.rs"]
mod kill_recovery_tests;
#[path = "unison_tests.rs"]
mod unison_tests;
use crate::Side::{Enemy, Party};
use crate::tests::{self, scenario::Step::Wait};
use crate::{
    Activity, Actor, ActorAvailability, Affinity, Battle, Control, DamageKind, GuardResult, Power,
};
use crate::{GuardKind, HitResult, OverLimit, ProtectionMode};
use resonance_content::{observe, scenarios};
use std::sync::Arc;

const OWNER: ActorId = ActorId(0);
const TARGET: ActorId = ActorId(1);

fn duel(owner: Actor, target: Actor) -> Result<Battle> {
    prepared([owner, target], 1).finish()
}

fn opposite(side: Side) -> Side {
    match side {
        Party => Enemy,
        Enemy => Party,
    }
}

fn contact_target(side: Side, hp: i32, radius: f32) -> Actor {
    let mut target = actor_with_collider(side, radius);
    target.hp = hp;
    target.equipment.max_hp = 1000;
    target
}

fn start_sequence(battle: &mut Battle, id: ActionId, actor: u8, target: u8) {
    battle.put_sequence(
        id,
        Box::new(crate::action::Sequence::new(
            crate::ActionKey(0),
            &Arc::new(tests::action(40)),
            ActorId(actor),
            ActorId(target),
            0,
        )),
    );
}

use crate::damage::cases::fixed_arte_hit as rule;

pub(super) fn contact_fixture(rule: HitRule) -> Contact {
    marker(OWNER, rule, 20.)
}

fn marker(owner: ActorId, rule: HitRule, size: f32) -> Contact {
    Contact {
        source: Melee {
            actor: owner,
            action: ActionId(1),
        },
        owner,
        origin: Origin::World([0.; 3]),
        radius: size,
        height: size,
        shape: HitShape::Box,
        rule,
        struck: ActorSet::default(),
    }
}

impl Contacts {
    pub(crate) fn resolve_test(&mut self, battle: &mut Battle) -> Result<Vec<Cue>> {
        let mut cues = vec![];
        self.resolve(battle, &mut cues, &[])?;
        Ok(cues)
    }
}

impl Battle {
    /// Resolve a single native melee marker without advancing the simulation.
    pub(crate) fn resolve_test_melee(
        &mut self,
        actor: ActorId,
        action: ActionId,
        hit: HitRule,
        size: f32,
    ) -> Result<Vec<Cue>> {
        let mut contacts = Contacts::default();
        contacts.melee(actor, action, &fixed_melee(hit, size, size))?;
        contacts.resolve_test(self)
    }
}

fn strike(battle: &mut Battle, rule: HitRule) -> Result<Vec<Cue>> {
    resolve_contact(battle, contact_fixture(rule))
}

#[track_caller]
pub(super) fn close_hit(battle: &mut Battle, rule: HitRule) -> HitResult {
    let contact = marker(OWNER, rule, 2.);
    hit_result(&resolve_contact(battle, contact).unwrap())
}

pub(super) fn resolve_contact(battle: &mut Battle, contact: Contact) -> Result<Vec<Cue>> {
    let mut contacts = Contacts::default();
    contacts.push(contact)?;
    contacts.resolve_test(battle)
}

#[track_caller]
pub(super) fn hit_result(cues: &[Cue]) -> HitResult {
    cue_values!(cues, Cue::Hit { actor: TARGET, result, .. } => *result)
        .next()
        .expect("the contact must hit")
}

#[test]
fn lethal_contact_brings_a_hovering_enemy_to_the_floor() -> Result<()> {
    for lift in [0., 10.] {
        let mut target = actor_with_collider(Enemy, 2.);
        target.position[1] = 15.;
        target.movement.flying = true;
        target.movement.gravity = 0.;
        target.guard.auto_disabled = true;
        let actors = [actor(Party), target, actor(Enemy)];
        let mut battle = prepared(actors, 1).finish()?;
        let mut body = crate::tests::model_definition(7, [(0, 30.), (3, 10.)]);
        body.reactions.hurt[0] = Some(3);
        let mut models = crate::tests::models(battle.actors(), [None, Some(Arc::new(body)), None])?;
        // Guard release normally holds the outgoing pose through this update.
        models.preserve_pose_through(TARGET, battle.update);
        battle.set_models(models);
        let mut hit = rule(999);
        hit.recoil.impulse[1] = lift;
        let cues = strike(&mut battle, hit)?;
        let mut frame = battle.publish(cues);
        battle.advance_models(&mut frame, crate::BattleClock::Running, true)?;
        assert_eq!(frame.models[0].clip, 3);
        assert_eq!(battle.actors[1].availability, ActorAvailability::Dead);
        assert_eq!(battle.actors[1].movement.vertical, lift);
        let airborne = 15. + 2. * lift - 1.;
        battle.trace_actor(TARGET, [(Wait(2), airborne), (Wait(40), 0.)], |v| {
            v.position[1]
        })?;
    }
    Ok(())
}

#[test]
fn instant_kill_only_finishes_damaging_enemy_contacts() -> Result<()> {
    for kind in [DamageKind::Slash, DamageKind::Magic] {
        for (side, affinity, enabled, expected_hp) in [
            (Enemy, Affinity::Normal, true, 0),
            (Enemy, Affinity::Normal, false, 490),
            (Party, Affinity::Normal, true, 490),
            (Enemy, Affinity::Absorb, true, 510),
            (Enemy, Affinity::Immune, true, 500),
        ] {
            let owner = actor(opposite(side));
            let mut target = contact_target(side, 500, 1.);
            target.equipment.affinities[0] = affinity;
            let mut battle = duel(owner, target)?;
            battle.set_instant_kill(true);
            battle.set_instant_kill(enabled);
            assert_eq!(battle.actors[1].hp, 500);
            let mut hit = rule(10);
            hit.kind = kind;
            let cues = strike(&mut battle, hit)?;
            assert_eq!(battle.actors[1].hp, expected_hp);
            assert_eq!(battle.ledger.kills[0], u16::from(expected_hp == 0));
            let defeated = Cue::Defeated { actor: TARGET };
            assert_eq!(cues.contains(&defeated), expected_hp == 0);
            assert_eq!(hit_result(&cues).hp_change, expected_hp - 500);
        }
    }
    Ok(())
}

#[test]
fn contact_uses_the_first_overlapping_marker_once_for_damage_and_feedback() -> Result<()> {
    use crate::model::tests::anchor;
    use crate::tests::{model_definition, models};

    for target_side in [Party, Enemy] {
        let owner = actor(opposite(target_side)).at([100., 0., 0.]);
        let mut target = actor_with_collider(target_side, 1.);
        target.body.scale = 2.;
        let hp = target.hp;
        let mut battle = duel(owner, target)?;
        let mut owner_model = model_definition(8, [(0, 1.)]);
        owner_model.add_bone("attack", 0, [96., 0., 0.]);
        let mut model = model_definition(7, [(0, 1.)]);
        model.add_bone("dm5_target", 0, [50., 0., 0.]);
        model.reception_spheres = Some(
            [(0, 1.), (1, 10.), (1, 15.)]
                .map(|(bone, radius)| crate::BodySphere { bone, radius })
                .into(),
        );
        battle.set_models(models(
            battle.actors(),
            [Some(Arc::new(owner_model)), Some(Arc::new(model))],
        )?);
        let mut contacts = Contacts::default();
        contacts.push(Contact {
            origin: Origin::Bone(anchor(crate::ResourceId(8), 1)),
            radius: 0.,
            height: 0.,
            shape: HitShape::Sphere,
            ..contact_fixture(rule(10))
        })?;
        let mut cues = Vec::new();
        // The attachment uses its current pose with the placement before movement.
        let placements = [Some(glam::Mat4::IDENTITY.to_cols_array_2d())];
        contacts.resolve(&mut battle, &mut cues, &placements)?;
        assert_eq!(battle.actors[1].hp, hp - 10);
        let impacts = cue_values!(cues, Cue::Hit { position, .. } => *position);
        assert!(impacts.eq([[90., 0., 0.]]));
    }
    Ok(())
}

#[test]
fn hp_drain_uses_nominal_damage_and_requires_an_unsuppressed_hit() -> Result<()> {
    use GuardKind::{Normal, Special};
    use GuardResult::{Broken, None as Unblocked};
    use damage::cases::ContactCase::{self, *};

    let mut owner = actor(Enemy);
    owner.hp = 990;
    owner.equipment.max_hp = 1000;
    let mut target = contact_target(Party, 1000, 1.);
    target.facing_direction = [0., 0., -1.];
    target.guard.break_pressure = 31;
    let fixture = duel(owner, target)?;
    let mut hit = rule(100);
    hit.hp_drain = true;

    let run = |case: ContactCase, mut hit: HitRule, hp, armored, protect| -> Result<_> {
        let mut b = fixture.clone();
        let victim = &mut b.actors[TARGET];
        victim.hp = hp;
        victim.reaction.hit_shake_disabled = case == Suppressed;
        victim.equipment.damage.low_hp_special_guard = protect;
        case.apply(victim, &mut hit);
        if armored {
            Protected(ProtectionMode::Armor).apply(victim, &mut hit);
        }
        let cues = strike(&mut b, hit)?;
        Ok((b, cues))
    };
    // Nominal damage ignores overkill, the attacker's own HP cap limits the gain.
    let (b, cues) = run(Open, hit, 25, false, false)?;
    let recovery = Cue::recovered(OWNER, crate::RecoveryKind::Hp, (100, 10), true);
    observe!("overkill"; b.actors[1].hp => 0; b.actors[0].hp => 1000; cues.contains(&recovery););
    assert_cue!(not cues, Cue::EffectNotice { .. });
    let nonlethal = HitRule {
        prevents_defeat: true,
        ..hit
    };
    let (b, cues) = run(Open, nonlethal, 1, false, false)?;
    let trails = Cue::ClearWeaponTrails { actor: TARGET };
    observe!("nonlethal"; b.actors[1].hp => 1; b.actors[0].hp => 1000; cues.contains(&trails););

    for (case, armored, guard, breaks, recovered) in [
        (Open, false, Unblocked, 0, true),
        (Guard(Normal), false, GuardResult::FIRST_BLOCK, 0, false),
        (BreakGuard, false, Broken, 1, false),
        (Open, true, Unblocked, 0, false),
        (Guard(Normal), true, Unblocked, 0, false),
        (BreakGuard, true, Unblocked, 0, false),
        (Immune, false, Unblocked, 0, false),
        (Absorb, false, Unblocked, 0, false),
        (Suppressed, false, Unblocked, 0, false),
    ] {
        let (b, cues) = run(case, hit, 1000, armored, false)?;
        observe!(format_args!("{case:?}, armor {armored}");
            b.actors[0].hp => if recovered { 1000 } else { 990 };
            b.ledger.achievements[1].guard_breaks => breaks;
            count_cues!(cues, Cue::Recovered { .. }) > 0 => recovered;
            hit_result(&cues).guard => guard;
        );
        if case == Suppressed {
            assert_eq!(b.actors[1].reaction.hit_shake_ticks, 0);
        }
    }
    for protected in [false, true] {
        let (b, cues) = run(Guard(Special), hit, 100, false, protected)?;
        let result = hit_result(&cues);
        observe!(format_args!("special guard {protected}");
            result.guard => GuardResult::SPECIAL_BLOCK; b.actors[0].hp => 990;
            cues.contains(&trails) => !protected; result.hp_change < 0 => !protected;
        );
    }
    let mut missed = fixture;
    missed.actors[1].position[0] = 1000.;
    observe!(strike(&mut missed, hit)?.is_empty(), missed.actors[0].hp => 990);
    Ok(())
}

#[test]
fn post_contact_power_preserves_current_damage_guard_and_projectile_ownership() -> Result<()> {
    let fixture = |recipients| -> Result<Battle> {
        let mut owner = actor(Enemy);
        owner.equipment.stats.slash = 1000;
        owner.equipment.stats.accuracy = 1000;
        let mut target = actor_with_collider(Party, 1.);
        target.hp = 10_000;
        target.equipment.max_hp = 10_000;
        target.facing_direction = [0., 0., -1.];
        target.guard.break_pressure = 31;
        prepared(
            std::iter::once(owner).chain(std::iter::repeat_n(target, recipients)),
            1,
        )
        .finish()
    };
    for guarded in [false, true] {
        let mut damage = Vec::new();
        for adjustment in [0, -5, 5] {
            let mut battle = fixture(1)?;
            let mut hit = rule(0);
            hit.power = if adjustment == 0 {
                Power::Normal
            } else {
                Power::AdjustAfterContact(adjustment)
            };
            battle.actors[1].position[0] = 1000.;
            observe!(strike(&mut battle, hit)?.is_empty(), battle.actors[0].attack_power => 100);
            battle.actors[1].position[0] = 0.;
            let mut amounts = Vec::new();
            for count in 1..=2 {
                battle.actors[1].guard.active = guarded;
                let cues = strike(&mut battle, hit)?;
                let result = hit_result(&cues);
                observe!(
                    result.blocked() => guarded,
                    battle.actors[0].attack_power as i16 => 100 + count * adjustment,
                );
                amounts.push(result.amount);
            }
            damage.push(amounts);
        }
        assert_eq!(damage[0][0], damage[1][0]);
        assert_eq!(damage[0][0], damage[2][0]);
        assert!(damage[1][1] < damage[0][1] && damage[0][1] < damage[2][1]);
    }
    let mut battle = fixture(1)?;
    let mut definition = contact_projectile(false, true);
    let mut hit = rule(0);
    hit.power = Power::AdjustAfterContact(-15);
    definition.contact.as_mut().unwrap().hit = HitRule {
        cooldown: 120,
        ..hit
    };
    let id = tests::fire(&mut battle, definition, 1, 0, [0.; 3])?;
    battle.actors[0].attack_power = 80;
    let contact = Contact {
        source: ContactSource::Projectile(id),
        radius: 5.,
        height: 5.,
        shape: HitShape::Sphere,
        ..contact_fixture(hit)
    };
    let cues = resolve_contact(&mut battle, contact)?;
    assert_cue!(cues, Cue::Hit { .. });
    observe!(battle.actors[0].attack_power => 65, battle.projectiles[&id].attack_power => 100);
    let mut battle = fixture(4)?;
    let sweep = fixed_melee(hit, 20., 20.);
    for expected in [40, 10, 10] {
        let mut contacts = Contacts::default();
        // Each marker hits one victim. An extra overlapping marker must not
        // hit anyone twice or apply another power adjustment in this update.
        for _ in 0..5 {
            contacts.melee(OWNER, ActionId(1), &sweep)?;
        }
        let cues = contacts.resolve_test(&mut battle)?;
        assert_eq!(count_cues!(cues, Cue::Hit { .. }), 4);
        assert_eq!(battle.actors[0].attack_power, expected);
    }
    Ok(())
}

#[test]
fn suppressed_contact_keeps_damage_and_ailments_without_guard_reaction_or_success() -> Result<()> {
    let mut hit = rule(40);
    hit.arte = false;
    hit.guard_pressure = 8;
    hit.suppress_reaction = true;
    hit.hitstun = 10;
    hit.stagger = 1;
    hit.recoil.impulse = [4., 0.];
    hit.condition = Some(certain_condition(HitAilment::PoisonMild));
    for (guarded, lethal) in [(false, false), (true, false), (true, true)] {
        let mut owner = actor(Party);
        owner.tp = 0;
        let mut target = actor_with_collider(Enemy, 2.);
        target.control = Control::Manual;
        target.hp = if lethal { 1 } else { 100 };
        target.guard.active = guarded;
        target.guard.pressure = 3;
        target.guard.break_pressure = 10;
        if !guarded {
            let streams = [false, true].map(|suppress| {
                let mut c = damage::cases::Combat::between(owner.clone(), target.clone(), hit);
                c.rule.suppress_reaction = suppress;
                c.context.incoming = [1., 0., 0.];
                c.fallback = |_| 0;
                let i = c.strike();
                observe!(
                    (i.hit.amount, i.hit.hp_change) => (40, -40),
                    c.target.conditions.effective().contains(HitAilment::PoisonMild),
                );
                i.draws
            });
            assert_eq!(
                streams[0], streams[1],
                "damage and ailment draws are unchanged"
            );
        }
        let mut battle = prepared([owner, target], 40).finish()?;
        for (actor, target, id) in [(0, 1, 1), (1, 0, 2)] {
            start_sequence(&mut battle, ActionId(id), actor, target);
        }
        let cues = strike(&mut battle, hit)?;
        let result = hit_result(&cues);
        assert_eq!(result.amount, 40);
        assert_eq!(result.guard, GuardResult::None);
        assert_eq!(result.reaction_suppressed, !lethal);
        let victim = &battle.actors[1];
        assert_eq!(victim.guard.pressure, 3);
        assert_eq!(victim.hp, if lethal { 0 } else { 60 });
        assert_eq!(battle.actors[0].tp, u16::from(lethal));
        assert_eq!(battle.sequence(&ActionId(2)).is_some(), !lethal);
        assert!(battle.runtime[0].combo.confirmed_contact);
        let sequence = battle.sequence(&ActionId(1)).unwrap();
        observe!(
            sequence.contact_target => Some(TARGET),
            sequence.struck_target() => lethal.then_some(TARGET),
            cues.contains(&Cue::ClearWeaponTrails { actor: TARGET }) => lethal,
        );
        if !lethal {
            observe!(victim.reaction.combo_hits => 0, victim.movement.forward => 0.);
            let poisoned = victim
                .conditions
                .effective()
                .contains(HitAilment::PoisonMild);
            assert_eq!(poisoned, !guarded);
        }
    }
    Ok(())
}

#[test]
fn authored_contact_effect_uses_the_hit_point_and_respects_guard_permission() -> Result<()> {
    let effect = crate::EffectAppearance {
        resource: crate::ResourceId(2),
        member: 7,
    };
    for guarded in [false, true] {
        let mut previous = None;
        for effect_on_guard in [false, true] {
            let mut target = actor_with_collider(Party, 2.);
            face_attack(&mut target, guarded);
            let mut battle = duel(actor(Enemy), target)?;
            let mut hit = rule(5);
            hit.effect = Some(effect);
            hit.effect_on_guard = effect_on_guard;
            hit.sound = Some(crate::Sound::Cue(107));
            hit.suppress_guard_sound = effect_on_guard;
            let cues = strike(&mut battle, hit)?;
            let mut feedback = cue_values!(
                cues, Cue::Hit { position, result, contact_sound, suppress_guard_sound, .. }
                    => (*position, *result, *contact_sound, *suppress_guard_sound)
            );
            let (position, result, sound, suppressed) = feedback.next().expect("contact feedback");
            assert_eq!(sound, hit.sound);
            assert_eq!(suppressed, effect_on_guard);
            assert_eq!(result.blocked(), guarded);
            if let Some(previous) = previous.replace(result) {
                assert_eq!(result, previous);
            }
            let requests = cue_values!(cues, Cue::DeferredEffect(request) => request);
            let expected = (!guarded || effect_on_guard).then_some(crate::EffectRequest {
                owner: OWNER,
                target: TARGET,
                appearance: effect,
                origin: position,
                heading: 180.,
                follow: None,
                scale: 1.,
                tint: Default::default(),
            });
            assert!(
                requests.eq(expected.iter()),
                "{guarded:?}/{effect_on_guard:?}: {cues:?}"
            );
        }
    }
    Ok(())
}

fn face_attack(target: &mut Actor, guarded: bool) {
    target.heading = 180.;
    target.facing_direction = crate::control::direction_from_heading(target.heading);
    target.guard.active = guarded;
    target.guard.break_pressure = 31;
}

fn combo_grade_contact(
    victim: Side,
    prior_hits: i32,
    hp: i32,
    guarded: bool,
) -> Result<(Battle, Vec<Cue>)> {
    let owner = actor(opposite(victim));
    let mut target = contact_target(victim, hp, 2.);
    face_attack(&mut target, guarded);
    target.reaction.combo_hits = prior_hits;
    target.reaction.combo_damage = 210;
    let mut battle = prepare_actors([owner, target], 1).finish()?;
    let cues = strike(&mut battle, rule(54))?;
    Ok((battle, cues))
}

#[test]
fn native_melee_volume_turns_scales_and_follows_the_owner_without_a_model() -> Result<()> {
    let mut owner = actor(Party).at([10., 0., 20.]);
    owner.heading = 90.;
    owner.body.scale = 2.;
    let front = actor_with_collider(Enemy, 2.).at([90., 60., 20.]);
    let behind = front.clone().at([-70., 60., 20.]);
    let definition = MeleeDefinition {
        hit: HitRule {
            overlimit_pause: false,
            ..rule(5)
        },
        trail: None,
        duration: 1,
        attachments: crate::MeleeVolume::Fixed([0., 30., 40.]),
        shape: HitShape::Cylinder,
        radius: 10.,
        height: 10.,
    };
    crate::melee::validate(&definition)?;
    let mut battle = prepared([owner.clone(), front.clone(), behind, owner, front], 1).finish()?;
    let mut contacts = Contacts::default();
    contacts.melee(OWNER, ActionId(1), &definition)?;
    contacts.melee(ActorId(3), ActionId(2), &definition)?;
    let previous: Vec<_> = battle.actors.iter().map(|actor| actor.position).collect();
    for actor in &mut battle.actors {
        actor.position[0] += 100.;
    }
    battle.push_bodies(&previous, &[100.; 5], &[]);
    assert_vector_close(
        contacts.0[0].position_at(&battle, None)?,
        [190., 60., 20.],
        0.001,
    );
    contacts.resolve_test(&mut battle)?;
    assert_eq!(battle.actors[1].hp, 45, "one contact per victim per update");
    assert_eq!(
        battle.actors[4].hp, 45,
        "separate melee markers can hit different victims"
    );
    assert_eq!(battle.actors[2].hp, 50);
    contacts.melee(ActorId(3), ActionId(2), &definition)?;
    contacts.resolve_test(&mut battle)?;
    assert_eq!(
        battle.actors[1].hp, 40,
        "the skipped attack remains eligible"
    );
    assert_eq!(
        battle.actors[4].hp, 45,
        "one marker accepts only its first eligible victim"
    );
    let mut invalid = definition.clone();
    invalid.attachments = crate::MeleeVolume::Fixed([f32::NAN, 30., 40.]);
    assert!(crate::melee::validate(&invalid).is_err());

    for (height, published, expected_hp) in [
        (140., false, 45),
        (540., false, 50),
        (140., true, 45),
        (540., true, 50),
    ] {
        let mut owner = actor(Enemy);
        owner.body.center_offset = [10., height, 20.];
        owner.body.scale = 2.;
        owner.heading = 90.;
        let target = actor_with_collider(Party, 30.).at([40., 80., -20.]);
        let mut battle = duel(owner, target)?;
        let definition = MeleeDefinition {
            hit: rule(5),
            trail: None,
            duration: 1,
            attachments: crate::MeleeVolume::BodyCenter,
            shape: HitShape::Sphere,
            radius: 120.,
            height: 120.,
        };
        crate::melee::validate(&definition)?;
        let mut contacts = Contacts::default();
        contacts.melee(OWNER, ActionId(1), &definition)?;
        let placement = published.then_some([
            [0., 0., -2., 0.],
            [-2., 0., 0., 0.],
            [0., 2., 0., 0.],
            [0., 0., 0., 1.],
        ]);
        if published {
            battle.actors[0].position[1] += 1000.;
            assert_eq!(
                contacts.0[0].position_at(&battle, placement)?,
                [40., height * 2., -20.],
            );
        }
        contacts.resolve(&mut battle, &mut vec![], &[placement])?;
        assert_eq!(battle.actors[1].hp, expected_hp);
    }
    Ok(())
}

fn ailment(condition: HitAilment) -> HitRule {
    HitRule {
        arte: false,
        condition: Some(certain_condition(condition)),
        ..rule(1)
    }
}

fn condition_contact(
    owner: Actor,
    mut target: Actor,
    rule: HitRule,
    label: ConditionLabel,
    end_at: u16,
) -> Result<(Battle, Vec<Cue>)> {
    target.position = [10., 20., 30.];
    target.body.center_offset = [1., 2., 3.];
    let contact = Contact {
        origin: Origin::World(target.position),
        ..contact_fixture(rule)
    };
    let mut battle = prepared([owner, target], end_at).finish()?;
    let cues = resolve_contact(&mut battle, contact)?;
    assert_cue!(cues, Cue::ConditionLabel {
        actor: TARGET, kind, position: [12., 24., 36.]
    } if *kind == label);
    Ok((battle, cues))
}

#[test]
fn hit_condition_label_matches_the_condition_and_application_pose() -> Result<()> {
    use crate::conditions::ConditionLabel::{Applied, StatusDown};

    for (condition, expected_label, duration) in [
        (HitAilment::Weak, StatusDown, None),
        (HitAilment::Curse, Applied, None),
        (HitAilment::Paralysis, Applied, Some(600)),
        (HitAilment::PoisonMild, Applied, None),
        (HitAilment::PoisonSevere, Applied, None),
    ] {
        let hit = ailment(condition);
        let target = contact_target(Enemy, 1000, 2.);
        let (battle, _) = condition_contact(actor(Party), target, hit, expected_label, 1)?;
        let state = &battle.actors[1].conditions;
        observe!(state.effective() => condition.into(), state.remaining(condition) => duration);
        if crate::conditions::POISON.contains(condition) {
            assert_eq!(state.periodic_effects().len(), 1);
        }
    }
    Ok(())
}

#[test]
fn petrification_stops_target_traversal_but_ordinary_hits_keep_recoil() -> Result<()> {
    use resonance_content::battle_action::Command;

    for (petrifies, force) in [(true, false), (true, true), (false, false)] {
        let mut target = actor_with_collider(Party, 1.).at([-10., 0., 0.]);
        // Petrification retains the last hit's direction instead of applying recoil.
        target.reaction.direction = [1., 0., 0.];
        let ally = actor(Party).at([-800., 0., 0.]);
        let mut prepared = prepare_actors([actor(Enemy), target, ally], 1);
        let action = prepared.resources.actions.insert(tests::action(20));
        let pass = Command::PassThrough {
            enabled: true,
            duration: 0,
        };
        let traverse = Command::TraverseTarget {
            duration: 9,
            clearance: 70.,
            max_distance: 200.,
        };
        prepared.attack_mut(action.0).events = vec![(0, pass.into()), (0, traverse.into())];
        let mut battle = prepared.finish()?;
        battle.start_admitted_action(tests::action_request(1, action, 0), &mut Vec::new())?;
        battle.idle()?;
        assert!(battle.actors[1].movement.forward > 0.);
        assert!(battle.runtime[1].body_bypass);
        let mut hit = rule(1);
        hit.force_reaction = force;
        hit.condition = petrifies.then_some(certain_condition(HitAilment::Petrified));
        hit.hitstun = 20;
        hit.recoil.impulse = [7., 0.];
        let cues = strike(&mut battle, hit)?;
        assert_eq!(hit_result(&cues).hp_change, -1);
        assert_cue!(cues, Cue::Interrupted { .. });
        observe!(
            battle.actors[1].is_petrified() => petrifies,
            cues.contains(&Cue::ClearWeaponTrails { actor: TARGET }) => !petrifies || force,
            !battle.runtime[1].body_bypass,
            battle.actors[1].movement.forward => if petrifies { 0. } else { 7. },
        );
        let position = battle.actors[1].position;
        battle.play(Wait(40))?;
        assert_eq!(battle.actors[1].movement.forward, 0.);
        assert_eq!(battle.actors[1].position == position, petrifies);
    }
    Ok(())
}

#[test]
fn last_party_member_petrified_during_group_camera_zoom() -> Result<()> {
    for (leader_control, orbit_step) in [(Control::Manual, 0.), (Control::Auto, 0.05)] {
        let enemy = actor(Enemy).at([3000., 0., 0.]);
        let mut survivor = actor_with_collider(Party, 1.);
        survivor.control = Control::Auto;
        survivor.control_slot = crate::ControllerPort::Two;
        let mut leader = actor(Party);
        leader.control = leader_control;
        leader.hp = 0;
        let mut battle = prepare_actors([enemy, survivor, leader], 1)
            .with_camera(crate::CameraDefinition {
                leader: ActorId(2),
                stage_pitch: 0.,
                auto_zoom: true,
                yaw_limits: None,
            })?
            .finish()?;
        // The enemy closes on the surviving companion. Group zoom is still moving inward.
        battle.actors[0].position = [0.; 3];
        let before = battle.idle()?.camera.unwrap();
        assert!(before.radius > 2000.);
        let mut hit = rule(1);
        hit.condition = Some(certain_condition(HitAilment::Petrified));
        strike(&mut battle, hit)?;
        assert!(battle.actors[1].is_petrified() && battle.actors[1].hp > 0);
        let frame = battle.idle()?;
        assert_eq!(frame.recognized_result, Some(crate::BattleResult::Defeat));
        let after = frame.camera.unwrap();
        let zoom_step = 4. + 0.025 * (before.radius - 1950.);
        crate::tests::assert_close(before.radius - after.radius, zoom_step, 0.001);
        crate::tests::assert_close(after.yaw - before.yaw, orbit_step, 0.001);
        observe!(after.focus[1] => before.focus[1], battle.idle()?.camera => Some(after));
    }
    Ok(())
}

#[test]
fn petrified_contact_is_skipped_without_condition_or_rng() -> Result<()> {
    let owner = actor(Party);
    let mut target = actor_with_collider(Enemy, 2.);
    target.availability = ActorAvailability::Petrified;
    let mut battle = duel(owner, target)?;
    let random = battle.random_state();
    let hp = battle.actors[1].hp;
    let hit = ailment(HitAilment::Paralysis);
    let cues = strike(&mut battle, hit)?;
    assert_eq!(battle.random_state(), random);
    assert_eq!(battle.actors[1].hp, hp);
    assert_eq!(battle.actors[1].conditions.effective(), ConditionSet::EMPTY);
    assert_cue!(not cues, Cue::Hit { .. });
    assert_cue!(not cues, Cue::ConditionLabel { .. });
    Ok(())
}

#[test]
fn long_combos_keep_the_recorded_maximum_without_narrowing() -> Result<()> {
    for prior in [i32::from(u16::MAX), i32::MAX] {
        let (battle, cues) = combo_grade_contact(Enemy, prior, 1000, false)?;
        assert_eq!(battle.ledger().maximum_combo, u16::MAX);
        assert_cue!(cues, Cue::Hit { .. });
    }
    Ok(())
}

#[test]
fn accepted_combo_contacts_adjust_grade_for_each_victim_side() -> Result<()> {
    for (prior, enemy_grade, party_grade) in
        [(0, 0, -1), (3, 0, -1), (4, 2, -10), (5, 0, -1), (9, 2, -10)]
    {
        for (victim, grade) in [(Enemy, enemy_grade), (Party, party_grade)] {
            let (battle, cues) = combo_grade_contact(victim, prior, 1000, false)?;
            assert_eq!(battle.actors[1].reaction.combo_hits, prior + 1);
            let recipient = usize::from(victim == Party);
            assert_eq!(
                battle.ledger().achievements[recipient].title_combo,
                (prior + 1) as u16
            );
            assert_eq!(battle.ledger().grade(), grade, "{victim:?}, prior={prior}");
            assert_eq!(count_cues!(cues, Cue::Combo { .. }) > 0, prior > 0);
        }
    }
    // A blocked contact leaves the enemy's existing fifth-hit count unchanged.
    // It must not replay the combo-grade adjustment on that same count.
    let (battle, cues) = combo_grade_contact(Enemy, 5, 1000, true)?;
    assert_eq!(battle.actors[1].reaction.combo_hits, 5);
    assert_eq!(battle.ledger().achievements[0].title_combo, 0);
    assert_eq!(battle.ledger().grade(), 0);
    assert!(hit_result(&cues).blocked());
    Ok(())
}

#[test]
fn lethal_fifth_contact_keeps_combo_grade_through_death_and_result_doubling() -> Result<()> {
    for (prior_hits, contact_grade, result_grade) in [(3, 0, 150), (4, 2, 154)] {
        let (mut battle, cues) = combo_grade_contact(Enemy, prior_hits, 31, false)?;
        assert_eq!(battle.actors[1].reaction.combo_hits, 0);
        assert_eq!(battle.actors[1].reaction.combo_damage, 0);
        assert_eq!(battle.ledger().maximum_combo_damage, 264);
        assert_eq!(battle.ledger().kills, [1, 0]);
        assert_eq!(battle.ledger().last_party_killer, Some(OWNER));
        assert_eq!(battle.ledger().maximum_combo, (prior_hits + 1) as u16);
        assert_eq!(battle.ledger().grade(), contact_grade);
        assert_cue!(cues, Cue::Combo { hits, damage: 264, .. } if *hits == prior_hits + 1);
        assert_eq!(
            battle.recognize_result(),
            Some(crate::BattleResult::Victory)
        );
        battle.retire_combat()?;
        battle.ledger.elapsed_ticks = 301;
        assert_eq!(
            battle.finalize_grade(&[ConditionSet::EMPTY], &[0], 0)?,
            result_grade
        );
    }
    Ok(())
}

#[test]
fn combo_feedback_includes_unselected_targets_and_automatic_allies() -> Result<()> {
    for side in [Party, Enemy] {
        let mut owner = actor(side);
        owner.control = Control::Auto;
        let mut target = contact_target(opposite(side), 975, 1.);
        target.control = Control::Auto;
        target.reaction.combo_hits = 1;
        target.reaction.combo_damage = 25;
        let mut other = target.clone();
        other.body.collider = None;
        if side == Enemy {
            other.control = Control::Manual;
        }
        let mut battle = prepare_actors([owner, target, other], 1).finish()?;
        battle.runtime[0].target = ActorId(2);
        let cues = strike(&mut battle, rule(25))?;
        assert_cue!(
            cues,
            Cue::Combo {
                actor: TARGET,
                hits: 2,
                damage: 50
            }
        );
        assert_eq!(battle.actors[1].hp, 950);
    }
    Ok(())
}

#[test]
fn defeat_commits_credit_once() -> Result<()> {
    for lethal in [false, true] {
        let owner = actor(Party);
        let mut target = contact_target(Enemy, if lethal { 1 } else { 1000 }, 1.);
        target.overlimit = OverLimit::new(73)?;

        let mut battle = prepare_actors([owner, target], 1).finish()?;
        battle.set_diagnostics(resonance_content::diagnostics::Diagnostics::new(false));
        let hit = rule(100);
        strike(&mut battle, hit)?;
        let victim = &battle.actors[1];
        assert_eq!(victim.available(), !lethal);
        assert_eq!(battle.activity(TARGET) == Activity::Defeated, lethal);
        assert_eq!(victim.overlimit.charge(), if lethal { 0 } else { 73 });
        assert_eq!(battle.ledger.kills[0], u16::from(lethal));

        assert!(!battle.is_diagnostic());
        if lethal {
            observe!(strike(&mut battle, hit)?.is_empty(), battle.ledger.kills[0] => 1);
        }
    }
    Ok(())
}

#[test]
fn ledger_counts_party_defeats_and_guarded_contacts() -> Result<()> {
    for guarded in [false, true] {
        let (battle, cues) =
            combo_grade_contact(Party, 9, if guarded { 1000 } else { 1 }, guarded)?;
        assert!(battle.ledger().party_was_hit);
        assert_eq!(battle.ledger().kills, [0, 0]);
        assert_eq!(battle.ledger().deaths, [0, u8::from(!guarded)]);
        assert_eq!(battle.ledger().last_party_killer, None);
        assert_eq!(battle.ledger().grade(), if guarded { 0 } else { -110 });
        assert_eq!(count_cues!(cues, Cue::Combo { hits: 10, .. }) > 0, !guarded);
    }
    Ok(())
}

fn projectile_duel(tp: u16, heading: f32, hp: i32, distance: f32) -> Result<Battle> {
    let mut owner = actor(Party);
    owner.tp = tp;
    owner.heading = heading;
    let mut target = actor_with_collider(Enemy, 1.);
    target.hp = hp;
    target.position[0] = distance;
    duel(owner, target)
}

#[test]
fn overlapping_projectiles_each_hit_once_restore_tp_and_retire() -> Result<()> {
    for matching_action in [true, false] {
        let mut battle = projectile_duel(1, 0., 100, 10.)?;
        let active_id = ActionId(if matching_action { 1 } else { 2 });
        start_sequence(&mut battle, active_id, 0, 1);
        let mut projectile = contact_projectile(false, false);
        projectile.velocity = [2., 0., 0.];
        let contact = projectile.contact.as_mut().unwrap();
        contact.hit.power = Power::Fixed(8);
        contact.hit.cooldown = 20;
        contact.radius = 1.;
        contact.height = 2.;
        let projectile = Arc::new(projectile);
        for _ in 0..2 {
            tests::fire(&mut battle, projectile.clone(), 1, 0, [0.; 3])?;
        }
        let (mut hits, mut expired) = (0, 0);
        let mut last_hit_update = None;
        for _ in 0..25 {
            let frame = battle.idle()?;
            for result in frame.hits_on(TARGET) {
                assert_ne!(last_hit_update, Some(frame.update));
                last_hit_update = Some(frame.update);
                hits += 1;
                assert_eq!(result.hp_change, -8);
            }
            expired += frame.count_cues(|cue| matches!(cue, Cue::ProjectileExpired { .. }));
        }
        assert_eq!((hits, expired), (2, 2));
        assert_eq!(battle.actors[1].hp, 84);
        assert_eq!(battle.actors[0].tp, 3);
        assert!(battle.projectiles.is_empty());
        assert!(!battle.is_diagnostic());
        assert_eq!(
            battle.sequence(&active_id).unwrap().struck_target(),
            matching_action.then_some(TARGET),
            "old projectiles must not supply the current action's victim"
        );
    }
    Ok(())
}

#[test]
fn animated_projectile_points_share_hits_without_moving_the_projectile() -> Result<()> {
    for (active, expected_hits) in [([2, 8], 1), ([0, 50], 1), ([0, 1], 0)] {
        let mut battle = projectile_duel(40, 90., 50, 50.)?;
        let mut definition = contact_projectile(false, true);
        definition.active = Some(active);
        definition.motion.contact_path = vec![
            vec![[0.; 3]],
            vec![[0.; 3]],
            // Earlier points overlap the victim; the final point is far away.
            vec![[0., 0., 50.], [0., 0., 50.], [0., 0., -50.]],
        ];
        definition.contact.as_mut().unwrap().hit.power = Power::Fixed(8);
        definition.validate()?;
        let id = tests::fire(&mut battle, definition, 1, 0, [0.; 3])?;
        let mut hits = 0;
        for age in 0..=8 {
            let frame = battle.idle()?;
            assert_eq!(frame.projectiles[0].position, [0.; 3]);
            if age >= 2 {
                let points: Vec<_> = battle.projectiles[&id].contact_origins([0.; 3]).collect();
                assert!((points[0][0] - 50.).abs() < 0.0001);
                assert!((points[2][0] + 50.).abs() < 0.0001);
            }
            for result in frame.hits_on(TARGET) {
                observe!(age => 2, result.hp_change => -8);
                hits += 1;
            }
        }
        observe!(hits => expected_hits, !battle.is_diagnostic());
    }
    Ok(())
}

#[test]
fn companion_hit_suppresses_selected_enemy_recoil_until_the_leaders_own_hit() -> Result<()> {
    let mut leader = actor(Party).at([0.; 3]);
    leader.control = Control::SemiAuto;
    let mut companion = actor(Party).at([0., 0., -100.]);
    companion.control = Control::Auto;
    let mut target = actor(Enemy).at([150., 0., 0.]);
    target.hp = 1000;
    target.equipment.max_hp = 1000;
    let mut battle = prepared([leader, companion, target], 1).finish()?;
    battle.runtime[0].target = ActorId(2);
    battle.actors[2].body.collider = Some(crate::Collider::sphere(1.));
    let previous_direction = [0., 0., -1.];
    battle.actors[2].reaction.direction = previous_direction;
    let mut hit = rule(25);
    hit.hitstun = 40;
    hit.recoil.impulse = [4., 0.];
    hit.recoil.suppression_distance = 400.;
    for (owner, expected_speed, direction) in [
        (ActorId(1), 0., previous_direction),
        (ActorId(0), 4., [1., 0., 0.]),
    ] {
        let mut contact = marker(owner, hit, 2.);
        contact.origin = Origin::World(battle.actors[2].position);
        resolve_contact(&mut battle, contact)?;
        let target = &battle.actors[2];
        assert_eq!(battle.activity(ActorId(2)), Activity::Hurt);
        assert_eq!(target.movement.forward, expected_speed);
        assert_eq!(target.reaction.recoil.pending, [expected_speed, 0.]);
        assert_vector_close(target.reaction.direction, direction, 0.00001);
    }
    observe!(battle.actors[2].hp => 950, battle.actors[2].reaction.combo_hits => 2);
    Ok(())
}

#[test]
fn defeat_retargets_a_surviving_opponent() -> Result<()> {
    let mut actors = [Party, Enemy, Enemy].map(actor);
    actors[0].control = Control::SemiAuto;
    actors[1].hp = 1;
    actors[1].body.collider = Some(crate::Collider::sphere(1.));
    actors[2].position = [300., 0., 0.];
    let mut battle = prepare_actors(actors, 1).finish()?;
    battle.set_decision_target(OWNER, TARGET)?;
    strike(&mut battle, rule(25))?;
    assert_eq!(battle.activity(TARGET), Activity::Defeated);
    assert_eq!(battle.target(OWNER), Some(ActorId(2)));
    Ok(())
}

#[test]
fn contacts_update_gauge_and_defeat_state() -> Result<()> {
    use crate::damage::cases::ContactCase::*;
    let partial = OverLimit::new(73)?;
    let full = OverLimit::active(1000)?;
    let expiring = OverLimit::active(3)?;
    for eligible in [false, true] {
        for (initial, scenario, expected, clear_trails) in [
            (partial, Open, 88, true),
            (partial, Absorb, 73, false),
            (partial, Immune, 73, false),
            (partial, Protected(ProtectionMode::Armor), 88, false),
            (partial, Guard(GuardKind::Normal), 73, true),
            (partial, Lethal, 15, true),
            (full, Lethal, 15, true),
            (full, Open, 995, false),
            (expiring, Immune, 3, false),
        ] {
            let active = initial.is_active();
            let lethal = scenario == Lethal;
            let mut owner = actor(Party);
            owner.tp = 17;
            let mut target = contact_target(Enemy, 500, 1.);
            target.overlimit = initial;
            target.facing_direction = [0., 0., -1.];
            target.heading = 180.;
            target.guard.break_pressure = 20;
            target.guard.reduction = 75;
            let mut hit = rule(100);
            scenario.apply(&mut target, &mut hit);
            let mut prepared = prepare_actors([owner, target], 1);
            prepared.resources.actor_setup[1].overlimit_gain = 15;
            let mut battle = prepared.finish()?;
            let mut contact = marker(OWNER, hit, 2.);
            contact.shape = HitShape::Sphere;
            contact.rule.overlimit_pause = eligible;
            let cues = resolve_contact(&mut battle, contact)?;
            assert_eq!(
                cues.contains(&Cue::ClearWeaponTrails { actor: TARGET }),
                clear_trails
            );
            let gauge = battle.actors[1].overlimit;
            let value = if active && !lethal {
                gauge.remaining()
            } else {
                gauge.charge()
            };
            assert_eq!(value, expected, "{initial:?} {scenario:?}");
            assert_eq!(gauge.is_active(), active && !lethal && expected > 0);
            assert_eq!(battle.actors[1].available(), !lethal);
            assert_eq!(battle.ledger.kills[0], u16::from(lethal));
            assert_eq!(battle.actors[0].tp, 17); // Arte excludes TP but not tension.
            assert_eq!(battle.is_paused(), active && eligible);
            if lethal {
                assert_eq!(battle.activity(TARGET), Activity::Defeated);
            }
        }
    }
    Ok(())
}

#[test]
fn ailment_ward_reports_feedback_without_erasing_critical_damage() -> Result<()> {
    let mut owner = actor(Enemy);
    owner.equipment.damage.critical_chance_bonus = 100;
    owner.equipment.stats.slash = 100;
    let mut target = contact_target(Party, 1000, 2.);
    target.conditions = Conditions::default().with_traits(Traits {
        magical_ailment_guard: true,
        ..Default::default()
    });
    let mut hit = rule(1);
    hit.power = Power::Normal;
    hit.condition = Some(certain_condition(HitAilment::Weak));
    let (battle, cues) = condition_contact(owner, target, hit, ConditionLabel::ExSkillEffect, 0)?;
    assert_cue!(cues, Cue::Hit { actor: TARGET, result, .. } if result.critical);
    assert_eq!(battle.actors[1].conditions.base(), ConditionSet::EMPTY);
    Ok(())
}

#[test]
fn title_counts_absorbed_and_immune_contacts_but_skips_resisted_hits() -> Result<()> {
    let owner = actor(Party);
    let mut target = contact_target(Enemy, 1000, 1.);
    target.equipment.affinities[0] = Affinity::Resistant;
    let mut battle = duel(owner, target)?;
    let mut hit = rule(10);
    hit.kind = DamageKind::Magic;
    for _ in 0..5 {
        strike(&mut battle, hit)?;
    }
    assert_eq!(battle.ledger.achievements[0].nullified_contacts, 0);
    assert!(battle.ledger.achievements[1].attacked_or_hit);
    for affinity in [Affinity::Absorb, Affinity::Immune] {
        battle.actors[1].equipment.affinities[0] = affinity;
        strike(&mut battle, hit)?;
    }
    assert_eq!(battle.ledger.achievements[0].nullified_contacts, 2);
    assert_eq!(battle.ledger.achievements[1].nullified_contacts, 0);
    assert!(battle.ledger.damage_outside_unison);
    Ok(())
}
