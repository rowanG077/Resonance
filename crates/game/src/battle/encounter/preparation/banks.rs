use super::*;

impl Artwork<'_> {
    /// Particle model bindings in scene banks suppress body attachments.
    /// The shared technique bank and enemy banks retain those nodes.
    fn bank_models(
        &mut self,
        bank: Option<&SourceBank>,
        scene: bool,
    ) -> Result<BTreeMap<u8, PreparedEffectModel>> {
        let mut prepared = BTreeMap::new();
        for (&slot, part) in bank
            .and_then(|b| b.art.as_ref())
            .into_iter()
            .flat_map(|art| &art.models)
        {
            if let Some((model, mut render)) =
                render::effect_model(self.files, part, self.handles.resource(), false, self.cache)?
            {
                if scene {
                    render.suppressed_nodes =
                        render::suppressed_body_nodes(&part.rig.skeleton, false);
                }
                prepared.insert(slot, model);
                self.models.push(render);
            }
        }
        Ok(prepared)
    }

    pub(super) fn scene_bank(&mut self, bank: &Arc<SourceBank>) -> Result<EffectResource> {
        Ok(EffectResource {
            bank: Some(bank.clone()),
            resource: self.handles.resource(),
            models: self.bank_models(Some(bank), true)?,
            members: Vec::new(),
        })
    }
}

impl Assets {
    pub(super) fn temporary_weapons<'a>(
        &'a self,
        art: &mut Artwork<'_>,
        team: &mut PartySetup<'a>,
    ) -> Result<(UnisonWeapons, SkillWeapons)> {
        let rows = &team.rows;
        let mut fit = |slot: usize,
                       source: &'a battle_model::Weapon,
                       weapon: &battle_model::Weapon,
                       attachment|
         -> Result<Weapons> {
            let mut prepared = self.prepare_weapon(
                attachment,
                rows[slot].profile,
                &self.party_actors[slot].source,
                weapon,
                false,
                &mut art.handles,
            )?;
            art.models.append(&mut prepared.models);
            art.render_trails.append(&mut prepared.render_trails);
            team.primary_weapons[slot].record(&prepared.weapons, source);
            Ok(prepared.weapons)
        };
        let mut unison_weapons = BTreeMap::new();
        let requests = self
            .unison_plan
            .weapon_requests(&self.unison.combinations, |slot| rows[slot].model.is_some());
        for (scene_key, slots) in requests {
            let single = self.scenes[scene_key]
                .choreography
                .weapon
                .as_ref()
                .context("missing combination weapon")?;
            for (slot, duplicate) in slots {
                let mut weapon = std::borrow::Cow::Borrowed(single);
                if duplicate {
                    let weapon = weapon.to_mut();
                    let part = weapon
                        .parts
                        .get(&0)
                        .context("missing first combination weapon part")?
                        .clone();
                    weapon.parts.insert(1, part);
                    if let Some(trail) = weapon.trails.get(&0).cloned() {
                        weapon.trails.insert(1, trail);
                    }
                    if let Some(animation) = weapon.uv_animation.get(&0).cloned() {
                        weapon.uv_animation.insert(1, animation);
                    }
                }
                let weapons = fit(
                    slot,
                    single,
                    &weapon,
                    battle_profile::WeaponAttachment::ByPart,
                )?;
                unison_weapons
                    .entry(slot)
                    .or_insert_with(BTreeMap::new)
                    .insert((scene_key.clone(), duplicate), weapons);
            }
        }
        let mut skill_weapons = BTreeMap::new();
        for (&id, selected) in &self.arte_scenes {
            let resonance_battle::ArteScene::Skill(catalogue) = id else {
                continue;
            };
            let Some(weapon) = &selected.choreography.weapon else {
                continue;
            };
            let (key, arte) = self.catalogue.entries().entry(usize::from(catalogue))?;
            for (slot, input) in self.party_actors.iter().enumerate() {
                if !self.catalogue.learned_by(&input.character)?.contains(key)
                    || !self.actions.get(&arte.action).is_ok_and(|action| {
                        battle::authored::equips_skill_weapon(action, &input.action_profile)
                    })
                {
                    continue;
                }
                let weapons = fit(slot, weapon, weapon, input.weapon_attachment)?;
                skill_weapons.insert((input.character.clone(), catalogue), weapons);
            }
        }

        Ok((unison_weapons, skill_weapons))
    }

    /// The thrown weapon follows the primary slot across equipment swaps.
    /// Allocate these models after techniques, in the same order as fitting.
    fn weapon_variants(
        &self,
        art: &mut Artwork<'_>,
        team: &PartySetup<'_>,
    ) -> Result<BTreeMap<usize, Arc<BTreeMap<ResourceId, PreparedEffectModel>>>> {
        let mut owners = BTreeMap::new();
        for (slot, primary) in team.primary_weapons.iter().enumerate() {
            if self.party_actors[slot].weapon_models.is_empty() || team.rows[slot].model.is_none() {
                continue;
            }
            let mut variants = BTreeMap::new();
            for &(resource, source) in &primary.0 {
                let part = source
                    .parts
                    .get(&0)
                    .context("thrown primary weapon artwork is missing")?;
                if let Some((model, render)) = render::effect_model(
                    &self.files,
                    part,
                    art.handles.resource(),
                    true,
                    &self.effect_models,
                )? {
                    variants.insert(resource, model);
                    art.models.push(render);
                }
            }
            owners.insert(slot, Arc::new(variants));
        }
        Ok(owners)
    }

    fn enemy_banks(&self, art: &mut Artwork<'_>) -> Result<BTreeMap<u8, EffectResource>> {
        let mut enemy_banks = BTreeMap::new();
        for input in &self.enemy_inputs {
            let bank = input.effects.as_ref();
            let definition = &input.definition;

            let resource = art.handles.resource();
            let prepared = art.bank_models(bank.map(Arc::as_ref), false)?;
            let mut members: BTreeSet<_> = definition
                .profile
                .passive_effects
                .iter()
                .map(|effect| effect.program)
                .collect();
            members.extend(definition.profile.idle_effect.map(|effect| effect.program));
            members.extend(
                definition
                    .profile
                    .movement_effect
                    .map(|effect| effect.program),
            );
            if let Some(resonance_content::battle_action::EnemyBehavior::ActionWeapons {
                effect,
                ..
            }) = &definition.actions.policy.behavior
            {
                members.insert(*effect);
            }
            if let Some(model) = &input.model {
                members.extend(model.source.uv_animation.iter().filter_map(
                    |(&slot, animation)| {
                        animation
                            .effect_every_ticks
                            .is_some()
                            .then_some(u16::from(slot))
                    },
                ));
                if model.source.weapon_variants.values().any(|variant| {
                    variant
                        .animation
                        .as_ref()
                        .is_some_and(|animation| animation.effect_every_ticks.is_some())
                }) {
                    members.insert(0);
                }
            }
            enemy_banks.insert(
                input.slot,
                EffectResource {
                    bank: bank.cloned(),
                    resource,
                    members: members.into_iter().collect(),
                    models: prepared,
                },
            );
        }

        Ok(enemy_banks)
    }

    pub(super) fn prepare_banks(
        &self,
        art: &mut Artwork<'_>,
        team: &PartySetup<'_>,
        techniques_id: ResourceId,
        feedback: &mut battle::feedback::Feedback,
    ) -> Result<Banks> {
        let technique_models = art.bank_models(self.technique_effects.as_deref(), false)?;
        let variants = self.weapon_variants(art, team)?;
        let hammer_effect = technique_models.contains_key(&HAMMER_MODEL).then_some(
            resonance_battle::EffectAppearance {
                resource: techniques_id,
                member: TechniqueEffect::Hammer.raw(),
            },
        );
        feedback.hammer = hammer_effect;

        let enemy_effects = self.enemy_banks(art)?;
        // A scene may have several names, with one render resource per source bank.
        let mut prepared_banks = BTreeMap::<_, EffectResource>::new();
        let mut prepare = |bank: &Arc<SourceBank>| -> Result<EffectResource> {
            use std::collections::btree_map::Entry;
            Ok(match prepared_banks.entry(Arc::as_ptr(bank)) {
                Entry::Occupied(entry) => entry.get().clone(),
                Entry::Vacant(entry) => entry.insert(art.scene_bank(bank)?).clone(),
            })
        };
        let arte_scenes = scenes(&self.arte_scenes, &mut prepare)?;
        let authored_effects = self
            .authored_effects
            .iter()
            .map(|(key, bank)| Ok((key.clone(), prepare(bank)?)))
            .collect::<Result<_>>()?;
        let unison_scenes = scenes(&self.scenes, &mut prepare)?;
        let presentation_effects = self
            .presentation_effects
            .iter()
            .map(|(key, bank)| Ok((key.clone(), prepare(bank)?)))
            .collect::<Result<_>>()?;
        let mut thrown_weapons = Vec::new();
        for (owner, variants) in variants {
            for &(skill, model_slot) in &self.party_actors[owner].weapon_models {
                let resource = if let Some(id) = skill {
                    let bank = arte_scenes
                        .get(&resonance_battle::ArteScene::Skill(id))
                        .and_then(|scene| scene.bank.as_ref())
                        .context("equipped-weapon skill scene needs an effect bank")?;
                    ensure!(
                        !bank.models.contains_key(&model_slot),
                        "equipped weapon overlaps a local skill scene model"
                    );
                    bank.resource
                } else {
                    ensure!(
                        !technique_models.contains_key(&model_slot),
                        "equipped weapon overlaps a shared technique model"
                    );
                    techniques_id
                };
                thrown_weapons.push(ThrownWeapon {
                    resource,
                    model_slot,
                    owner,
                    variants: Arc::clone(&variants),
                });
            }
        }

        Ok(Banks {
            techniques: EffectResource {
                bank: self.technique_effects.clone(),
                resource: techniques_id,
                members: hammer_effect.iter().map(|effect| effect.member).collect(),
                models: technique_models,
            },

            enemy_effects,
            arte_scenes,
            authored_effects,
            unison_scenes,
            presentation_effects,
            thrown_weapons,
        })
    }

    pub(super) fn ambient_effect(
        &self,
        handles: &mut Handles,
        action_resources: &mut battle::ActionResources,
    ) -> Result<Option<resonance_battle::AmbientEffect>> {
        let ambient_effect = if let Some(interval) = self.stage.recurring_interval {
            let resource = handles.resource();
            action_resources.effect(EffectResource {
                bank: self.stage_effects.clone(),
                resource,
                members: vec![1],
                models: BTreeMap::new(),
            })?;
            Some(resonance_battle::AmbientEffect {
                appearance: resonance_battle::EffectAppearance {
                    resource,
                    member: 1,
                },
                interval,
                translation: self.stage.translation,
                yaw_degrees: self.stage.yaw_degrees,
            })
        } else {
            None
        };
        Ok(ambient_effect)
    }

    pub(super) fn compile_effects(
        &self,
        action_resources: &battle::ActionResources,
        thrown_weapons: Vec<ThrownWeapon>,
        ids: &[ActorId],
        sound: &mut ResolveSound<'_>,
    ) -> Result<Vec<resonance_battle::EffectBank>> {
        let mut effect_banks = action_resources.prepare_effects(
            &self.effect_programs,
            &mut |id| (sound)(battle::voice::Sound::Cue(id)),
            self.files.diagnostics(),
        )?;
        for ThrownWeapon {
            resource,
            model_slot,
            owner,
            variants,
        } in thrown_weapons
        {
            // Only banks with requested effects are compiled. A cut-in alone needs no model.
            if let Some(bank) = effect_banks
                .iter_mut()
                .find(|bank| bank.resource() == resource)
            {
                bank.bind_weapon_models(model_slot, ids[owner], WeaponSlot(0), variants);
            }
        }

        Ok(effect_banks)
    }
}

fn scenes<K: Clone + Ord>(
    inputs: &BTreeMap<K, EncounterScene<Option<Arc<SourceBank>>>>,
    prepare: &mut impl FnMut(&Arc<SourceBank>) -> Result<EffectResource>,
) -> Result<SceneBanks<K>> {
    inputs
        .iter()
        .map(|(key, scene)| {
            let scene = scene.map_bank(|bank| bank.as_ref().map(&mut *prepare).transpose())?;
            Ok((key.clone(), scene))
        })
        .collect()
}
