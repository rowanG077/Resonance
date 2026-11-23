use crate::{
    ActionId, ActorId, Affinity, Battle, ContactSource, Cue, GuardResult, HitProtection, HitResult,
    HitRule, HitShape, MeleeDefinition, Side, damage, damage::ContactMode, geometry,
    projectile::Projectile, reaction::ContactReaction,
};
use anyhow::{Context, Result, ensure};

#[cfg(test)]
#[path = "contact/alone_tests.rs"]
mod alone_tests;
#[cfg(test)]
#[path = "contact/lethal_rescue_tests.rs"]
mod lethal_rescue_tests;
#[cfg(test)]
mod tests;

#[derive(Clone)]
pub(crate) struct Contact {
    pub source: ContactSource,
    pub owner: ActorId,
    origin: Origin,
    radius: f32,
    height: f32,
    shape: HitShape,
    rule: HitRule,
    clashes: bool,
    /// Melee eligibility captured when submitted, even if the action is interrupted later.
    struck: Vec<ActorId>,
}

/// The source action and hit mode are fixed when the victim accepts the contact.
/// Retaliation and interruption may remove the originating action later in this visit.
#[derive(Clone, Copy)]
struct Impact<'a> {
    attack: &'a Contact,
    actor: ActorId,
    action: ActionId,
    mode: ContactMode,
    combat: bool,
    activity: crate::Activity,
    party_attack: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum Origin {
    World([f32; 3]),
    /// Resolved from the owner after movement and body separation.
    Melee([f32; 3]),
    Bone(crate::MeleeAnchor),
    FrozenBone([f32; 3], crate::MeleeAnchor),
    BodyCenter,
}

impl Origin {
    fn anchor(self) -> Option<crate::MeleeAnchor> {
        match self {
            Self::Bone(anchor) | Self::FrozenBone(_, anchor) => Some(anchor),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(crate) struct Contacts(pub Vec<Contact>);

impl Contacts {
    pub(crate) fn pending_melee(&self, action: ActionId, victim: ActorId) -> bool {
        self.0.iter().any(|contact| {
            matches!(contact.source, ContactSource::Melee { action: id, .. } if id == action)
                && !contact.struck.contains(&victim)
        })
    }

    pub fn weapon(&mut self, owner: ActorId, flight: &crate::weapon_flight::Flight) -> Result<()> {
        let definition = &flight.definition;
        self.push(Contact {
            source: ContactSource::Weapon {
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
            clashes: false,
            struck: Vec::new(),
        })
    }

    pub fn submit(&mut self, projectile: &Projectile) -> Result<()> {
        let Some(definition) = &projectile.definition.contact else {
            return Ok(());
        };
        if !projectile.frame.contact_active {
            return Ok(());
        }
        for origin in projectile.contact_origins(definition.offset) {
            self.push(Contact {
                source: ContactSource::Projectile(projectile.frame.id),
                owner: projectile.frame.owner,
                origin: Origin::World(origin),
                radius: projectile.radius,
                height: projectile.height,
                shape: definition.shape,
                rule: definition.hit,
                clashes: definition.clashes,
                struck: Vec::new(),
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
        struck: &[ActorId],
    ) -> Result<()> {
        self.melee_at(actor, action, definition, struck, None)
    }

    pub(crate) fn melee_at(
        &mut self,
        actor: ActorId,
        action: ActionId,
        definition: &MeleeDefinition,
        struck: &[ActorId],
        frozen: Option<&[Origin]>,
    ) -> Result<()> {
        use crate::MeleeVolume::{Attached, BodyCenter, Fixed};
        let (shape, radius, height) = match definition.volume {
            Fixed {
                radius,
                half_height,
                ..
            } => (HitShape::Cylinder, radius, half_height),
            BodyCenter {
                shape,
                radius,
                half_height,
            }
            | Attached {
                shape,
                radius,
                half_height,
                ..
            } => (shape, radius, half_height),
        };
        let mut submit = |origin| {
            self.push(Contact {
                source: ContactSource::Melee { actor, action },
                owner: actor,
                origin,
                radius,
                height,
                shape,
                rule: definition.hit,
                clashes: false,
                struck: struck.to_vec(),
            })
        };
        if let Some(points) = frozen {
            return points.iter().copied().try_for_each(submit);
        }
        match &definition.volume {
            Fixed { offset, .. } => submit(Origin::Melee(*offset)),
            BodyCenter { .. } => submit(Origin::BodyCenter),
            Attached { anchors, .. } => anchors
                .iter()
                .copied()
                .map(Origin::Bone)
                .try_for_each(submit),
        }
    }

    fn push(&mut self, contact: Contact) -> Result<()> {
        ensure!(
            !contact.rule.reaction.capture || contact.origin.anchor().is_some(),
            "capture requires a melee body attachment"
        );
        if let Origin::World(point) | Origin::Melee(point) | Origin::FrozenBone(point, _) =
            contact.origin
        {
            ensure!(
                point.iter().all(|v| v.is_finite()),
                "contact position overflow"
            );
        }
        self.0.push(contact);
        Ok(())
    }

    pub fn resolve(
        &mut self,
        battle: &mut crate::Battle,
        cues: &mut Vec<Cue>,
        placements: &[Option<resonance_content::animation::Matrix>],
    ) -> Result<()> {
        // Equipment requests take effect after submission. Expand only fresh
        // markers, leaving already sampled hit-stop positions unchanged.
        if let Some(models) = &battle.models {
            for index in (0..self.0.len()).rev() {
                let contact = &self.0[index];
                if let Origin::Bone(anchor) = contact.origin
                    && let Some(markers) = models.replacement_markers(contact.owner, anchor)
                {
                    let template = contact.clone();
                    self.0.splice(
                        index..=index,
                        markers.iter().map(|&marker| Contact {
                            origin: Origin::Bone(marker),
                            ..template.clone()
                        }),
                    );
                }
            }
        }
        // A hand's grouped swing is admitted before this update's catch. Store
        // only eligible origins when the action holds this pose for a hit.
        if !battle.weapon_flights.is_empty() {
            let flights = &battle.weapon_flights;
            self.0.retain(|c| {
                let group = c.origin.anchor().and_then(|anchor| anchor.group);
                group.is_none_or(|id| !flights.contains_key(&(c.owner, crate::WeaponSlot(id))))
            });
        }
        for contact in &mut self.0 {
            if let ContactSource::Melee { actor, action } = contact.source
                && !matches!(contact.origin, Origin::World(_) | Origin::FrozenBone(_, _))
            {
                let position = contact.position_at(
                    battle,
                    placements.get(contact.owner.index()).copied().flatten(),
                )?;
                contact.origin = match contact.origin {
                    Origin::Bone(anchor) => Origin::FrozenBone(position, anchor),
                    _ => Origin::World(position),
                };
                if let Some((id, sequence)) = battle.runtime[actor.index()].action_mut()
                    && *id == action
                    && let Some(window) = &mut sequence.melee
                {
                    window.origins.push(contact.origin);
                }
            }
        }
        self.resolve_clashes(battle, cues)?;
        // Each victim accepts one contact per update; skipped attacks remain eligible.
        let mut accepted = crate::ActorSet::default();
        for contact in self.0.drain(..) {
            for actor in 0..battle.actors.len() {
                if accepted.contains(ActorId(actor as u8)) {
                    continue;
                }
                let Some(point) =
                    contact.hit_point(battle, actor, placements.get(actor).copied().flatten())?
                else {
                    continue;
                };
                contact.apply(battle, actor, point, cues)?;
                accepted.insert(ActorId(actor as u8));
                break;
            }
        }
        Ok(())
    }

    /// Clash-capable projectiles cancel opposing projectiles within their radii.
    /// A melee or thrown weapon remains armed.
    /// Resolve every clash before searching for actor hits, without side priority.
    fn resolve_clashes(&self, battle: &mut crate::Battle, cues: &mut Vec<Cue>) -> Result<()> {
        for contact in &self.0 {
            let ContactSource::Projectile(id) = contact.source else {
                continue;
            };
            if !contact.clashes || !contact.armed(battle) {
                continue;
            }
            let origin = contact.position(battle)?;
            let side = battle.actors[contact.owner.index()].side;
            for other in &self.0 {
                let point = other.position(battle)?;
                if battle.actors[other.owner.index()].side == side || !other.armed(battle) {
                    continue;
                }
                let delta = std::array::from_fn(|i| origin[i] - point[i]);
                let overlaps = crate::distance::length(delta) < contact.radius + other.radius;
                if !overlaps {
                    continue;
                }
                let position = std::array::from_fn(|i| (origin[i] + point[i]) * 0.5);
                let projectile = battle.projectiles.get_mut(&id).unwrap();
                let effect = projectile.definition.effects.clash;
                projectile.clash();
                if let ContactSource::Projectile(other) = other.source {
                    battle.projectiles.get_mut(&other).unwrap().clash();
                }
                cues.push(Cue::ProjectileClashed {
                    projectile: id,
                    other: other.source,
                    position,
                });
                let Some(effect) = effect else { break };
                cues.push(Cue::Effect(crate::EffectRequest {
                    owner: contact.owner,
                    target: contact.owner,
                    appearance: effect,
                    origin: position,
                    heading: 0.,
                    follow: None,
                    scale: 1.,
                    tint: Default::default(),
                }));
                break;
            }
        }
        Ok(())
    }
}

impl Contact {
    fn position(&self, battle: &crate::Battle) -> Result<[f32; 3]> {
        self.position_at(battle, None)
    }

    fn position_at(
        &self,
        battle: &crate::Battle,
        body_placement: Option<resonance_content::animation::Matrix>,
    ) -> Result<[f32; 3]> {
        let point = match self.origin {
            Origin::World(point) | Origin::FrozenBone(point, _) => point,
            Origin::Melee(offset) => battle.actors[self.owner.index()].local_point(offset),
            Origin::BodyCenter => {
                let owner = &battle.actors[self.owner.index()];
                if let Some(world) = body_placement {
                    let [x, y, z] = owner.body.center_offset;
                    // The published model placement uses Z-up local coordinates.
                    resonance_content::animation::transform_point(world, [x, -z, y])
                } else {
                    owner.effect_origin()
                }
            }
            Origin::Bone(anchor) => battle
                .models
                .as_ref()
                .context("missing melee playback")?
                .anchor_at(self.owner, anchor, body_placement)?,
        };
        ensure!(
            point.iter().all(|v| v.is_finite()),
            "contact position overflow"
        );
        Ok(point)
    }

    fn armed(&self, battle: &crate::Battle) -> bool {
        match self.source {
            ContactSource::Projectile(id) => !battle.projectiles[&id].frame.disarmed,
            ContactSource::Melee { .. } | ContactSource::Weapon { .. } => true,
        }
    }

    fn hit_point(
        &self,
        battle: &crate::Battle,
        index: usize,
        placement: Option<resonance_content::animation::Matrix>,
    ) -> Result<Option<geometry::HurtPoint>> {
        if !self.armed(battle) {
            return Ok(None);
        }
        let id = ActorId(index as u8);
        let owner = &battle.actors[self.owner.index()];
        let actor = &battle.actors[index];
        if actor.side == owner.side
            || !actor.available()
            || actor
                .conditions
                .effective()
                .contains(crate::conditions::Condition::Invulnerable)
            || !battle.unison_contact_allowed(self.owner, id)
        {
            return Ok(None);
        }
        let can_hit = match self.source {
            ContactSource::Projectile(projectile) => battle.projectiles[&projectile].can_hit(id),
            ContactSource::Melee { .. } => !self.struck.contains(&id),
            ContactSource::Weapon { actor, slot, .. } => {
                battle.weapon_flights[&(actor, slot)].can_hit(id)
            }
        };
        if !can_hit {
            return Ok(None);
        }
        let position = self.position(battle)?;
        for point in battle.hurt_points(id, position[1], placement) {
            if geometry::overlaps(
                self.shape,
                [self.radius, self.height],
                position,
                owner.body.scale,
                point,
                actor.body.scale,
                actor.position[1],
            )? {
                return Ok(Some(point));
            }
        }
        Ok(None)
    }

    fn apply(
        &self,
        battle: &mut crate::Battle,
        victim: usize,
        point: geometry::HurtPoint,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let Self {
            source,
            owner: attacker_id,
            rule,
            ..
        } = *self;
        let attacker = attacker_id.index();
        let combat = battle.phase() == crate::BattlePhase::Combat;
        let position = self.position(battle)?;
        let actor = ActorId(victim as u8);
        let owner = &battle.actors[attacker];
        let target = &battle.actors[victim];
        let party_attack = owner.side == Side::Party;
        let side = target.side;
        let (source_action, power, projectile) = match source {
            ContactSource::Projectile(id) => {
                let p = &battle.projectiles[&id];
                (p.action, p.attack_power, Some(p))
            }
            ContactSource::Melee { action, .. } => (action, owner.attack_power, None),
            ContactSource::Weapon {
                action,
                actor,
                slot,
            } => {
                let power = battle.weapon_flights[&(actor, slot)].attack_power;
                (action, power, None)
            }
        };
        let feedback = projectile.and_then(|projectile| projectile.definition.effects.contact);
        let element = damage::resolve_element(rule.element, owner);
        if target.side == Side::Party {
            battle.ledger.party_was_hit = true;
        }
        // Start feedback at the collider surface in the planar contact direction.
        // Capture state before damage and condition changes.
        let rescue_conditions = target.conditions.effective();
        let activity = battle.activity(actor);
        let was_casting = matches!(activity, crate::Activity::Casting { .. });
        let normal = crate::distance::planar_direction(position, point.center, [0.; 3]);
        let radius = point.radius * target.body.scale;
        let impact_position = std::array::from_fn(|i| point.center[i] + normal[i] * radius);
        // Only spell emissions use casting power. A Unison attack can also deal magic damage.
        let strength_percent = if rule.kind != damage::DamageKind::Magic {
            power
        } else if projectile.is_some_and(|p| p.from_spell) {
            u16::from(owner.casting_state.power_percent)
        } else {
            100
        };
        let incoming = projectile.map_or(owner.facing_direction, |p| p.velocity);
        let direction =
            rule.reaction
                .direction(owner.position, target.position, position, incoming);
        let suppressed = battle.suppress_recoil(
            attacker_id,
            actor,
            rule.reaction.recoil.suppression_distance,
        );
        let mut available_counts = [0u8; 2];
        for actor in &battle.actors {
            if actor.available() {
                available_counts[actor.side as usize] += 1;
            }
        }
        let unison_defeat_pending = battle.unison_defeat_pending(actor);
        let captured = battle.is_captured(actor);
        let mode = match (
            battle.unison_contact_mode(attacker_id, source_action),
            captured,
        ) {
            (ContactMode::Ordinary, true) => ContactMode::Captured,
            (ContactMode::Ordinary, false)
                if rule.reaction.hits_down
                    && activity == crate::Activity::KnockedDown
                    && target.reaction.stagger.window == 0
                    && target.reaction.stagger.get_up_held_by == Some(source_action)
                    && battle.sequence(&source_action).is_some() =>
            {
                ContactMode::DeferredGetUp
            }
            (ContactMode::Unison { bonus, .. }, true) => ContactMode::Unison { held: true, bonus },
            (mode, _) => mode,
        };
        let impact = Impact {
            attack: self,
            actor,
            action: source_action,
            mode,
            combat,
            activity,
            party_attack,
        };
        let result = impact.damage(battle, strength_percent, incoming, available_counts, cues)?;
        impact.react(battle, result, direction, suppressed, cues)?;

        let effect = feedback
            .filter(|feedback| feedback.on_guard || result.is_unblocked_damage())
            .map(|feedback| feedback.appearance)
            .or_else(|| {
                rule.effect
                    .filter(|_| rule.effect_on_guard || result.is_unblocked_damage())
            });
        if let Some(appearance) = effect {
            cues.push(Cue::DeferredEffect(crate::EffectRequest {
                owner: attacker_id,
                target: actor,
                appearance,
                origin: impact_position,
                heading: battle.actors[victim].heading,
                follow: None,
                scale: 1.,
                tint: Default::default(),
            }));
        }
        let repeated = battle.actors[victim]
            .reaction
            .contact_feedback(result.guard);
        // A rescued victim receives the hit before the rescue feedback it triggered.
        let hit_index = cues.len();
        let defeated = battle.actors[victim].hp == 0
            && (!unison_defeat_pending || result.is_damage())
            && (unison_defeat_pending
                || (!battle.restore_event_boss_hp(actor)
                    && !battle.try_lethal_rescue(actor, rescue_conditions, cues)?))
            && !battle.defer_unison_defeat(actor, rule.finisher_grade);
        let (attacker_voice, defender_voice) =
            battle.contact_voices(attacker_id, actor, result, rule.arte, was_casting, defeated);
        let hit = Cue::Hit {
            source,
            owner: attacker_id,
            actor,
            position: impact_position,
            element,
            contact_sound: feedback
                .and_then(|feedback| feedback.sound)
                .or(rule.sound.filter(|_| {
                    result.is_unblocked_damage()
                        || matches!(result.guard, GuardResult::Blocked { .. })
                })),
            suppress_guard_sound: rule.guard.suppress_sound,
            defender_voice,
            attacker_voice,
            overlimit: battle.actors[victim].overlimit.is_active(),
            stunned: battle.activity(actor) == crate::Activity::Stunned,
            defeated,
            repeated,
            result,
        };
        cues.insert(hit_index, hit);
        if defeated {
            // Only a confirmed defeat earns kill credit and recovery.
            battle.record_technical_smash(actor, rule.arte, rule.finisher_grade, cues);
            battle.enter_contact_death(actor, cues);
            if rule.finisher_grade && side == Side::Enemy {
                battle.ledger.finisher();
            }
            if party_attack {
                battle.ledger.kill(attacker_id);
                // The pre-contact count includes the victim. Two enemies must survive.
                if available_counts[Side::Enemy as usize] >= 3
                    && battle.runtime[attacker].contact_voices.enemy_defeated()
                {
                    cues.push(Cue::EnemyDefeatedReaction { actor: attacker_id });
                }
            }
            if battle.actors[attacker].available() {
                battle.recover_after_kill(attacker_id, cues);
            }
            battle.retarget_after_defeat(actor)?;
        }
        battle.record_enemy_contact(attacker_id, result, battle.actors[victim].hp == 0);
        if result.is_damage() {
            battle.contact_overlimit(actor, result.is_unblocked_damage());
        }

        impact.record_contact(battle, result);
        Ok(())
    }
}

impl Impact<'_> {
    fn damage(
        self,
        battle: &mut Battle,
        strength_percent: u16,
        incoming: [f32; 3],
        available_counts: [u8; 2],
        cues: &mut Vec<Cue>,
    ) -> Result<HitResult> {
        let actor = self.actor;
        let rule = self.attack.rule;
        let attacker = self.attack.owner.index();
        let victim = actor.index();
        let activity = self.activity;
        let [owner, target] = battle.actors.get_disjoint_mut([attacker, victim]).unwrap();
        #[cfg(feature = "test-support")]
        if let Some(observations) = &mut battle.contact_observations {
            observations.push(crate::contact_observation::ContactObservation {
                source: self.attack.source,
                owner_id: self.attack.owner,
                target_id: actor,
                owner: owner.clone(),
                target: target.clone(),
                activity,
                rule,
                attack_power: strength_percent,
                all_divide: battle.items.all_divide,
                ordinary_mode: self.mode == ContactMode::Ordinary,
            });
        }
        #[cfg(any(test, feature = "test-support"))]
        let mut input_error = None;
        let (mut result, condition_label) = damage::resolve_contact(
            owner,
            target,
            activity,
            rule,
            strength_percent,
            incoming,
            &mut |_draw| {
                #[cfg(any(test, feature = "test-support"))]
                if let Some(inputs) = &mut battle.random_inputs
                    && inputs.owns_action(self.action)
                    && inputs.observes_damage(_draw)
                {
                    use crate::random_inputs::CriticalRole;
                    use damage::Draw::*;
                    let key = self.draw_key(battle.ledger.elapsed_ticks, "damage");
                    let observed = key.and_then(|key| match _draw {
                        CriticalChance => inputs.critical(key, CriticalRole::Chance),
                        Critical => inputs.critical(key, CriticalRole::Roll),
                        _ => {
                            inputs.ailment(key, rule.condition, matches!(_draw, AilmentResistance))
                        }
                    });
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
            },
            crate::damage::BattleDamageScale {
                divide: battle.items.all_divide,
                multiply: battle.items.all_multiply,
            },
            available_counts,
            self.mode,
        );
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
        cues.extend(condition_label.map(|kind| target.condition_label(actor, kind)));
        let nullified = result.nullified();
        let party_attack = self.party_attack;
        if self.combat {
            let ledger = &mut battle.ledger;
            if result.is_damage() {
                // Absorption, avoidance, immunity and post-combat contacts retain previous values.
                let recovery = &mut battle.runtime[victim].recovery;
                recovery.last_hit_damage = result.amount.max(0);
                recovery.last_hit_recovery = recovery.last_hit_damage >> 1;
                ledger.damage_outside_unison |=
                    party_attack && !matches!(self.mode, ContactMode::Unison { .. });
            }
            if target.side == Side::Enemy && result.protection != HitProtection::Avoided {
                if result.affinity == Affinity::Weak {
                    target.weakness_known = true;
                    ledger.discovered_weaknesses.insert(actor);
                } else if nullified || result.affinity == Affinity::Resistant {
                    target.resistance_known = true;
                    ledger.discovered_resistances.insert(actor);
                }
            }
            if result.guard == GuardResult::Broken {
                let count = &mut ledger.achievements[victim].guard_breaks;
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
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let rule = self.attack.rule;
        let attacker_id = self.attack.owner;
        let actor = self.actor;
        let attacker = attacker_id.index();
        let victim = actor.index();
        let party_attack = self.party_attack;
        let petrifying = battle.actors[victim]
            .conditions
            .base()
            .contains(crate::conditions::Condition::Petrified);
        battle.contact_retaliation(attacker_id, actor, result, cues)?;
        let captured = battle.is_captured(actor);
        let [owner, target] = battle.actors.get_disjoint_mut([attacker, victim]).unwrap();
        if rule.hp_drain && result.effective() {
            cues.push(owner.recover_flat(
                attacker_id,
                crate::RecoveryKind::Hp,
                result.amount,
                true,
            ));
        }
        if !rule.arte && result.is_unblocked_damage() && !result.reaction_suppressed {
            owner.tp = owner.tp.saturating_add(1).min(owner.equipment.max_tp);
        }
        let previous_combo = target.reaction.combo_hits;
        let held_motion = captured.then_some((target.movement, target.reaction.recoil));
        let mut reaction = None;
        if !petrifying {
            reaction = crate::reaction::respond(
                owner,
                target,
                rule.reaction,
                result,
                direction,
                suppressed,
                self.mode,
            );
        }
        if let Some((movement, recoil)) = held_motion {
            if !result.suppresses_reaction() && target.time_stop == 0 {
                battle.runtime[victim]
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
                cues.push(Cue::Combo {
                    actor,
                    hits: combo_hits,
                    damage: target.reaction.combo_damage,
                });
            }
            ledger.achievements[victim].attacked_or_hit = true;
            ledger.combo_contact(&battle.actors, side, combo_hits);
        }
        // Guarded and absorbed hits also enable automatic chains. For forms,
        // a projectile from a previous arte cannot confirm the current one.
        let current_contact = if let Some((action, sequence)) =
            battle.runtime[attacker].action_mut()
            && *action == self.action
        {
            sequence.contact_made = true;
            if combo_hits > previous_combo
                && sequence.target == actor
                && let Some(scene) = battle
                    .action_scenes
                    .iter_mut()
                    .find(|s| s.action == self.action)
            {
                scene.hit_target = true;
            }
            true
        } else {
            false
        };
        if current_contact || !battle.prepared.actor_setup[attacker].battle_form {
            battle.confirm_actor_contact(attacker_id);
        }
        battle.unison_opener_contact(
            attacker_id,
            self.action,
            actor,
            battle.actors[victim].hp == 0
                || (result.is_unblocked_damage() && !result.suppresses_reaction()),
        );
        if petrifying {
            battle.enter_petrified(actor, cues);
            battle.retarget_after_defeat(actor)?;
        } else if let Some(reaction) = reaction {
            match reaction {
                ContactReaction::Guard => battle.interrupt_actor(actor, cues),
                ContactReaction::Hurt {
                    remaining,
                    alternate,
                } => {
                    battle.begin_hurt(actor, remaining, cues);
                    battle
                        .model_requests
                        .push(crate::ModelRequest::Hurt { actor, alternate });
                    if rule.reaction.capture
                        && result.guard == GuardResult::None
                        && let Some(anchor) = self.attack.origin.anchor()
                    {
                        battle.capture_contact(attacker_id, actor, self.action, anchor)?;
                    }
                }
            }
        }
        // An authored forced reaction also overrides protection from newly applied stone.
        let forced_reaction = rule.reaction.force && result.reaction_forced;
        if result.unprotected() && (!petrifying || forced_reaction) {
            cues.push(Cue::ClearWeaponTrails { actor });
        }
        // Unblocked party damage gains Unison, including armored and lethal hits.
        if result.is_unblocked_damage() && party_attack {
            battle.add_unison_gauge(16, cues);
        }
        battle.pause_overlimit_contact(actor, rule.overlimit_pause);
        // A petrified actor retains its pose.
        if !petrifying {
            self.apply_status(battle, result, cues)?;
        }
        Ok(())
    }

    fn record_contact(self, battle: &mut Battle, result: HitResult) {
        let actor = self.actor;
        let hp = battle.actors[actor.index()].hp;
        // A capture that cannot acquire an already held victim cancels its
        // effective result; ordinary hits do not require a capture link.
        let capture_failed = self.attack.rule.reaction.capture
            && hp > 0
            && battle.is_captured(actor)
            && battle.held_victim(self.attack.owner).is_none();
        // Only an effective hit can supply a steal victim or release an effective-hit
        // wait. Guarded, absorbed and protected contacts latch ordinary chaining.
        if let Some((action, sequence)) = battle.runtime[self.attack.owner.index()].action_mut()
            && *action == self.action
        {
            if hp == 0 || result.effective() {
                sequence.struck_target = (!capture_failed).then_some(actor);
                sequence.struck_damage = if capture_failed {
                    0
                } else {
                    result.amount.max(0)
                };
            }
            if matches!(self.attack.source, ContactSource::Melee { .. }) {
                sequence.contact_target = Some(actor);
                if let Some(window) = &mut sequence.melee {
                    window.struck.push(actor);
                }
            }
        }
        match self.attack.source {
            ContactSource::Projectile(id) => battle
                .projectiles
                .get_mut(&id)
                .unwrap()
                .hit(actor, result.guard != GuardResult::None),
            ContactSource::Weapon {
                actor: owner, slot, ..
            } => battle
                .weapon_flights
                .get_mut(&(owner, slot))
                .unwrap()
                .hit(actor),
            ContactSource::Melee { .. } => {}
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    fn draw_key(self, clock: u32, draw: &str) -> Result<crate::random_inputs::Key> {
        let contact = match self.attack.source {
            ContactSource::Melee { .. } => crate::random_inputs::Contact::Attached,
            ContactSource::Projectile(projectile) => {
                crate::random_inputs::Contact::Projectile(projectile.0)
            }
            ContactSource::Weapon { .. } => {
                anyhow::bail!("{draw} input requested by a detached weapon contact")
            }
        };
        Ok(crate::random_inputs::Key {
            clock,
            owner: self.attack.owner,
            target: self.actor,
            action: self.action.0,
            contact,
        })
    }

    fn apply_status(
        self,
        battle: &mut Battle,
        result: HitResult,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let actor = self.actor;
        let actor_index = actor.index();
        let captured = battle.is_captured(actor);
        let target = &mut battle.actors[actor_index];
        if captured {
            return Ok(());
        }
        if target.conditions.sleeping() {
            battle.enter_sleep(actor, cues);
        } else if !result.reaction_suppressed && crate::knockdown::threshold_reached(target) {
            if target.reaction.profile.can_knock_down {
                target.reaction.stagger.received = 0;
                battle.enter_knockdown(actor, cues);
            }
        } else {
            let stunned = crate::stun::roll(
                &battle.actors[self.attack.owner.index()],
                &battle.actors[actor_index],
                self.attack.rule.reaction.stun_chance,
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
                battle.enter_stun(actor, cues);
            }
        }
        Ok(())
    }
}
