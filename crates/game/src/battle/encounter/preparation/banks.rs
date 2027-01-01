use super::*;

impl Artwork<'_> {
    pub(in crate::battle::encounter) fn reserve_bank(
        &mut self,
        source: Option<&Arc<SourceBank>>,
    ) -> Result<ResourceId> {
        let id = self.resource();
        self.banks.bind(id, source.cloned())?;
        Ok(id)
    }

    fn bank_models(&mut self, id: ResourceId, style: render::EffectModel) -> Result<()> {
        let source = self.banks.0[&id].source.clone();
        if let Some(art) = source.as_ref().and_then(|b| b.art.as_ref()) {
            for (&slot, part) in &art.models {
                if let Some(model) = self.effect_model(part, style)? {
                    self.banks
                        .0
                        .get_mut(&id)
                        .unwrap()
                        .models
                        .insert(slot, model);
                }
            }
        }
        Ok(())
    }

    pub(super) fn scene_bank(&mut self, source: &Arc<SourceBank>) -> Result<ResourceId> {
        let id = self.reserve_bank(Some(source))?;
        self.bank_models(id, render::EffectModel::Scene)?;
        Ok(id)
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
                roster.rows[slot].setup.model.is_some()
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
            for row in &mut roster.rows {
                let Owner::Party(fighter) = &mut row.owner else {
                    continue;
                };
                if !fighter.input.skill_weapons.contains(&catalogue) {
                    continue;
                }
                let weapons = fighter.equip(art, weapon, Fitting::Weapon)?;
                fighter.skills.insert(catalogue, weapons);
            }
        }
        Ok(())
    }

    pub(super) fn prepare_banks(
        &self,
        art: &mut Artwork<'_>,
        roster: &Roster<'_>,
        techniques: ResourceId,
        feedback: &mut battle::feedback::Feedback,
    ) -> Result<(SceneBanks<ResourceId>, Vec<ResourceId>)> {
        art.bank_models(techniques, render::EffectModel::Bank)?;
        // A thrown weapon follows the primary slot across equipment swaps.
        // Allocate these models after techniques, in the same order as fitting.
        let mut thrown = Vec::new();
        for row in &roster.rows {
            let Owner::Party(fighter) = &row.owner else {
                continue;
            };
            let requests = &fighter.input.weapon_models;
            if requests.is_empty() || row.setup.model.is_none() {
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
        if art.banks.0[&techniques].models.contains_key(&HAMMER_MODEL) {
            feedback.hammer = Some(
                art.banks
                    .effect_member(techniques, TechniqueEffect::Hammer.raw())?,
            );
        }
        let mut enemy_effects = Vec::with_capacity(self.enemies.resources.len());
        for input in &self.enemies.resources {
            let bank = art.reserve_bank(input.effects.as_ref())?;
            art.bank_models(bank, render::EffectModel::Bank)?;
            enemy_effects.push(bank);
        }
        // A scene may have several names, with one render resource per source bank.
        let mut prepared_banks = BTreeMap::<_, ResourceId>::new();
        let scenes = self.scenes.clone().try_map(|bank| -> Result<_> {
            use std::collections::btree_map::Entry;
            let shared = match prepared_banks.entry(Arc::as_ptr(&bank)) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(art.scene_bank(&bank)?),
            };
            Ok(*shared)
        })?;
        for (owner, requests, variants) in thrown {
            for &(skill, model_slot) in requests {
                let bank = weapon_bank(&scenes.artes, techniques, skill)
                    .context("equipped-weapon skill scene needs an effect bank")?;
                if art.banks.0[&bank].models.contains_key(&model_slot) {
                    let scope = if skill.is_some() {
                        "local skill scene"
                    } else {
                        "shared technique"
                    };
                    anyhow::bail!("equipped weapon overlaps a {scope} model");
                }
                art.banks
                    .0
                    .get_mut(&bank)
                    .unwrap()
                    .weapons
                    .insert((owner, model_slot), Arc::clone(&variants));
            }
        }

        Ok((scenes, enemy_effects))
    }

    pub(super) fn ambient_effect(
        &self,
        handles: &mut Artwork<'_>,
        action_resources: &mut battle::EffectBanks,
    ) -> Result<Option<resonance_battle::AmbientEffect>> {
        let Some(interval) = self.stage.recurring_interval else {
            return Ok(None);
        };
        let resource = handles.resource();
        action_resources.bind(resource, self.stage_effects.clone())?;
        Ok(Some(resonance_battle::AmbientEffect {
            appearance: action_resources.effect_member(resource, 1)?,
            interval,
            translation: self.stage.translation,
            yaw_degrees: self.stage.yaw_degrees,
        }))
    }
}
