use crate::RecoveryKind::Hp;
use crate::prelude::*;
use crate::{
    ActorSet, Affinity, ContactSource, GuardResult, HitProtection, HitResult, HitRule, HitShape,
    MeleeDefinition,
    damage::{self, ContactMode, HitContext},
    geometry,
    projectile::Projectile as LiveProjectile,
    reaction::ContactReaction,
    state::ActionPass,
};
use crate::{
    MeleeAnchor,
    action::finite,
    conditions::Condition::{Invulnerable, Petrified},
};
use ContactSource::*;
use resonance_content::animation::{Matrix, transform_point};

#[cfg(test)]
#[path = "contact/alone_tests.rs"]
mod alone_tests;
#[cfg(test)]
#[path = "contact/lethal_rescue_tests.rs"]
mod lethal_rescue_tests;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub(crate) struct Contact {
    pub source: ContactSource,
    pub owner: ActorId,
    origin: Origin,
    radius: f32,
    height: f32,
    shape: HitShape,
    rule: HitRule,
    /// Melee eligibility captured when submitted, even if the action is interrupted later.
    struck: ActorSet,
}

/// The source action and hit mode are fixed when the victim accepts the contact.
/// Retaliation and interruption may remove the originating action later in this visit.
#[derive(Clone, Copy)]
struct Impact<'a> {
    attack: &'a Contact,
    actor: ActorId,
    action: ActionId,
    context: HitContext,
    combat: bool,
    party_attack: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum Origin {
    World([f32; 3]),
    /// Resolved from the owner after movement and body separation.
    Melee([f32; 3]),
    Bone(MeleeAnchor),
    FrozenBone([f32; 3], MeleeAnchor),
    BodyCenter,
}

impl Origin {
    fn anchor(self) -> Option<MeleeAnchor> {
        match self {
            Self::Bone(anchor) | Self::FrozenBone(_, anchor) => Some(anchor),
            _ => None,
        }
    }
}

impl ActionPass {
    pub(crate) fn pending_melee(&self, action: ActionId, victim: ActorId) -> bool {
        self.contacts.iter().any(|contact| {
            matches!(contact.source, Melee { action: id, .. } if id == action)
                && !contact.struck.contains(victim)
        })
    }

    pub(crate) fn submit_weapon(
        &mut self,
        owner: ActorId,
        flight: &crate::weapon_flight::Flight,
    ) -> Result<()> {
        let definition = &flight.definition;
        self.push(Contact {
            source: Weapon {
                actor: owner,
                slot: definition.slot,
                action: flight.action,
            },
            owner,
            origin: Origin::World(flight.position),
            radius: definition.radius,
            height: definition.radius,
            shape: HitShape::Box,
            rule: definition.hit,
            struck: ActorSet::default(),
        })
    }

    pub(crate) fn submit_projectile(&mut self, projectile: &LiveProjectile) -> Result<()> {
        let Some(definition) = &projectile.definition.contact else {
            return Ok(());
        };
        if !projectile.frame.contact_active {
            return Ok(());
        }
        for origin in projectile.contact_origins(definition.offset) {
            self.push(Contact {
                source: Projectile(projectile.frame.id),
                owner: projectile.frame.owner,
                origin: Origin::World(origin),
                radius: projectile.radius,
                height: projectile.height,
                shape: definition.shape,
                rule: definition.hit,
                struck: ActorSet::default(),
            })?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn melee(
        &mut self,
        actor: ActorId,
        action: ActionId,
        definition: &MeleeDefinition,
    ) -> Result<()> {
        self.submit_melee(actor, action, definition, ActorSet::default(), None)
    }

    pub(crate) fn submit_melee(
        &mut self,
        actor: ActorId,
        action: ActionId,
        definition: &MeleeDefinition,
        struck: ActorSet,
        frozen: Option<&[Origin]>,
    ) -> Result<()> {
        use crate::MeleeVolume::{Attached, BodyCenter, Fixed};
        let mut submit = |origin| {
            self.push(Contact {
                source: Melee { actor, action },
                owner: actor,
                origin,
                radius: definition.radius,
                height: definition.height,
                shape: definition.shape,
                rule: definition.hit,
                struck,
            })
        };
        if let Some(points) = frozen {
            return points.iter().copied().try_for_each(submit);
        }
        match &definition.attachments {
            Fixed(offset) => submit(Origin::Melee(*offset)),
            BodyCenter => submit(Origin::BodyCenter),
            Attached(anchors) => anchors
                .iter()
                .copied()
                .map(Origin::Bone)
                .try_for_each(submit),
        }
    }

    fn push(&mut self, contact: Contact) -> Result<()> {
        (!contact.rule.capture || contact.origin.anchor().is_some())
            .require("capture requires a melee body attachment")?;
        if let Origin::World(point) | Origin::Melee(point) | Origin::FrozenBone(point, _) =
            contact.origin
        {
            finite(point).require("contact position overflow")?;
        }
        self.contacts.push(contact);
        Ok(())
    }

    pub(crate) fn resolve_contacts(&mut self, battle: &mut Battle) -> Result<()> {
        // Equipment requests take effect after submission. Expand only fresh
        // markers, leaving already sampled hit-stop positions unchanged.
        for index in (0..self.contacts.len()).rev() {
            let contact = &self.contacts[index];
            if let Origin::Bone(anchor) = contact.origin
                && let Some(markers) = battle.models.replacement_markers(contact.owner, anchor)
            {
                let template = *contact;
                let mapped = markers.iter().map(|&anchor| Contact {
                    origin: Origin::Bone(anchor),
                    ..template
                });
                self.contacts.splice(index..=index, mapped);
            }
        }
        // A hand's grouped swing is admitted before this update's catch. Store
        // only eligible origins when the action holds this pose for a hit.
        if !battle.weapon_flights.is_empty() {
            let flights = &battle.weapon_flights;
            self.contacts.retain(|c| {
                let group = c.origin.anchor().and_then(|anchor| anchor.group);
                group.is_none_or(|id| !flights.contains_key(&(c.owner, crate::WeaponSlot(id))))
            });
        }
        for contact in &mut self.contacts {
            if let Melee { actor, action } = contact.source
                && !matches!(contact.origin, Origin::World(_) | Origin::FrozenBone(_, _))
            {
                let position = contact
                    .position_at(battle, battle.runtime[contact.owner].geometry.placement)?;
                contact.origin = match contact.origin {
                    Origin::Bone(anchor) => Origin::FrozenBone(position, anchor),
                    _ => Origin::World(position),
                };
                if let Some(window) = battle.runtime[actor]
                    .sequence_mut(action)
                    .and_then(|sequence| sequence.melee.as_mut())
                {
                    window.origins.push(contact.origin);
                }
            }
        }
        self.resolve_clashes(battle)?;
        // Each victim accepts one contact per update; skipped attacks remain eligible.
        let mut accepted = ActorSet::default();
        for contact in self.contacts.drain(..) {
            if !contact.armed(battle) {
                continue;
            }
            let position = contact.position_at(battle, None)?;
            for actor in battle.actor_ids() {
                if accepted.contains(actor) {
                    continue;
                }
                let placement = battle.runtime[actor].geometry.placement;
                if let Some(point) = contact.hit_point(battle, actor, position, placement)? {
                    contact.apply(battle, actor, position, point)?;
                    accepted.insert(actor);
                    break;
                }
            }
        }
        Ok(())
    }

    /// Clash-capable projectiles cancel opposing projectiles within their radii.
    /// A melee or thrown weapon remains armed.
    /// Resolve every clash before searching for actor hits, without side priority.
    fn resolve_clashes(&self, battle: &mut Battle) -> Result<()> {
        for contact in &self.contacts {
            let Projectile(id) = contact.source else {
                continue;
            };
            let shot = &battle.projectiles[&id];
            if shot.frame.disarmed || !shot.definition.contact.as_ref().is_some_and(|c| c.clashes) {
                continue;
            }
            let origin = contact.position_at(battle, None)?;
            let side = battle.actors[contact.owner].side;
            for other in &self.contacts {
                if battle.actors[other.owner].side == side || !other.armed(battle) {
                    continue;
                }
                let point = other.position_at(battle, None)?;
                let delta = std::array::from_fn(|i| origin[i] - point[i]);
                let overlaps = crate::distance::length(delta) < contact.radius + other.radius;
                if !overlaps {
                    continue;
                }
                let position = std::array::from_fn(|i| (origin[i] + point[i]) * 0.5);
                let projectile = battle.projectiles.get_mut(&id).unwrap();
                let effect = projectile.definition.effects.clash.map(|appearance| {
                    appearance
                        .at(contact.owner, contact.owner, position, 0.)
                        .with_element(projectile.element)
                });
                projectile.clash();
                if let Projectile(other) = other.source {
                    battle.projectiles.get_mut(&other).unwrap().clash();
                }
                battle.cues.push(Cue::ProjectileClashed {
                    projectile: id,
                    other: other.source,
                    position,
                });
                battle.cues.extend(effect.map(Cue::Effect));
                break;
            }
        }
        Ok(())
    }
}

impl Contact {
    fn position_at(&self, battle: &Battle, body_placement: Option<Matrix>) -> Result<[f32; 3]> {
        let point = match self.origin {
            // push already checked world points, including retained melee samples.
            Origin::World(point) | Origin::FrozenBone(point, _) => return Ok(point),
            Origin::Melee(offset) => battle.actors[self.owner].local_point(offset),
            Origin::BodyCenter => {
                let owner = &battle.actors[self.owner];
                if let Some(world) = body_placement {
                    let [x, y, z] = owner.body.center_offset;
                    // The published model placement uses Z-up local coordinates.
                    transform_point(world, [x, -z, y])
                } else {
                    owner.effect_origin()
                }
            }
            Origin::Bone(anchor) => battle.models.require("missing melee playback")?.anchor_at(
                self.owner,
                anchor,
                body_placement,
            )?,
        };
        finite(point).require("contact position overflow")?;
        Ok(point)
    }

    fn armed(&self, battle: &Battle) -> bool {
        match self.source {
            Projectile(id) => !battle.projectiles[&id].frame.disarmed,
            Melee { .. } | Weapon { .. } => true,
        }
    }

    fn hit_point(
        &self,
        battle: &Battle,
        id: ActorId,
        position: [f32; 3],
        placement: Option<Matrix>,
    ) -> Result<Option<[f32; 3]>> {
        let owner = &battle.actors[self.owner];
        let actor = &battle.actors[id];
        if actor.side == owner.side
            || !actor.available()
            || actor.conditions.effective().contains(Invulnerable)
            || !battle.unison_contact_allowed(self.owner, id)
        {
            return Ok(None);
        }
        let can_hit = match self.source {
            Projectile(projectile) => battle.projectiles[&projectile].can_hit(id),
            Melee { .. } => !self.struck.contains(id),
            Weapon { actor, slot, .. } => battle.weapon_flights[&(actor, slot)].can_hit(id),
        };
        if !can_hit {
            return Ok(None);
        }
        for point in battle.hurt_points(id, position[1], placement) {
            if let Some(impact) = geometry::impact_point(
                self.shape,
                [self.radius, self.height],
                position,
                owner.body.scale,
                point,
                actor.body.scale,
                actor.position[1],
            )? {
                return Ok(Some(impact));
            }
        }
        Ok(None)
    }

    fn apply(
        &self,
        battle: &mut Battle,
        actor: ActorId,
        position: [f32; 3],
        impact_position: [f32; 3],
    ) -> Result<()> {
        let source = self.source;
        let attacker = self.owner;
        let rule = self.rule;
        let combat = battle.phase() == crate::BattlePhase::Combat;
        let owner = &battle.actors[attacker];
        let target = &battle.actors[actor];
        let party_attack = owner.side == Side::Party;
        let side = target.side;
        let (action, power, projectile) = match source {
            Projectile(id) => {
                let p = &battle.projectiles[&id];
                (p.action, p.attack_power, Some(p))
            }
            Melee { action, .. } => (action, owner.attack_power, None),
            Weapon { action, slot, .. } => (
                action,
                battle.weapon_flights[&(attacker, slot)].attack_power,
                None,
            ),
        };
        let feedback = projectile.and_then(|projectile| projectile.definition.effects.contact);
        let element = damage::resolve_element(rule.element, owner);
        battle.ledger.party_was_hit |= side == Side::Party;
        // Capture state before damage and condition changes.
        let rescue_conditions = target.conditions.effective();
        let activity = battle.activity(actor);
        let was_casting = matches!(activity, Activity::Casting { .. });
        // Only spell emissions use casting power. A Unison attack can also deal magic damage.
        let power = if rule.kind != damage::DamageKind::Magic {
            power
        } else if projectile.is_some_and(|p| p.from_spell) {
            u16::from(owner.casting_state.power_percent)
        } else {
            100
        };
        let incoming = projectile.map_or(owner.facing_direction, |p| p.velocity);
        let direction = crate::reaction::direction(
            rule.recoil_direction,
            owner.position,
            target.position,
            position,
            incoming,
        );
        let suppressed = battle.suppress_recoil(attacker, actor, rule.recoil.suppression_distance);
        let mut available = [0; 2];
        for actor in battle.actors.iter().filter(|a| a.available()) {
            available[actor.side as usize] += 1;
        }
        let unison_defeat_pending = battle.unison_defeat_pending(actor);
        use ContactMode::*;
        let captured = battle.is_captured(actor);
        let stagger = &target.reaction.stagger;
        let mode = match battle.unison_contact_mode(attacker, action) {
            Ordinary if captured => Captured,
            Ordinary
                if rule.hits_down
                    && activity == Activity::KnockedDown
                    && stagger.window == 0
                    && stagger.get_up_held_by == Some(action)
                    && battle.sequence(&action).is_some() =>
            {
                DeferredGetUp
            }
            Unison { bonus, .. } if captured => Unison { held: true, bonus },
            mode => mode,
        };
        let impact = Impact {
            attack: self,
            actor,
            action,
            context: HitContext {
                element,
                mode,
                activity,
                power,
                incoming,
                available,
                scale: battle.items.damage,
            },
            combat,
            party_attack,
        };
        let result = impact.damage(battle)?;
        impact.react(battle, result, direction, suppressed)?;

        let target = &mut battle.actors[actor];
        let damage = result.is_unblocked_damage();
        let effect = feedback
            .filter(|f| f.on_guard || damage)
            .map(|f| f.appearance)
            .or(rule.effect.filter(|_| rule.effect_on_guard || damage));
        if let Some(effect) = effect {
            let request = effect
                .at(attacker, actor, impact_position, target.heading)
                .with_element(element);
            battle.cues.push(Cue::DeferredEffect(request));
        }
        let repeated = target.reaction.contact_feedback(result.guard);
        // A rescued victim receives the hit before the rescue feedback it triggered.
        let hit_index = battle.cues.len();
        let defeated = battle.actors[actor].hp == 0
            && (!unison_defeat_pending || result.is_damage())
            && (unison_defeat_pending
                || (!battle.restore_event_boss_hp(actor)
                    && !battle.try_lethal_rescue(actor, rescue_conditions)?))
            && !battle.defer_unison_defeat(actor, rule.finisher_grade);
        let (attacker_voice, defender_voice) =
            battle.contact_voices(attacker, actor, result, rule.arte, was_casting, defeated);
        let ordinary_sound = rule.sound.filter(|_| damage || result.blocked());
        let hit = Cue::Hit {
            source,
            owner: attacker,
            actor,
            position: impact_position,
            element,
            contact_sound: feedback.and_then(|f| f.sound).or(ordinary_sound),
            suppress_guard_sound: rule.suppress_guard_sound,
            defender_voice,
            attacker_voice,
            overlimit: battle.actors[actor].overlimit.is_active(),
            stunned: battle.activity(actor) == Activity::Stunned,
            defeated,
            repeated,
            result,
        };
        battle.cues.insert(hit_index, hit);
        if defeated {
            // Only a confirmed defeat earns kill credit and recovery.
            battle.record_technical_smash(actor, rule.arte, rule.finisher_grade);
            battle.enter_contact_death(actor);
            if rule.finisher_grade && side == Side::Enemy {
                battle.ledger.finisher();
            }
            if party_attack {
                battle.ledger.kill(attacker);
                // The pre-contact count includes the victim. Two enemies must survive.
                if available[Side::Enemy as usize] >= 3
                    && battle.runtime[attacker].contact_voices.enemy_defeated()
                {
                    battle
                        .cues
                        .push(Cue::EnemyDefeatedReaction { actor: attacker });
                }
            }
            if battle.actors[attacker].available() {
                battle.recover_after_kill(attacker);
            }
            battle.retarget_after_defeat(actor)?;
        }
        battle.record_enemy_contact(attacker, result, battle.actors[actor].hp == 0);
        if result.is_damage() {
            battle.contact_overlimit(actor, damage);
        }

        impact.record_contact(battle, result);
        Ok(())
    }
}

impl Impact<'_> {
    fn participants(self, actors: &mut [Actor]) -> [&mut Actor; 2] {
        let pair = [self.attack.owner.index(), self.actor.index()];
        actors
            .get_disjoint_mut(pair)
            .expect("opposing contact actors")
    }

    fn damage(self, battle: &mut Battle) -> Result<HitResult> {
        let actor = self.actor;
        let rule = self.attack.rule;
        let attacker = self.attack.owner;
        let [owner, target] = self.participants(&mut battle.actors);
        #[cfg(feature = "test-support")]
        if let Some(observations) = &mut battle.contact_observations {
            observations.push(crate::contact_observation::ContactObservation {
                source: self.attack.source,
                owner_id: self.attack.owner,
                target_id: actor,
                owner: owner.clone(),
                target: target.clone(),
                activity: self.context.activity,
                rule,
                attack_power: self.context.power,
                all_divide: self.context.scale.divide,
                ordinary_mode: self.context.mode == ContactMode::Ordinary,
            });
        }
        #[cfg(any(test, feature = "test-support"))]
        let mut input_error = None;
        let (mut result, condition_label) =
            self.context.resolve(rule, owner, target, &mut |_draw| {
                #[cfg(any(test, feature = "test-support"))]
                if let Some(inputs) = &mut battle.random_inputs
                    && inputs.owns_action(self.action)
                {
                    let key = || self.draw_key(battle.ledger.elapsed_ticks, "damage");
                    let observed = inputs.damage(_draw, key, rule.condition);
                    match observed {
                        Ok(Some(value)) => return value,
                        Ok(None) => {}
                        Err(error) => {
                            input_error = Some(error);
                            return 0;
                        }
                    }
                }
                battle.random.next_u16()
            });
        #[cfg(any(test, feature = "test-support"))]
        if let Some(error) = input_error {
            return Err(error);
        }
        if battle.instant_kill && target.side == Side::Enemy && result.hp_change < 0 {
            result.hp_change -= target.hp;
            result.amount = result.amount.max(-result.hp_change);
            target.hp = 0;
            result.clear_protection(target, false);
        }
        if let crate::Power::AdjustAfterContact(adjustment) = rule.power {
            owner.attack_power = u16::try_from(
                (i32::from(owner.attack_power) + i32::from(adjustment))
                    .max(i32::from(damage::MIN_ATTACK_POWER)),
            )
            .context("contact power adjustment exceeds the actor power range")?;
        }
        battle
            .cues
            .extend(condition_label.map(|kind| target.condition_label(actor, kind)));
        let nullified = result.nullified();
        let party_attack = self.party_attack;
        if self.combat {
            let ledger = &mut battle.ledger;
            if result.is_damage() {
                // Absorption, avoidance, immunity and post-combat contacts retain previous values.
                battle.runtime[actor]
                    .recovery
                    .record_hit(result.amount.max(0));
                ledger.damage_outside_unison |=
                    party_attack && !matches!(self.context.mode, ContactMode::Unison { .. });
            }
            if target.side == Side::Enemy && result.protection != HitProtection::Avoided {
                if result.affinity == Affinity::Weak {
                    target.weakness_known = true;
                    ledger.achievements[actor].discovered_weakness = true;
                } else if nullified || result.affinity == Affinity::Resistant {
                    target.resistance_known = true;
                    ledger.achievements[actor].discovered_resistance = true;
                }
            }
            if result.guard == GuardResult::Broken {
                let count = &mut ledger.achievements[actor].guard_breaks;
                *count = count.saturating_add(1);
            }
            if party_attack && nullified {
                let count = &mut ledger.achievements[attacker].nullified_contacts;
                *count = count.saturating_add(1);
            }
        }
        Ok(result)
    }

    fn react(
        self,
        battle: &mut Battle,
        result: HitResult,
        direction: [f32; 3],
        suppressed: bool,
    ) -> Result<()> {
        let rule = self.attack.rule;
        let attacker = self.attack.owner;
        let actor = self.actor;
        let party_attack = self.party_attack;
        let petrifying = battle.actors[actor].conditions.base().contains(Petrified);
        battle.contact_retaliation(attacker, actor, result)?;
        let captured = battle.is_captured(actor);
        let [owner, target] = self.participants(&mut battle.actors);
        if rule.hp_drain && result.effective() {
            battle
                .cues
                .push(owner.recover_flat(attacker, Hp, result.amount, true));
        }
        if !rule.arte && result.is_unblocked_damage() && !result.reaction_suppressed {
            owner.tp = owner.tp.saturating_add(1).min(owner.equipment.max_tp);
        }
        let previous_combo = target.reaction.combo_hits;
        let held_motion = captured.then_some((target.movement, target.reaction.recoil));
        let mut reaction = if petrifying {
            None
        } else {
            crate::reaction::respond(
                owner,
                target,
                rule,
                result,
                direction,
                suppressed,
                self.context.mode,
            )
        };
        if let Some((movement, recoil)) = held_motion {
            if !result.suppresses_reaction() && target.time_stop == 0 {
                battle.runtime[actor]
                    .capture
                    .retain_recoil(target.reaction.recoil.kind);
            }
            // Contacts retain their authored release reaction without changing the
            // held pose or integrating an impulse before the capture ends.
            target.movement = movement;
            target.reaction.recoil = recoil;
            reaction = None;
        }
        let combo_hits = target.reaction.combo_hits;
        let side = target.side;
        let ledger = &mut battle.ledger;
        if party_attack && combo_hits > i32::from(ledger.maximum_combo) {
            ledger.maximum_combo = combo_hits.min(i32::from(u16::MAX)) as u16;
        }
        if combo_hits != previous_combo {
            if self.combat && combo_hits > 1 {
                battle.cues.push(Cue::Combo {
                    actor,
                    hits: combo_hits,
                    damage: target.reaction.combo_damage,
                });
            }
            ledger.achievements[actor].attacked_or_hit = true;
            ledger.combo_contact(&battle.actors, side, combo_hits);
        }
        // Guarded and absorbed hits also enable automatic chains. For forms,
        // a projectile from a previous arte cannot confirm the current one.
        let sequence = battle.runtime[attacker].sequence_mut(self.action);
        let current_contact = sequence.is_some();
        if let Some(sequence) = sequence {
            sequence.contact_made = true;
            sequence.hit_target |= combo_hits > previous_combo && sequence.target == actor;
        }
        if current_contact || !battle.prepared.actor_setup[attacker].battle_form {
            battle.confirm_actor_contact(attacker);
        }
        battle.unison_opener_contact(
            attacker,
            self.action,
            actor,
            battle.actors[actor].hp == 0
                || (result.is_unblocked_damage() && !result.suppresses_reaction()),
        );
        if petrifying {
            battle.enter_petrified(actor);
            battle.retarget_after_defeat(actor)?;
        } else if let Some(reaction) = reaction {
            match reaction {
                ContactReaction::Guard => battle.interrupt_actor(actor),
                ContactReaction::Hurt {
                    remaining,
                    alternate,
                } => {
                    battle.hurt_with_pose(actor, remaining, alternate);
                    if rule.capture
                        && result.guard == GuardResult::None
                        && let Some(anchor) = self.attack.origin.anchor()
                    {
                        battle.capture_contact(attacker, actor, self.action, anchor)?;
                    }
                }
            }
        }
        // An authored forced reaction also overrides protection from newly applied stone.
        let forced_reaction = rule.force_reaction && result.reaction_forced;
        if result.unprotected() && (!petrifying || forced_reaction) {
            battle.cues.push(Cue::ClearWeaponTrails { actor });
        }
        // Unblocked party damage gains Unison, including armored and lethal hits.
        if result.is_unblocked_damage() && party_attack {
            battle.add_unison_gauge(16);
        }
        battle.pause_overlimit_contact(actor, rule.overlimit_pause);
        // A petrified actor retains its pose.
        if !petrifying {
            self.apply_status(battle, result)?;
        }
        Ok(())
    }

    fn record_contact(self, battle: &mut Battle, result: HitResult) {
        let actor = self.actor;
        let hp = battle.actors[actor].hp;
        // A capture that cannot acquire an already held victim cancels its
        // effective result; ordinary hits do not require a capture link.
        let capture_failed = self.attack.rule.capture
            && hp > 0
            && battle.is_captured(actor)
            && battle.held_victim(self.attack.owner).is_none();
        // Only an effective hit can supply a steal victim or release an effective-hit
        // wait. Guarded, absorbed and protected contacts latch ordinary chaining.
        if let Some(sequence) = battle.runtime[self.attack.owner].sequence_mut(self.action) {
            if hp == 0 || result.effective() {
                sequence.struck = (!capture_failed).then_some((actor, result.amount.max(0)));
            }
            if matches!(self.attack.source, Melee { .. }) {
                sequence.contact_target = Some(actor);
                if let Some(window) = &mut sequence.melee {
                    window.struck.insert(actor);
                }
            }
        }
        match self.attack.source {
            Projectile(id) => battle
                .projectiles
                .get_mut(&id)
                .unwrap()
                .hit(actor, result.guard != GuardResult::None),
            Weapon {
                actor: owner, slot, ..
            } => battle
                .weapon_flights
                .get_mut(&(owner, slot))
                .unwrap()
                .hit(actor),
            Melee { .. } => {}
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    fn draw_key(self, clock: u32, draw: &str) -> Result<crate::random_inputs::Key> {
        self.attack
            .source
            .draw_key(clock, self.attack.owner, self.actor, |_| self.action)
            .with_context(|| format!("{draw} input requested by a detached weapon contact"))
    }

    fn apply_status(self, battle: &mut Battle, result: HitResult) -> Result<()> {
        let actor = self.actor;
        if battle.is_captured(actor) {
            return Ok(());
        }
        let target = &mut battle.actors[actor];
        if target.conditions.sleeping() {
            battle.enter_sleep(actor);
        } else if !result.reaction_suppressed && crate::knockdown::threshold_reached(target) {
            if target.reaction.profile.can_knock_down {
                target.reaction.stagger.received = 0;
                battle.enter_knockdown(actor);
            }
        } else {
            let stunned = crate::stun::roll(
                &battle.actors[self.attack.owner],
                &battle.actors[actor],
                self.attack.rule.stun_chance,
                result,
                |_chance| {
                    #[cfg(any(test, feature = "test-support"))]
                    if let Some(inputs) = &mut battle.random_inputs
                        && inputs.owns_action(self.action)
                    {
                        return inputs
                            .stun(self.draw_key(battle.ledger.elapsed_ticks, "stun")?, _chance);
                    }
                    Ok(battle.random.next_u16())
                },
            )?;
            if stunned {
                battle.enter_stun(actor);
            }
        }
        Ok(())
    }
}

#[cfg(any(test, feature = "test-support"))]
impl ContactSource {
    /// Damage, stun and seal recordings identify the same contact. Projectile
    /// releases can outlive the parent action, so use the emission's action.
    pub(crate) fn draw_key(
        self,
        clock: u32,
        owner: ActorId,
        target: ActorId,
        emitted: impl FnOnce(crate::ProjectileId) -> ActionId,
    ) -> Option<crate::random_inputs::Key> {
        use crate::random_inputs::{Contact, Key};
        let (action, contact) = match self {
            Melee { action, .. } => (action, Contact::Attached),
            Projectile(id) => (emitted(id), Contact::Projectile(id.0)),
            Weapon { .. } => return None,
        };
        Some(Key {
            clock,
            owner,
            target,
            action: action.0,
            contact,
        })
    }
}
