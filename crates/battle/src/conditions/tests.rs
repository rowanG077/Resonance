use super::*;
use crate::damage::certain_condition;
use crate::tests::scenario::Step::Pause;
use crate::{
    ActorAvailability::{self, Absent, Active, Dead},
    Side::Party,
    tests::{actor, prepared},
};
use resonance_content::observe;
use resonance_content::scenarios;

pub(super) const INACTIVE: [ActorAvailability; 3] = [Absent, Dead, ActorAvailability::Petrified];
impl Actor {
    #[track_caller]
    pub(super) fn check_condition_hold(&mut self, inactive: [ActorAvailability; 3]) {
        let before = self.conditions.clone();
        self.advance_conditions(false);
        for availability in inactive {
            self.availability = availability;
            assert!(!self.advance_conditions(true));
            assert_eq!(self.conditions, before, "{availability:?}");
        }
        self.availability = Active;
        self.hit_stop = 10;
    }

    pub(crate) fn apply_test_stat(&mut self, condition: Condition, value: i16, duration: u32) {
        assert!(
            self.conditions
                .apply_stat_condition(condition, value, duration, false),
            "{condition:?}"
        );
    }

    pub(crate) fn advance_condition_ticks(&mut self, ticks: u32) {
        for _ in 0..ticks {
            self.advance_conditions(true);
        }
    }

    pub(crate) fn grant(&mut self, buff: Buff) -> Option<ConditionLabel> {
        self.apply_buff(buff, false)
    }
}

impl Conditions {
    pub(crate) fn from_base(base: ConditionSet) -> Self {
        Self::new(Layers {
            base,
            ..Default::default()
        })
    }

    pub(crate) fn equipped(equipment_overlay: ConditionSet) -> Self {
        Self::new(Layers {
            equipment_overlay,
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

// Separate observations at zero and at expiry catch a one-visit shift in a clock.
scenarios! {
    cure_erases_magnitude_and_lifetime_before_reapplication(c = Conditions::default()) {
        { assert!(c.apply_stat_condition(DefenseDown, -10, 50, false)); }
            => [c.defense_with_conditions(100) => 90];
        { c.cure(Cure::All); }
            => [c.active_effects().is_empty(), c.remaining(DefenseDown) => None,
                c.magnitude(DefenseDown) => 0, c.defense_with_conditions(100) => 100];
        { assert!(c.apply_stat_condition(DefenseDown, -5, 20, false)); }
            => [c.defense_with_conditions(100) => 95, c.remaining(DefenseDown) => Some(20)];
    }
    stat_modifiers_keep_extreme_values_nonnegative_and_bounded(c = Conditions::default()) {
        { c.apply_stat_condition(AttackUp, i16::MAX, 1, false); }
            => [c.attack_with_conditions(i32::MAX) => i32::MAX];
        {
            c.cure(Cure::All);
            c.apply_stat_condition(DefenseDown, i16::MAX, 1, false);
        } => [c.defense_with_conditions(i32::MAX) => 0];
    }
    stronger_refresh_preserves_magnitude_and_restarts_lifetime(owner = actor(Party)) {
        {
            owner.apply_test_stat(AttackUp, 20, 3);
            owner.advance_conditions(true);
            owner.apply_test_stat(AttackUp, 10, 5);
        } => [owner.conditions.attack_with_conditions(100) => 120,
              owner.conditions.remaining(AttackUp) => Some(5)];
        { owner.advance_condition_ticks(4); } => [owner.conditions.remaining(AttackUp) => Some(1)];
        { owner.advance_conditions(true); }
            => [owner.conditions.remaining(AttackUp) => Some(0),
                owner.conditions.attack_with_conditions(100) => 120];
        { owner.advance_conditions(true); }
            => [owner.conditions.effective().is_empty(), owner.conditions.magnitude(AttackUp) => 0,
                owner.conditions.attack_with_conditions(100) => 100];
    }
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

    let mut owner = actor(Party);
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

impl Conditions {
    fn physical(&self, attack: i32, defense: i32) -> (i32, i32) {
        (
            self.attack_with_conditions(attack),
            self.defense_with_conditions(defense),
        )
    }
}

scenarios! {
    stat_effects_expire_independently(owner = actor(Party)) {
        {
            for (condition, magnitude, ticks) in [
                (AttackUp, 20, 1), (DefenseUp, 10, 2),
                (MagicAttackUp, 10, 3), (MagicDefenseUp, 10, 2),
            ] {
                owner.apply_test_stat(condition, magnitude, ticks);
            }
            owner.advance_condition_ticks(2);
        } => [owner.conditions.physical(100, 100) => (100, 110)];
        { owner.advance_conditions(true); }
            => [owner.conditions.defense_with_conditions(100) => 100,
                owner.conditions.remaining(MagicDefenseUp) => None,
                owner.conditions.remaining(MagicAttackUp) => Some(0)];
    }
    physical_boost_uses_the_authored_amount_and_compounds_after_stat_changes(owner = actor(Party)) {
        {
            owner.apply_test_stat(AttackUp, 20, 7);
            boost(owner, 25);
        } => [owner.conditions.physical(100, 100) => (150, 125),
              owner.conditions.magnitude(HolySong) => 25];
    }
    holy_song_compounds_with_stat_buffs_and_survives_dispel_until_expiry(owner = actor(Party)) {
        {
            let initial = ConditionSet::of(&[Weak, Flare, Guard, Acuity, Revive]);
            owner.conditions = Conditions::from_base(initial);
            boost(owner, 10);
            for buff in [AttackUp, DefenseUp] {
                owner.apply_test_stat(buff, 15, 1);
            }
        } => [owner.conditions.physical(1000, 300) => (1265, 379)];
        {
            owner.advance_conditions(true);
            owner.conditions.cure(Cure::AntiMagic);
        } => [owner.conditions.base() => ConditionSet::of(&[HolySong, AttackUp, DefenseUp, Revive]),
              owner.conditions.physical(1000, 300) => (1265, 379)];
        { owner.advance_conditions(true); }
            => [owner.conditions.physical(1000, 300) => (1100, 330)];
        { owner.advance_condition_ticks(4); } => [owner.conditions.remaining(HolySong) => Some(1)];
        { owner.advance_condition_ticks(2); }
            => [owner.conditions.physical(1000, 300) => (1000, 300)];
    }
    cures_preserve_passive_effects_and_equipment_layers(c = Conditions::new(Layers {
        base: ConditionSet::of(&[Weak, Paralysis, MovementBoost]),
        intrinsic: ConditionSet::of(&[CastingSpeed, RegenerateHp]),
        equipment_overlay: ConditionSet::of(&[Curse, Heavy]),
        ..Default::default()
    })) {
        {
            let periodic = c.periodic_effects().to_vec();
            c.cure(Cure::All);
        } => [
            c.base() => MovementBoost.into(),
            c.effective() => ConditionSet::of(&[CastingSpeed, RegenerateHp, Curse, Heavy, MovementBoost]),
            c.periodic_effects() => periodic, !c.arte_queue_allowed(),
        ];
        { c.reload_layers(Layers::default()); }
            => [c.effective().is_empty(), c.periodic_effects().is_empty(), c.arte_queue_allowed()];
    }
    ailment_cure_preserves_stronger_blessings_and_revival(c = Conditions::from_base(ConditionSet::of(&[
        Petrified, PoisonSevere, AttackDown, Flare, AttackUp, PhysicalProtection, RegenerateHp, Revive,
    ]))) {
        { c.cure(Cure::Ailments); }
            => [c.base() => ConditionSet::of(&[AttackUp, PhysicalProtection, RegenerateHp, Revive])];
    }
    reload_preserves_only_effects_that_remain_active(c = Conditions::default()) {
        {
            c.apply_stat_condition(AttackUp, 15, 17, false);
            let effects = c.active_effects().to_vec();
            let entry = Layers { base: AttackUp.into(), ..Default::default() };
            c.reload_layers(Layers { intrinsic: CastingSpeed.into(), ..entry });
        } => [c.active_effects() => effects];
        {
            c.reload_layers(Layers::default());
            c.reload_layers(entry);
        } => [c.magnitude(AttackUp) => 10, c.remaining(AttackUp) => Some(1800)];
    }
    newly_imported_effects_use_recipient_duration_without_restarting_live_timers(c = extended()) {
        {
            // Immunity only blocks future applications.
            let initial = ConditionSet::of(&[Paralysis, AttackUp]);
            c.initialize_profile(initial, ConditionSet::EMPTY, Paralysis.into());
        } => [c.remaining(Paralysis) => Some(750), c.remaining(AttackUp) => Some(2250)];
        {
            c.advance(&mut None);
            let retained = c.active_effects().to_vec();
            *c = std::mem::take(c).with_traits(Traits::default());
            c.initialize_profile(initial, CastingSpeed.into(), Paralysis.into());
            c.reload_layers(c.layers());
        } => [c.active_effects() => retained, c.apply_hit(certain_condition(Paralysis)).is_none()];
        { c.reload_layers(Layers { base: c.base().union(DefenseUp.into()), ..c.layers() }); }
            => [c.remaining(DefenseUp) => Some(DEFAULT_STAT_CONDITION_DURATION),
                c.remaining(Paralysis) => Some(749)];
    }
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
    observe!(
        conditions.defense_with_conditions(100) => 88,
        !conditions.effective().intersects(ConditionSet::of(&[Paralysis, Heavy])),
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

scenarios! {
    persistent_ailments_survive_elapsed_time(owner = actor(Party)) {
        {
            for condition in [Weak, Curse] {
                assert!(owner.conditions.apply_hit(certain_condition(condition)).is_some());
            }
            owner.advance_condition_ticks(1000);
        } => [owner.conditions.effective() => ConditionSet::of(&[Weak, Curse])];
    }
    rejected_buffs_do_not_mutate(owner = actor(Party)) {
        {
            owner.conditions = Conditions::immune_to(Flare);
            let before = owner.clone();
        } => [owner.grant(Buff::Flare) => None, *owner => before];
    }
    paralysis_only_activates_for_grounded_affected_actors(owner = actor(Party)) {
        {
            owner.equipment.luck = 0;
            let mut random = crate::state::Random::new(1);
        } => [!paralysis_controller_roll(owner, &mut random)];
        {
            owner.conditions.apply_hit(certain_condition(Paralysis));
            owner.position[1] = 1.;
        } => [!paralysis_controller_roll(owner, &mut random)];
        { owner.position[1] = 0.; } => [paralysis_controller_roll(owner, &mut random)];
    }
}

#[test]
fn protection_has_an_explicit_persistent_or_timed_lifetime() {
    use Buff::{MagicalAilmentGuard, PhysicalAilmentGuard};
    use Buff::{MagicalBarrier as Magic, PhysicalBarrier as Physical};
    for (guard, protection, barrier, ailment) in [
        (
            PhysicalAilmentGuard,
            PhysicalProtection,
            PhysicalBarrier,
            Paralysis,
        ),
        (MagicalAilmentGuard, MagicalProtection, MagicalBarrier, Weak),
    ] {
        let make_barrier = |duration| match barrier {
            PhysicalBarrier => Physical { duration },
            _ => Magic { duration },
        };
        let timed = make_barrier(Some(900));
        // Restore and Anti-Magic can refresh a barrier granted by a summon.
        for (buff, refresh, condition, persistent) in [
            (guard, None, protection, true),
            (timed, None, barrier, false),
            (make_barrier(None), Some(timed), barrier, true),
        ] {
            let mut owner = actor(Party);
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
    let mut owner = actor(Party);
    for element in [Element::Fire, Element::Ice] {
        owner.grant(Buff::Quartz(element));
        assert_eq!(owner.elements.enchantment, Some(element));
        assert_eq!(owner.conditions.remaining(Quartz), Some(1200));
    }
    owner.advance_condition_ticks(1200);
    assert_eq!(owner.elements.enchantment, Some(Element::Ice));
    owner.advance_conditions(true);
    observe!(
        owner.elements.enchantment => None,
        !owner.conditions.base().intersects(ConditionSet::of(&[Quartz, Enchanted])),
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
    owner.apply_buff(enchant, true);
    assert_eq!(owner.conditions.remaining(Quartz), Some(2250));
    assert!(owner.conditions.cure(Cure::All));
    assert!(owner.conditions.active_effects().is_empty());
}

#[test]
fn conditions_hold_for_phase_availability_and_global_pauses_not_local_hit_stop() {
    let mut owner = actor(Party);
    owner.grant(Buff::Flare);
    owner.check_condition_hold(INACTIVE);
    assert_eq!(owner.conditions.remaining(Flare), Some(1200));
    let mut battle = prepared([owner], 0).finish().unwrap();
    let before = battle.actors[0].conditions.clone();
    battle.play(Pause).unwrap();
    assert_eq!(battle.actors[0].conditions, before);
    battle.advance_actor_common(0, &mut vec![]).unwrap();
    assert_eq!(battle.actors[0].conditions.remaining(Flare), Some(1199));
    assert_eq!(battle.actors[0].hit_stop, 9);
}
