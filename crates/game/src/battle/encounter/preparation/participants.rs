use super::*;

impl Assets {
    pub(super) fn prepare_party<'a>(
        &'a self,
        menus: &'a MenuData,
        options: &PrepareOptions,
        art: &mut Artwork<'_>,
        cosmetic_random: &mut Random,
        sound: &mut ResolveSound<'_>,
    ) -> Result<PartySetup<'a>> {
        let party = &self.party;
        let table = &self.party_profiles;
        let Artwork {
            handles,
            models,
            render_trails,
            ..
        } = art;
        let mut rows = Vec::with_capacity(self.party_actors.len() + self.enemies.spawns.len());
        let mut performances = Vec::new();
        // A transformed Colette uses the form's voice and rig, even after gaining wings.
        let colette_transformed = self.party_actors.iter().any(|a| {
            a.form_unison.is_some()
                && self
                    .native_role(&a.character)
                    .is_ok_and(|role| role == Some(Character::Colette))
        });
        let angel_progress =
            u32::try_from(options.colette_state).context("negative Colette state")?;
        let colette_state = if colette_transformed {
            ColetteState::Normal
        } else {
            ColetteState::from(angel_progress)
        };
        let colette_has_wings = colette_state != ColetteState::Normal;
        let [_, presea_recovered] = options.victory_story_flags;
        let mut equipment = Vec::new();
        let mut primary_weapons = Vec::new();
        let mut event_bodies = BTreeMap::new();
        let mut postures = Vec::new();
        let mut ex_sources = BTreeMap::new();
        for (slot, input) in self.party_actors.iter().enumerate() {
            let character = input.character.clone();
            let original = self.native_role(&character)?;
            let settings = table.member(&character)?;
            let profile = &settings.profile.body;
            let member = party.member(&character).context("missing party member")?;
            let native_role = original;
            let original = original.filter(|_| member.battle_form().is_none());
            let loadout = battle::party::profile_loadout(menus, member, settings.combat)?;
            for key in member.equipped_ex(&menus.ex_skills) {
                for &effect in &menus.ex_skills.skills[key].effects {
                    ex_sources.entry(effect).or_insert(key);
                }
            }
            let motions = &input.motions;
            let initial = self.files.diagnostics().attempt(
                "party entry pose",
                entry::initial_playback(
                    cosmetic_random,
                    &table.entry,
                    profile,
                    resonance_battle::Side::Party,
                    motions,
                    (i32::from(member.hp), loadout.attributes.max_hp),
                    member.ailments.petrified,
                )
                .with_context(|| format!("initial playback for character {character:?}")),
            )?;
            let resource = handles.resource();
            let setup = battle::party::Setup {
                position: input.position,
                heading: 0.,
                model: initial.map(|initial| model::ModelSetup {
                    resource,
                    initial,
                    suppress_root_translation: [false; 3],
                }),
            };
            let mut prepared = self.prepare_party_member(
                menus,
                slot,
                loadout,
                setup,
                options.devils_arms_unlocked,
                handles.resource,
                self.enemies.settings.celebrate.then_some(&self.victory),
            )?;
            let costume = self.select_costume_prop(slot, &mut prepared, cosmetic_random)?;
            let mut primary = PrimaryWeapons::default();
            if let Some(body) = &prepared.model
                && !input.weapon_models.is_empty()
            {
                if let Some(source) = &input.form_weapon {
                    primary.record(&body.weapons, source);
                }
                for (item, weapons) in &prepared.equipment {
                    if !weapons.is_empty() {
                        primary.record(weapons, &self.weapons[item]);
                    }
                }
                if let Some((weapons, source)) = costume.as_ref().zip(input.costume_weapon.as_ref())
                {
                    primary.record(weapons, source);
                }
            }
            primary_weapons.push(primary);
            if let Some(eyes) = original.and_then(|role| {
                resonance_content::appearance::forced_face(role.into(), options.colette_state)
            }) && let Some(model) = &mut prepared.model
            {
                Arc::make_mut(model).forced_eye_frame = Some(eyes);
            }
            handles.resource = prepared.next_resource;
            // Keep the story model's own face, costume and equipped weapons.
            // Its clips are bound from the event scripts after preparation.
            let native_body =
                if let Some((source, profile, attachment)) = input.event_body.as_deref() {
                    let mut actor = prepared.actor.clone();
                    actor.body.scale = profile.model_scale;
                    let setup = model::ModelSetup {
                        resource: handles.resource(),
                        initial: prepared
                            .model
                            .as_ref()
                            .context("missing battle form model")?
                            .initial,
                        suppress_root_translation: [false; 3],
                    };
                    let (mut native, body) = PartyArt {
                        files: &self.files,
                        profile,
                        source,
                    }
                    .body(BTreeMap::new(), &actor, setup)?;
                    for (slot, shield) in [(0, false), (5, true)] {
                        if let Some(weapon) = member.equipment[slot]
                            .as_ref()
                            .and_then(|item| self.weapons.get(item))
                        {
                            let component = self.prepare_weapon(
                                *attachment,
                                profile,
                                source,
                                weapon,
                                shield,
                                handles,
                            )?;
                            models.extend(component.models);
                            Arc::make_mut(&mut native).weapons.extend(component.weapons);
                        }
                    }
                    event_bodies.insert(character.clone(), (profile.model_scale, native));
                    models.push(body);
                    models.last_mut()
                } else if member.battle_form().is_some() {
                    None
                } else {
                    prepared
                        .models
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
            models.append(&mut prepared.models);
            render_trails.append(&mut prepared.render_trails);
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

            equipment.push(member.equipment);
            postures.push(battle::victory::prepare_posture(
                &self.files,
                member.character.clone(),
                member.model.as_deref(),
            )?);
            rows.push(ActorRow {
                actor: member.actor,
                weapon_groups: Vec::new(),
                profile,
                actions: None,
                strategy,
                quick_item: member.loadout.quick_item,
                extended_overlimit: member.loadout.extended_overlimit,
                source: model::ModelSource::Party(character.clone()),
                model: member.model,
                setup: resonance_battle::ActorSetup {
                    floating_backstep: original == Some(Character::Colette) && colette_has_wings,
                    arte_chain_limit: member.loadout.arte_chain_limit,
                    spell_charge: member.loadout.spell_charge,
                    aerial_spells: member.loadout.aerial_spells,
                    ..Default::default()
                },
            });
        }

        Ok(PartySetup {
            rows,
            equipment,
            primary_weapons,
            event_bodies,
            ex_sources,
            performances,
            postures,
            colette_state,
            angel_progress,
        })
    }

    pub(super) fn prepare_enemies<'a>(
        &'a self,
        options: &PrepareOptions,
        art: &mut Artwork<'_>,
        rows: &mut Vec<ActorRow<'a>>,
        enemy_banks: &BTreeMap<u8, EffectResource>,
        random: &mut Random,
        cosmetic_random: &mut Random,
    ) -> Result<EnemySetup> {
        let Artwork {
            handles,
            models,
            render_trails,
            ..
        } = art;
        let mut passive_effects = Vec::new();
        let mut enemy_resources = BTreeMap::new();
        let mut result_enemies = Vec::new();
        let mut species_history = self.party.battles.species_history;
        let mut enemy_entry_rows = Vec::new();
        for (spawn_index, spawn) in self.enemies.spawns.iter().enumerate() {
            let input = &self.enemy_inputs[spawn.resource];
            let enemy_slot = input.slot;
            let enemy = &self.enemies.resources[spawn.resource];
            let monster = &enemy.monster;
            let source = &input.definition;
            let resource = *enemy_resources
                .entry(enemy_slot)
                .or_insert_with(|| handles.resource());
            let prepared = self.prepare_enemy_member(
                spawn_index,
                resource,
                handles.resource,
                cosmetic_random,
            )?;
            handles.resource = prepared.next_resource;
            for model in prepared.models {
                if let Some(existing) = models
                    .iter_mut()
                    .find(|existing| existing.resource == model.resource)
                {
                    match (&mut existing.instances, model.instances) {
                        (
                            render::RenderInstances::Fixed(total),
                            render::RenderInstances::Fixed(count),
                        ) => *total += count,
                        _ => anyhow::bail!("duplicate particle render resource"),
                    }
                } else {
                    models.push(model);
                }
            }
            render_trails.extend(prepared.render_trails);
            let id = ActorId::from_index(rows.len())?;
            let mut actor = prepared.actor;
            species_history.record(actor.species);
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
            result_enemies.push(battle::results::PreparedEnemy {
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
            for (effect, idle_only) in source
                .profile
                .passive_effects
                .iter()
                .map(|effect| (effect, false))
                .chain(
                    source
                        .profile
                        .idle_effect
                        .iter()
                        .map(|effect| (effect, true)),
                )
            {
                passive_effects.push(resonance_battle::PassiveEffect {
                    actor: id,
                    appearance: resonance_battle::EffectAppearance {
                        resource: enemy_banks[&enemy_slot].resource,
                        member: effect.program,
                    },
                    interval: effect.interval,
                    idle_only,
                    weapon: None,
                });
            }
            for weapon in model.iter().flat_map(|model| &model.weapons) {
                if let (Some(interval), Some(slot)) = (weapon.effect_interval, weapon.slot) {
                    passive_effects.push(resonance_battle::PassiveEffect {
                        actor: id,
                        appearance: resonance_battle::EffectAppearance {
                            resource: enemy_banks[&enemy_slot].resource,
                            member: u16::from(slot.0),
                        },
                        interval,
                        idle_only: false,
                        weapon: Some(weapon.primary_resource()),
                    });
                }
            }
            rows.push(ActorRow {
                actor,
                weapon_groups: prepared.weapon_groups,
                quick_item: false,
                extended_overlimit: false,
                profile: &source.profile.body,
                actions: None,
                strategy: source
                    .target_strategy
                    .context("unsupported enemy target strategy")?,
                source: model::ModelSource::Enemy(enemy_slot),
                model,
                setup: resonance_battle::ActorSetup {
                    target_excluded: source.profile.hosted_body.is_some(),
                    movement_effect: source.profile.movement_effect.map(|effect| {
                        (
                            resonance_battle::EffectAppearance {
                                resource: enemy_banks[&enemy_slot].resource,
                                member: effect.program,
                            },
                            effect.interval,
                        )
                    }),
                    ..Default::default()
                },
            });
        }
        // All targets use the same history, including every spawn in this encounter.
        for row in rows.iter_mut() {
            row.actor.species_encounters = species_history.count(row.actor.species);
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
        let level_difference = ((rows
            .iter()
            .take(self.party_actors.len())
            .map(|row| i32::from(row.actor.equipment.stats.level))
            .sum::<i32>()
            / self.party_actors.len() as i32)
            - (result_enemies
                .iter()
                .map(|enemy| i32::from(enemy.level))
                .sum::<i32>()
                / result_enemies.len() as i32))
            .clamp(-8, 8) as i8;

        Ok(EnemySetup {
            enemies: result_enemies,
            species_history,
            passive_effects,
            level_difference,
        })
    }
}
