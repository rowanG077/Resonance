use super::*;
use resonance_content::Required;

impl Fighter<'_> {
    fn actor(
        &self,
        formation: &[u8],
        devils_arms_unlocked: bool,
        ex_sources: &mut ExSources,
    ) -> Result<(Actor, resonance_battle::ActorSetup)> {
        let slot = self.id.index();
        let input = self.input;
        let settings = self.rig.member;
        let profile = &settings.profile.body;
        let owner = &input.character;
        let current = self.member;
        let party = &self.assets.party;
        let recoil = &self.assets.rules.recoil;
        let menus = &self.assets.menus;
        let mut loadout =
            battle::party::profile_loadout(menus, current, settings.combat, ex_sources)?;
        let collider = settings.body_collider;
        let control = match party.settings.battle_controls[slot] {
            0 => resonance_battle::Control::Manual,
            1 => resonance_battle::Control::SemiAuto,
            2 => resonance_battle::Control::Auto,
            _ => anyhow::bail!("invalid battle control for slot {slot}"),
        };
        let guard_bonus =
            5 * u8::from(loadout.has(resonance_content::menu_data::ExEffect::GuardReduction));
        let controls = loadout.setup();
        loadout.attributes.stats = loadout.battle_stats(
            formation,
            devils_arms_unlocked,
            party.battles.kills.get(owner).copied().unwrap_or_default(),
        );
        let mut actor = battle::party::actor(loadout, current, control, input.position, 0.)?;

        collider.validate()?;
        actor.body.collider = Some(resonance_battle::Collider::standing(
            collider.radius,
            collider.height,
        ));
        // Project the battle-entry technique balance without changing the suspended party.
        actor.equipment.technique_balance = current.activated_technique_balance(menus)?;
        battle::profile::apply(recoil, profile, &mut actor)?;
        actor.control_slot = resonance_battle::ControllerPort::from_index(slot)?;
        // Guard recovery depends on position strategy and character identity, not formation slot.
        actor.guard.recovery_bonus = recoil.guard_recovery_bonus(current.strategy[2], owner);
        actor.guard.reduction = actor.guard.reduction.saturating_add(guard_bonus).min(100);
        Ok((actor, controls))
    }

    fn body(
        &mut self,
        actor: &Actor,
        output: &mut Artwork<'_>,
        random: &mut Random,
        performances: &mut Vec<battle::victory::Performance>,
    ) -> Result<Option<Arc<ModelDefinition>>> {
        let files = &self.assets.files;
        let input = self.input;
        let owner = &input.character;
        let current = self.member;
        let carried = current.carried_items();
        let resource = output.resource();
        let initial = entry::initial_playback(
            random,
            &self.assets.rules.party.entry,
            &self.rig.member.profile.body,
            actor.side,
            &input.body.motions,
            (actor.hp, actor.equipment.max_hp),
            current.ailments.petrified,
        )
        .with_context(|| format!("initial playback for character {owner:?}"));
        let mut body = if let Some(initial) =
            files.diagnostics().attempt("party entry pose", initial)?
        {
            let (mut body, render) = self
                .rig
                .body(files, resource, initial)
                .with_context(|| format!("party body for character {owner:?}"))?;
            output.models.push(render);
            if self.assets.enemies.settings.celebrate {
                performances.extend(battle::victory::prepare_with_motions(
                    files,
                    &self.assets.victory,
                    owner.clone(),
                    current.costume.clone(),
                    &mut body,
                    input.body.victory_motions.as_deref(),
                )?);
            }
            if let Some(form) = input.form() {
                if let Some(weapon) = &form.weapon {
                    body.weapons
                        .extend(self.equip(output, weapon, Fitting::Weapon)?);
                }
            } else {
                for (item, captured) in &input.equipment {
                    let weapons = if let Some((weapon, fitting)) = attachment(captured) {
                        let weapons = self.equip(output, weapon, fitting).with_context(|| {
                            format!("equipment item {item} for character {owner:?}")
                        })?;
                        if carried[usize::from(fitting == Fitting::Shield)] == Some(item) {
                            body.weapons.extend(weapons.iter().cloned());
                        }
                        weapons
                    } else {
                        // A nonvisual weapon keeps the body's contact joints.
                        body.weapon_fallbacks
                            .clone_from(&input.body.source.body.attachments);
                        Vec::new()
                    };
                    body.equipment.insert(item.clone(), weapons);
                }
            }
            Some(body)
        } else {
            None
        };
        // Draw even when an optional body failed. Props replace artwork only;
        // a later equipment change restores the real inventory weapon.
        if let Outfit::Costume(Some((one_in, weapon))) = &input.outfit
            && random.next_u32().is_multiple_of(u32::from(one_in.get()))
            && let Some(model) = &mut body
        {
            let prop = self.equip(output, weapon, Fitting::Weapon)?;
            let weapons = &mut model.weapons;
            if let Some(item) = carried[0] {
                let current = model
                    .equipment
                    .get(item)
                    .context("equipped weapon is not prepared")?;
                weapons.retain(|weapon| !current.iter().any(|part| Arc::ptr_eq(weapon, part)));
            }
            weapons.extend(prop);
        }
        Ok(body.map(Arc::new))
    }
}

impl Assets {
    pub(super) fn prepare_party<'a>(
        &'a self,
        options: &PrepareOptions,
        art: &mut Artwork<'_>,
        cosmetic_random: &mut Random,
        sound: &mut ResolveSound<'_>,
    ) -> Result<Roster<'a>> {
        let party = &self.party;
        let table = self.rules.party.as_ref();
        let mut rows = Vec::with_capacity(self.party_actors.len() + self.enemies.spawns.len());
        let mut performances = Vec::new();
        let mut actors = Vec::with_capacity(self.party_actors.len());
        // A transformed Colette uses the form's voice and rig, even after gaining wings.
        let colette_transformed = self
            .party_actors
            .iter()
            .any(|a| a.form().is_some() && a.role == Some(Character::Colette));
        let angel_progress =
            u32::try_from(options.colette_state).context("negative Colette state")?;
        let colette_state = if colette_transformed {
            ColetteState::Normal
        } else {
            ColetteState::from(angel_progress)
        };
        let colette_has_wings = colette_state != ColetteState::Normal;
        use symphonia_constants::StoryFlag::{PreseaDefaultCostumeEnabled, RegalFullNameRevealed};
        let victory_story_flags = [RegalFullNameRevealed, PreseaDefaultCostumeEnabled]
            .map(|flag| options.event_flags.contains(&flag.raw()));
        let [_, presea_recovered] = victory_story_flags;
        let devils_arms_unlocked =
            crate::menu::stats::Projection::scaling_unlocked(&options.event_flags);
        let mut event_bodies = BTreeMap::new();
        let mut postures = Vec::new();
        let mut ex_sources = ExSources::default();
        use resonance_events::battle::Rules;
        let rules = &self.party.battle_rules;
        let floor_bonus = |increase, decrease| {
            i8::from(rules.modifiers & increase != 0) - i8::from(rules.modifiers & decrease != 0)
        };
        let adjustments = resonance_battle::CombatAdjustments {
            attack: rules.attack_adjustment,
            defense: rules.defense_adjustment,
            intelligence: rules.intelligence_adjustment,
            attack_quarters: floor_bonus(Rules::ATTACK_UP, Rules::ATTACK_DOWN),
            defense_eighths: floor_bonus(Rules::DEFENSE_UP, Rules::DEFENSE_DOWN),
            // Both floor flags reduce accuracy, even the one labelled as an increase.
            accuracy_quarters: u8::from(rules.modifiers & Rules::ACCURACY_UP != 0)
                + u8::from(rules.modifiers & Rules::ACCURACY_DOWN != 0),
        };
        let formation: Vec<_> = self
            .party_actors
            .iter()
            .filter_map(|input| input.role.map(u8::from))
            .collect();
        self.party_actors
            .iter()
            .map(|row| &row.character)
            .eq(party
                .formation
                .iter()
                .take(resonance_battle::PARTY_CAPACITY))
            .require("learning roster differs from formation")?;
        for (slot, input) in self.party_actors.iter().enumerate() {
            let character = &input.character;
            let member = party
                .members
                .get(input.member)
                .filter(|saved| &saved.character == character)
                .context("missing learning member")?;
            let id = ActorId::from_index(slot)?;
            let settings = table.member(character)?;
            let profile = &settings.profile.body;
            let mut fighter = Fighter {
                id,
                assets: self,
                input,
                member,
                rig: PartyArt::combat(settings, input, options, colette_has_wings),
                primary: Vec::new(),
                skills: Default::default(),
                temporary: BTreeMap::new(),
            };
            let (mut actor, mut setup) =
                fighter.actor(&formation, devils_arms_unlocked, &mut ex_sources)?;
            let training = battle::learning::training(
                &self.rules.techniques,
                party,
                member,
                &actor,
                angel_progress,
            )?;
            setup.repertoire = resonance_battle::learning::Repertoire::new(training);
            actor.combat_adjustments = adjustments;
            let start = art.models.len();
            let first = performances.len();
            let model = fighter.body(&actor, art, cosmetic_random, &mut performances)?;
            let native_role = input.role;
            let original = native_role.filter(|_| input.form().is_none());
            // Keep the story model's own face, costume and equipped weapons.
            // Its clips are bound from the event scripts after preparation.
            if let Some((source, original)) = input.form().and_then(|f| f.event_body.as_deref()) {
                let initial = model.as_ref().context("missing battle form model")?.initial;
                let rig = PartyArt::scripted(original, source, native_role, &options.event_flags);
                let mut story = Artwork::new(art.files, art.cache, art.next);
                let (mut native, body) = rig.body(&self.files, story.resource(), initial)?;
                let carried = member
                    .carried_items()
                    .into_iter()
                    .flatten()
                    .filter_map(|item| input.equipment.get(item).map(Arc::as_ref));
                rig.wear(&mut story, &mut native, carried)?;
                event_bodies.insert(
                    character.clone(),
                    (original.profile.model_scale, Arc::new(native)),
                );
                // The event draws before the combat model but receives later
                // resource IDs. Its detached artwork never publishes trails.
                story.models.push(body);
                art.next = story.next;
                art.models.splice(start..start, story.models);
            }
            actor.neutral_portrait = match original {
                Some(Character::Colette) => colette_state == ColetteState::Sealed,
                Some(Character::Presea) => !presea_recovered,
                _ => false,
            };
            setup.floating_backstep = fighter.rig.apply_wings(&mut actor);
            if self.events.is_some() && native_role == Some(Character::Kratos) {
                actor.availability = resonance_battle::ActorAvailability::Absent;
            }
            setup.entry_target = Some(table.target_strategy(character, member.strategy[0])?);
            for performance in &performances[first..] {
                for (_, event) in performance.timeline.iter().flatten() {
                    if let Some(cue) = event.sound() {
                        sound(cue)?.context("victory sound is unavailable")?;
                    }
                }
            }

            postures.push(battle::victory::prepare_posture(
                &self.files,
                character.clone(),
                model.as_deref(),
            )?);
            actors.push((id, character.clone()));
            setup.model = model;
            rows.push(ActorRow {
                id,
                actor,
                owner: Owner::Party(fighter),
                profile,
                setup,
            });
        }
        let results = battle::results::Setup {
            enemies: Vec::with_capacity(self.enemies.spawns.len()),
            species_history: party.battles.species_history,
            formation_drops: self.enemies.formation_drops.clone(),
            level_difference: 0,
            actors,
            formation: self.setup.formation()?.clone(),
            formation_count: self.setup.formations()?.len(),
            hunting_symbol: options.hunting_symbol.clone(),
            style: self.enemies.settings,
            lineups: self.lineups.clone(),
            fixed_result_view: self.stage.fixed_result_view,
            story: options
                .story
                .try_into()
                .context("negative battle story progress")?,
            colette_state,
            victory_story_flags,
            devils_arms_unlocked,
            groups: Vec::new(),
            performances,
            postures,
            victory_voices: BTreeMap::new(),
        };
        Ok(Roster {
            rows,
            event_bodies,
            ex_sources,
            results,
            passive_effects: Vec::new(),
        })
    }

    pub(super) fn prepare_enemies<'a>(
        &'a self,
        options: &PrepareOptions,
        difficulty: Difficulty,
        art: &mut Artwork<'_>,
        roster: &mut Roster<'a>,
        resources: &mut Resources<'_>,
        random: &mut Random,
        cosmetic_random: &mut Random,
    ) -> Result<()> {
        let rows = &mut roster.rows;
        let results = &mut roster.results;
        let mut enemy_resources = BTreeMap::new();
        let mut enemy_entry_rows = Vec::new();
        for (spawn_index, spawn) in self.enemies.spawns.iter().enumerate() {
            let input = &self.enemies.resources[spawn.resource];
            let enemy_slot = input.slot;
            let enemy = &input.resource;
            let monster = &enemy.monster;
            let source = &input.definition;
            let resource = *enemy_resources
                .entry(enemy_slot)
                .or_insert_with(|| art.resource());
            if let Some(reason) = &spawn.unsupported_reason {
                anyhow::bail!("{reason}");
            }
            let id = ActorId::from_index(rows.len())?;
            let mut actor = battle::enemy::spawn(
                monster,
                source,
                spawn.variant,
                difficulty,
                source.actions.policy.fixed_hp,
                &self.rules.recoil,
            )?;
            if let Some(knowledge) = self.party.monsters.get(&enemy.monster_key) {
                actor.weakness_known |= knowledge.scanned || knowledge.weakness_known;
                actor.resistance_known |= knowledge.scanned || knowledge.resistance_known;
            }
            let (model, weapon_groups) = if let Some(captured) = &input.model {
                let rig = EnemyArt {
                    captured,
                    rules: source,
                    spawn_index,
                    effects: input.effects.as_deref(),
                };
                let entrance = Entrance {
                    settings: &self.rules.party.entry,
                    motions: &input.motions,
                    spawn,
                    random: cosmetic_random,
                };
                rig.body(art, &actor, resource, Some(entrance))?
            } else {
                (None, Vec::new())
            };
            actor.target_excluded = source.profile.hosted_body.is_some();
            results.species_history.record(actor.species);
            for rule in &source.actions.policy.normalize_affinities {
                if rule
                    .flags
                    .iter()
                    .all(|flag| options.event_flags.contains(flag))
                {
                    if rule.neutral {
                        actor.equipment.affinities[0] = resonance_battle::Affinity::Normal;
                    }
                    for element in &rule.elements {
                        actor.equipment.affinities[*element as usize + 1] =
                            resonance_battle::Affinity::Normal;
                    }
                }
            }
            enemy_entry_rows.push(source.entry_row);
            results.enemies.push(battle::results::PreparedEnemy {
                actor: id,
                level: actor.equipment.stats.level,
                grade: monster.grade,
                steal: monster.steal.clone(),
                steal_chance: monster.steal_chance,
                reward: battle::rewards::EnemyReward::from_monster(
                    &enemy.monster_key,
                    monster,
                    spawn.variant,
                )?,
            });
            // Select each emitter with its actor. A reserve's alternate weapon
            // does not activate a private effect unless a spawn equips it.
            let mut passive = |member, interval, idle_only, weapon| -> Result<()> {
                roster
                    .passive_effects
                    .push(resonance_battle::PassiveEffect {
                        actor: id,
                        appearance: resources.enemy_effect(input.slot, member)?,
                        interval,
                        idle_only,
                        weapon,
                    });
                Ok(())
            };
            let profile = &source.profile;
            for effect in &profile.passive_effects {
                passive(effect.program, effect.interval, false, None)?;
            }
            if let Some(effect) = &profile.idle_effect {
                passive(effect.program, effect.interval, true, None)?;
            }
            for weapon in model.iter().flat_map(|model| &model.weapons) {
                if let (Some(interval), Some(slot)) = (weapon.effect_interval, weapon.slot) {
                    passive(
                        u16::from(slot.0),
                        interval,
                        false,
                        Some(weapon.primary_resource()),
                    )?;
                }
            }
            rows.push(ActorRow {
                actor,
                id,
                owner: Owner::Enemy {
                    input,
                    variant: spawn.variant,
                    weapon_groups,
                },
                profile: &profile.body,
                setup: resonance_battle::ActorSetup {
                    entry_target: Some(
                        source
                            .target_strategy
                            .context("unsupported enemy target strategy")?,
                    ),
                    model,
                    movement_effect: if let Some(effect) = profile.movement_effect {
                        Some((
                            resources.enemy_effect(input.slot, effect.program)?,
                            effect.interval,
                        ))
                    } else {
                        None
                    },
                    ..Default::default()
                },
            });
        }
        // All targets use the same history, including every spawn in this encounter.
        for row in rows.iter_mut() {
            row.actor.species_encounters = results.species_history.count(row.actor.species);
        }
        let enemy_positions = super::super::placement::enemy_positions(
            &self.enemies.spawns,
            &enemy_entry_rows,
            || random.next_u16(),
        )?;
        for (row, [x, z]) in rows[self.party_actors.len()..]
            .iter_mut()
            .zip(enemy_positions)
        {
            row.actor.position[0] = x;
            row.actor.position[2] = z;
        }
        results.level_difference =
            resonance_battle::PreparedBattle::level_difference(rows.iter().map(|row| &row.actor));
        Ok(())
    }
}
