//! Automatic and player-controlled target selection.
use crate::{
    Activity, ActorId,
    BattlePhase::Combat,
    ControlInput, Cue,
    Side::{self, Party},
    TechniqueId, distance,
};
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
    use TargetPolicy::*;
    let n = actors.len();
    ensure!(owner.index() < n, "invalid target owner");
    ensure!(n <= usize::from(u8::MAX) + 1, "too many target actors");
    ensure!(
        actors
            .iter()
            .all(|a| a.target.is_none_or(|id| id.index() < n)
                && a.position.iter().all(|v| v.is_finite())),
        "invalid targeting roster"
    );

    let get = |id: ActorId| &actors[id.index()];
    let side = get(owner).side;
    let active = |a: &TargetActor| a.available && !a.dying;
    let eligible = |a: &TargetActor| active(a) && !a.hidden;
    if policy == SelfTarget {
        return Ok(eligible(get(owner)).then_some(owner));
    }
    let ids = || (0..n).map(|i| ActorId(i as u8));
    let team = || ids().filter(|&id| get(id).side == side);
    let pool = || ids().filter(|&id| (get(id).side == side) == allies);

    // Random and Spread sample the full roster, including unavailable actors.
    let sample = |draw: u16, count: usize| pool().nth(usize::from(draw) % count).unwrap();
    if policy == Random {
        let count = pool().count();
        return Ok((count != 0).then(|| sample(random(), count)));
    }
    let candidate = |id| {
        let a = get(id);
        if policy == NearestIncapacitated {
            a.hp <= 0 && a.dying && !a.hidden
        } else {
            eligible(a)
        }
    };
    let candidates = || pool().filter(|&id| candidate(id));
    let Some(first) = candidates().next() else {
        return Ok(None);
    };
    // Count active actors even when hidden. If all visible candidates are
    // down keep the first as fallback, after any retries.
    let skip_down = !matches!(policy, Leader | NearestIncapacitated)
        && pool().filter(|&id| active(get(id))).nth(1).is_some();
    let allowed = |id| candidate(id) && (!skip_down || !get(id).knocked_down);
    let legal = || pool().filter(|&id| allowed(id));
    let by_distance = |from: ActorId| {
        move |a: &ActorId, b: &ActorId| {
            let gap = |to| crate::distance::planar_gap64(get(from).position, get(to).position);
            gap(*a).total_cmp(&gap(*b))
        }
    };
    let nearest = || legal().min_by(by_distance(owner));
    let mut spread = || {
        // Sixteen rejected draws precede nearest fallback.
        let mut claimed = crate::ActorSet::default();
        for ally in team().filter(|&id| id != owner && active(get(id))) {
            if let Some(target) = get(ally).target {
                claimed.insert(target);
            }
        }
        let count = pool().count();
        for _ in 0..16 {
            let id = sample(random(), count);
            if !claimed.contains(id) && allowed(id) {
                return Some(id);
            }
        }
        nearest()
    };
    let selected = match policy {
        Nearest | NearestIncapacitated => nearest(),
        Farthest => legal().max_by(by_distance(owner)),
        LowestHp => legal().min_by_key(|&id| get(id).hp),
        Leader => team()
            .next()
            .and_then(|id| get(id).target)
            .filter(|&id| (get(id).side == side) == allies && allowed(id))
            .or_else(nearest),
        // Both ties prefer the last roster entry.
        Protect => team()
            .rev()
            .min_by_key(|&id| get(id).hp_percent)
            .and_then(|ally| legal().rev().min_by(by_distance(ally))),
        Flying => legal()
            .filter(|&id| get(id).flying)
            .min_by(by_distance(owner))
            .or_else(spread),
        // Block Magic uses the acting character's history even with no active chant.
        Casting if get(owner).has_cast_spell => nearest(),
        Casting | Spread => spread(),
        SelfTarget | Random => unreachable!(),
    };
    Ok(selected.or(Some(first)))
}

impl crate::Battle {
    pub fn target(&self, actor: ActorId) -> Option<ActorId> {
        self.runtime.get(actor.index()).map(|state| state.target)
    }

    pub(crate) fn target_available(&self, actor: ActorId, target: ActorId) -> bool {
        if self.target_excluded(target) {
            return false;
        }
        let target = &self.actors[target.index()];
        target.side != self.actors[actor.index()].side && target.available()
    }

    /// The issuer owns the cursor, but the caster's effective arte decides
    /// which opponents it can select. Keep the ordinary controller target intact.
    pub fn select_command_target(
        &mut self,
        issuer: ActorId,
        caster: ActorId,
        technique: TechniqueId,
        previous: Option<ActorId>,
        step: i8,
    ) -> Result<Option<ActorId>> {
        ensure!(self.phase() == Combat, "command target requires combat");
        ensure!(
            self.actor(issuer)?.side == Party && self.actor(caster)?.side == Party,
            "command target requires a party member"
        );
        let candidates = self.command_targets_in_screen_order(caster, technique);
        let selected = Self::target_step(&candidates, previous, step);
        self.command_target = selected.map(|target| (issuer, target));
        Ok(selected)
    }

    pub fn clear_command_target(&mut self) {
        self.command_target = None;
    }

    pub(crate) fn nearest_target(&self, actor: ActorId, avoid: Option<ActorId>) -> Option<ActorId> {
        let origin = self.actors[actor.index()].position;
        let available = || {
            self.actor_ids()
                .filter(|&id| self.target_available(actor, id))
        };
        // Keep the sole opponent even when the player asked to cycle away.
        let skip = avoid.filter(|_| available().nth(1).is_some());
        available()
            .filter(|&id| Some(id) != skip)
            .filter_map(|id| {
                let gap = distance::planar_gap(self.actors[id.index()].position, origin);
                (gap < f32::MAX).then_some((id, gap))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    pub(crate) fn screen_x(&self, point: [f32; 3]) -> f32 {
        self.camera
            .as_ref()
            .map_or(point[0], |c| crate::project_screen_x(c.frame(), point))
    }
    /// Both tap-to-cycle and selector input restart the settlement clock on
    /// a direction edge, even if the sole opponent stays selected.
    pub(crate) fn set_player_target(
        &mut self,
        actor: ActorId,
        target: ActorId,
        directed: bool,
    ) -> Option<Cue> {
        let state = &mut self.runtime[actor.index()];
        let changed = state.target != target;
        state.set_target(target);
        if directed {
            state.target_settle_remaining = crate::state::TARGET_SETTLE_UPDATES;
        }
        (directed && changed).then_some(Cue::TargetChanged { actor, target })
    }

    pub(crate) fn control_target_selector(
        &mut self,
        inputs: &[ControlInput],
    ) -> Result<Option<Cue>> {
        let actor = self.target_selector.unwrap();
        let input = inputs
            .iter()
            .find(|input| input.actor == actor)
            .copied()
            .unwrap_or_else(|| ControlInput::neutral(actor));
        let Some(target) = self.select_target_step(actor, self.target(actor), input.target_step)
        else {
            self.target_selector = None;
            return Ok(None);
        };
        let changed = self.set_player_target(actor, target, input.target_step != 0);
        self.step_camera(crate::camera::Update::Selecting(target))?;
        if !input.target.held {
            self.target_selector = None;
            self.refresh_selector_facing(actor, target);
        }
        Ok(changed)
    }

    pub(crate) fn render_command_target(&mut self) -> Result<()> {
        if let Some((_, target)) = self.command_target {
            self.step_camera(crate::camera::Update::Selecting(target))?;
        }
        Ok(())
    }

    /// Live opponents in the order they appear on screen.
    pub fn targets_in_screen_order(&self, actor: ActorId) -> Vec<ActorId> {
        if self.actors.get(actor.index()).is_none() {
            return Vec::new();
        }
        self.targets_where(|target| self.target_available(actor, target))
    }

    /// The command script may also select fallen opponents when the arte can revive them.
    pub fn command_targets_in_screen_order(
        &self,
        caster: ActorId,
        technique: TechniqueId,
    ) -> Vec<ActorId> {
        let Some(&row) = self.prepared_technique(caster, technique) else {
            return Vec::new();
        };
        let effective = self.selection_technique(caster, row);
        self.targets_where(|target| {
            effective.capabilities.target == crate::TechniqueTarget::Enemy
                && self.prepared_target_eligible(caster, &effective, target)
        })
    }

    fn targets_where(&self, eligible: impl Fn(ActorId) -> bool) -> Vec<ActorId> {
        let mut candidates: Vec<_> = self
            .actor_ids()
            .filter(|&target| eligible(target))
            .collect();
        let x = |id: &ActorId| self.screen_x(self.actors[id.index()].target_center());
        // Stable sort leaves exact ties in roster order.
        candidates.sort_by(|a, b| x(a).total_cmp(&x(b)));
        candidates
    }

    /// Choose among live opponents in screen order. The caller owns the selected target.
    pub fn select_target_step(
        &self,
        actor: ActorId,
        previous: Option<ActorId>,
        step: i8,
    ) -> Option<ActorId> {
        Self::target_step(&self.targets_in_screen_order(actor), previous, step)
    }

    fn target_step(candidates: &[ActorId], previous: Option<ActorId>, step: i8) -> Option<ActorId> {
        let index =
            previous.and_then(|selected| candidates.iter().position(|&target| target == selected));
        let Some(index) = index else {
            return candidates.first().copied();
        };
        let next =
            (index as isize + isize::from(step.signum())).rem_euclid(candidates.len() as isize);
        Some(candidates[next as usize])
    }

    pub(crate) fn refresh_selector_facing(&mut self, actor: ActorId, target: ActorId) {
        let activity = self.activity(actor);
        let target = self.actors[target.index()].position;
        let owner = &mut self.actors[actor.index()];
        if owner.airborne() || matches!(activity, Activity::Action | Activity::Guarding) {
            return;
        }
        let direction = distance::planar_direction(target, owner.position, owner.facing_direction);
        owner.move_and_face(direction);
        owner.movement.ground_turn_origin = None;
        if let Some(control) = &mut self.runtime[actor.index()].control {
            control.selector_turn_pending = true;
        }
    }

    pub(crate) fn target_roster(&self) -> Vec<TargetActor> {
        self.actor_ids()
            .map(|id| {
                let i = id.index();
                TargetActor::new(
                    &self.actors[i],
                    self.activity(id),
                    self.target_excluded(id),
                    self.runtime[i].has_cast_spell,
                    self.target(id),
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
        let Some((_, s)) = self.runtime[actor.index()].task().action() else {
            return false;
        };
        s.target == target && self.spell_recovers(actor, s.action, target) == Some(true)
    }

    pub(crate) fn retarget_after_defeat(&mut self, victim: crate::ActorId) -> Result<()> {
        let side = self.actors[victim.index()].side;
        if !self.actors.iter().any(|a| a.side == side && a.available()) {
            return Ok(());
        }
        let actors = self.target_roster();
        let mut no_draw = || unreachable!("nearest target draws no RNG");
        for (i, actor) in actors.iter().enumerate() {
            let owner = ActorId(i as u8);
            if actor.side != side
                && actor.target == Some(victim)
                && !self.recovering_opponent(owner, victim)
                && let Some(target) =
                    select_target(&actors, owner, TargetPolicy::Nearest, &mut no_draw)?
            {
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
        let players =
            |a: &&crate::Actor| a.side == Side::Party && a.control != crate::Control::Auto;
        if self.actors.iter().filter(players).nth(1).is_some()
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
        if crate::distance::planar_gap(a, b) < 350. {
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
