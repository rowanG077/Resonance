use super::*;

impl Artwork<'_> {
    fn bank_models(
        &mut self,
        bank: Option<&SourceBank>,
        style: render::EffectModel,
    ) -> Result<BTreeMap<u8, PreparedEffectModel>> {
        let mut prepared = BTreeMap::new();
        if let Some(art) = bank.and_then(|b| b.art.as_ref()) {
            for (&slot, part) in &art.models {
                if let Some(model) = self.effect_model(part, style)? {
                    prepared.insert(slot, model);
                }
            }
        }
        Ok(prepared)
    }

    pub(super) fn scene_bank(&mut self, bank: &Arc<SourceBank>) -> Result<EffectResource> {
        Ok(EffectResource {
            bank: Some(bank.clone()),
            resource: self.resource(),
            models: self.bank_models(Some(bank), render::EffectModel::Scene)?,
            members: Vec::new(),
        })
    }
}

impl Assets {
    pub(super) fn temporary_weapons<'a>(
        &'a self,
        art: &mut Artwork<'_>,
        team: &mut PartySetup<'a>,
    ) -> Result<()> {
        let requests = self
            .unison_plan
            .weapon_requests(&self.unison.combinations, |slot| {
                team.rows[slot].model.is_some()
            });
        for (scene_key, slots) in requests {
            let single = self.scenes[scene_key]
                .choreography
                .weapon
                .as_ref()
                .context("missing combination weapon")?;
            for (slot, duplicate) in slots {
                let row = &mut team.rows[slot];
                let Owner::Party(fighter) = &mut row.owner else {
                    anyhow::bail!("temporary weapon requires a party member")
                };
                let mut rig = fighter.input.rig(row.profile);
                rig.attachment = battle_profile::WeaponAttachment::ByPart;
                let weapons = rig.fit(art, single, false, duplicate)?;
                fighter.primary.record(&weapons, single);
                fighter
                    .temporary
                    .insert((scene_key.clone(), duplicate), weapons);
            }
        }
        for (&id, selected) in &self.arte_scenes {
            let resonance_battle::ArteScene::Skill(catalogue) = id else {
                continue;
            };
            let Some(weapon) = &selected.choreography.weapon else {
                continue;
            };
            let (key, arte) = self.catalogue.entries().entry(usize::from(catalogue))?;
            for row in &mut team.rows {
                let Owner::Party(fighter) = &mut row.owner else {
                    continue;
                };
                let input = fighter.input;
                if !self.catalogue.learned_by(&input.character)?.contains(key)
                    || !self.actions.get(&arte.action).is_ok_and(|action| {
                        battle::authored::equips_skill_weapon(action, &input.action_profile)
                    })
                {
                    continue;
                }
                let weapons = input.rig(row.profile).equipment(art, weapon, false)?;
                fighter.primary.record(&weapons, weapon);
                fighter.skills.insert(catalogue, weapons);
            }
        }
        Ok(())
    }

    fn enemy_banks(&self, art: &mut Artwork<'_>) -> Result<BTreeMap<u8, EffectResource>> {
        let mut enemy_banks = BTreeMap::new();
        for input in &self.enemy_inputs {
            let bank = input.effects.as_ref();
            let definition = &input.definition;

            let resource = art.resource();
            let prepared = art.bank_models(bank.map(Arc::as_ref), render::EffectModel::Bank)?;
            let profile = &definition.profile;
            let mut members: BTreeSet<_> = profile
                .passive_effects
                .iter()
                .map(|effect| effect.program)
                .collect();
            members.extend(profile.idle_effect.map(|effect| effect.program));
            members.extend(profile.movement_effect.map(|effect| effect.program));
            if let Some(resonance_content::battle_action::EnemyBehavior::ActionWeapons {
                effect,
                ..
            }) = &definition.actions.policy.behavior
            {
                members.insert(*effect);
            }
            if let Some(model) = &input.model {
                let source = &model.source;
                for (&slot, animation) in &source.uv_animation {
                    if animation.effect_every_ticks.is_some() {
                        members.insert(u16::from(slot));
                    }
                }
                for variant in source.weapon_variants.values() {
                    if let Some(animation) = &variant.animation
                        && animation.effect_every_ticks.is_some()
                    {
                        members.insert(0);
                        break;
                    }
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
        let technique_models =
            art.bank_models(self.technique_effects.as_deref(), render::EffectModel::Bank)?;
        // A thrown weapon follows the primary slot across equipment swaps.
        // Allocate these models after techniques, in the same order as fitting.
        let mut thrown = Vec::new();
        for row in &team.rows {
            let Owner::Party(fighter) = &row.owner else {
                continue;
            };
            let requests = &fighter.input.weapon_models;
            if requests.is_empty() || row.model.is_none() {
                continue;
            }
            let mut variants = BTreeMap::new();
            for &(id, source) in &fighter.primary.0 {
                let part = source
                    .parts
                    .get(&0)
                    .context("thrown primary weapon artwork is missing")?;
                if let Some(model) = art.effect_model(part, render::EffectModel::Equipment)? {
                    variants.insert(id, model);
                }
            }
            thrown.push((row.id, requests, Arc::new(variants)));
        }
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
        let techniques = EffectResource {
            bank: self.technique_effects.clone(),
            resource: techniques_id,
            members: hammer_effect.iter().map(|effect| effect.member).collect(),
            models: technique_models,
        };
        let mut thrown_weapons = Vec::new();
        for (owner, requests, variants) in thrown {
            for &(skill, model_slot) in requests {
                let bank = weapon_bank(&arte_scenes, &techniques, skill)
                    .context("equipped-weapon skill scene needs an effect bank")?;
                if bank.models.contains_key(&model_slot) {
                    let scope = if skill.is_some() {
                        "local skill scene"
                    } else {
                        "shared technique"
                    };
                    anyhow::bail!("equipped weapon overlaps a {scope} model");
                }
                thrown_weapons.push(ThrownWeapon {
                    resource: bank.resource,
                    model_slot,
                    owner,
                    variants: Arc::clone(&variants),
                });
            }
        }

        Ok(Banks {
            techniques,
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
        handles: &mut Artwork<'_>,
        action_resources: &mut battle::ActionResources,
    ) -> Result<Option<resonance_battle::AmbientEffect>> {
        let Some(interval) = self.stage.recurring_interval else {
            return Ok(None);
        };
        let resource = handles.resource();
        action_resources.effect(EffectResource {
            bank: self.stage_effects.clone(),
            resource,
            members: vec![1],
            models: BTreeMap::new(),
        })?;
        Ok(Some(resonance_battle::AmbientEffect {
            appearance: resonance_battle::EffectAppearance {
                resource,
                member: 1,
            },
            interval,
            translation: self.stage.translation,
            yaw_degrees: self.stage.yaw_degrees,
        }))
    }

    pub(super) fn compile_effects(
        &self,
        action_resources: &battle::ActionResources,
        thrown_weapons: Vec<ThrownWeapon>,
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
                bank.bind_weapon_models(model_slot, owner, WeaponSlot(0), variants);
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
