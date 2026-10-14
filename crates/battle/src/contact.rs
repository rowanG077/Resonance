use crate::{
    ActionId, ActorId, ContactSource, Cue, HitRule, HitShape, MeleeDefinition, Side, damage,
    geometry, projectile::Projectile,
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

#[derive(Clone, Copy)]
pub(crate) enum Origin {
    World([f32; 3]),
    /// Resolved from the owner after movement and body separation.
    Melee([f32; 3]),
    Bone(crate::MeleeAnchor),
    FrozenBone([f32; 3], crate::MeleeAnchor),
    BodyCenter,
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
        let (origins, radius, height, shape) = match &definition.volume {
            crate::MeleeVolume::Fixed {
                offset,
                radius,
                half_height,
            } => (
                vec![Origin::Melee(*offset)],
                *radius,
                *half_height,
                HitShape::Cylinder,
            ),
            crate::MeleeVolume::BodyCenter {
                radius,
                half_height,
                shape,
                ..
            } => (vec![Origin::BodyCenter], *radius, *half_height, *shape),
            crate::MeleeVolume::Attached {
                anchors,
                radius,
                half_height,
                shape,
                ..
            } => (
                anchors.iter().copied().map(Origin::Bone).collect(),
                *radius,
                *half_height,
                *shape,
            ),
        };
        for &origin in frozen.unwrap_or(&origins) {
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
            })?;
        }
        Ok(())
    }

    fn push(&mut self, contact: Contact) -> Result<()> {
        ensure!(
            !contact.rule.reaction.capture
                || matches!(contact.origin, Origin::Bone(_) | Origin::FrozenBone(_, _)),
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
                let contact = &mut self.0[index];
                if let Origin::Bone(anchor) = contact.origin
                    && let Some(markers) = models.replacement_markers(contact.owner, anchor)
                {
                    let Some((&first, rest)) = markers.split_first() else {
                        self.0.remove(index);
                        continue;
                    };
                    contact.origin = Origin::Bone(first);
                    for &marker in rest.iter().rev() {
                        self.0.insert(
                            index + 1,
                            Contact {
                                origin: Origin::Bone(marker),
                                ..self.0[index].clone()
                            },
                        );
                    }
                }
            }
        }
        // A hand's grouped swing is admitted before this update's catch. Store
        // only eligible origins when the action holds this pose for a hit.
        if !battle.weapon_flights.is_empty() {
            self.0.retain(|contact| match contact.origin {
                Origin::Bone(anchor) | Origin::FrozenBone(_, anchor) => {
                    anchor.group.is_none_or(|group| {
                        !battle
                            .weapon_flights
                            .contains_key(&(contact.owner, crate::WeaponSlot(group)))
                    })
                }
                _ => true,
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
            let mut found = None;
            for other in &self.0 {
                let other_position = other.position(battle)?;
                if battle.actors[other.owner.index()].side
                    != battle.actors[contact.owner.index()].side
                    && other.armed(battle)
                    && crate::distance::length(std::array::from_fn(|i| {
                        origin[i] - other_position[i]
                    })) < contact.radius + other.radius
                {
                    found = Some(other);
                    break;
                }
            }
            let Some(other) = found else { continue };
            let other_position = other.position(battle)?;
            let position = std::array::from_fn(|i| (origin[i] + other_position[i]) * 0.5);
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
            let Some(effect) = effect else { continue };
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
        let owner = &battle.actors[self.owner.index()];
        let actor = &battle.actors[index];
        if actor.side == owner.side
            || !actor.available()
            || actor
                .conditions
                .effective()
                .contains(crate::conditions::Condition::Invulnerable)
            || !battle.unison_contact_allowed(self.owner, ActorId(index as u8))
        {
            return Ok(None);
        }
        let id = ActorId(index as u8);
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
        actor_index: usize,
        point: geometry::HurtPoint,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
        let combat = battle.phase() == crate::BattlePhase::Combat;
        let position = self.position(battle)?;
        let actor = ActorId(actor_index as u8);
        let owner = &battle.actors[self.owner.index()];
        let projectile = match self.source {
            ContactSource::Projectile(id) => Some(&battle.projectiles[&id]),
            ContactSource::Melee { .. } | ContactSource::Weapon { .. } => None,
        };
        let feedback = projectile.and_then(|projectile| projectile.definition.effects.contact);
        let element = damage::resolve_element(self.rule.element, owner);
        if battle.actors[actor_index].side == Side::Party {
            battle.ledger.party_was_hit = true;
        }
        // Start feedback at the collider surface in the planar contact direction.
        let target = &battle.actors[actor_index];
        // Capture state before damage and condition changes.
        let rescue_conditions = target.conditions.effective();
        let activity = battle.activity(actor);
        let was_casting = matches!(activity, crate::Activity::Casting { .. });
        let normal = crate::distance::planar_direction(position, point.center, [0.; 3]);
        let radius = point.radius * target.body.scale;
        let impact_position = std::array::from_fn(|i| point.center[i] + normal[i] * radius);
        // Only spell emissions use casting power. A Unison attack can also deal magic damage.
        let strength_percent = match self.source {
            _ if self.rule.kind == damage::DamageKind::Magic => {
                if projectile.is_some_and(|p| p.from_spell) {
                    u16::from(owner.casting_state.power_percent)
                } else {
                    100
                }
            }
            ContactSource::Melee { .. } => owner.attack_power,
            ContactSource::Projectile(id) => battle.projectiles[&id].attack_power,
            ContactSource::Weapon { actor, slot, .. } => {
                battle.weapon_flights[&(actor, slot)].attack_power
            }
        };
        let incoming = projectile.map_or(owner.facing_direction, |p| p.velocity);
        let direction = self.rule.reaction.direction(
            owner.position,
            battle.actors[actor_index].position,
            position,
            incoming,
        );
        let suppressed = battle.suppress_recoil(
            self.owner,
            actor,
            self.rule.reaction.recoil.suppression_distance,
        );
        let mut available_counts = [0u8; 2];
        for actor in &battle.actors {
            if actor.available() {
                available_counts[actor.side as usize] += 1;
            }
        }
        let unison_defeat_pending = battle.unison_defeat_pending(actor);
        let source_action = match self.source {
            ContactSource::Projectile(id) => battle.projectiles[&id].action,
            ContactSource::Melee { action, .. } | ContactSource::Weapon { action, .. } => action,
        };
        let captured = battle.is_captured(actor);
        let mode = match (
            battle.unison_contact_mode(self.owner, source_action),
            captured,
        ) {
            (damage::ContactMode::Ordinary, true) => damage::ContactMode::Captured,
            (damage::ContactMode::Ordinary, false)
                if self.rule.reaction.hits_down
                    && activity == crate::Activity::KnockedDown
                    && target.reaction.stagger.window == 0
                    && target.reaction.stagger.get_up_held_by == Some(source_action)
                    && battle.sequence(&source_action).is_some() =>
            {
                damage::ContactMode::DeferredGetUp
            }
            (damage::ContactMode::Unison { bonus, .. }, true) => {
                damage::ContactMode::Unison { held: true, bonus }
            }
            (mode, _) => mode,
        };
        #[cfg(feature = "test-support")]
        if let Some(observations) = &mut battle.contact_observations {
            observations.push(crate::contact_observation::ContactObservation {
                source: self.source,
                owner_id: self.owner,
                target_id: actor,
                owner: battle.actors[self.owner.index()].clone(),
                target: battle.actors[actor_index].clone(),
                activity,
                rule: self.rule,
                attack_power: strength_percent,
                all_divide: battle.items.all_divide,
                ordinary_mode: mode == damage::ContactMode::Ordinary,
            });
        }
        let [owner, target] = battle
            .actors
            .get_disjoint_mut([self.owner.index(), actor_index])
            .unwrap();
        #[cfg(any(test, feature = "test-support"))]
        let mut input_error = None;
        let (mut result, condition_label) = damage::resolve_contact(
            owner,
            target,
            activity,
            self.rule,
            strength_percent,
            incoming,
            &mut |_draw| {
                #[cfg(any(test, feature = "test-support"))]
                if let Some(inputs) = &mut battle.random_inputs
                    && inputs.owns_action(source_action)
                    && inputs.observes_damage(_draw)
                {
                    let observed = (|| -> Result<_> {
                        let key = self.draw_key(
                            battle.ledger.elapsed_ticks,
                            actor,
                            source_action,
                            "damage",
                        )?;
                        match _draw {
                            damage::Draw::CriticalChance => {
                                inputs.critical(key, crate::random_inputs::CriticalRole::Chance)
                            }
                            damage::Draw::Critical => {
                                inputs.critical(key, crate::random_inputs::CriticalRole::Roll)
                            }
                            _ => inputs.ailment(
                                key,
                                self.rule.condition,
                                matches!(_draw, damage::Draw::AilmentResistance),
                            ),
                        }
                    })();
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
            mode,
        );
        #[cfg(any(test, feature = "test-support"))]
        if let Some(error) = input_error {
            return Err(error);
        }
        if battle.instant_kill && target.side == Side::Enemy && result.hp_change < 0 {
            result.hp_change -= target.hp;
            result.amount = result.amount.max(-result.hp_change);
            target.hp = 0;
            target.guard.active = false;
            result.guard = crate::GuardResult::None;
            result.protection = crate::HitProtection::None;
            result.reaction_suppressed = false;
        }
        let petrifying = target
            .conditions
            .base()
            .contains(crate::conditions::Condition::Petrified);
        if let crate::Power::AdjustAfterContact(adjustment) = self.rule.power {
            owner.attack_power = u16::try_from(
                (i32::from(owner.attack_power) + i32::from(adjustment))
                    .max(i32::from(damage::MIN_ATTACK_POWER)),
            )
            .context("contact power adjustment exceeds the actor power range")?;
        }
        let condition_position = target.condition_label_origin();
        if let Some(kind) = condition_label {
            cues.push(Cue::ConditionLabel {
                actor,
                kind,
                position: condition_position,
            });
        }
        if combat && result.is_damage() {
            // Retain half of nominal damage for recovery. Absorption,
            // avoidance, immunity, and contacts after combat retain the previous value.
            let nominal = result.amount.max(0);
            battle.runtime[actor_index].recovery.last_hit_damage = nominal;
            battle.runtime[actor_index].recovery.last_hit_recovery = nominal >> 1;
        }
        let nullified = matches!(
            result.affinity,
            crate::Affinity::Absorb | crate::Affinity::Immune
        );
        let resisted = nullified || result.affinity == crate::Affinity::Resistant;
        if combat {
            if battle.actors[actor_index].side == Side::Enemy
                && result.protection != crate::HitProtection::Avoided
            {
                if result.affinity == crate::Affinity::Weak {
                    battle.actors[actor_index].weakness_known = true;
                    battle.ledger.discovered_weaknesses.insert(actor);
                }
                if resisted {
                    battle.actors[actor_index].resistance_known = true;
                    battle.ledger.discovered_resistances.insert(actor);
                }
            }
            if result.guard == crate::GuardResult::Broken {
                let count = &mut battle.ledger.achievements[actor.index()].guard_breaks;
                *count = count.saturating_add(1);
            }
            if battle.actors[self.owner.index()].side == Side::Party {
                if result.is_damage() && !matches!(mode, crate::damage::ContactMode::Unison { .. })
                {
                    battle.ledger.damage_outside_unison = true;
                }
                if nullified {
                    let count =
                        &mut battle.ledger.achievements[self.owner.index()].nullified_contacts;
                    *count = count.saturating_add(1);
                }
            }
        }
        battle.contact_retaliation(self.owner, actor, result, cues)?;
        let unprotected_hit = !nullified
            && result.protection == crate::HitProtection::None
            && !result.reaction_suppressed;
        let effective_hit =
            result.amount > 0 && unprotected_hit && result.guard == crate::GuardResult::None;
        if self.rule.hp_drain && effective_hit {
            let owner = &mut battle.actors[self.owner.index()];
            let before = owner.hp;
            owner.recover_flat_hp(result.amount);
            cues.push(Cue::Recovered {
                floating: true,
                actor: self.owner,
                kind: crate::RecoveryKind::Hp,
                nominal: result.amount,
                applied: owner.hp - before,
            });
        }
        let captured = battle.is_captured(actor);
        let [owner, target] = battle
            .actors
            .get_disjoint_mut([self.owner.index(), actor_index])
            .unwrap();
        if !self.rule.arte && result.is_unblocked_damage() && !result.reaction_suppressed {
            owner.tp = owner.tp.saturating_add(1).min(owner.equipment.max_tp);
        }
        let previous_combo = target.reaction.combo_hits;
        let held_motion = captured.then_some((target.movement, target.reaction.recoil));
        let reaction = if petrifying {
            None
        } else {
            crate::reaction::respond(
                owner,
                target,
                self.rule.reaction,
                result,
                direction,
                suppressed,
                mode,
            )
        };
        let reaction = if let Some((movement, recoil)) = held_motion {
            if !result.suppresses_reaction() && target.time_stop == 0 {
                battle.runtime[actor_index]
                    .capture
                    .retain_recoil(target.reaction.recoil.kind);
            }
            // Contacts retain their authored release reaction without changing the
            // held pose or integrating an impulse before the capture ends.
            target.movement = movement;
            target.reaction.recoil = recoil;
            None
        } else {
            reaction
        };
        let combo_hits = target.reaction.combo_hits;
        if owner.side == Side::Party
            && target.reaction.combo_hits > i32::from(battle.ledger.maximum_combo)
        {
            battle.ledger.maximum_combo =
                target.reaction.combo_hits.min(i32::from(u16::MAX)) as u16;
        }
        if combat && combo_hits != previous_combo && combo_hits > 1 {
            cues.push(Cue::Combo {
                actor,
                hits: combo_hits,
                damage: battle.actors[actor_index].reaction.combo_damage,
            });
        }
        if combo_hits != previous_combo {
            battle.ledger.achievements[actor_index].attacked_or_hit = true;
            battle.ledger.combo_contact(
                &battle.actors,
                battle.actors[actor_index].side,
                combo_hits,
            );
        }
        // Guarded and absorbed hits also enable automatic chains. For forms,
        // a projectile from a previous arte cannot confirm the current one.
        let current_contact = if let Some((action, sequence)) =
            battle.runtime[self.owner.index()].action_mut()
            && *action == source_action
        {
            sequence.contact_made = true;
            if combo_hits > previous_combo
                && sequence.target == actor
                && let Some(scene) = battle
                    .action_scenes
                    .iter_mut()
                    .find(|s| s.action == source_action)
            {
                scene.hit_target = true;
            }
            true
        } else {
            false
        };
        if current_contact || !battle.prepared.actor_setup[self.owner.index()].battle_form {
            battle.confirm_actor_contact(self.owner);
        }
        battle.unison_opener_contact(
            self.owner,
            source_action,
            actor,
            battle.actors[actor_index].hp == 0
                || (result.is_unblocked_damage() && !result.suppresses_reaction()),
        );
        if petrifying {
            battle.enter_petrified(actor, cues);
            battle.retarget_after_defeat(actor)?;
        } else if let Some(reaction) = reaction {
            match reaction {
                crate::reaction::ContactReaction::Hurt { remaining, .. } => {
                    battle.begin_hurt(actor, remaining, cues);
                }
                crate::reaction::ContactReaction::Guard => {
                    battle.interrupt_actor(actor, cues);
                }
            }
            if let crate::reaction::ContactReaction::Hurt { alternate, .. } = reaction {
                battle
                    .model_requests
                    .push(crate::ModelRequest::Hurt { actor, alternate });
                if self.rule.reaction.capture
                    && result.guard == crate::GuardResult::None
                    && let Origin::Bone(anchor) | Origin::FrozenBone(_, anchor) = self.origin
                {
                    battle.capture_contact(self.owner, actor, source_action, anchor)?;
                }
            }
        }
        // An authored forced reaction also overrides protection from newly applied stone.
        let forced_reaction = self.rule.reaction.force && result.reaction_forced;
        if unprotected_hit && (!petrifying || forced_reaction) {
            cues.push(Cue::ClearWeaponTrails { actor });
        }
        // Unblocked party damage gains Unison, including armored and lethal hits.
        if result.is_unblocked_damage() && battle.actors[self.owner.index()].side == Side::Party {
            battle.add_unison_gauge(16, cues);
        }
        battle.pause_overlimit_contact(actor, self.rule.overlimit_pause);
        // A petrified actor retains its pose.
        if !petrifying {
            self.apply_status(battle, actor, result, source_action, cues)?;
        }
        let effect = feedback
            .filter(|feedback| feedback.on_guard || result.is_unblocked_damage())
            .map(|feedback| feedback.appearance)
            .or_else(|| {
                self.rule
                    .effect
                    .filter(|_| self.rule.effect_on_guard || result.is_unblocked_damage())
            });
        if let Some(appearance) = effect {
            cues.push(Cue::DeferredEffect(crate::EffectRequest {
                owner: self.owner,
                target: actor,
                appearance,
                origin: impact_position,
                heading: battle.actors[actor_index].heading,
                follow: None,
                scale: 1.,
                tint: Default::default(),
            }));
        }
        let repeated = battle.actors[actor_index]
            .reaction
            .contact_feedback(result.guard);
        // A rescued victim receives the hit before the rescue feedback it triggered.
        let hit_index = cues.len();
        let defeated = battle.actors[actor_index].hp == 0
            && (!unison_defeat_pending || result.is_damage())
            && (unison_defeat_pending
                || (!battle.restore_event_boss_hp(actor)
                    && !battle.try_lethal_rescue(actor, rescue_conditions, cues)?))
            && !battle.defer_unison_defeat(actor, self.rule.finisher_grade);
        let (attacker_voice, defender_voice) = battle.contact_voices(
            self.owner,
            actor,
            result,
            self.rule.arte,
            was_casting,
            defeated,
        );
        let hit = Cue::Hit {
            source: self.source,
            owner: self.owner,
            actor,
            position: impact_position,
            element,
            contact_sound: feedback
                .and_then(|feedback| feedback.sound)
                .or(self.rule.sound.filter(|_| {
                    result.is_unblocked_damage()
                        || matches!(result.guard, crate::GuardResult::Blocked { .. })
                })),
            suppress_guard_sound: self.rule.guard.suppress_sound,
            defender_voice,
            attacker_voice,
            overlimit: battle.actors[actor_index].overlimit.is_active(),
            stunned: battle.activity(actor) == crate::Activity::Stunned,
            defeated,
            repeated,
            result,
        };
        cues.insert(hit_index, hit);
        if defeated {
            // Only a confirmed defeat earns kill credit and recovery.
            battle.record_technical_smash(actor, self.rule.arte, self.rule.finisher_grade, cues);
            battle.enter_contact_death(actor, cues);
            if self.rule.finisher_grade && battle.actors[actor_index].side == Side::Enemy {
                battle.ledger.finisher();
            }
            if battle.actors[self.owner.index()].side == Side::Party {
                battle.ledger.kill(self.owner);
                // The pre-contact count includes the victim. Two enemies must survive.
                if available_counts[Side::Enemy as usize] >= 3
                    && battle.runtime[self.owner.index()]
                        .contact_voices
                        .enemy_defeated()
                {
                    cues.push(Cue::EnemyDefeatedReaction { actor: self.owner });
                }
            }
            if battle.actors[self.owner.index()].available() {
                battle.recover_after_kill(self.owner, cues);
            }
            battle.retarget_after_defeat(actor)?;
        }
        battle.record_enemy_contact(self.owner, result, battle.actors[actor_index].hp == 0);
        if result.is_damage() {
            battle.contact_overlimit(actor, result.is_unblocked_damage());
        }

        self.record_contact(battle, actor, source_action, effective_hit, result);
        Ok(())
    }

    fn record_contact(
        &self,
        battle: &mut crate::Battle,
        actor: ActorId,
        source_action: ActionId,
        effective_hit: bool,
        result: crate::HitResult,
    ) {
        let hp = battle.actors[actor.index()].hp;
        // A capture that cannot acquire an already held victim cancels its
        // effective result; ordinary hits do not require a capture link.
        let capture_failed = self.rule.reaction.capture
            && hp > 0
            && battle.is_captured(actor)
            && battle.held_victim(self.owner).is_none();
        // Only an effective hit can supply a steal victim or release an effective-hit
        // wait. Guarded, absorbed and protected contacts latch ordinary chaining.
        if (hp == 0 || effective_hit)
            && let Some((action, sequence)) = battle.runtime[self.owner.index()].action_mut()
            && *action == source_action
        {
            sequence.struck_target = (!capture_failed).then_some(actor);
            sequence.struck_damage = if capture_failed {
                0
            } else {
                result.amount.max(0)
            };
        }
        match self.source {
            ContactSource::Projectile(id) => {
                let projectile = battle.projectiles.get_mut(&id).unwrap();
                projectile.hit(actor, result.guard != crate::GuardResult::None);
            }
            ContactSource::Melee {
                actor: owner,
                action,
            } => {
                if let Some((id, sequence)) = battle.runtime[owner.index()].action_mut()
                    && *id == action
                {
                    sequence.contact_target = Some(actor);
                    if let Some(window) = &mut sequence.melee {
                        window.struck.push(actor);
                    }
                }
            }
            ContactSource::Weapon {
                actor: owner, slot, ..
            } => battle
                .weapon_flights
                .get_mut(&(owner, slot))
                .unwrap()
                .hit(actor),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    fn draw_key(
        &self,
        clock: u32,
        actor: ActorId,
        source_action: ActionId,
        draw: &str,
    ) -> Result<crate::random_inputs::Key> {
        let contact = match self.source {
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
            owner: self.owner,
            target: actor,
            action: source_action.0,
            contact,
        })
    }

    fn apply_status(
        &self,
        battle: &mut crate::Battle,
        actor: ActorId,
        result: crate::HitResult,
        _source_action: ActionId,
        cues: &mut Vec<Cue>,
    ) -> Result<()> {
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
                &battle.actors[self.owner.index()],
                &battle.actors[actor_index],
                self.rule.reaction.stun_chance,
                result,
                |_chance| {
                    #[cfg(any(test, feature = "test-support"))]
                    if let Some(inputs) = &mut battle.random_inputs
                        && inputs.owns_action(_source_action)
                    {
                        return inputs.stun(
                            self.draw_key(
                                battle.ledger.elapsed_ticks,
                                actor,
                                _source_action,
                                "stun",
                            )?,
                            _chance,
                        );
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
