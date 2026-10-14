use super::*;
use crate::damage::certain_condition;
use crate::{
    ActorAvailability, Side,
    tests::{actor, prepared},
};

impl Actor {
    pub(crate) fn advance_condition_ticks(&mut self, ticks: u32) {
        for _ in 0..ticks {
            self.advance_conditions(true);
        }
    }

    pub(crate) fn grant(&mut self, buff: Buff) -> Option<ConditionLabel> {
        self.conditions.prepare_buff(buff, false).commit(self)
    }
}

impl Conditions {
    pub(crate) fn from_base(base: ConditionSet) -> Self {
        Self::new(Layers {
            base,
            ..Default::default()
        })
    }

    pub(crate) fn from_intrinsic(intrinsic: ConditionSet) -> Self {
        Self::new(Layers {
            intrinsic,
            ..Default::default()
        })
    }

    pub(crate) fn immune_to(condition: Condition) -> Self {
        Self::new(Layers {
            immunity: condition.into(),
            ..Default::default()
        })
    }
}

fn boost(owner: &mut Actor, percent: u8) {
    owner.grant(Buff::PhysicalBoost {
        percent,
        duration: 7,
    });
}

fn extended() -> Conditions {
    Conditions::default().with_traits(Traits {
        extended_duration: true,
        ..Default::default()
    })
}

#[test]
fn cure_erases_magnitude_and_lifetime_before_reapplication() {
    let mut conditions = Conditions::default();
    assert!(conditions.apply_stat_condition(DefenseDown, -10, 50, false));
    assert_eq!(conditions.defense_with_conditions(100), 90);
    conditions.cure(Cure::All);
    assert!(conditions.active_effects().is_empty());
    assert_eq!(conditions.remaining(DefenseDown), None);
    assert_eq!(conditions.magnitude(DefenseDown), 0);
    assert_eq!(conditions.defense_with_conditions(100), 100);
    assert!(conditions.apply_stat_condition(DefenseDown, -5, 20, false));
    assert_eq!(conditions.defense_with_conditions(100), 95);
    assert_eq!(conditions.remaining(DefenseDown), Some(20));
}

#[test]
fn stat_modifiers_keep_extreme_values_nonnegative_and_bounded() {
    let mut conditions = Conditions::default();
    conditions.apply_stat_condition(AttackUp, i16::MAX, 1, false);
    assert_eq!(conditions.attack_with_conditions(i32::MAX), i32::MAX);
    conditions.cure(Cure::All);
    conditions.apply_stat_condition(DefenseDown, i16::MAX, 1, false);
    assert_eq!(conditions.defense_with_conditions(i32::MAX), 0);
}

#[test]
fn stronger_refresh_preserves_magnitude_and_restarts_lifetime() {
    let mut owner = actor(Side::Party);
    owner
        .conditions
        .apply_stat_condition(AttackUp, 20, 3, false);
    owner.advance_conditions(true);
    owner
        .conditions
        .apply_stat_condition(AttackUp, 10, 5, false);
    assert_eq!(owner.conditions.attack_with_conditions(100), 120);
    assert_eq!(owner.conditions.remaining(AttackUp), Some(5));
    owner.advance_condition_ticks(4);
    assert_eq!(owner.conditions.remaining(AttackUp), Some(1));
    owner.advance_conditions(true);
    assert_eq!(owner.conditions.remaining(AttackUp), Some(0));
    assert_eq!(owner.conditions.attack_with_conditions(100), 120);
    owner.advance_conditions(true);
    assert!(owner.conditions.effective().is_empty());
    assert_eq!(owner.conditions.magnitude(AttackUp), 0);
    assert_eq!(owner.conditions.attack_with_conditions(100), 100);
}

#[test]
fn stat_pairs_cancel_or_coexist() {
    for (up, down, coexist) in [
        (AttackUp, AttackDown, false),
        (DefenseUp, DefenseDown, false),
        (MagicAttackUp, MagicAttackDown, true),
        (MagicDefenseUp, MagicDefenseDown, true),
    ] {
        let mut conditions = Conditions::default();
        assert!(conditions.apply_stat_condition(up, 10, 20, false));
        assert_eq!(
            conditions.apply_stat_condition(down, 10, 20, false),
            coexist,
            "{up:?}"
        );
        if coexist {
            assert_eq!(conditions.base(), ConditionSet::of(&[up, down]));
        } else {
            assert!(conditions.active_effects().is_empty());
            assert!(conditions.apply_stat_condition(down, 10, 20, false));
            assert_eq!(conditions.magnitude(down), -10);
        }
    }

    let mut owner = actor(Side::Party);
    let conditions = &mut owner.conditions;
    assert!(conditions.apply_stat_condition(AccuracyDown, 20, 2, false));
    conditions.bless_stat(AccuracyUp, 15);
    assert!(conditions.base().contains(AccuracyUp));
    assert!(conditions.base().contains(AccuracyDown));
    assert_eq!(conditions.remaining(AccuracyUp), None);
    assert_eq!(conditions.remaining(AccuracyDown), Some(2));
    assert_eq!(conditions.accuracy_with_conditions(100), 115);
    assert_eq!(conditions.magnitude(AccuracyDown), 15);
    assert!(conditions.apply_stat_condition(AccuracyDown, 10, 2, true));
    assert_eq!(conditions.magnitude(AccuracyUp), -12);
    assert_eq!(conditions.accuracy_with_conditions(100), 88);
    assert!(conditions.apply_stat_condition(AccuracyUp, 10, 3, true));
    assert!(conditions.apply_stat_condition(AccuracyUp, 11, 3, true));
    assert_eq!(conditions.magnitude(AccuracyDown), 12);
    assert_eq!(conditions.accuracy_with_conditions(100), 112);
    owner.advance_condition_ticks(3);
    assert!(!owner.conditions.base().contains(AccuracyDown));
    assert!(owner.conditions.base().contains(AccuracyUp));
    assert_eq!(owner.conditions.accuracy_with_conditions(100), 100);
}

#[test]
fn stat_effects_expire_independently() {
    let mut owner = actor(Side::Party);
    for (condition, magnitude, ticks) in [
        (AttackUp, 20, 1),
        (DefenseUp, 10, 2),
        (MagicAttackUp, 10, 3),
        (MagicDefenseUp, 10, 2),
    ] {
        owner
            .conditions
            .apply_stat_condition(condition, magnitude, ticks, false);
    }
    owner.advance_condition_ticks(2);
    assert_eq!(owner.conditions.attack_with_conditions(100), 100);
    assert_eq!(owner.conditions.defense_with_conditions(100), 110);
    owner.advance_conditions(true);
    assert_eq!(owner.conditions.defense_with_conditions(100), 100);
    assert_eq!(owner.conditions.remaining(MagicDefenseUp), None);
    assert_eq!(owner.conditions.remaining(MagicAttackUp), Some(0));
}

#[test]
fn physical_boost_uses_the_authored_amount_and_compounds_after_stat_changes() {
    let mut owner = actor(Side::Party);
    owner
        .conditions
        .apply_stat_condition(AttackUp, 20, 7, false);
    boost(&mut owner, 25);
    assert_eq!(owner.conditions.attack_with_conditions(100), 150);
    assert_eq!(owner.conditions.defense_with_conditions(100), 125);
    assert_eq!(owner.conditions.magnitude(HolySong), 25);
}

#[test]
fn holy_song_compounds_with_stat_buffs_and_survives_dispel_until_expiry() {
    let mut owner = actor(Side::Party);
    owner.conditions =
        Conditions::from_base(ConditionSet::of(&[Weak, Flare, Guard, Acuity, Revive]));
    boost(&mut owner, 10);
    for buff in [AttackUp, DefenseUp] {
        owner.conditions.apply_stat_condition(buff, 15, 1, false);
    }
    let stats = |c: &Conditions| {
        (
            c.attack_with_conditions(1000),
            c.defense_with_conditions(300),
        )
    };
    assert_eq!(stats(&owner.conditions), (1265, 379));

    owner.advance_conditions(true);
    owner.conditions.cure(Cure::AntiMagic);
    assert_eq!(
        owner.conditions.base(),
        ConditionSet::of(&[HolySong, AttackUp, DefenseUp, Revive])
    );
    assert_eq!(stats(&owner.conditions), (1265, 379));
    owner.advance_conditions(true);
    assert_eq!(stats(&owner.conditions), (1100, 330));
    owner.advance_condition_ticks(4);
    assert_eq!(owner.conditions.remaining(HolySong), Some(1));
    owner.advance_condition_ticks(2);
    assert_eq!(stats(&owner.conditions), (1000, 300));
}

#[test]
fn cures_preserve_passive_effects_and_equipment_layers() {
    let mut conditions = Conditions::new(Layers {
        base: ConditionSet::of(&[Weak, Paralysis, MovementBoost]),
        intrinsic: ConditionSet::of(&[CastingSpeed, RegenerateHp]),
        equipment_overlay: ConditionSet::of(&[Curse, Heavy]),
        ..Default::default()
    });
    let periodic = conditions.periodic_effects().to_vec();
    conditions.cure(Cure::All);
    assert_eq!(conditions.base(), MovementBoost.into());
    assert_eq!(
        conditions.effective(),
        ConditionSet::of(&[CastingSpeed, RegenerateHp, Curse, Heavy, MovementBoost])
    );
    assert_eq!(conditions.periodic_effects(), periodic);
    assert!(!conditions.arte_queue_allowed());
    conditions.reload_layers(Layers::default());
    assert!(conditions.effective().is_empty());
    assert!(conditions.periodic_effects().is_empty());
    assert!(conditions.arte_queue_allowed());
}

#[test]
fn ailment_cure_preserves_stronger_blessings_and_revival() {
    let mut conditions = Conditions::from_base(ConditionSet::of(&[
        Petrified,
        PoisonSevere,
        AttackDown,
        Flare,
        AttackUp,
        PhysicalProtection,
        RegenerateHp,
        Revive,
    ]));
    conditions.cure(Cure::Ailments);
    assert_eq!(
        conditions.base(),
        ConditionSet::of(&[AttackUp, PhysicalProtection, RegenerateHp, Revive,])
    );
}

#[test]
fn reload_preserves_only_effects_that_remain_active() {
    let mut conditions = Conditions::default();
    conditions.apply_stat_condition(AttackUp, 15, 17, false);
    let effects = conditions.active_effects().to_vec();
    conditions.reload_layers(Layers {
        base: AttackUp.into(),
        intrinsic: CastingSpeed.into(),
        ..Default::default()
    });
    assert_eq!(conditions.active_effects(), effects);
    conditions.reload_layers(Layers::default());
    conditions.reload_layers(Layers {
        base: AttackUp.into(),
        ..Default::default()
    });
    assert_eq!(conditions.magnitude(AttackUp), 10);
    assert_eq!(conditions.remaining(AttackUp), Some(1800));
}

#[test]
fn newly_imported_effects_use_recipient_duration_without_restarting_live_timers() {
    let mut conditions = extended();
    // Immunity blocks future applications, not ailments already present at entry.
    let initial = ConditionSet::of(&[Paralysis, AttackUp]);
    conditions.initialize_profile(initial, ConditionSet::EMPTY, Paralysis.into());
    assert_eq!(conditions.remaining(Paralysis), Some(750));
    assert_eq!(conditions.remaining(AttackUp), Some(2250));
    conditions.advance(&mut None);
    let retained = conditions.active_effects().to_vec();
    conditions = conditions.with_traits(Traits::default());
    conditions.initialize_profile(initial, CastingSpeed.into(), Paralysis.into());
    conditions.reload_layers(conditions.layers());
    assert_eq!(conditions.active_effects(), retained);
    assert!(conditions.apply_hit(certain_condition(Paralysis)).is_none());
    conditions.reload_layers(Layers {
        base: conditions.base().union(DefenseUp.into()),
        ..conditions.layers()
    });
    assert_eq!(
        conditions.remaining(DefenseUp),
        Some(DEFAULT_STAT_CONDITION_DURATION)
    );
    assert_eq!(conditions.remaining(Paralysis), Some(749));
}

#[test]
fn recipient_traits_control_immunity_duration_and_strength() {
    let mut conditions = extended();
    for condition in [Paralysis, Heavy] {
        assert!(conditions.apply_hit(certain_condition(condition)).is_some());
        assert_eq!(conditions.remaining(condition), Some(750));
    }
    assert!(conditions.apply_stat_condition(DefenseDown, -10, 100, true));
    assert_eq!(conditions.magnitude(DefenseDown), -12);
    assert_eq!(conditions.remaining(DefenseDown), Some(125));
    assert!(conditions.apply_stat_condition(DefenseDown, -10, 70_000, true));
    assert_eq!(conditions.remaining(DefenseDown), Some(87_500));
    for _ in 0..87_500 {
        conditions.advance(&mut None);
    }
    assert_eq!(conditions.defense_with_conditions(100), 88);
    assert!(
        !conditions
            .effective()
            .intersects(ConditionSet::of(&[Paralysis, Heavy]))
    );
    conditions.advance(&mut None);
    assert_eq!(conditions.defense_with_conditions(100), 100);
    assert!(conditions.apply_stat_condition(DefenseDown, -10, u32::MAX, false));
    assert_eq!(conditions.remaining(DefenseDown), Some(u32::MAX));
    conditions.advance(&mut None);
    assert_eq!(conditions.remaining(DefenseDown), Some(u32::MAX - 1));
    for conditions in [
        Conditions::immune_to(DefenseDown),
        Conditions::default().with_traits(Traits {
            magical_ailment_guard: true,
            ..Default::default()
        }),
    ] {
        let mut changed = conditions.clone();
        assert!(!changed.apply_stat_condition(DefenseDown, -10, 100, false));
        assert_eq!(changed, conditions);
    }
}

#[test]
fn persistent_ailments_survive_elapsed_time() {
    let mut owner = actor(Side::Party);
    for condition in [Weak, Curse] {
        assert!(
            owner
                .conditions
                .apply_hit(certain_condition(condition))
                .is_some()
        );
    }
    owner.advance_condition_ticks(1000);
    assert_eq!(
        owner.conditions.effective(),
        ConditionSet::of(&[Weak, Curse])
    );
}

#[test]
fn protection_has_an_explicit_persistent_or_timed_lifetime() {
    use Buff::{MagicalAilmentGuard, PhysicalAilmentGuard};
    let physical: fn(Option<u16>) -> Buff = |duration| Buff::PhysicalBarrier { duration };
    let magical: fn(Option<u16>) -> Buff = |duration| Buff::MagicalBarrier { duration };
    for (guard, protection, barrier, make_barrier, ailment) in [
        (
            PhysicalAilmentGuard,
            PhysicalProtection,
            PhysicalBarrier,
            physical,
            Paralysis,
        ),
        (
            MagicalAilmentGuard,
            MagicalProtection,
            MagicalBarrier,
            magical,
            Weak,
        ),
    ] {
        let timed = make_barrier(Some(900));
        // Restore and Anti-Magic can refresh a barrier granted by a summon.
        for (buff, refresh, condition, persistent) in [
            (guard, None, protection, true),
            (timed, None, barrier, false),
            (make_barrier(None), Some(timed), barrier, true),
        ] {
            let mut owner = actor(Side::Party);
            owner.grant(buff);
            if let Some(buff) = refresh {
                owner.grant(buff);
            }
            assert_eq!(owner.conditions.base(), condition.into());
            let hit = certain_condition(ailment);
            assert!(owner.conditions.apply_hit(hit).is_none());
            owner.advance_condition_ticks(901);
            owner.conditions.cure(Cure::AntiMagic);
            assert_eq!(
                owner.conditions.effective().contains(condition),
                persistent,
                "{buff:?}"
            );
            assert_eq!(owner.conditions.apply_hit(hit).is_none(), persistent);
            owner.conditions.cure(Cure::All);
            assert!(!owner.conditions.effective().contains(condition));
            assert!(owner.conditions.apply_hit(hit).is_some());
        }
    }
}

#[test]
fn quartz_replacement_and_expiry_clear_the_enchantment_together() {
    let mut owner = actor(Side::Party);
    for element in [Element::Fire, Element::Ice] {
        owner.grant(Buff::Quartz(element));
        assert_eq!(owner.elements.enchantment, Some(element));
        assert_eq!(owner.conditions.remaining(Quartz), Some(1200));
    }
    owner.advance_condition_ticks(1200);
    assert_eq!(owner.elements.enchantment, Some(Element::Ice));
    owner.advance_conditions(true);
    assert_eq!(owner.elements.enchantment, None);
    assert!(
        !owner
            .conditions
            .base()
            .intersects(ConditionSet::of(&[Quartz, Enchanted]))
    );
    owner.conditions = owner.conditions.with_traits(Traits {
        extended_duration: true,
        ..Default::default()
    });
    let enchant = Buff::Enchant {
        element: Element::Wind,
        duration: resonance_content::battle_conditions::Duration {
            ticks: 1200,
            prolonged: 1800,
        },
    };
    owner
        .conditions
        .prepare_buff(enchant, true)
        .commit(&mut owner);
    assert_eq!(owner.conditions.remaining(Quartz), Some(2250));
    assert!(owner.conditions.cure(Cure::All));
    assert!(owner.conditions.active_effects().is_empty());
}

#[test]
fn rejected_buffs_do_not_mutate() {
    let mut owner = actor(Side::Party);
    owner.conditions = Conditions::immune_to(Flare);
    let before = owner.clone();
    assert_eq!(owner.grant(Buff::Flare), None);
    assert_eq!(owner, before);
}

#[test]
fn conditions_hold_for_phase_availability_and_global_pauses_not_local_hit_stop() {
    let mut owner = actor(Side::Party);
    owner.grant(Buff::Flare);
    owner.advance_conditions(false);
    for availability in [
        ActorAvailability::Absent,
        ActorAvailability::Dead,
        ActorAvailability::Petrified,
    ] {
        owner.availability = availability;
        owner.advance_conditions(true);
        assert_eq!(owner.conditions.remaining(Flare), Some(1200));
    }
    owner.availability = ActorAvailability::Active;
    owner.hit_stop = 10;
    let mut battle = prepared(vec![owner], 0).finish().unwrap();
    let before = battle.actors[0].conditions.clone();
    battle.step_paused().unwrap();
    assert_eq!(battle.actors[0].conditions, before);
    battle.advance_actor_common(0, &mut vec![]).unwrap();
    assert_eq!(battle.actors[0].conditions.remaining(Flare), Some(1199));
    assert_eq!(battle.actors[0].hit_stop, 9);
}

#[test]
fn paralysis_only_activates_for_grounded_affected_actors() {
    let mut owner = actor(Side::Party);
    owner.equipment.luck = 0;
    let mut random = crate::state::Random::new(1);
    assert!(!paralysis_controller_roll(&owner, &mut random));
    owner.conditions.apply_hit(certain_condition(Paralysis));
    owner.position[1] = 1.;
    assert!(!paralysis_controller_roll(&owner, &mut random));
    owner.position[1] = 0.;
    assert!(paralysis_controller_roll(&owner, &mut random));
}
