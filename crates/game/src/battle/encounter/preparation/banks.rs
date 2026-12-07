use super::*;

impl Artwork<'_> {
    pub(in crate::battle::encounter) fn reserve_bank(
        &mut self,
        bank: Option<&Arc<SourceBank>>,
    ) -> EffectResource {
        EffectResource {
            bank: bank.cloned(),
            resource: self.resource(),
            models: BTreeMap::new(),
            members: Vec::new(),
        }
    }

    fn bank_models(&mut self, bank: &mut EffectResource, style: render::EffectModel) -> Result<()> {
        if let Some(art) = bank.bank.as_ref().and_then(|b| b.art.as_ref()) {
            for (&slot, part) in &art.models {
                if let Some(model) = self.effect_model(part, style)? {
                    bank.models.insert(slot, model);
                }
            }
        }
        Ok(())
    }

    pub(super) fn scene_bank(&mut self, bank: &Arc<SourceBank>) -> Result<EffectResource> {
        let mut bank = self.reserve_bank(Some(bank));
        self.bank_models(&mut bank, render::EffectModel::Scene)?;
        Ok(bank)
    }
}

impl Assets {
    pub(super) fn temporary_weapons<'a>(
        &'a self,
        art: &mut Artwork<'_>,
        roster: &mut Roster<'a>,
    ) -> Result<()> {
        let requests = self
            .unison_plan
            .weapon_requests(&self.rules.unison.combinations, |slot| {
                roster.rows[slot].model.is_some()
            });
        for (scene_key, slots) in requests {
            let single = self.scenes.unison[scene_key]
                .choreography
                .weapon
                .as_ref()
                .context("missing combination weapon")?;
            for (slot, duplicate) in slots {
                let row = &mut roster.rows[slot];
                let Owner::Party(fighter) = &mut row.owner else {
                    anyhow::bail!("temporary weapon requires a party member")
                };
                let weapons = fighter.equip(art, single, Fitting::Combination { duplicate })?;
                fighter
                    .temporary
                    .insert((scene_key.clone(), duplicate), weapons);
            }
        }
        for (&id, selected) in &self.scenes.artes {
            let resonance_battle::ArteScene::Skill(catalogue) = id else {
                continue;
            };
            let Some(weapon) = &selected.choreography.weapon else {
                continue;
            };
            let (key, arte) = self
                .rules
                .techniques
                .entries()
                .entry(usize::from(catalogue))?;
            for row in &mut roster.rows {
                let Owner::Party(fighter) = &mut row.owner else {
                    continue;
                };
                let input = fighter.input;
                if !self
                    .rules
                    .techniques
                    .learned_by(&input.character)?
                    .contains(key)
                    || !self.actions.get(&arte.action).is_ok_and(|action| {
                        battle::authored::equips_skill_weapon(action, &input.action_profile)
                    })
                {
                    continue;
                }
                let weapons = fighter.equip(art, weapon, Fitting::Weapon)?;
                fighter.skills.insert(catalogue, weapons);
            }
        }
        Ok(())
    }

    fn enemy_banks(&self, art: &mut Artwork<'_>) -> Result<Vec<EffectResource>> {
        let mut enemy_banks = Vec::with_capacity(self.enemies.resources.len());
        for input in &self.enemies.resources {
            let definition = &input.definition;
            let mut bank = art.reserve_bank(input.effects.as_ref());
            art.bank_models(&mut bank, render::EffectModel::Bank)?;
            let profile = &definition.profile;
            let mut members: BTreeSet<_> = profile
                .passive_effects
                .iter()
                .map(|effect| effect.program)
                .collect();
            members.extend(profile.idle_effect.map(|effect| effect.program));
            members.extend(profile.movement_effect.map(|effect| effect.program));
            if let Some(resonance_content::battle_action::EnemyBehavior::ActionWeapons(set)) =
                &definition.actions.policy.behavior
            {
                members.insert(set.effect);
            }
            if let Some(source) = &input.model {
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
            bank.members.extend(members);
            enemy_banks.push(bank);
        }
        Ok(enemy_banks)
    }

    pub(super) fn prepare_banks(
        &self,
        art: &mut Artwork<'_>,
        roster: &Roster<'_>,
        techniques: &mut EffectResource,
        feedback: &mut battle::feedback::Feedback,
    ) -> Result<(
        SceneBanks<SharedBank>,
        Vec<EffectResource>,
        Vec<ThrownWeapon>,
    )> {
        art.bank_models(techniques, render::EffectModel::Bank)?;
        // A thrown weapon follows the primary slot across equipment swaps.
        // Allocate these models after techniques, in the same order as fitting.
        let mut thrown = Vec::new();
        for row in &roster.rows {
            let Owner::Party(fighter) = &row.owner else {
                continue;
            };
            let requests = &fighter.input.weapon_models;
            if requests.is_empty() || row.model.is_none() {
                continue;
            }
            let mut variants = BTreeMap::new();
            for &(id, source) in &fighter.primary {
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
        if techniques.models.contains_key(&HAMMER_MODEL) {
            let member = TechniqueEffect::Hammer.raw();
            techniques.members.push(member);
            feedback.hammer = Some(EffectAppearance {
                resource: techniques.resource,
                member,
            });
        }
        let enemy_effects = self.enemy_banks(art)?;
        // A scene may have several names, with one render resource per source bank.
        let mut prepared_banks = BTreeMap::<_, SharedBank>::new();
        let scenes = self.scenes.clone().try_map(|bank| -> Result<_> {
            use std::collections::btree_map::Entry;
            let shared = match prepared_banks.entry(Arc::as_ptr(&bank)) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(Arc::new(art.scene_bank(&bank)?)),
            };
            Ok(shared.clone())
        })?;
        let mut thrown_weapons = Vec::new();
        for (owner, requests, variants) in thrown {
            for &(skill, model_slot) in requests {
                let bank = weapon_bank(&scenes.artes, techniques, skill)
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

        Ok((scenes, enemy_effects, thrown_weapons))
    }

    pub(super) fn ambient_effect(
        &self,
        handles: &mut Artwork<'_>,
        action_resources: &mut battle::ActionResources,
    ) -> Result<Option<resonance_battle::AmbientEffect>> {
        let Some(interval) = self.stage.recurring_interval else {
            return Ok(None);
        };
        let mut bank = handles.reserve_bank(self.stage_effects.as_ref());
        let resource = bank.resource;
        bank.members.push(1);
        action_resources.effect(bank)?;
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
