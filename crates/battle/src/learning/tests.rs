use super::*;
use crate::tests::LearningFixture;
use crate::tests::{arte_key as key, learning_catalogue};
use LearningRoute::{Strike, Technical};
use resonance_content::{arte::LearningPrerequisite, scenarios};

fn catalogue() -> LearningFixture {
    let mut data = learning_catalogue(5, &[1, 2, 3]);
    for row in &mut data.rules[1..=3] {
        row.required_level = 1;
        row.action_range = 400.;
    }
    data.rules[1].learning.technical_successor = Some(key(2));
    data.rules[1].learning.strike_successor = Some(key(3));
    for row in &mut data.rules[2..=3] {
        row.learning.parent = Some(key(1));
        row.learning.parent_uses = 50;
    }
    data
}

fn member(data: LearningFixture, current: &[u16], balance: i8, counts: &[(u16, u16)]) -> Training {
    let mut learner = data.member(current, counts).unwrap();
    learner.entry.level = 10;
    learner.entry.balance = balance;
    learner
}

fn attempt(current: Option<u16>) -> LearningAttempt {
    LearningAttempt {
        mode: LearningMode::Martial,
        current: current.map(TechniqueId),
        airborne: false,
    }
}

impl Training {
    fn select(
        &self,
        attempt: LearningAttempt,
        available: bool,
        roll: Option<u32>,
    ) -> Result<Option<u16>> {
        self.select_after_count(
            attempt,
            |_| available,
            || roll.expect("unexpected learning roll"),
        )
        .map(|choice| choice.map(|id| id.0))
    }
    fn choose(&self, current: Option<u16>) -> Result<Option<u16>> {
        self.select(attempt(current), true, Some(0))
    }
    fn automatic(&self, current: Option<u16>) -> Result<Option<u16>> {
        self.select(attempt(current), true, None)
    }
}

fn requires<const N: usize>(ids: [u16; N], minimum_uses: u16) -> Vec<LearningPrerequisite<Key>> {
    vec![LearningPrerequisite {
        any_of: ids.map(key).into(),
        minimum_uses,
    }]
}

scenarios! {
    setup { let mut data = catalogue(); }

    both_paths_learn_the_missing_successor_on_the_next_eligible_use(balance in [-40, 40]) {
        data.rules[2].learning.route = Some(Technical);
        let other = &mut data.rules[3];
        other.required_level = 11;
        other.learning.route = Some(Strike);
        other.learning.minimum_angel_progress = 1;
        other.learning.excludes = vec![key(2)];
        other.learning.prerequisites = requires([2], 25);
        let mut learner = member(data, &[1, 2], balance, &[(1, 50), (2, 25)]);
        learner.entry.learn_both_arte_paths = true;
        assert_eq!(learner.current(), &[TechniqueId(1), TechniqueId(2)].into());
        // Level, progress, base uses and the extra prerequisite gate learning separately.
        assert_eq!(learner.automatic(Some(1))?, None);
        learner.entry.level = 11;
        learner.entry.angel_progress = 0;
        assert_eq!(learner.automatic(Some(1))?, None);
        learner.entry.angel_progress = 1;
        learner.entry.counts.insert(TechniqueId(1), 49);
        assert_eq!(learner.automatic(Some(1))?, None);
        learner.record_use(TechniqueId(1));
        learner.entry.counts.insert(TechniqueId(2), 24);
        assert_eq!(learner.automatic(Some(1))?, None);
        learner.record_use(TechniqueId(2));
        let airborne = LearningAttempt { airborne: true, ..attempt(Some(1)) };
        assert_eq!(learner.select(attempt(Some(1)), false, Some(0))?, None);
        assert_eq!(learner.select(airborne, true, Some(0))?, None);
        assert_eq!(learner.automatic(Some(1))?, Some(3));
        assert_eq!(learner.count(TechniqueId(1)), 50);
        assert_eq!(learner.count(TechniqueId(2)), 25);
        learner.mark_acquired(TechniqueId(3))?;
    } => [learner.automatic(Some(1))? => None];

    both_paths_only_relax_opposing_path_exclusions(
        excluded_route in [None, Some(Strike), Some(Technical)]
    ) {
        let rule = &mut data.rules[1].learning;
        rule.route = Some(Strike);
        rule.excludes = vec![key(2)];
        rule.prerequisites = requires([2], 50);
        data.rules[2].learning.route = excluded_route;
        let mut learner = member(data, &[2], -40, &[(2, 49)]);
        assert_eq!(learner.choose(None)?, None);
        learner.entry.learn_both_arte_paths = true;
        assert_eq!(learner.choose(None)?, None);
        learner.record_use(TechniqueId(2));
    } => [learner.automatic(None)? => (excluded_route == Some(Technical)).then_some(1)];

    learns_bases_and_successors_from_eligible_usage {
        data.rules[1].learning.minimum_angel_progress = 2000;
        data.rules[2].learning.minimum_angel_progress = 1;
        let mut learner = member(data, &[], 0, &[(1, 49), (4, 20)]);
        assert_eq!(learner.counts(), &[(TechniqueId(1), 49)].into());
        for (progress, expected) in [(1999, None), (2000, Some(1))] {
            learner.entry.angel_progress = progress;
            assert_eq!(learner.choose(None)?, expected);
        }
        learner.mark_acquired(TechniqueId(1))?;
        assert_eq!(learner.choose(Some(1))?, None);
        assert_eq!(learner.record_use(TechniqueId(1)), Some(()));
        for (progress, expected) in [(0, None), (1, Some(2))] {
            learner.entry.angel_progress = progress;
            assert_eq!(learner.choose(Some(1))?, expected);
        }
        let strike = member(catalogue(), &[1], 10, &[(1, 50)]);
        assert_eq!(strike.choose(Some(1))?, Some(3));
        learner.mark_acquired(TechniqueId(2))?;
        assert_eq!(learner.choose(Some(1))?, None);
        assert!(learner.forget(TechniqueId(2))?);
        assert!(!learner.current().contains(&TechniqueId(2)));
        // A forgotten arte releases its assignments. Relearning it restores
        // its original place in shortcut order without a second assignment.
        assert!(learner.forgotten().eq([&key(2)]));
        assert!(learner.acquired().eq([&key(1)]));
        learner.mark_acquired(TechniqueId(3))?;
        learner.mark_acquired(TechniqueId(2))?;
    } => [
        learner.forgotten().next() => None,
        learner.acquired().eq([&key(1), &key(2), &key(3)]),
    ];

    learning_requires_eligible_actions(
        (level, airborne, mode, current, available, roll) in [
            (20, false, LearningMode::Martial, None, true, 0),
            (1, true, LearningMode::Martial, None, true, 0),
            (1, false, LearningMode::Casting, None, true, 0),
            (1, false, LearningMode::Martial, None, true, 1),
            (1, false, LearningMode::Martial, None, false, 0),
            (1, false, LearningMode::Martial, Some(1), false, 0),
        ]
    ) {
        data.rules[1].required_level = level;
        let counts = if available { &[][..] } else { &[(1, 50)][..] };
        let learner = member(data, current.as_slice(), 0, counts);
        let trial = LearningAttempt { mode, airborne, ..attempt(current) };
    } => [learner.select(trial, available, Some(roll))? => None];

    excludes_opposite_successor_and_missing_prerequisites {
        data.rules.push(Default::default());
        data.allowed.extend([key(4), key(5)]);
        let successor = &mut data.rules[2].learning;
        // Original successor links can disagree with the destination's route.
        successor.route = Some(Strike);
        successor.prerequisites = requires([4], 25);
        successor.excludes = vec![key(5)];
        for (known, uses) in [(&[1, 4][..], 24), (&[1, 4, 5], 25), (&[1, 3, 4], 25)] {
            let learner = member(data.clone(), known, 0, &[(1, 50), (4, uses)]);
            assert_eq!(learner.automatic(Some(1))?, None);
        }
        let learner = member(data, &[1, 4], 0, &[(1, 50), (4, 25)]);
        assert_eq!(learner.select(attempt(Some(1)), true, Some(99))?, None);
        assert_eq!(learner.choose(Some(1))?, Some(2));
        let mut data = catalogue();
        data.rules[1].learning.prerequisites = requires([2], 50);
        for (known, uses, expected) in [
            (&[][..], 50, None),
            (&[2][..], 49, None),
            (&[2][..], 50, Some(1)),
        ] {
            let learner = member(data.clone(), known, 0, &[(2, uses)]);
            assert_eq!(learner.choose(None)?, expected, "known {known:?}, uses {uses}");
        }
    }

    combination_accepts_either_qualified_successor(successor in [2, 3]) {
        data.allowed.push(key(4));
        data.rules[4].required_level = 1;
        data.rules[4].learning.prerequisites = requires([2, 3], 50);
        let learner = member(data, &[1, 2, 3], 0, &[(successor, 50)]);
    } => [learner.choose(None)? => Some(4)];

    airborne_techniques_require_airborne_use {
        data.rules[1].capabilities.regal_family = Some(crate::RegalArteFamily::Aerial);
        let learner = member(data, &[], 0, &[]);
        let aerial = LearningAttempt { airborne: true, ..attempt(None) };
    } => [learner.choose(None)? => None, learner.select(aerial, true, Some(0))? => Some(1)];
}

#[test]
fn elemental_variant_learns_on_its_fiftieth_use_only_when_enabled() -> Result<()> {
    use resonance_content::arte::elemental::{LEARNING_USES, LIGHTNING_TIGER};
    let mut data = learning_catalogue(usize::from(LIGHTNING_TIGER) + 1, &[6, LIGHTNING_TIGER]);
    data.rules[6].required_level = 1;
    data.rules[6].learning.technical_successor = Some(key(LIGHTNING_TIGER));
    data.rules[usize::from(LIGHTNING_TIGER)].required_level = 1;
    data.link_elemental(6, LIGHTNING_TIGER, crate::Element::Lightning);
    let tiger = TechniqueId(LIGHTNING_TIGER);
    for enabled in [false, true] {
        data.elemental_learning = enabled;
        let counts = [(6, 999), (LIGHTNING_TIGER, LEARNING_USES - 1)];
        let mut learner = data.clone().member(&[6], &counts)?;
        learner.entry.angel_progress = 0;
        // Variants never enter ordinary rolls, including after the base's 999 uses.
        for current in [None, Some(6), Some(LIGHTNING_TIGER)] {
            assert_eq!(learner.automatic(current)?, None);
        }
        learner.record_use(tiger);
        assert_eq!(
            learner.automatic(Some(LIGHTNING_TIGER))?,
            enabled.then_some(LIGHTNING_TIGER)
        );
        if enabled {
            learner.mark_acquired(tiger)?;
            assert_eq!(learner.automatic(Some(LIGHTNING_TIGER))?, None);
        }
    }
    Ok(())
}
