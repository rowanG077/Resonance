//! Normal and technique links on the outgoing action's timeline.
use super::*;
use BufferedAction::{Normal, Technique};

impl NormalContinuation {
    pub(crate) fn permits(self, next: NormalAttack) -> bool {
        self.directions & (1 << next as u8) != 0
    }
}

impl Actor {
    pub(crate) fn reduce_chain_power(&mut self) {
        self.attack_power = self
            .attack_power
            .saturating_sub(crate::damage::CHAIN_POWER_REDUCTION)
            .max(crate::damage::MIN_ATTACK_POWER);
    }
}

impl Battle {
    pub(crate) fn initialize_normal(&mut self, sequence: &mut Sequence) {
        let id = sequence.actor;
        let (Some(controls), Some(attack)) = (
            &self.prepared.actor_setup[id].control,
            sequence.definition.normal,
        ) else {
            return;
        };
        let actor = &mut self.actors[id];
        let state = &mut self.runtime[id];
        let control = state.control.as_mut().unwrap();
        let direction = actor.movement.target_direction;
        if !actor.movement.turning_disabled
            && !actor.airborne()
            && state.target == control.attack_target
            && (actor.control != Manual || distance::dot(actor.facing_direction, direction) >= 0.)
        {
            actor.move_and_face(direction);
            face(actor, direction, controls.turn_step());
        }
        sequence.normal = Some(NormalState::Attack(attack));
        actor.movement.airborne_action = attack.airborne();
        control.run_ticks = 0;
        state.combo.normal_kinds |= 1 << attack as u8;
    }

    pub(crate) fn start_control_normal(
        &mut self,
        actor: ActorId,
        selection: NormalAttack,
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        let action = self.controls_for(actor).normals[selection as usize].action;
        let target = self.runtime[actor].target;
        self.start_actor_command(actor.request(action, target), cues)
    }

    /// Check the common slot and posture rules before selecting the next
    /// direction. Auto and player input consult combo history at different times.
    pub(crate) fn normal_chain(
        &self,
        actor: ActorId,
        normal: NormalState,
    ) -> Option<NormalContinuation> {
        let equipment = &self.actors[actor].equipment;
        let traits = equipment.combo_traits;
        let links = self.runtime[actor].combo.normal_links;
        if links >= equipment.normal_combo_limit.saturating_sub(1)
            || normal.airborne() && !traits.sky_combo
        {
            return None;
        }
        Some(normal.continuations(self.controls_for(actor), traits.jump_combo))
    }

    pub(crate) fn sample_action_combo(&mut self, s: &Sequence) {
        let id = s.actor;
        let actor = &self.actors[id];
        if !matches!(actor.control, Manual | SemiAuto) || !s.accepts_combo_input() {
            return;
        }
        let Some(control) = self.controller(id) else {
            return;
        };
        let input = control.combo_input;
        let combo = self.runtime[id].combo;
        // The outgoing attack commits the link. Discard attack and arte
        // edges on the actual first update of the successor's pose.
        if combo.normal_links != 0
            && matches!(s.normal, Some(NormalState::Attack(_)))
            && s.age == 0
            && actor.hit_stop == 0
        {
            return;
        }
        let pending = if let Some(arte) = input.assigned_arte {
            self.assigned_action(id, arte).map(Technique)
        } else if input.attack.pressed
            && combo.history.is_empty()
            && let Some(next) = s.normal.and_then(|n| self.normal_chain(id, n))
        {
            let aerial = actor.airborne() || next.buffer_aerial_input;
            let direction = NormalAttack::from_input(input.stick, aerial);
            next.permits(direction)
                .then_some(direction)
                .or(next.fallback)
                .map(Normal)
        } else {
            None
        };
        if pending.is_some() {
            self.runtime[id].combo.buffered = pending;
        }
    }

    fn ready_combo_window(&self, s: &Sequence) -> Option<ComboWindow> {
        let i = s.actor.index();
        let actor = &self.actors[i];
        if self.escape_ending_phase()
            || actor.control == Enemy
            || s.at_admission(self.update)
            || actor.control_ex_state.counter_active && !actor.equipment.combo_traits.counter_combo
        {
            return None;
        }
        let age = s.age;
        let window = if actor.control == Auto {
            s.combo?
        } else {
            let window = s.player_combo_window()?;
            // A missed first link holds input until the second opens.
            if window
                .retry_at
                .is_some_and(|retry| window.opens_at < age && age < retry)
            {
                return None;
            }
            // Only the request and completion updates can link across a pose blend.
            let between = |b: &std::ops::Range<u32>| b.start > 0 && b.start < age && age < b.end;
            if matches!(s.normal, Some(NormalState::Attack(_)))
                && matches!(self.runtime[i].combo.buffered, Some(Normal(_)))
                && s.pose_blend.as_ref().is_some_and(between)
            {
                return None;
            }
            window
        };
        (age >= window.opens_at).then_some(window)
    }

    /// Auto makes the equivalent choice through its offensive combo policy.
    pub(crate) fn overlimit_finisher(&self, actor: ActorId) -> Option<ActionKey> {
        self.follow_up_if(actor, |_| true)
    }

    pub(crate) fn follow_up_if(
        &self,
        actor: ActorId,
        eligible: impl Fn(ActionKey) -> bool,
    ) -> Option<ActionKey> {
        let owner = &self.actors[actor];
        if !owner.overlimit.is_active()
            || !self.runtime[actor].combo.confirmed_contact
            || self.martial_finisher_blocked()
        {
            return None;
        }
        let current = self.combo_technique(actor)?.catalogue;
        let held = owner.control == Auto
            || self
                .controller(actor)
                .is_some_and(|c| c.combo_input.attack.held);
        for rule in &self.prepared.actor_setup[actor].martial_finishers {
            if let crate::MartialTrigger::FollowUp { after, hold_attack } = &rule.trigger
                && (!hold_attack || held)
                && after.contains(&current)
                && eligible(rule.output)
                && self.linked_finisher_ready(actor, rule.output, owner.airborne())
                && self.chain_technique_available(actor, rule.output, None)
            {
                return Some(rule.output);
            }
        }
        None
    }

    /// Auto visits only the opening and retry checkpoints. Landing has
    /// its own clock, while ordinary recovery holds the final attack age.
    /// Explicit Tech commands can use any remaining frame of the window.
    fn visit_companion_combo(&mut self, s: &Sequence, window: ComboWindow) -> Result<bool> {
        let id = s.actor;
        let age = s.age;
        let checkpoint = if s.normal == Some(NormalState::Landing) {
            age == window.opens_at
        } else {
            s.running() && (age == window.opens_at.max(1) || window.retry_at == Some(age))
        };
        if !checkpoint && self.pending_technique(id).is_none()
            || self.prepared.actor_setup[id].companion.is_none()
            || age > window.ends_at
        {
            return Ok(false);
        }
        let contact = self.runtime[id].combo.confirmed_contact;
        if !contact
            && !self
                .combo_technique(id)
                .is_some_and(|row| row.capabilities.chains_without_contact)
        {
            return Ok(false);
        }
        self.advance_ai_combo(id, s.normal)
    }

    pub(crate) fn chain_normal(
        &mut self,
        id: ActionId,
        s: &Sequence,
        height: f32,
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        let Some(window) = self.ready_combo_window(s) else {
            return Ok(false);
        };
        let actor = s.actor;
        let auto = self.actors[actor].control == Auto;
        let height_allows =
            |battle: &Battle, action| battle.player_arte_height_allows(actor, action, height);
        if auto {
            if !self.visit_companion_combo(s, window)? {
                return Ok(false);
            }
        } else if let Some(action) = self.follow_up_if(actor, |a| height_allows(self, a)) {
            self.runtime[actor].combo.buffered = Some(Technique(action));
        }
        match self.runtime[actor].combo.buffered.take() {
            None => return Ok(false),
            Some(Normal(next)) => {
                if !self.runtime[actor].combo.history.is_empty() {
                    return Ok(false);
                }
                if !self.start_control_normal(actor, next, cues)? {
                    return Ok(false);
                }
                let owner = &mut self.actors[actor];
                owner.reduce_chain_power();
                if owner.equipment.combo_traits.combo_force {
                    owner.attack_power = owner.attack_power.saturating_add(5);
                }
                // Only aerial-to-aerial transitions supply another lift.
                if next.airborne() && s.normal.is_some_and(NormalState::airborne) {
                    owner.movement.vertical = AERIAL_COMBO_LIFT;
                }
            }
            Some(Technique(action)) => {
                let selection =
                    (!auto && self.prepared.actor_setup[actor].battle_form).then(|| {
                        self.attack_finisher_at(actor, action, height)
                            .unwrap_or(action)
                    });
                let chain = (auto || height_allows(self, action))
                    && self.chain_technique_available(actor, action, selection);
                if self.can_use_aerial_spell(actor, action, height)
                    && !(chain && selection.is_some_and(|a| a != action))
                {
                    self.try_aerial_spell_selection(actor, action, height, Some(id), cues)?;
                    return Ok(false);
                }
                if !chain || !self.link_technique(actor, action, selection, cues)? {
                    return Ok(false);
                }
            }
        }
        let owner = &mut self.actors[actor];
        if owner.equipment.combo_traits.flash {
            owner.reaction.protection.armor(10);
        }
        cues.push(Cue::Completed { action: id });
        Ok(true)
    }

    fn link_technique(
        &mut self,
        actor: ActorId,
        action: ActionKey,
        selection: Option<ActionKey>,
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        let target = self
            .queued_technique(actor)
            .filter(|pending| pending.action == action)
            .and_then(|pending| pending.target);
        if target.is_some_and(|id| !self.technique_target_eligible(actor, action, id)) {
            self.clear_technique_command(actor);
            return Ok(false);
        }
        // Starting the successor clears the outgoing contact flag.
        let connected = self.runtime[actor].combo.confirmed_contact;
        let target = target.unwrap_or(self.runtime[actor].target);
        let request = actor.request(action, target);
        if !self.start_actor_command_with_selection(request, selection, cues)? {
            return Ok(false);
        }
        // A hidden finisher has its own admission flash and ring.
        let combo = self.runtime[actor].combo;
        let finisher = |&key: &ActionKey| {
            self.used_finishers.contains(&(actor, key)) || self.is_form_finisher(actor, key)
        };
        let action = combo.last.filter(finisher).unwrap_or(action);
        cues.push(Cue::TechniqueLinked { actor, action });
        // Connected chains skip Finisher and count both aerials as one kind.
        let ground = combo.normal_kinds & ((1 << NormalAttack::Finisher as u8) - 1);
        let aerial = combo.normal_kinds >> NormalAttack::AerialSlash as u8 != 0;
        let count = ground.count_ones() as u8 + u8::from(aerial);
        if connected && count != 0 {
            let milestone = crate::TitleMilestone::NormalChain(count);
            self.ledger.achievements[actor].qualify(milestone, self.actors[actor].control);
        }
        Ok(true)
    }
    pub(crate) fn chain_technique_available(
        &self,
        actor: ActorId,
        action: ActionKey,
        selection: Option<ActionKey>,
    ) -> bool {
        self.chain_count_available(actor, self.runtime[actor].combo.normal_links)
            && self.chain_descriptor_available(actor, action, self.random, selection)
    }

    pub(crate) fn confirm_actor_contact(&mut self, owner: ActorId) {
        self.runtime[owner].combo.confirmed_contact = true;
    }

    pub(crate) fn queue_companion_chain(
        &mut self,
        actor: ActorId,
        action: ActionKey,
    ) -> Result<bool> {
        ensure!(
            self.prepared.actor_setup[actor].companion.is_some(),
            "chain needs a companion policy"
        );
        // Prepared Tech commands are disjoint from normal bindings. A live
        // order bypasses the policy toggle, never the family's link rules.
        if self.pending_technique(actor) != Some(action) && !self.technique_enabled(actor, action)
            || !self.chain_technique_available(actor, action, None)
            || self.action_admission(actor, action, false, None).is_err()
        {
            return Ok(false);
        }
        self.runtime[actor].combo.buffered = Some(Technique(action));
        Ok(true)
    }

    pub(crate) fn brake_control(&mut self, index: usize) -> Option<(ActionId, u32)> {
        let (&id, sequence) = self.runtime[index].action_mut()?;
        let NormalState::Attack(normal) = sequence.normal? else {
            return None;
        };
        let actor = &mut self.actors[index];
        if actor.airborne() {
            actor.movement.airborne_action |= actor.movement.vertical > 0.;
            return None;
        }
        // A jump can reach the floor on the selection update. Its first
        // swing still owns a pose before the next movement visit lands it.
        if !actor.movement.airborne_action && !normal.airborne() {
            return None;
        }
        if sequence.running() {
            sequence.cancel_attack_events();
        }
        let crate::ActionExecution::Attack(attack) = &sequence.definition.execution else {
            unreachable!("normal attacks use an attack execution")
        };
        // The landing clock includes its final chain visit, then authored recovery.
        let remaining = NORMAL_LANDING_TICKS + 1 + u32::from(attack.recovery);
        let owner = ActorId(index as u8);
        if let Some(motions) = self.controls_for(owner).motions {
            let pose = crate::Pose {
                rate: 0.4,
                blend: 6,
                restart: false,
                ..Default::default()
            };
            self.request_pose(owner, Some(motions.landing), pose);
        }
        Some((id, remaining))
    }

    /// Returns true if the outgoing attack started its successor on the landing update.
    pub(crate) fn land_normal(
        &mut self,
        id: ActionId,
        sequence: &mut Sequence,
        height: f32,
        cues: &mut Vec<Cue>,
    ) -> Result<bool> {
        let index = sequence.actor.index();
        if matches!(self.actors[index].control, Manual | SemiAuto) {
            let buffered = self.runtime[index].combo.buffered;
            match buffered {
                // Landing interrupts the swing after it consumes a combo slot.
                Some(Normal(_)) if self.ready_combo_window(sequence).is_some() => {
                    self.runtime[index].combo.normal_links += 1;
                }
                // Visit the technique at its airborne height. If its chain has
                // yet to open, the buffer carries into the landing window.
                Some(Technique(_)) if self.chain_normal(id, sequence, height, cues)? => {
                    return Ok(true);
                }
                _ => {}
            }
        }
        sequence.normal = Some(NormalState::Landing);
        let ends_at = sequence.age + NORMAL_LANDING_TICKS;
        sequence.combo = Some(ComboWindow {
            opens_at: sequence.age,
            retry_at: None,
            ends_at,
            // Landing plays the final part of the move after the floor pose blends.
            closed_input_ticks: sequence.combo.map_or(0, |window| window.closed_input_ticks),
        });
        let combo = &mut self.runtime[index].combo;
        if matches!(combo.buffered, Some(Normal(_))) {
            combo.buffered = None;
        }
        Ok(false)
    }
}
