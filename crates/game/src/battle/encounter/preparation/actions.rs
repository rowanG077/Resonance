use super::*;

impl Fighter<'_> {
    /// Bind controls and spell, guard, and finisher choices to executable
    /// actions. The same catalogue IDs serve control and Unison.
    fn bind(
        &mut self,
        inputs: &Assets,
        resources: &mut Resources<'_>,
        options: &PrepareOptions,
        model: Option<&ModelDefinition>,
        setup: &mut resonance_battle::ActorSetup,
    ) -> Result<()> {
        use resonance_content::{action::Execution, battle_normal::document::Role};
        let input = self.input;
        let actor = &inputs.party.members[input.member];
        let null_motions = &input.source.null_motions;
        let character = &input.character;
        let source = model::ModelSource::Party(character.clone());
        let member = resources.voices.party_table().member(character)?;
        let mut normals = Vec::new();
        for role in Role::ALL {
            let normal = &member.normal_attacks[&role];
            let selected = resources
                .actions
                .get(&normal.action)
                .context("uncaptured normal action")?;
            let attack = match &selected.execution {
                Execution::Normal { track } => {
                    resources.prepare_normal(&source, track, model, null_motions)?
                }
                Execution::Martial(track) => {
                    resources.local_attack(&source, &normal.action, track, model)?
                }
                _ => anyhow::bail!("directional normal requires a martial action"),
            };
            let action = battle::ActionDefinition::normal(attack, role, normal);
            normals.push(resonance_battle::NormalControl::bind(
                normal,
                resources.definitions.insert(action),
            ));
        }
        let normals = normals
            .try_into()
            .map_err(|_| anyhow::anyhow!("invalid normal count"))?;
        setup.control = Some(Arc::new(battle::control::party(
            &member.profile.body,
            normals,
            battle::control::motions(model),
        )));
        let performer = battle::martial::Performer {
            source: &source,
            profile: &input.action_profile,
            guard: member.special_guard.as_ref(),
            form: actor.battle_form().map(|form| (input.member, form)),
            costume: &actor.costume,
            null_motions,
            skills: &self.skills,
        };
        let catalogue = resources.catalogue;
        let mut techniques = BTreeMap::new();
        for key in catalogue.learned_by(character)? {
            let arte = crate::battle::encounter::resources::Arte::resolve(catalogue, key)?;
            if let Some(action) = resources.prepare_technique(performer, model, arte)? {
                techniques.insert(arte.id, action);
            }
        }
        let links = resources.form_links(actor, &techniques)?;
        for technique in &actor.techniques {
            if resources
                .arte_handle(technique)
                .is_ok_and(|id| !techniques.contains_key(&id))
            {
                resources.files.diagnostics().report("battle technique preparation",
                    anyhow::anyhow!("learned technique {technique} for character {character:?} has no executable action"))?;
            }
        }
        let casts = |&key| {
            matches!(
                resources.definitions[key].execution,
                battle::ActionExecution::Casting(_)
            )
        };
        if !techniques.values().any(casts) {
            setup.spell_charge = None;
        }
        inputs.prepare_finishers(character, options, &techniques, setup)?;
        setup.martial_finishers.extend(links);
        let guard = actor.special_guard();
        setup.techniques =
            battle::control::techniques(resources.catalogue, character, guard, &techniques)?;
        let action =
            |key| -> Result<_> { Ok(techniques.get(&resources.arte_handle(key)?).copied()) };
        setup.disabled_techniques = actor
            .disabled_techniques
            .iter()
            .filter_map(|key| action(key).transpose())
            .collect::<Result<_>>()?;
        setup.companion = Some(battle::companion::prepare(&inputs.party_profiles, actor)?);
        setup.special_guard = guard.map(action).transpose()?.flatten();
        anyhow::ensure!(
            actor.battle_form().is_none() || setup.special_guard.is_some(),
            "missing form guard"
        );
        self.techniques = techniques;
        Ok(())
    }
}
impl Assets {
    pub(super) fn bind_motions(
        &self,
        rows: &mut [ActorRow<'_>],
    ) -> Result<battle::authored::MotionBindings> {
        let mut authored_motions = battle::authored::MotionBindings::default();
        for row in rows {
            let (keys, null_motions, profile) = match &row.owner {
                Owner::Party(fighter) => {
                    let input = fighter.input;
                    (
                        &input.actions,
                        &input.source.null_motions,
                        Some(&input.action_profile),
                    )
                }
                Owner::Enemy { input, .. } => {
                    (&input.actions, &input.definition.null_motions, None)
                }
            };
            for key in keys {
                let selected = self
                    .actions
                    .get(key)
                    .context("selected action was not captured")?;
                match &mut row.model {
                    Some(model) => authored_motions.bind(
                        &self.files,
                        key,
                        selected,
                        profile,
                        null_motions,
                        model,
                    )?,
                    None => ensure!(selected.motions.is_empty(), "action {key} requires a model"),
                }
            }
        }
        Ok(authored_motions)
    }

    pub(super) fn bind_actions(
        &self,
        rows: &mut [ActorRow<'_>],
        resources: &mut Resources<'_>,
        options: &PrepareOptions,
        difficulty: Difficulty,
    ) -> Result<()> {
        resources.prepare()?;
        for row in rows {
            let model = row.model.as_deref();
            match &mut row.owner {
                Owner::Party(fighter) => {
                    fighter.bind(self, resources, options, model, &mut row.setup)?
                }
                Owner::Enemy {
                    input,
                    weapon_groups,
                    variant,
                } => {
                    let enemy = input.slot;
                    let variant = *variant;
                    let source = &input.definition;
                    let weapon_groups = std::mem::take(weapon_groups);
                    let actions = resources.enemy(enemy, model, source, &weapon_groups)?;
                    let key = &self.enemies.resources[usize::from(enemy)].key;
                    let mut decision = battle::ai::definition(
                        key,
                        source,
                        &actions,
                        difficulty,
                        model,
                        &self.files,
                    )?;
                    decision.walk_motion = model::common_motion(model, MotionRole::Walk);
                    use resonance_content::battle_action::EnemyBehavior::ActionWeapons;
                    if let Some(ActionWeapons {
                        actions,
                        idle_group,
                        effect,
                        anchors,
                        drop_on_hurt,
                        ..
                    }) = &source.actions.policy.behavior
                    {
                        use resonance_battle::{EnemyBehavior, MeleeAnchor};
                        let model = model.context("missing enemy weapon model")?;
                        let art = input
                            .model
                            .as_ref()
                            .context("missing enemy weapon artwork")?;
                        let slots = &art.source.body.attachments;
                        let anchor = |slot| -> Result<_> {
                            let &bone = slots
                                .get(&slot)
                                .context("missing enemy weapon effect attachment")?;
                            Ok(MeleeAnchor {
                                group: None,
                                resource: model.resource,
                                bone,
                            })
                        };
                        let resource = resources.enemy_effects[&enemy].resource;
                        let anchors = anchors.iter().copied().map(anchor).collect::<Result<_>>()?;
                        let drop_on_hurt = drop_on_hurt
                            .map(|drop| anchor(drop.slot.0).map(|bone| (drop, bone)))
                            .transpose()?;
                        decision.behavior = Some(EnemyBehavior::ActionWeapons {
                            groups: weapon_groups,
                            actions: actions.clone(),
                            idle_group: *idle_group,
                            effect: EffectAppearance {
                                resource,
                                member: *effect,
                            },
                            anchors,
                            drop_on_hurt,
                        });
                    }
                    battle::enemy_stage::apply(source, variant, model, &mut decision)?;
                    if let Some(spell) = &source.periodic_spell
                        && variant >= usize::from(spell.from_variant)
                    {
                        row.setup.periodic_spell = Some(resonance_battle::PeriodicSpell {
                            interval_ticks: spell.interval_ticks,
                            choices: spell
                                .choices
                                .iter()
                                .map(|arte| resources.enemy_spell(enemy, arte, None))
                                .collect::<Result<_>>()?,
                        });
                    }
                    decision
                        .disabled_choices
                        .extend(battle::ai::disabled_by_flags(
                            &source.actions.rows,
                            &options.event_flags,
                        ));
                    row.setup.enemy_decision = Some(decision);
                }
            }
        }
        Ok(())
    }

    pub(super) fn prepare_unison(
        &self,
        rows: &[ActorRow<'_>],
        ex_sources: &ExSources<'_>,
        resources: &mut Resources<'_>,
    ) -> Result<Option<resonance_battle::UnisonDefinition>> {
        let party = &self.party;
        let mut unison_members = BTreeMap::new();
        for slot in self.unison_plan.slots() {
            let row = &rows[slot];
            let Owner::Party(fighter) = &row.owner else {
                anyhow::bail!("missing Unison party owner")
            };
            let input = fighter.input;
            let Some(model) = row.model.as_deref() else {
                continue;
            };
            unison_members.insert(
                slot,
                battle::unison::HostMember {
                    form: input.form_unison.as_ref(),
                    selected: party.members[input.member].active_unison_arte(),
                    actor: row.id,
                    character: &input.character,
                    model,
                    null_motions: &input.source.null_motions,
                    techniques: &fighter.techniques,
                    temporary_weapons: &fighter.temporary,
                    short_weapon: row.actor.equipment.dagger_reach,
                },
            );
        }
        if unison_members.len() < 2 {
            return Ok(None);
        }
        let immune_targets = rows
            .iter()
            .filter(|row| {
                row.actor.side == resonance_battle::Side::Enemy
                    && row.profile.traits.immune_to_unison
            })
            .map(|row| row.id)
            .collect();
        battle::unison::prepare_host(
            &self.unison,
            &self.unison_plan,
            &unison_members,
            immune_targets,
            ex_sources,
            resources,
        )
        .map(Some)
    }

    pub(super) fn elemental_variants(
        &self,
        rows: &[ActorRow<'_>],
    ) -> Result<Vec<(TechniqueId, resonance_battle::Element, TechniqueId, u16)>> {
        let selected_artes = rows
            .iter()
            .flat_map(|row| &row.setup.techniques)
            .map(|technique| technique.catalogue)
            .collect::<BTreeSet<_>>();
        let mut elemental_variants = Vec::new();

        let entries = self.catalogue.entries();
        for variant in selected_artes {
            let (_, entry) = entries.entry(usize::from(variant.0))?;
            if let Some(base) = &entry.menu.elemental_base {
                elemental_variants.push((
                    TechniqueId(self.arte_handle(base)?),
                    entry
                        .rules
                        .element
                        .context("elemental arte has no element")?,
                    variant,
                    entry.menu.elemental_uses,
                ));
            }
        }

        Ok(elemental_variants)
    }

    pub(super) fn bosses(
        &self,
        rows: &[ActorRow<'_>],
        resources: &mut Resources<'_>,
    ) -> Result<(
        Option<resonance_battle::DefenseSystemDefinition>,
        Vec<resonance_battle::HostedParticipant>,
    )> {
        let mut defense_members = Vec::new();
        for row in rows {
            if let Owner::Enemy { input, .. } = &row.owner {
                let key = &self.enemies.resources[usize::from(input.slot)].key;
                if self.defense_system.contains(key) {
                    defense_members.push((row.id, key.clone()));
                }
            }
        }
        let defense_system = if defense_members.is_empty() {
            None
        } else {
            let core = defense_members
                .iter()
                .find(|(_, key)| key == &self.defense_system.core.enemy)
                .context("Defense System core is absent")?
                .0;
            let source = self.defense_system.clone().try_map(Ok, |key| {
                resources
                    .voices
                    .sound(&key, resonance_content::sound::Role::Effect)
            })?;
            Some(battle::defense_system::definition(
                &source,
                &defense_members,
                rows[core.index()]
                    .model
                    .as_deref()
                    .context("Defense System core model is absent")?,
                &mut *resources.sound,
            )?)
        };
        let mut hosted_participants = Vec::new();
        if defense_system.is_none()
            && let Some(host) = rows.get(self.party_actors.len())
            && host.profile.traits.hosts_participants
        {
            for (slot, row) in rows[self.party_actors.len()..].iter().enumerate().skip(1) {
                let Some(release) = row.profile.hosted_body else {
                    continue;
                };
                let model = host
                    .model
                    .as_deref()
                    .context("participant host body is not prepared")?;
                let marker = format!("pa{:02}_", slot - 1);
                let bone = model
                    .skeleton
                    .bones
                    .iter()
                    .position(|bone| bone.name.to_ascii_lowercase().starts_with(&marker))
                    .with_context(|| format!("participant host is missing {marker} attachment"))?;
                let body = row.model.as_deref();
                let hurt = model::common_motion(body, MotionRole::Hurt);
                hosted_participants.push(resonance_battle::HostedParticipant {
                    actor: row.id,
                    host: host.id,
                    anchor: resonance_battle::MeleeAnchor {
                        group: None,
                        resource: model.resource,
                        bone: bone.try_into()?,
                    },
                    release,
                    released_hurt: [hurt, model::motion(body, 4).or(hurt)],
                });
            }
        }
        Ok((defense_system, hosted_participants))
    }
}
