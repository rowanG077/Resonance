use super::*;

impl Fighter<'_> {
    /// Bind controls and spell, guard, and finisher choices to executable
    /// actions. The same catalogue IDs serve control and Unison.
    fn bind(
        &mut self,
        resources: &mut Resources<'_>,
        options: &PrepareOptions,
        source: &model::ModelSource,
        model: Option<&ModelDefinition>,
        setup: &mut resonance_battle::ActorSetup,
    ) -> Result<()> {
        use resonance_content::action::Execution;
        let input = self.input;
        let actor = self.member;
        let null_motions = &input.source.null_motions;
        let character = &input.character;
        let member = self.settings;
        setup.control = Some(battle::control::party(member, model, |normal, role| {
            let selected = resources
                .actions
                .get(&normal.action)
                .context("uncaptured normal action")?;
            let attack = match &selected.execution {
                Execution::Normal { track } => {
                    resources.prepare_normal(source, track, model, null_motions)?
                }
                Execution::Martial(track) => {
                    resources.local_attack(source, &normal.action, track, model)?
                }
                _ => anyhow::bail!("directional normal requires a martial action"),
            };
            let action = battle::ActionDefinition::normal(attack, role, normal);
            Ok(resources.definitions.insert(action))
        })?);
        let performer = battle::martial::Performer {
            source,
            profile: &input.action_profile,
            guard: member.special_guard.as_ref(),
            form: actor.battle_form().map(|form| (input.member, form)),
            costume: &actor.costume,
            null_motions,
            skills: &self.skills,
        };
        let catalogue = &resources.rules.techniques;
        let techniques = &mut self.techniques;
        for key in catalogue.learned_by(character)? {
            let arte = crate::battle::encounter::resources::Arte::resolve(catalogue, key)?;
            if let Some(action) = resources.prepare_technique(performer, model, arte)? {
                techniques.insert(arte.id, action);
            }
        }
        let links = self.form_links(&resources.definitions)?;
        let techniques = &self.techniques;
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
        self.prepare_finishers(options, setup)?;
        setup.martial_finishers.extend(links);
        let guard = actor.special_guard();
        setup.techniques =
            battle::control::techniques(&resources.rules.techniques, character, guard, techniques)?;
        let action =
            |key| -> Result<_> { Ok(techniques.get(&resources.arte_handle(key)?).copied()) };
        setup.disabled_techniques = actor
            .disabled_techniques
            .iter()
            .filter_map(|key| action(key).transpose())
            .collect::<Result<_>>()?;
        setup.companion = Some(battle::companion::prepare(&self.assets.rules.party, actor)?);
        setup.special_guard = guard.map(action).transpose()?.flatten();
        anyhow::ensure!(
            actor.battle_form().is_none() || setup.special_guard.is_some(),
            "missing form guard"
        );
        Ok(())
    }

    /// Both profile commands and form links resolve through the actor's bound
    /// techniques. A weapon restriction only applies to a present party member.
    fn trigger(
        &self,
        trigger: &resonance_content::battle_rules::MartialTrigger,
    ) -> Result<MartialTrigger> {
        trigger.clone().try_map(
            |key| self.assets.arte_handle(&key).map(TechniqueId),
            |blocked| {
                let Some((actor, item)) = blocked else {
                    return Ok(None);
                };
                let slot = self
                    .assets
                    .party_actors
                    .iter()
                    .position(|row| row.character == actor);
                slot.map(|i| Ok((resonance_battle::ActorId::from_index(i)?, item)))
                    .transpose()
            },
        )
    }

    /// Check every authored link, including the ones locked behind a higher level.
    fn form_links(&self, definitions: &battle::ActionDefinitions) -> Result<Vec<MartialFinisher>> {
        use battle::ActionExecution::Attack;
        let mut links = Vec::new();
        let Some(form) = self.member.battle_form() else {
            return Ok(links);
        };
        let attack = |id: u16| {
            let key = *self.techniques.get(&id)?;
            let Attack(attack) = &definitions[key].execution else {
                return None;
            };
            Some((key, attack))
        };
        for link in &form.overlimit_links {
            let finisher = &link.finisher;
            let (output, _) = attack(self.assets.arte_handle(finisher)?).with_context(|| {
                format!("battle form finisher {finisher} must be a martial action")
            })?;
            let trigger = self.trigger(&link.trigger)?;
            if let MartialTrigger::FollowUp { after, .. } = &trigger {
                for id in after {
                    let key = self
                        .assets
                        .rules
                        .techniques
                        .entries()
                        .entry(usize::from(id.0))?
                        .0
                        .as_str();
                    anyhow::ensure!(
                        attack(id.0).is_some_and(|(_, source)| source.chain_at.is_some()),
                        "battle form follow-up source {key} must be a martial action with chain_at"
                    );
                }
            }
            if self.member.level >= link.minimum_level {
                links.push(MartialFinisher {
                    trigger,
                    output,
                    learn_on_victory: None,
                });
            }
        }
        Ok(links)
    }

    fn prepare_finishers(
        &self,
        options: &PrepareOptions,
        setup: &mut resonance_battle::ActorSetup,
    ) -> Result<()> {
        use resonance_content::battle_rules::FinisherTrigger;
        let owner = &self.input.character;
        let binding = |key| -> Result<_> {
            let id = self.assets.arte_handle(key)?;
            let action = self.techniques.get(&id).with_context(|| {
                format!("finisher for {owner} requires an executable action for {key}")
            })?;
            Ok((TechniqueId(id), *action))
        };
        for rule in &self.settings.finishers {
            if rule
                .event_flag
                .is_some_and(|flag| !options.event_flags.contains(&flag))
                || rule
                    .minimum_story
                    .is_some_and(|stage| options.story < stage)
            {
                continue;
            }
            let (_, output) = binding(&rule.output)?;
            if rule
                .item
                .as_ref()
                .is_some_and(|item| self.assets.party.items.get(item).copied().unwrap_or(0) == 0)
            {
                continue;
            }
            match &rule.trigger {
                FinisherTrigger::Cast {
                    input,
                    required_uses,
                    payment,
                } => {
                    setup
                        .cast_replacements
                        .push(resonance_battle::CastReplacement {
                            input: binding(input)?.1,
                            output,
                            required_uses: required_uses
                                .iter()
                                .map(|(key, uses)| {
                                    Ok((TechniqueId(self.assets.arte_handle(key)?), *uses))
                                })
                                .collect::<Result<_>>()?,
                            trigger: *payment,
                        });
                }
                FinisherTrigger::Martial(trigger) => {
                    if let resonance_content::battle_rules::MartialTrigger::Overlimit {
                        input,
                        ..
                    } = trigger
                    {
                        binding(input)?;
                    }
                    setup.martial_finishers.push(MartialFinisher {
                        trigger: self.trigger(trigger)?,
                        output,
                        learn_on_victory: rule
                            .learn_on_victory
                            .as_ref()
                            .map(|key| binding(key).map(|pair| pair.0))
                            .transpose()?,
                    });
                }
            }
        }
        Ok(())
    }
}
impl Assets {
    pub(super) fn bind_actions(
        &self,
        rows: &mut [ActorRow<'_>],
        sources: &[model::ModelSource],
        resources: &mut Resources<'_>,
        options: &PrepareOptions,
        difficulty: Difficulty,
    ) -> Result<()> {
        // Every model must have its action-local clips before moves can
        // reference another actor, including Unison and combined spells.
        for row in &mut *rows {
            if let Some(model) = &mut row.model {
                Arc::make_mut(model).tint[..3].copy_from_slice(&self.stage.actor_color[..3]);
            }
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
                    Some(model) => resources.authored_motions.bind(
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
        resources.prepare()?;
        for row in rows {
            let model = row.model.as_deref();
            match &mut row.owner {
                Owner::Party(fighter) => fighter.bind(
                    resources,
                    options,
                    &sources[row.id.index()],
                    model,
                    &mut row.setup,
                )?,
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
                    let key = &input.resource.key;
                    let mut decision = battle::ai::definition(
                        key,
                        source,
                        &actions,
                        difficulty,
                        model,
                        &self.files,
                        |set| {
                            let model = model.context("missing enemy weapon model")?;
                            let art = input
                                .model
                                .as_ref()
                                .context("missing enemy weapon artwork")?;
                            let slots = &art.body.attachments;
                            let anchor = |slot| -> Result<_> {
                                Ok(resonance_battle::MeleeAnchor {
                                    group: None,
                                    resource: model.resource,
                                    bone: *slots
                                        .get(&slot)
                                        .context("missing enemy weapon effect attachment")?,
                                })
                            };
                            Ok(resonance_battle::EnemyWeapons {
                                groups: weapon_groups,
                                actions: set.actions,
                                idle_group: set.idle_group,
                                effect: EffectAppearance {
                                    resource: resources.enemy_effects[usize::from(enemy)].resource,
                                    member: set.effect,
                                },
                                anchors: set
                                    .anchors
                                    .into_iter()
                                    .map(anchor)
                                    .collect::<Result<_>>()?,
                                drop_on_hurt: set
                                    .drop_on_hurt
                                    .map(|drop| anchor(drop.slot.0).map(|bone| (drop, bone)))
                                    .transpose()?,
                            })
                        },
                    )?;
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
        sources: &[model::ModelSource],
        ex_sources: &ExSources,
        resources: &mut Resources<'_>,
    ) -> Result<Option<resonance_battle::UnisonDefinition>> {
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
                    selected: fighter.member.active_unison_arte(),
                    actor: row.id,
                    source: &sources[row.id.index()],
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
            &self.rules.unison,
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

        let entries = self.rules.techniques.entries();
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
                let key = &input.resource.key;
                if self.rules.defense.contains(key) {
                    defense_members.push((row.id, key.clone()));
                }
            }
        }
        let defense_system = if defense_members.is_empty() {
            None
        } else {
            let core = defense_members
                .iter()
                .find(|(_, key)| key == &self.rules.defense.core.enemy)
                .context("Defense System core is absent")?
                .0;
            let sound = resources.voices.sound(
                &self.rules.defense.repair_sound,
                resonance_content::sound::Role::Effect,
            )?;
            Some(battle::defense_system::definition(
                &self.rules.defense,
                &defense_members,
                rows[core.index()]
                    .model
                    .as_deref()
                    .context("Defense System core model is absent")?,
                |_| (resources.sound)(sound),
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
