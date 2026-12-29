use crate::{ActorId, Side};
use anyhow::{Result, ensure};

#[derive(Debug, Clone, Copy)]
pub struct TargetActor {
    pub side: Side,
    pub position: [f32; 3],
    pub hp: i32,
    pub hp_percent: i16,
    pub flying: bool,
    /// Native Block Magic reads the acting character's spell-history latch.
    pub has_cast_spell: bool,
    pub available: bool,
    pub hidden: bool,
    pub dying: bool,
    pub knocked_down: bool,
    pub target: Option<ActorId>,
}

impl TargetActor {
    pub(crate) fn new(
        actor: &crate::Actor,
        activity: crate::Activity,
        hidden: bool,
        has_cast_spell: bool,
        target: Option<ActorId>,
    ) -> Self {
        Self {
            side: actor.side,
            position: actor.position,
            hp: actor.hp,
            hp_percent: actor.hp_percent(),
            flying: actor.movement.flying,
            available: actor.available(),
            dying: actor.availability == crate::ActorAvailability::Dead,
            knocked_down: activity == crate::Activity::KnockedDown,
            hidden,
            has_cast_spell,
            target,
        }
    }
}

pub use resonance_content::battle_action::TargetPolicy;

pub fn select_target(
    actors: &[TargetActor],
    owner: ActorId,
    policy: TargetPolicy,
    random: &mut impl FnMut() -> u16,
) -> Result<Option<ActorId>> {
    select_target_pool(actors, owner, policy, false, random)
}

pub(crate) fn select_target_pool(
    actors: &[TargetActor],
    owner: ActorId,
    policy: TargetPolicy,
    allies: bool,
    random: &mut impl FnMut() -> u16,
) -> Result<Option<ActorId>> {
    let owner = owner.index();
    ensure!(owner < actors.len(), "invalid target owner");
    ensure!(
        actors.len() <= usize::from(u8::MAX) + 1,
        "too many target actors"
    );
    ensure!(
        actors.iter().all(|actor| actor
            .target
            .is_none_or(|target| target.index() < actors.len())
            && actor.position.iter().all(|value| value.is_finite())),
        "invalid targeting roster"
    );
    let side = actors[owner].side;
    let eligible = |actor: &TargetActor| actor.available && !actor.hidden && !actor.dying;
    if policy == TargetPolicy::SelfTarget {
        return Ok(eligible(&actors[owner]).then_some(ActorId(owner as u8)));
    }
    let mut candidates: Vec<_> = actors
        .iter()
        .enumerate()
        .filter(|(_, actor)| {
            (actor.side == side) == allies
                && match policy {
                    TargetPolicy::Random => true,
                    TargetPolicy::NearestIncapacitated => {
                        actor.hp <= 0 && actor.dying && !actor.hidden
                    }
                    _ => eligible(actor),
                }
        })
        .map(|(index, _)| index)
        .collect();
    let Some(&first) = candidates.first() else {
        return Ok(None);
    };
    if policy == TargetPolicy::Random {
        // One draw from the full opposing roster, including unavailable actors.
        return Ok(Some(ActorId(
            candidates[usize::from(random()) % candidates.len()] as u8,
        )));
    }
    // Count active participants regardless of visibility. If all visible
    // candidates are down, keep the first as fallback after Spread's retries.
    if !matches!(
        policy,
        TargetPolicy::Leader | TargetPolicy::NearestIncapacitated
    ) && actors
        .iter()
        .filter(|actor| (actor.side == side) == allies && actor.available && !actor.dying)
        .nth(1)
        .is_some()
    {
        candidates.retain(|&index| !actors[index].knocked_down);
    }
    let distance = |from: usize, to: usize| {
        let a = actors[from].position;
        let b = actors[to].position;
        (f64::from(a[0]) - f64::from(b[0])).hypot(f64::from(a[2]) - f64::from(b[2]))
    };
    let nearest = |from, candidates: &[usize]| {
        candidates
            .iter()
            .copied()
            .min_by(|&a, &b| distance(from, a).total_cmp(&distance(from, b)))
    };
    let mut spread = || {
        let roster: Vec<_> = actors
            .iter()
            .enumerate()
            .filter(|(_, actor)| (actor.side == side) == allies)
            .map(|(index, _)| index)
            .collect();
        // Sample the whole roster, including invalid and already
        // claimed entries. Sixteen rejected draws precede nearest fallback.
        for _ in 0..16 {
            let candidate = roster[usize::from(random()) % roster.len()];
            if candidates.contains(&candidate)
                && !actors.iter().enumerate().any(|(index, actor)| {
                    index != owner
                        && actor.side == side
                        && actor.available
                        && !actor.dying
                        && actor
                            .target
                            .is_some_and(|target| target.index() == candidate)
                })
            {
                return Some(candidate);
            }
        }
        nearest(owner, &candidates)
    };
    let target = match policy {
        TargetPolicy::Nearest | TargetPolicy::NearestIncapacitated => nearest(owner, &candidates),
        TargetPolicy::Farthest => candidates
            .iter()
            .copied()
            .max_by(|&a, &b| distance(owner, a).total_cmp(&distance(owner, b))),
        TargetPolicy::LowestHp => candidates
            .iter()
            .copied()
            .min_by_key(|&index| actors[index].hp),
        TargetPolicy::Leader => actors
            .iter()
            .find(|actor| actor.side == side)
            .and_then(|actor| actor.target)
            .map(ActorId::index)
            .filter(|target| candidates.contains(target))
            .or_else(|| nearest(owner, &candidates)),
        TargetPolicy::Protect => actors
            .iter()
            .enumerate()
            .filter(|(_, actor)| actor.side == side)
            .rev()
            .min_by_key(|(_, actor)| actor.hp_percent)
            .and_then(|(ally, _)| {
                // Resolve both ties in roster order: the last equally
                // injured ally and last equally close opponent win.
                candidates
                    .iter()
                    .copied()
                    .rev()
                    .min_by(|&a, &b| distance(ally, a).total_cmp(&distance(ally, b)))
            }),
        TargetPolicy::Flying => {
            let preferred: Vec<_> = candidates
                .iter()
                .copied()
                .filter(|&index| actors[index].flying)
                .collect();
            nearest(owner, &preferred).or_else(spread)
        }
        // Block Magic uses the acting character's spell history, even when
        // no opponent is chanting.
        TargetPolicy::Casting if actors[owner].has_cast_spell => nearest(owner, &candidates),
        TargetPolicy::Casting | TargetPolicy::Spread => spread(),
        TargetPolicy::SelfTarget | TargetPolicy::Random => unreachable!(),
    };
    Ok(Some(ActorId(target.unwrap_or(first) as u8)))
}

impl crate::Battle {
    pub(crate) fn target_roster(&self) -> Vec<TargetActor> {
        self.actors
            .iter()
            .enumerate()
            .map(|(index, actor)| {
                TargetActor::new(
                    actor,
                    self.activity(ActorId(index as u8)),
                    self.prepared.actor_setup[index].target_excluded,
                    self.runtime[index].has_cast_spell,
                    self.target(ActorId(index as u8)),
                )
            })
            .collect()
    }

    pub(crate) fn target_excluded(&self, actor: crate::ActorId) -> bool {
        self.prepared.actor_setup[actor.index()].target_excluded
    }

    // After payment the order is gone and the element can change. Only the
    // admitted spell can decide which unavailable target to keep until release.
    pub(crate) fn recovering_opponent(&self, actor: ActorId, target: ActorId) -> bool {
        self.runtime[actor.index()]
            .task()
            .action()
            .is_some_and(|(_, sequence)| {
                sequence.target == target
                    && self.prepared.casting(sequence.action).is_some_and(|cast| {
                        cast.release
                            .targeted_recovery(
                                &self.actors[actor.index()],
                                &self.actors[target.index()],
                            )
                            .any(|pulse| pulse.accepts(&self.actors[target.index()]))
                    })
            })
    }

    pub(crate) fn retarget_after_defeat(&mut self, victim: crate::ActorId) -> Result<()> {
        let side = self.actors[victim.index()].side;
        if !self
            .actors
            .iter()
            .any(|actor| actor.side == side && actor.available())
        {
            return Ok(());
        }
        let actors = self.target_roster();
        for index in 0..self.actors.len() {
            let owner = crate::ActorId(index as u8);
            if self.actors[index].side != side
                && self.target(owner) == Some(victim)
                && !self.recovering_opponent(owner, victim)
            {
                let Some(target) =
                    select_target(&actors, owner, TargetPolicy::Nearest, &mut || {
                        unreachable!("nearest target draws no RNG")
                    })?
                else {
                    continue;
                };
                self.set_decision_target(owner, target)?;
            }
        }
        Ok(())
    }

    pub(crate) fn retarget_selected_opponent(&mut self) -> Result<()> {
        if self.phase() != crate::BattlePhase::Combat {
            return Ok(());
        }
        let Some(leader) = self.preferred_party_leader() else {
            return Ok(());
        };
        if self
            .actors
            .iter()
            .filter(|actor| actor.side == Side::Party && actor.control != crate::Control::Auto)
            .nth(1)
            .is_some()
            || !self.actors[leader.index()].available()
        {
            return Ok(());
        }
        let Some(selected) = self.target(leader) else {
            return Ok(());
        };
        // An admitted action retains its target through recovery.
        if self.runtime[selected.index()].task().action().is_some()
            || self.approach_within_range(selected.index())
        {
            return Ok(());
        }
        let a = self.actors[leader.index()].position;
        let b = self.actors[selected.index()].position;
        if crate::distance::length([a[0] - b[0], 0., a[2] - b[2]]) < 350. {
            self.set_decision_target(selected, leader)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(side: Side, x: f32) -> TargetActor {
        TargetActor {
            side,
            position: [x, 0., 0.],
            hp: 100,
            hp_percent: 100,
            flying: false,
            has_cast_spell: false,
            available: true,
            hidden: false,
            dying: false,
            knocked_down: false,
            target: None,
        }
    }

    fn select(actors: &[TargetActor], policy: TargetPolicy) -> Option<usize> {
        select_target(actors, ActorId(0), policy, &mut || 0)
            .unwrap()
            .map(ActorId::index)
    }

    #[test]
    fn incapacitated_selection_uses_only_dead_recipients_and_nearest_stable_order() -> Result<()> {
        let mut actors = [
            actor(Side::Enemy, 0.),
            actor(Side::Party, 1.),
            actor(Side::Enemy, 20.),
            actor(Side::Enemy, 10.),
        ];
        let select = |actors: &[TargetActor]| {
            select_target_pool(
                actors,
                ActorId(0),
                TargetPolicy::NearestIncapacitated,
                true,
                &mut || panic!("nearest target needs no random draw"),
            )
            .map(|target| target.map(ActorId::index))
        };
        assert_eq!(select(&actors)?, None);
        for index in [1, 2, 3] {
            actors[index].hp = 0;
            actors[index].available = false;
            actors[index].dying = true;
        }
        assert_eq!(select(&actors)?, Some(3));
        actors[2].position[0] = 10.;
        assert_eq!(select(&actors)?, Some(2));
        actors[2].hidden = true;
        assert_eq!(select(&actors)?, Some(3));
        actors[3].hp = 1;
        actors[3].available = true;
        actors[3].dying = false;
        assert_eq!(select(&actors)?, None);
        Ok(())
    }

    #[test]
    fn every_opponent_policy_requires_an_eligible_candidate() {
        let mut actors = [actor(Side::Party, 0.), actor(Side::Enemy, 1.)];
        for (available, hidden, dying) in [
            (false, false, false),
            (true, true, false),
            (true, false, true),
        ] {
            actors[1].available = available;
            actors[1].hidden = hidden;
            actors[1].dying = dying;
            for policy in [
                TargetPolicy::Nearest,
                TargetPolicy::Farthest,
                TargetPolicy::Leader,
                TargetPolicy::Spread,
                TargetPolicy::Flying,
                TargetPolicy::Casting,
                TargetPolicy::LowestHp,
                TargetPolicy::Protect,
            ] {
                assert_eq!(select(&actors, policy), None, "{policy:?}");
            }
        }
        assert_eq!(select(&actors[..1], TargetPolicy::Nearest), None);
        assert_eq!(select(&actors, TargetPolicy::SelfTarget), Some(0));
        actors[0].available = false;
        assert_eq!(select(&actors, TargetPolicy::SelfTarget), None);
    }

    #[test]
    fn random_target_draws_once_from_the_whole_opposing_roster() {
        let mut actors = [
            actor(Side::Enemy, 0.),
            actor(Side::Party, 10.),
            actor(Side::Enemy, 20.),
            actor(Side::Party, 30.),
            actor(Side::Party, 40.),
        ];
        actors[1].hp = 0;
        actors[1].available = false;
        actors[3].hidden = true;
        actors[4].dying = true;
        for (draw, expected) in [(3, 1), (4, 3), (5, 4)] {
            let mut draws = 0;
            let selected = select_target(&actors, ActorId(0), TargetPolicy::Random, &mut || {
                draws += 1;
                draw
            })
            .unwrap();
            assert_eq!(selected, Some(ActorId(expected)));
            assert_eq!(draws, 1);
        }
        assert_eq!(
            select_target(&actors[..1], ActorId(0), TargetPolicy::Random, &mut || {
                panic!("empty opposing roster must not draw")
            })
            .unwrap(),
            None
        );
    }

    #[test]
    fn distance_and_health_selection_have_no_sentinel_limits() {
        let mut actors = [
            actor(Side::Party, 0.),
            actor(Side::Enemy, 30_000.),
            actor(Side::Enemy, 20_000.),
        ];
        actors[1].hp = 30_000_000;
        actors[2].hp = 20_000_000;
        actors[2].position[1] = 100_000.;
        assert_eq!(select(&actors, TargetPolicy::Nearest), Some(2));
        assert_eq!(select(&actors, TargetPolicy::Farthest), Some(1));
        assert_eq!(select(&actors, TargetPolicy::LowestHp), Some(2));
        assert_eq!(select(&actors, TargetPolicy::Protect), Some(2));
        actors[1].position[0] = f32::MAX;
        actors[2].position[0] = f32::MAX / 2.;
        actors[0].position[0] = -f32::MAX;
        assert_eq!(select(&actors, TargetPolicy::Nearest), Some(2));
    }

    #[test]
    fn spread_retries_the_roster_then_falls_back_to_nearest() {
        let mut actors = [
            actor(Side::Party, 0.),
            actor(Side::Party, 1.),
            actor(Side::Enemy, 10.),
            actor(Side::Enemy, 20.),
        ];
        actors[1].target = Some(ActorId(2));
        let mut draws = 0;
        assert_eq!(
            select_target(&actors, ActorId(0), TargetPolicy::Spread, &mut || {
                draws += 1;
                if draws == 1 { 0 } else { 1 }
            })
            .unwrap(),
            Some(ActorId(3))
        );
        assert_eq!(draws, 2);
        draws = 0;
        assert_eq!(
            select_target(&actors, ActorId(0), TargetPolicy::Spread, &mut || {
                draws += 1;
                0
            })
            .unwrap(),
            Some(ActorId(2))
        );
        assert_eq!(draws, 16);
        actors[1].available = false;
        assert_eq!(select(&actors, TargetPolicy::Spread), Some(2));
        actors[1].available = true;
        actors[3].hidden = true;
        assert_eq!(select(&actors, TargetPolicy::Spread), Some(2));
    }

    #[test]
    fn preferences_consider_live_opponent_and_ally_state() {
        let mut actors = [
            actor(Side::Party, 0.),
            actor(Side::Party, 200.),
            actor(Side::Enemy, 10.),
            actor(Side::Enemy, 220.),
        ];
        actors[0].target = Some(ActorId(3));
        actors[1].hp_percent = 25;
        actors[3].flying = true;
        for policy in [
            TargetPolicy::Leader,
            TargetPolicy::Flying,
            TargetPolicy::Protect,
        ] {
            assert_eq!(select(&actors, policy), Some(3), "{policy:?}");
        }
        actors[3].hidden = true;
        for policy in [
            TargetPolicy::Leader,
            TargetPolicy::Flying,
            TargetPolicy::Protect,
        ] {
            assert_eq!(select(&actors, policy), Some(2), "{policy:?}");
        }
        actors[3].hidden = false;
        actors[1].available = false;
        assert_eq!(select(&actors, TargetPolicy::Protect), Some(3));
    }

    #[test]
    fn block_magic_remembers_chant_start_independently_of_cast_memory() -> Result<()> {
        let mut prepared = crate::companion::tests::prepared()?;
        crate::tests::assign_action(&mut prepared, 2, crate::ActionKey(7));
        let mut battle = prepared.finish()?;
        let owner = ActorId(2);
        battle.set_decision_target(ActorId(0), ActorId(3))?;
        assert_eq!(
            battle.decision_target(owner, TargetPolicy::Casting)?,
            Some(ActorId(4))
        );
        battle.start(
            crate::ActionRequest {
                actor: owner,
                action: crate::ActionKey(7),
                target: ActorId(3),
            },
            &mut Vec::new(),
        )?;
        assert!(!battle.runtime[2].has_cast_spell);
        battle.step(crate::BattleInput {
            paused: true,
            ..Default::default()
        })?;
        assert!(!battle.runtime[2].has_cast_spell);
        let mut chanted = false;
        for _ in 0..30 {
            let frame = battle.step(crate::BattleInput::default())?;
            chanted |= frame.cues.iter().any(|cue| {
                matches!(cue, crate::Cue::Casting {
                actor, phase: crate::CastPhase::Started, .. } if *actor == owner)
            });
            if chanted {
                break;
            }
        }
        assert!(chanted);
        assert!(battle.runtime[2].has_cast_spell);
        battle.clear_cast_memory(owner);
        assert!(battle.runtime[2].has_cast_spell);
        assert_eq!(
            battle.decision_target(owner, TargetPolicy::Casting)?,
            Some(ActorId(3))
        );
        Ok(())
    }

    fn battle(enemy_count: usize) -> crate::Battle {
        let mut actors = vec![
            crate::tests::actor(Side::Party),
            crate::tests::actor(Side::Party),
        ];
        actors[0].control = crate::Control::SemiAuto;
        actors[1].control = crate::Control::Auto;
        for index in 1..=enemy_count {
            let mut enemy = crate::tests::actor(Side::Enemy);
            enemy.position[0] = 100. * index as f32;
            actors.push(enemy);
        }
        let mut action = crate::tests::action(3);
        crate::tests::attack_mut(&mut action).recovery = 3;
        let mut prepared = crate::PreparedBattle::new(
            (actors)
                .into_iter()
                .map(|actor| (actor, Default::default()))
                .collect(),
            (vec![action]).into(),
            42,
        )
        .unwrap();
        crate::tests::assign_action(&mut prepared, 2, crate::ActionKey(0));
        let mut battle = prepared.finish().unwrap();
        battle
            .set_decision_target(crate::ActorId(0), crate::ActorId(2))
            .unwrap();
        battle
            .set_decision_target(crate::ActorId(1), crate::ActorId(2))
            .unwrap();
        battle
            .set_decision_target(crate::ActorId(2), crate::ActorId(1))
            .unwrap();
        battle
    }

    #[test]
    fn nearest_and_spread_prefer_standing_opponents_and_keep_a_fallback() -> Result<()> {
        let mut battle = battle(2);
        let owner = ActorId(2);
        battle.actors[0].position[0] = 90.;
        battle.actors[3].availability = crate::ActorAvailability::Dead;
        battle.enter_knockdown(ActorId(0), &mut Vec::new());
        assert_eq!(
            battle.decision_target(owner, TargetPolicy::Nearest)?,
            Some(ActorId(1))
        );
        let mut draws = [0, 1].into_iter();
        assert_eq!(
            select_target(
                &battle.target_roster(),
                owner,
                TargetPolicy::Spread,
                &mut || { draws.next().unwrap() }
            )?,
            Some(ActorId(1))
        );
        assert_eq!(draws.len(), 0);
        battle.enter_knockdown(ActorId(1), &mut Vec::new());
        battle.actors[0].position[0] = 300.;
        let mut draws = 0;
        let selected = select_target(
            &battle.target_roster(),
            owner,
            TargetPolicy::Spread,
            &mut || {
                draws += 1;
                1
            },
        )?;
        assert_eq!(selected, Some(ActorId(0)));
        assert_eq!(draws, 16);
        battle.actors[1].availability = crate::ActorAvailability::Dead;
        for policy in [TargetPolicy::Nearest, TargetPolicy::Spread] {
            assert_eq!(battle.decision_target(owner, policy)?, Some(ActorId(0)));
        }
        Ok(())
    }

    #[test]
    fn defeat_retargets_remaining_opponents() -> Result<()> {
        let mut battle = battle(3);
        battle.actors[0].control = crate::Control::Manual;
        battle.actors[2].availability = crate::ActorAvailability::Dead;
        battle.enter_knockdown(ActorId(3), &mut Vec::new());
        battle.enter_knockdown(ActorId(4), &mut Vec::new());
        battle.actors[4].position[0] = 50.;

        battle.retarget_after_defeat(crate::ActorId(2))?;
        assert_eq!(battle.target(crate::ActorId(0)), Some(crate::ActorId(3)));
        assert_eq!(battle.target(crate::ActorId(1)), Some(crate::ActorId(3)));

        battle.prepared.actor_setup[3].target_excluded = true;
        assert_eq!(
            battle.decision_target(ActorId(0), TargetPolicy::Nearest)?,
            Some(ActorId(4))
        );
        battle.actors[4].availability = crate::ActorAvailability::Dead;
        assert_eq!(
            battle.decision_target(crate::ActorId(0), TargetPolicy::Nearest)?,
            None
        );
        Ok(())
    }

    #[test]
    fn selected_opponent_keeps_committed_actions_and_respects_pause() -> Result<()> {
        let mut battle = battle(2);
        battle.start(
            crate::ActionRequest {
                actor: crate::ActorId(2),
                action: crate::ActionKey(0),
                target: crate::ActorId(1),
            },
            &mut vec![],
        )?;
        battle.retarget_selected_opponent()?;
        assert_eq!(battle.target(crate::ActorId(2)), Some(crate::ActorId(1)));
        battle.step(crate::BattleInput {
            paused: true,
            ..Default::default()
        })?;
        assert_eq!(battle.target(crate::ActorId(2)), Some(crate::ActorId(1)));
        let mut recovered = false;
        for _ in 0..30 {
            let frame = battle.step(crate::BattleInput::default())?;
            let activity = frame.actors[2].activity;
            if activity == crate::Activity::Idle {
                break;
            }
            recovered |= activity == crate::Activity::Recovering;
            assert_eq!(battle.target(crate::ActorId(2)), Some(crate::ActorId(1)));
        }
        assert!(recovered);
        battle.step(crate::BattleInput::default())?;
        assert_eq!(battle.target(crate::ActorId(2)), Some(crate::ActorId(0)));
        Ok(())
    }
}
