use super::*;
use crate::TechniqueId;
use crate::tests::{arte_key as key, learning_catalogue, learning_owner as owner};
use resonance_content::arte::{Definition, LearningPrerequisite};

fn catalogue() -> crate::tests::LearningFixture {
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

fn member(
    data: crate::tests::LearningFixture,
    current: &[u16],
    balance: i8,
    counts: &[(u16, u16)],
) -> LearningMember {
    LearningCatalogue::new(Arc::new(data.build()))
        .unwrap()
        .prepare_member(LearningEntry {
            character: owner(),
            level: 10,
            balance,
            angel_progress: 1,
            current: current.iter().copied().map(TechniqueId).collect(),
            counts: counts
                .iter()
                .map(|&(id, count)| (TechniqueId(id), count))
                .collect(),
        })
        .unwrap()
}

fn attempt(current: Option<u16>) -> LearningAttempt {
    LearningAttempt {
        mode: LearningMode::Martial,
        current: current.map(TechniqueId),
        airborne: false,
    }
}

#[test]
fn both_paths_learn_the_missing_successor_on_the_next_eligible_use() -> Result<()> {
    let mut data = catalogue();
    data.rules[2].learning.route = Some(LearningRoute::Technical);
    let other = &mut data.rules[3];
    other.required_level = 11;
    other.learning.route = Some(LearningRoute::Strike);
    other.learning.minimum_angel_progress = 1;
    other.learning.excludes = vec![key(2)];
    other.learning.prerequisites = vec![LearningPrerequisite {
        any_of: vec![key(2)],
        minimum_uses: 25,
    }];
    for balance in [-40, 40] {
        let mut learner = member(data.clone(), &[1, 2], balance, &[(1, 50), (2, 25)]);
        learner.catalogue = learner.catalogue.with_both_arte_paths(true);
        let select = |learner: &LearningMember| {
            learner.select_after_count(
                attempt(Some(1)),
                |_| true,
                || panic!("learning both paths must not wait for a random roll"),
            )
        };
        assert_eq!(learner.current(), &[TechniqueId(1), TechniqueId(2)].into());
        assert_eq!(select(&learner)?, None);
        learner.entry.level = 11;
        learner.entry.angel_progress = 0;
        assert_eq!(select(&learner)?, None);
        learner.entry.angel_progress = 1;
        learner.entry.counts.insert(TechniqueId(1), 49);
        assert_eq!(select(&learner)?, None);
        learner.record_use(TechniqueId(1));
        learner.entry.counts.insert(TechniqueId(2), 24);
        assert_eq!(select(&learner)?, None);
        learner.record_use(TechniqueId(2));
        assert_eq!(
            learner.select_after_count(attempt(Some(1)), |_| false, || 0)?,
            None
        );
        assert_eq!(
            learner.select_after_count(
                LearningAttempt {
                    airborne: true,
                    ..attempt(Some(1))
                },
                |_| true,
                || 0
            )?,
            None
        );
        assert_eq!(select(&learner)?, Some(TechniqueId(3)));
        assert_eq!(learner.count(TechniqueId(1)), 50);
        assert_eq!(learner.count(TechniqueId(2)), 25);
        learner.mark_acquired(TechniqueId(3))?;
        assert_eq!(select(&learner)?, None);
    }
    Ok(())
}

#[test]
fn both_paths_only_relax_opposing_path_exclusions() -> Result<()> {
    for excluded_route in [
        None,
        Some(LearningRoute::Strike),
        Some(LearningRoute::Technical),
    ] {
        let mut data = catalogue();
        data.rules[1].learning.route = Some(LearningRoute::Strike);
        data.rules[1].learning.excludes = vec![key(2)];
        data.rules[1].learning.prerequisites = vec![LearningPrerequisite {
            any_of: vec![key(2)],
            minimum_uses: 50,
        }];
        data.rules[2].learning.route = excluded_route;
        let mut learner = member(data, &[2], -40, &[(2, 49)]);
        assert_eq!(
            learner.select_after_count(attempt(None), |_| true, || 0)?,
            None
        );
        learner.catalogue = learner.catalogue.with_both_arte_paths(true);
        assert_eq!(
            learner.select_after_count(attempt(None), |_| true, || 0)?,
            None
        );
        learner.record_use(TechniqueId(2));
        assert_eq!(
            learner.select_after_count(attempt(None), |_| true, || panic!("random roll"))?,
            (excluded_route == Some(LearningRoute::Technical)).then_some(TechniqueId(1))
        );
    }
    Ok(())
}

#[test]
fn elemental_variant_learns_on_its_fiftieth_use_only_when_enabled() -> Result<()> {
    use resonance_content::arte::elemental::{LEARNING_USES, LIGHTNING_TIGER};
    let mut data = learning_catalogue(usize::from(LIGHTNING_TIGER) + 1, &[6, LIGHTNING_TIGER]);
    data.rules[6].required_level = 1;
    data.rules[6].learning.technical_successor = Some(key(LIGHTNING_TIGER));
    data.rules[usize::from(LIGHTNING_TIGER)].required_level = 1;
    data.link_elemental(6, LIGHTNING_TIGER, crate::Element::Lightning);
    let data = Arc::new(data.build());
    for enabled in [false, true] {
        let mut learner = LearningCatalogue::new(data.clone())?
            .with_elemental_learning(enabled)
            .prepare_member(LearningEntry {
                character: owner(),
                level: 1,
                balance: 0,
                angel_progress: 0,
                current: [TechniqueId(6)].into(),
                counts: [
                    (TechniqueId(6), 999),
                    (TechniqueId(LIGHTNING_TIGER), LEARNING_USES - 1),
                ]
                .into(),
            })?;
        for current in [None, Some(6)] {
            assert_eq!(
                learner.select_after_count(
                    attempt(current),
                    |_| true,
                    || panic!("elemental variants cannot enter ordinary learning rolls"),
                )?,
                None
            );
        }
        let select = |learner: &LearningMember| {
            learner.select_after_count(
                attempt(Some(LIGHTNING_TIGER)),
                |_| true,
                || panic!("elemental learning must not depend on chance"),
            )
        };
        assert_eq!(select(&learner)?, None);
        learner.record_use(TechniqueId(LIGHTNING_TIGER));
        assert_eq!(
            select(&learner)?,
            enabled.then_some(TechniqueId(LIGHTNING_TIGER))
        );
        if enabled {
            learner.mark_acquired(TechniqueId(LIGHTNING_TIGER))?;
            assert_eq!(select(&learner)?, None);
        }
    }
    Ok(())
}

#[test]
fn learns_bases_and_successors_from_eligible_usage() -> Result<()> {
    let mut data = catalogue();
    data.rules[1].learning.minimum_angel_progress = 2000;
    data.rules[2].learning.minimum_angel_progress = 1;
    let mut learner = member(data, &[], 0, &[(1, 49), (4, 20)]);
    assert_eq!(learner.counts(), &[(TechniqueId(1), 49)].into());
    learner.entry.angel_progress = 1999;
    assert_eq!(
        learner.select_after_count(attempt(None), |_| true, || 0)?,
        None
    );
    learner.entry.angel_progress = 2000;
    assert_eq!(
        learner.select_after_count(attempt(None), |_| true, || 0)?,
        Some(TechniqueId(1))
    );
    learner.mark_acquired(TechniqueId(1))?;
    assert_eq!(
        learner.select_after_count(attempt(Some(1)), |_| true, || 0)?,
        None
    );
    assert_eq!(learner.record_use(TechniqueId(1)), Some(()));
    learner.entry.angel_progress = 0;
    assert_eq!(
        learner.select_after_count(attempt(Some(1)), |_| true, || 0)?,
        None
    );
    learner.entry.angel_progress = 1;
    assert_eq!(
        learner.select_after_count(attempt(Some(1)), |_| true, || 0)?,
        Some(TechniqueId(2))
    );
    assert_eq!(
        member(catalogue(), &[1], 10, &[(1, 50)]).select_after_count(
            attempt(Some(1)),
            |_| true,
            || 0
        )?,
        Some(TechniqueId(3))
    );
    learner.mark_acquired(TechniqueId(2))?;
    assert_eq!(
        learner.select_after_count(attempt(Some(1)), |_| true, || 0)?,
        None
    );
    assert!(learner.forget(TechniqueId(2))?);
    assert!(!learner.current().contains(&TechniqueId(2)));
    Ok(())
}

#[test]
fn learning_requires_eligible_actions() -> Result<()> {
    for (level, airborne, mode) in [
        (20, false, LearningMode::Martial),
        (1, true, LearningMode::Martial),
        (1, false, LearningMode::Casting),
    ] {
        let mut data = catalogue();
        data.rules[1].required_level = level;
        let learner = member(data, &[], 0, &[]);
        assert_eq!(
            learner.select_after_count(
                LearningAttempt {
                    mode,
                    airborne,
                    current: None
                },
                |_| true,
                || 0
            )?,
            None
        );
    }
    let learner = member(catalogue(), &[], 0, &[]);
    assert_eq!(
        learner.select_after_count(attempt(None), |_| true, || 1)?,
        None
    );
    for current in [None, Some(1)] {
        let learner = member(
            catalogue(),
            &current.into_iter().collect::<Vec<_>>(),
            0,
            &[(1, 50)],
        );
        assert_eq!(
            learner.select_after_count(attempt(current), |_| false, || 0)?,
            None
        );
    }
    Ok(())
}

#[test]
fn excludes_opposite_successor_and_missing_prerequisites() -> Result<()> {
    let mut data = catalogue();
    data.rules.push(Default::default());
    data.allowed.extend([key(4), key(5)]);
    let successor = &mut data.rules[2].learning;
    // Original successor links can disagree with the destination's route.
    successor.route = Some(LearningRoute::Strike);
    successor.prerequisites = vec![LearningPrerequisite {
        any_of: vec![key(4)],
        minimum_uses: 25,
    }];
    successor.excludes = vec![key(5)];
    for (known, uses) in [(&[1, 4][..], 24), (&[1, 4, 5], 25), (&[1, 3, 4], 25)] {
        let learner = member(data.clone(), known, 0, &[(1, 50), (4, uses)]);
        assert_eq!(
            learner.select_after_count(attempt(Some(1)), |_| true, || panic!("ineligible roll"))?,
            None
        );
    }
    let learner = member(data, &[1, 4], 0, &[(1, 50), (4, 25)]);
    assert_eq!(
        learner.select_after_count(attempt(Some(1)), |_| true, || 99)?,
        None
    );
    assert_eq!(
        learner.select_after_count(attempt(Some(1)), |_| true, || 0)?,
        Some(TechniqueId(2))
    );
    let mut data = catalogue();
    data.rules[1].learning.prerequisites = vec![LearningPrerequisite {
        any_of: vec![key(2)],
        minimum_uses: 50,
    }];
    assert_eq!(
        member(data.clone(), &[], 0, &[(2, 50)]).select_after_count(
            attempt(None),
            |_| true,
            || 0
        )?,
        None
    );
    assert_eq!(
        member(data.clone(), &[2], 0, &[(2, 49)]).select_after_count(
            attempt(None),
            |_| true,
            || 0
        )?,
        None
    );
    assert_eq!(
        member(data, &[2], 0, &[(2, 50)]).select_after_count(attempt(None), |_| true, || 0)?,
        Some(TechniqueId(1))
    );
    Ok(())
}

#[test]
fn combination_accepts_either_qualified_successor() -> Result<()> {
    let mut data = catalogue();
    data.allowed.push(key(4));
    data.rules[4] = Definition {
        required_level: 1,
        learning: LearningRules {
            prerequisites: vec![LearningPrerequisite {
                any_of: vec![key(2), key(3)],
                minimum_uses: 50,
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    // Both routes are known; either sufficiently used successor satisfies the combination.
    assert_eq!(
        member(data, &[1, 2, 3], 0, &[(3, 50)]).select_after_count(
            attempt(None),
            |_| true,
            || 0
        )?,
        Some(TechniqueId(4))
    );
    Ok(())
}

#[test]
fn airborne_techniques_require_airborne_use() -> Result<()> {
    let mut data = catalogue();
    data.rules[1].capabilities.regal_family = Some(crate::RegalArteFamily::Aerial);
    let learner = member(data, &[], 0, &[]);
    assert_eq!(
        learner.select_after_count(attempt(None), |_| true, || 0)?,
        None
    );
    assert_eq!(
        learner.select_after_count(
            LearningAttempt {
                airborne: true,
                ..attempt(None)
            },
            |_| true,
            || 0
        )?,
        Some(TechniqueId(1))
    );
    Ok(())
}
