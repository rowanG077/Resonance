use super::*;

impl Fighter<'_> {
    pub(super) fn entry_setup(
        &self,
        loadout: &Loadout,
        resource: ResourceId,
        random: &mut Random,
    ) -> Result<Setup> {
        let input = self.input;
        let character = &input.character;
        let member = self.member;
        let health = (i32::from(member.hp), loadout.attributes.max_hp);
        let initial = entry::initial_playback(
            random,
            &self.assets.rules.party.entry,
            &self.settings.profile.body,
            resonance_battle::Side::Party,
            &input.motions,
            health,
            member.ailments.petrified,
        )
        .with_context(|| format!("initial playback for character {character:?}"));
        let initial = self
            .assets
            .files
            .diagnostics()
            .attempt("party entry pose", initial)?;
        Ok(Setup {
            position: input.position,
            heading: 0.,
            model: initial.map(|initial| model::ModelSetup::new(resource, initial)),
        })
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
            .any(|a| a.form_unison.is_some() && a.role == Some(Character::Colette));
        let angel_progress =
            u32::try_from(options.colette_state).context("negative Colette state")?;
        let colette_state = if colette_transformed {
            ColetteState::Normal
        } else {
            ColetteState::from(angel_progress)
        };
        let colette_has_wings = colette_state != ColetteState::Normal;
        let [_, presea_recovered] = options.victory_story_flags;
        let mut event_bodies = BTreeMap::new();
        let mut postures = Vec::new();
        let mut ex_sources = BTreeMap::new();
        let victory = self.enemies.settings.celebrate.then_some(&self.victory);
        let rules = self.party_rules(options.devils_arms_unlocked, victory);
        for (slot, input) in self.party_actors.iter().enumerate() {
            let character = input.character.clone();
            let mut fighter = self.fighter(slot)?;
            let settings = fighter.settings;
            let profile = &settings.profile.body;
            let member = fighter.member;
            let native_role = input.role;
            let original = native_role.filter(|_| member.battle_form().is_none());
            let resource = art.next;
            let start = art.models.len();
            let mut prepared = fighter.prepare(Placement::Entry(cosmetic_random), art, &rules)?;
            if let Some(eyes) = original.and_then(|role| {
                resonance_content::appearance::forced_face(role.into(), options.colette_state)
            }) && let Some(model) = &mut prepared.model
            {
                Arc::make_mut(model).forced_eye_frame = Some(eyes);
            }
            // Keep the story model's own face, costume and equipped weapons.
            // Its clips are bound from the event scripts after preparation.
            let native_body = if let Some((source, profile, attachment)) =
                input.event_body.as_deref()
            {
                let mut actor = prepared.actor.clone();
                actor.body.scale = profile.model_scale;
                let initial = prepared
                    .model
                    .as_ref()
                    .context("missing battle form model")?
                    .initial;
                let setup = model::ModelSetup::new(art.resource(), initial);
                let rig = PartyArt {
                    profile,
                    source,
                    attachment: *attachment,
                };
                let (mut native, body) = rig.body(&self.files, BTreeMap::new(), &actor, setup)?;
                let combat_end = art.models.len();
                let combat_trails = art.render_trails.len();
                for (slot, fitting) in [(0, Fitting::Weapon), (5, Fitting::Shield)] {
                    if let Some(item) = &member.equipment[slot]
                        && let Some((weapon, _)) = input
                            .equipment
                            .get(item)
                            .and_then(|gear| super::attachment(gear))
                    {
                        let parts = rig.fit(art, weapon, fitting)?;
                        native.weapons.extend(parts);
                    }
                }
                // Story clips use the native equipment without combat trails.
                art.render_trails.truncate(combat_trails);
                event_bodies.insert(character.clone(), (profile.model_scale, Arc::new(native)));
                art.models.push(body);
                // Story models are published before this slot's combat models.
                let count = art.models.len() - combat_end;
                art.models[start..].rotate_right(count);
                art.models.get_mut(start + count - 1)
            } else if member.battle_form().is_some() {
                None
            } else {
                art.models[start..]
                    .iter_mut()
                    .find(|body| body.resource == resource)
            };
            if let Some(body) = native_body {
                CostumeDetails::new(native_role, &options.event_flags).apply(body);
            }
            prepared.actor.neutral_portrait = match original {
                Some(Character::Colette) => colette_state == ColetteState::Sealed,
                Some(Character::Presea) => !presea_recovered,
                _ => false,
            };
            if original == Some(Character::Colette) && colette_has_wings {
                prepared.actor.body.center_offset[1] += COLETTE_WING_CENTER_RISE;
            }
            if self.events.is_some() && native_role == Some(Character::Kratos) {
                prepared.actor.availability = resonance_battle::ActorAvailability::Absent;
            }
            let strategy = table.target_strategy(&character, member.strategy[0])?;
            let member = prepared;
            for performance in member.performances {
                for (_, event) in performance.timeline.iter().flatten() {
                    if let Some(cue) = event.sound() {
                        sound(cue)?.context("victory sound is unavailable")?;
                    }
                }
                performances.push(performance);
            }

            postures.push(battle::victory::prepare_posture(
                &self.files,
                member.character.clone(),
                member.model.as_deref(),
            )?);
            for (effect, key) in member.effects {
                ex_sources.entry(effect).or_insert(key);
            }
            let id = fighter.id;
            actors.push((id, member.character));
            rows.push(ActorRow {
                id,
                actor: member.actor,
                owner: Owner::Party(fighter),
                profile,
                strategy,
                setup: resonance_battle::ActorSetup {
                    floating_backstep: original == Some(Character::Colette) && colette_has_wings,
                    ..member.setup
                },
                model: member.model,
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
            victory_story_flags: options.victory_story_flags,
            devils_arms_unlocked: options.devils_arms_unlocked,
            groups: Vec::new(),
            performances,
            postures,
            victory_voices: BTreeMap::new(),
        };
        Ok(Roster {
            rows,
            event_bodies,
            ex_sources,
            angel_progress,
            results,
            passive_effects: Vec::new(),
        })
    }

    pub(super) fn prepare_enemies<'a>(
        &'a self,
        options: &PrepareOptions,
        art: &mut Artwork<'_>,
        roster: &mut Roster<'a>,
        enemy_banks: &[EffectResource],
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
            let prepared = self.enemy_member(spawn_index, resource, art, cosmetic_random)?;
            let id = ActorId::from_index(rows.len())?;
            let mut actor = prepared.actor;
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
            let model = prepared.model;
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
            let appearance = |member| EffectAppearance {
                resource: enemy_banks[spawn.resource].resource,
                member,
            };
            let mut passive = |member, interval, idle_only, weapon| {
                roster
                    .passive_effects
                    .push(resonance_battle::PassiveEffect {
                        actor: id,
                        appearance: appearance(member),
                        interval,
                        idle_only,
                        weapon,
                    })
            };
            let profile = &source.profile;
            for effect in &profile.passive_effects {
                passive(effect.program, effect.interval, false, None);
            }
            if let Some(effect) = &profile.idle_effect {
                passive(effect.program, effect.interval, true, None);
            }
            for weapon in model.iter().flat_map(|model| &model.weapons) {
                if let (Some(interval), Some(slot)) = (weapon.effect_interval, weapon.slot) {
                    passive(
                        u16::from(slot.0),
                        interval,
                        false,
                        Some(weapon.primary_resource()),
                    );
                }
            }
            rows.push(ActorRow {
                actor,
                id,
                owner: Owner::Enemy {
                    input,
                    variant: spawn.variant,
                    weapon_groups: prepared.weapon_groups,
                },
                profile: &profile.body,
                strategy: source
                    .target_strategy
                    .context("unsupported enemy target strategy")?,
                model,
                setup: resonance_battle::ActorSetup {
                    target_excluded: source.profile.hosted_body.is_some(),
                    movement_effect: profile
                        .movement_effect
                        .map(|effect| (appearance(effect.program), effect.interval)),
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
        let average = |rows: &[ActorRow<'_>]| {
            rows.iter()
                .map(|r| i32::from(r.actor.equipment.stats.level))
                .sum::<i32>()
                / rows.len() as i32
        };
        let (party, enemies) = rows.split_at(self.party_actors.len());
        results.level_difference = (average(party) - average(enemies)).clamp(-8, 8) as i8;
        Ok(())
    }
}
