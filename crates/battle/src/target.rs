//! Automatic and player-controlled target selection.
use crate::{
    Activity, ActorId,
    BattlePhase::Combat,
    ControlInput, Cue,
    Side::{self, Party},
    TechniqueId, distance,
};
use anyhow::{Result, ensure};

state_record! {
    #[derive(Debug, Clone, Copy)]
    pub struct TargetActor {
        pub(crate) fn new(
            actor: &crate::Actor,
            activity: Activity,
            hidden: bool,
            has_cast_spell: bool,
            target: Option<ActorId>,
        ) -> Self {}

        pub side: Side = actor.side,
        pub position: [f32; 3] = actor.position,
        pub hp: i32 = actor.hp,
        pub hp_percent: i16 = actor.hp_percent(),
        pub flying: bool = actor.movement.flying,
        /// Native Block Magic reads the acting character's spell-history latch.
        pub has_cast_spell: bool = has_cast_spell,
        pub available: bool = actor.available(),
        pub hidden: bool = hidden,
        pub dying: bool = actor.availability == crate::ActorAvailability::Dead,
        pub knocked_down: bool = activity == Activity::KnockedDown,
        pub target: Option<ActorId> = target,
    }
}

pub use resonance_content::battle_action::TargetPolicy;

pub fn select_target(
    actors: &[TargetActor],
    owner: ActorId,
    policy: TargetPolicy,
    random: &mut impl FnMut() -> u16,
) -> Result<Option<ActorId>> {
    Ok(TargetPool::new(actors, owner)?.select(policy, false, random))
}

/// A weighted table probes many rows against the same immutable view.
/// Validate the roster once, before the first draw.
#[derive(Clone, Copy)]
pub(crate) struct TargetPool<'a> {
    pub owner: ActorId,
    actors: &'a [TargetActor],
}

impl<'a> TargetPool<'a> {
    pub fn new(actors: &'a [TargetActor], owner: ActorId) -> Result<Self> {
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

        Ok(Self { owner, actors })
    }

    pub fn select(
        self,
        policy: TargetPolicy,
        allies: bool,
        random: &mut impl FnMut() -> u16,
    ) -> Option<ActorId> {
        use TargetPolicy::*;
        let Self { owner, actors } = self;
        let n = actors.len();
        let get = |id: ActorId| &actors[id.index()];
        let side = get(owner).side;
        let active = |a: &TargetActor| a.available && !a.dying;
        let eligible = |a: &TargetActor| active(a) && !a.hidden;
        if policy == SelfTarget {
            return eligible(get(owner)).then_some(owner);
        }
        let ids = || (0..n).map(|i| ActorId(i as u8));
        let team = || ids().filter(|&id| get(id).side == side);
        let pool = || ids().filter(|&id| (get(id).side == side) == allies);

        // Random and Spread sample the full roster, including unavailable actors.
        let sample = |draw: u16, count: usize| pool().nth(usize::from(draw) % count).unwrap();
        if policy == Random {
            let count = pool().count();
            return (count != 0).then(|| sample(random(), count));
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
        let first = candidates().next()?;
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
        selected.or(Some(first))
    }
}

impl crate::Battle {
    pub fn target(&self, actor: ActorId) -> Option<ActorId> {
        self.runtime.get(actor.index()).map(|state| state.target)
    }

    pub(crate) fn target_available(&self, actor: ActorId, target: ActorId) -> bool {
        if self.target_excluded(target) {
            return false;
        }
        let target = &self.actors[target];
        target.side != self.actors[actor].side && target.available()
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
        let origin = self.actors[actor].position;
        let available = || {
            self.actor_ids()
                .filter(|&id| self.target_available(actor, id))
        };
        // Keep the sole opponent even when the player asked to cycle away.
        let skip = avoid.filter(|_| available().nth(1).is_some());
        available()
            .filter(|&id| Some(id) != skip)
            .filter_map(|id| {
                let gap = distance::planar_gap(self.actors[id].position, origin);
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
        let state = &mut self.runtime[actor];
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
        let input = ControlInput::for_actor(inputs, actor);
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
        let x = |id: &ActorId| self.screen_x(self.actors[*id].target_center());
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
        let target = self.actors[target].position;
        let owner = &mut self.actors[actor];
        if owner.airborne() || matches!(activity, Activity::Action | Activity::Guarding) {
            return;
        }
        let direction = distance::planar_direction(target, owner.position, owner.facing_direction);
        owner.move_and_face(direction);
        owner.movement.ground_turn_origin = None;
        if let Some(control) = &mut self.runtime[actor].control {
            control.selector_turn_pending = true;
        }
    }

    pub(crate) fn target_roster(&self) -> Vec<TargetActor> {
        self.actor_ids()
            .map(|id| {
                TargetActor::new(
                    &self.actors[id],
                    self.activity(id),
                    self.target_excluded(id),
                    self.runtime[id].has_cast_spell,
                    self.target(id),
                )
            })
            .collect()
    }

    pub(crate) fn target_excluded(&self, actor: crate::ActorId) -> bool {
        self.prepared.actor_setup[actor].target_excluded
    }

    // After payment the order is gone and the element can change. Only the
    // admitted spell can decide which unavailable target to keep until release.
    pub(crate) fn recovering_opponent(&self, actor: ActorId, target: ActorId) -> bool {
        let Some((_, s)) = self.actor_sequence(actor) else {
            return false;
        };
        s.target == target && self.spell_recovers(actor, s.action, target) == Some(true)
    }

    pub(crate) fn retarget_after_defeat(&mut self, victim: crate::ActorId) -> Result<()> {
        let side = self.actors[victim].side;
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
        if self.actors.iter().filter(players).nth(1).is_some() || !self.actors[leader].available() {
            return Ok(());
        }
        let Some(selected) = self.target(leader) else {
            return Ok(());
        };
        // An admitted action retains its target through recovery.
        if self.actor_sequence(selected).is_some() || self.approach_within_range(selected.index()) {
            return Ok(());
        }
        let a = self.actors[leader].position;
        let b = self.actors[selected].position;
        if crate::distance::planar_gap(a, b) < 350. {
            self.set_decision_target(selected, leader)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::scenario::Step::Pause;
    use crate::{
        ActionKey,
        ActorAvailability::Dead,
        Control::{Auto, Manual, SemiAuto},
        Side::Enemy,
        tests::{assign_action, prepare_actors},
    };
    use TargetPolicy::*;
    use resonance_content::scenarios;

    fn roster<const N: usize>(slots: [(Side, f32); N]) -> [TargetActor; N] {
        slots.map(|(side, x)| {
            let mut actor = crate::tests::actor(side).at([x, 0., 0.]);
            actor.hp = 100;
            TargetActor::new(&actor, Activity::Idle, false, false, None)
        })
    }

    /// The script is exact. Unexpected retries and unused draws both fail the case.
    #[track_caller]
    fn sample(
        actors: &[TargetActor],
        owner: ActorId,
        policy: TargetPolicy,
        script: impl IntoIterator<Item = u16>,
        expected: Option<u8>,
    ) {
        let mut draws = script.into_iter();
        let actual = select_target(actors, owner, policy, &mut || {
            draws.next().expect("unexpected target draw")
        })
        .unwrap();
        assert_eq!(actual, expected.map(ActorId), "{policy:?}");
        assert_eq!(draws.next(), None, "unused {policy:?} draw");
    }

    #[track_caller]
    fn expect(
        actors: &[TargetActor],
        policies: impl IntoIterator<Item = TargetPolicy>,
        slot: Option<u8>,
    ) {
        for policy in policies {
            let selected = select_target(actors, ActorId(0), policy, &mut || 0).unwrap();
            assert_eq!(selected, slot.map(ActorId), "{policy:?}");
        }
    }

    scenarios! {
        incapacitated_selection_uses_only_dead_recipients_and_nearest_stable_order(
            a = roster([(Enemy, 0.), (Party, 1.), (Enemy, 20.), (Enemy, 10.)])
        ) {
            {
                let select = |a: &[TargetActor]| -> Result<_> {
                    let pool = TargetPool::new(a, ActorId(0))?;
                    let mut draw = || panic!("nearest target needs no random draw");
                    Ok(pool.select(NearestIncapacitated, true, &mut draw).map(ActorId::index))
                };
            } => [select(a)? => None];
            {
                for actor in &mut a[1..] {
                    actor.hp = 0;
                    actor.available = false;
                    actor.dying = true;
                }
            } => [select(a)? => Some(3)];
            { a[2].position[0] = 10.; } => [select(a)? => Some(2)];
            { a[2].hidden = true; } => [select(a)? => Some(3)];
            {
                a[3].hp = 1;
                a[3].available = true;
                a[3].dying = false;
            } => [select(a)? => None];
        }
    }

    #[test]
    fn every_opponent_policy_requires_an_eligible_candidate() {
        let mut a = roster([(Party, 0.), (Enemy, 1.)]);
        for state in [
            (false, false, false),
            (true, true, false),
            (true, false, true),
        ] {
            (a[1].available, a[1].hidden, a[1].dying) = state;
            expect(&a, TargetPolicy::PARTY, None);
        }
        expect(&a[..1], [Nearest], None);
        expect(&a, [SelfTarget], Some(0));
        a[0].available = false;
        expect(&a, [SelfTarget], None);
    }

    #[test]
    fn random_target_draws_once_from_the_whole_opposing_roster() {
        let mut actors = roster([
            (Enemy, 0.),
            (Party, 10.),
            (Enemy, 20.),
            (Party, 30.),
            (Party, 40.),
        ]);
        actors[1].hp = 0;
        actors[1].available = false;
        actors[3].hidden = true;
        actors[4].dying = true;
        for (draw, expected) in [(3, 1), (4, 3), (5, 4)] {
            sample(&actors, ActorId(0), Random, [draw], Some(expected));
        }
        sample(&actors[..1], ActorId(0), Random, [], None);
    }

    #[test]
    fn distance_and_health_selection_have_no_sentinel_limits() {
        let mut a = roster([(Party, 0.), (Enemy, 30_000.), (Enemy, 20_000.)]);
        a[1].hp = 30_000_000;
        a[2].hp = 20_000_000;
        a[2].position[1] = 100_000.;
        expect(&a, [Nearest, LowestHp, Protect], Some(2));
        expect(&a, [Farthest], Some(1));
        a[1].position[0] = f32::MAX;
        a[2].position[0] = f32::MAX / 2.;
        a[0].position[0] = -f32::MAX;
        expect(&a, [Nearest], Some(2));
    }

    #[test]
    fn spread_retries_the_roster_then_falls_back_to_nearest() {
        let mut a = roster([(Party, 0.), (Party, 1.), (Enemy, 10.), (Enemy, 20.)]);
        a[1].target = Some(ActorId(2));
        sample(&a, ActorId(0), Spread, [0, 1], Some(3));
        sample(&a, ActorId(0), Spread, [0; 16], Some(2));
        a[1].available = false;
        expect(&a, [Spread], Some(2));
        a[1].available = true;
        a[3].hidden = true;
        expect(&a, [Spread], Some(2));
    }

    #[test]
    fn preferences_consider_live_opponent_and_ally_state() {
        let mut a = roster([(Party, 0.), (Party, 200.), (Enemy, 10.), (Enemy, 220.)]);
        a[0].target = Some(ActorId(3));
        a[1].hp_percent = 25;
        a[3].flying = true;
        expect(&a, [Leader, Flying, Protect], Some(3));
        a[3].hidden = true;
        expect(&a, [Leader, Flying, Protect], Some(2));
        a[3].hidden = false;
        a[1].available = false;
        expect(&a, [Protect], Some(3));
    }

    const OWNER: ActorId = ActorId(2);
    const FIRST: ActorId = ActorId(0);
    const SECOND: ActorId = ActorId(1);

    scenarios! {
        block_magic_remembers_chant_start_independently_of_cast_memory(
            @owned mut p = crate::companion::tests::prepared()?
        ) {
            {
                assign_action(&mut p, 2, ActionKey(7));
                let mut b = p.finish()?;
                b.set_decision_target(FIRST, ActorId(3))?;
            } => [b.decision_target(OWNER, Casting)? => Some(ActorId(4))];
            { b.start(OWNER.request(ActionKey(7), ActorId(3)), &mut Vec::new())?; }
                => [!b.runtime[OWNER].has_cast_spell];
            { b.play(Pause)?; } => [!b.runtime[OWNER].has_cast_spell];
            {
                b.idle_until(30, |_, frame| frame.has_cue(|cue| matches!(cue,
                    Cue::Casting { actor: OWNER, phase: crate::CastPhase::Started, .. }
                )))?;
            } => [b.runtime[OWNER].has_cast_spell];
            { b.clear_cast_memory(OWNER); } => [
                b.runtime[OWNER].has_cast_spell, b.decision_target(OWNER, Casting)? => Some(ActorId(3)),
            ];
        }
    }

    fn battle(enemy_count: usize) -> crate::Battle {
        let mut actors = vec![crate::tests::actor(Party); 2];
        actors[0].control = SemiAuto;
        actors[1].control = Auto;
        actors.extend(
            (1..=enemy_count).map(|i| crate::tests::actor(Enemy).at([100. * i as f32, 0., 0.])),
        );
        let mut prepared = prepare_actors(actors, 42);
        let mut action = crate::tests::action(3);
        crate::tests::attack_mut(&mut action).recovery = 3;
        let key = prepared.resources.actions.insert(action);
        assign_action(&mut prepared, 2, key);
        let mut battle = prepared.finish().unwrap();
        for (actor, target) in [(0, 2), (1, 2), (2, 1)] {
            battle
                .set_decision_target(ActorId(actor), ActorId(target))
                .unwrap();
        }
        battle
    }

    scenarios! {
        nearest_and_spread_prefer_standing_opponents_and_keep_a_fallback(b = battle(2)) {
            {
                b.actors[FIRST].position[0] = 90.;
                b.actors[3].availability = Dead;
                b.enter_knockdown(FIRST, &mut Vec::new());
            } => [b.decision_target(OWNER, Nearest)? => Some(SECOND)];
            {
                sample(&b.target_roster(), OWNER, Spread, [0, 1], Some(1));
                b.enter_knockdown(SECOND, &mut Vec::new());
                b.actors[FIRST].position[0] = 300.;
                sample(&b.target_roster(), OWNER, Spread, [1; 16], Some(0));
                b.actors[SECOND].availability = Dead;
            } => [
                b.decision_target(OWNER, Nearest)? => Some(FIRST),
                b.decision_target(OWNER, Spread)? => Some(FIRST),
            ];
        }
        defeat_retargets_remaining_opponents(b = battle(3)) {
            {
                b.actors[FIRST].control = Manual;
                b.actors[OWNER].availability = Dead;
                for foe in [ActorId(3), ActorId(4)] {
                    b.enter_knockdown(foe, &mut Vec::new());
                }
                b.actors[4].position[0] = 50.;
                b.retarget_after_defeat(OWNER)?;
            } => [b.target(FIRST) => Some(ActorId(3)), b.target(SECOND) => Some(ActorId(3))];
            { b.prepared.actor_setup[3].target_excluded = true; }
                => [b.decision_target(FIRST, Nearest)? => Some(ActorId(4))];
            { b.actors[4].availability = Dead; } => [b.decision_target(FIRST, Nearest)? => None];
        }
        selected_opponent_keeps_committed_actions_and_respects_pause(b = battle(2)) {
            {
                b.start(OWNER.request(ActionKey(0), SECOND), &mut vec![])?;
                b.retarget_selected_opponent()?;
            } => [b.target(OWNER) => Some(SECOND)];
            { b.play(Pause)?; } => [b.target(OWNER) => Some(SECOND)];
            {
                let mut recovered = false;
                b.idle_until(30, |b, frame| {
                    let activity = frame.actors[OWNER].activity;
                    if activity == Activity::Idle { return true; }
                    recovered |= activity == Activity::Recovering;
                    assert_eq!(b.target(OWNER), Some(SECOND));
                    false
                })?;
            } => [recovered];
            { b.idle()?; } => [b.target(OWNER) => Some(FIRST)];
        }
    }
}
