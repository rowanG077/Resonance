use super::*;
use resonance_content::Required;

impl Fighter<'_> {
    /// Bind controls and spell, guard, and finisher choices to executable
    /// actions. The same catalogue IDs serve control and Unison.
    fn bind(
        &mut self,
        resources: &mut Resources<'_>,
        options: &PrepareOptions,
        source: &model::ModelSource,
        setup: &mut resonance_battle::ActorSetup,
    ) -> Result<()> {
        let model = setup.model.as_deref();
        let input = self.input;
        let actor = self.member;
        let null_motions = &input.body.source.null_motions;
        let character = &input.character;
        let member = self.rig.member;
        setup.control = Some(battle::control::party(member, model, |normal, role| {
            let attack = resources.normal(source, &normal.action, model, null_motions)?;
            let action = battle::ActionDefinition::normal(attack, role, normal);
            Ok(resources.definitions.insert(action))
        })?);
        let performer = battle::martial::Performer {
            source,
            profile: &input.action_profile,
            guard: member.special_guard.as_ref(),
            form: input.form().map(|form| (input.member, form.rules.as_ref())),
            costume: &actor.costume,
            null_motions,
            skills: &self.skills,
        };
        let guard = actor.special_guard();
        let training = setup
            .repertoire
            .training()
            .context("missing fighter training")?;
        let mut disabled = Vec::new();
        let mut has_spell = false;
        setup.techniques = battle::control::techniques(training, guard, |arte| {
            let current = training.current().contains(&TechniqueId(arte.id));
            let Some(action) = resources.prepare_technique(performer, model, arte)? else {
                if current {
                    resources.files.diagnostics().report("battle technique preparation",
                        anyhow::anyhow!("learned technique {} for character {character:?} has no executable action", arte.key))?;
                }
                return Ok(None);
            };
            if guard == Some(arte.key) {
                setup.special_guard = Some(action);
            }
            if current && actor.disabled_techniques.contains(arte.key) {
                disabled.push(action);
            }
            has_spell |= matches!(
                resources.definitions[action],
                battle::ActionDefinition::Casting(_)
            );
            Ok(Some(action))
        })?;
        for action in disabled {
            setup.repertoire.set_enabled(action, false);
        }
        if !has_spell {
            setup.spell_charge = None;
        }
        self.prepare_finishers(options, setup)?;
        self.form_links(&resources.definitions, setup)?;
        setup.companion = Some(battle::companion::prepare(&self.assets.rules.party, actor)?);
        (input.form().is_none() || setup.special_guard.is_some()).require("missing form guard")
    }

    /// Both profile commands and form links resolve through the actor's bound
    /// techniques. A weapon restriction only applies to a present party member.
    fn trigger(
        &self,
        trigger: &resonance_content::battle_rules::MartialTrigger,
    ) -> Result<MartialTrigger> {
        trigger.clone().try_map(
            |key| self.assets.rules.techniques.technique_id(&key),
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
    fn form_links(
        &self,
        definitions: &battle::ActionDefinitions,
        setup: &mut resonance_battle::ActorSetup,
    ) -> Result<()> {
        use battle::ActionDefinition::Attack;
        let Some(form) = self.input.form().map(|form| &form.rules) else {
            return Ok(());
        };
        let attack = |setup: &resonance_battle::ActorSetup, id: TechniqueId| {
            let key = setup.technique_by_id(id)?.action;
            let Attack(attack) = &definitions[key] else {
                return None;
            };
            Some((key, attack))
        };
        for link in &form.overlimit_links {
            let finisher = &link.finisher;
            let (output, _) = attack(setup, self.assets.rules.techniques.technique_id(finisher)?)
                .with_context(|| {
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
                        .key(usize::from(id.0))?;
                    attack(setup, *id).is_some_and(|(_, source)| source.chain_at.is_some()).require_with(|| format!("battle form follow-up source {key} must be a martial action with chain_at"))?;
                }
            }
            if self.member.level >= link.minimum_level {
                setup.martial_finishers.push(MartialFinisher {
                    trigger,
                    output,
                    learn_on_victory: None,
                });
            }
        }
        Ok(())
    }

    fn prepare_finishers(
        &self,
        options: &PrepareOptions,
        setup: &mut resonance_battle::ActorSetup,
    ) -> Result<()> {
        use resonance_content::battle_rules::FinisherTrigger;
        let owner = &self.input.character;
        let binding = |key| -> Result<_> {
            let id = self.assets.rules.techniques.technique_id(key)?;
            let technique = setup
                .techniques
                .iter()
                .find(|row| row.catalogue == id)
                .with_context(|| {
                    format!("finisher for {owner} requires an executable action for {key}")
                })?;
            Ok((technique.catalogue, technique.action))
        };
        let form = self.input.form().map(|form| &form.rules);
        for rule in &self.rig.member.finishers {
            // A doll can borrow a profile without taking all of its hidden commands.
            if form.is_some_and(|form| !form.hidden.contains(&rule.output))
                || rule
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
                                    Ok((self.assets.rules.techniques.technique_id(key)?, *uses))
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
        for row in rows {
            let model = row.setup.model.as_mut().map(|model| {
                let body = Arc::make_mut(model);
                body.tint[..3].copy_from_slice(&self.stage.actor_color[..3]);
                body
            });
            match &mut row.owner {
                Owner::Party(fighter) => {
                    let input = fighter.input;
                    resources.install_motions(
                        model,
                        &input.actions,
                        Some(&input.local_slots),
                        &input.body.source.null_motions,
                    )?;
                    fighter.bind(resources, options, &sources[row.id.index()], &mut row.setup)?;
                }
                Owner::Enemy {
                    input,
                    weapon_groups,
                    variant,
                } => {
                    let enemy = input.slot;
                    let variant = *variant;
                    let source = &input.definition;
                    use resonance_content::battle_enemy::document::ActionUse;
                    let clips = input
                        .actions
                        .iter()
                        .filter_map(|(key, usage)| (*usage == ActionUse::Performed).then_some(key));
                    resources.install_motions(model, clips, None, &source.null_motions)?;
                    let model = row.setup.model.as_deref();
                    let mut decision = resources.enemy_decision(
                        input,
                        model,
                        std::mem::take(weapon_groups),
                        difficulty,
                        &options.event_flags,
                    )?;
                    // Validate only after the loadout, action tracks and AI have
                    // all registered their effects against the actor's rig.
                    let bank = resources.enemy_effects[usize::from(enemy)];
                    battle::effect_program::validate_owner(
                        bank,
                        &resources.prepared.0[&bank],
                        model,
                    )
                    .with_context(|| format!("enemy {enemy} effect origins"))?;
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
            let Some(model) = row.setup.model.as_deref() else {
                continue;
            };
            unison_members.insert(
                slot,
                battle::unison::HostMember {
                    form: input.form().map(|form| &form.unison),
                    selected: fighter.member.active_unison_arte(),
                    actor: row.id,
                    source: &sources[row.id.index()],
                    character: &input.character,
                    model,
                    null_motions: &input.body.source.null_motions,
                    setup: &row.setup,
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
            ex_sources.active,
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
                    entries.technique_id(base)?,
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
                    .setup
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
                    .setup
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
                let body = row.setup.model.as_deref();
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
