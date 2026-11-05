use super::*;

impl Assets {
    pub(super) fn bind_motions(
        &self,
        rows: &mut [ActorRow<'_>],
    ) -> Result<battle::authored::MotionBindings> {
        let mut authored_motions = battle::authored::MotionBindings::default();
        for (slot, row) in rows.iter_mut().enumerate() {
            let enemy_keys;
            let (keys, null_motions, profile) = match &row.source {
                model::ModelSource::Party(_) => {
                    let actor = &self.party_actors[slot];
                    (
                        &actor.actions,
                        &actor.source.null_motions,
                        Some(&actor.action_profile),
                    )
                }
                model::ModelSource::Enemy(enemy) => {
                    let actor = &self.enemy_inputs[usize::from(*enemy)].definition;
                    enemy_keys = actor
                        .actions
                        .rows
                        .iter()
                        .filter_map(|row| row.execution.as_ref())
                        .map(|execution| execution.resolve(&self.catalogue).cloned())
                        .collect::<Result<_>>()?;
                    (&enemy_keys, &actor.null_motions, None)
                }
                _ => unreachable!(),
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
    ) -> Result<battle::ActionDefinitions> {
        let party = &self.party;
        let mut bindings = battle::ActionDefinitions::default();
        resources.prepare()?;
        for (row_index, row) in rows.iter_mut().enumerate() {
            match row.source.clone() {
                model::ModelSource::Party(character) => {
                    let owner = party.member_index(&character).map_err(anyhow::Error::msg)?;
                    let member = &party.members[owner];
                    let actions = resources.party(
                        member.battle_form().map(|form| (owner, form)),
                        row.model.as_deref(),
                        &self.party_actors[row_index],
                        &mut bindings,
                    )?;
                    for technique in member.techniques.iter().filter(|key| {
                        self.arte_handle(key)
                            .is_ok_and(|id| !actions.techniques.contains_key(&id))
                    }) {
                        self.files.diagnostics().report("battle technique preparation",
                            anyhow::anyhow!("learned technique {technique} for character {character:?} has no executable action"))?;
                    }
                    if !actions.techniques.values().any(|&key| {
                        matches!(bindings[key].execution, battle::ActionExecution::Casting(_))
                    }) {
                        row.setup.spell_charge = None;
                    }
                    self.prepare_finishers(
                        &character,
                        options,
                        &actions.techniques,
                        &mut row.setup,
                    )?;
                    row.actions = Some(actions);
                }
                model::ModelSource::Enemy(enemy) => {
                    let input = &self.enemy_inputs[usize::from(enemy)];
                    let source = &input.definition;
                    let weapon_groups = std::mem::take(&mut row.weapon_groups);
                    let actions = resources.enemy(
                        enemy,
                        row.model.as_deref(),
                        source,
                        &weapon_groups,
                        &mut bindings,
                    )?;
                    let mut decision = battle::ai::definition(
                        &self.enemies.resources[usize::from(enemy)].key,
                        source,
                        &actions,
                        difficulty,
                        row.model.as_deref(),
                        &self.files,
                    )?;
                    decision.walk_motion =
                        model::common_motion(row.model.as_deref(), MotionRole::Walk);
                    if let Some(resonance_content::battle_action::EnemyBehavior::ActionWeapons {
                        actions,
                        idle_group,
                        effect,
                        anchors,
                        drop_on_hurt,
                        ..
                    }) = &source.actions.policy.behavior
                    {
                        let model = row.model.as_ref().context("missing enemy weapon model")?;
                        let body = &input
                            .model
                            .as_ref()
                            .context("missing enemy weapon artwork")?
                            .source
                            .body;
                        let anchor = |slot| -> Result<_> {
                            Ok(resonance_battle::MeleeAnchor {
                                group: None,
                                resource: model.resource,
                                bone: *body
                                    .attachments
                                    .get(&slot)
                                    .context("missing enemy weapon effect attachment")?,
                            })
                        };
                        decision.behavior = Some(resonance_battle::EnemyBehavior::ActionWeapons {
                            groups: weapon_groups,
                            actions: actions.clone(),
                            idle_group: *idle_group,
                            effect: resonance_battle::EffectAppearance {
                                resource: resources.enemy_effects[&enemy].resource,
                                member: *effect,
                            },
                            anchors: anchors
                                .iter()
                                .map(|&slot| anchor(slot))
                                .collect::<Result<_>>()?,
                            drop_on_hurt: drop_on_hurt
                                .map(|drop| Ok::<_, anyhow::Error>((drop, anchor(drop.slot.0)?)))
                                .transpose()?,
                        });
                    }
                    let variant = self.enemies.spawns[row_index - self.party_actors.len()].variant;
                    battle::enemy_stage::apply(
                        source,
                        variant,
                        row.model.as_deref(),
                        &mut decision,
                    )?;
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
                _ => unreachable!("encounter rows contain party and enemy actors"),
            }
        }
        Ok(bindings)
    }

    pub(super) fn prepare_unison(
        &self,
        rows: &[ActorRow<'_>],
        ids: &[ActorId],
        unison_weapons: &UnisonWeapons,
        ex_sources: &ExSources<'_>,
        resources: &mut Resources<'_>,
        bindings: &mut battle::ActionDefinitions,
    ) -> Result<Option<resonance_battle::UnisonDefinition>> {
        let party = &self.party;
        let empty_weapons = BTreeMap::new();
        let mut unison_members = BTreeMap::new();
        for slot in self.unison_plan.slots() {
            let input = &self.party_actors[slot];
            let row = &rows[slot];
            let Some(model) = row.model.as_deref() else {
                continue;
            };
            unison_members.insert(
                slot,
                battle::unison::HostMember {
                    form: input.form_unison.as_ref(),
                    selected: party
                        .member(&input.character)
                        .context("missing Unison party owner")?
                        .active_unison_arte(),
                    actor: ids[slot],
                    character: &input.character,
                    model,
                    null_motions: &input.source.null_motions,
                    techniques: &row
                        .actions
                        .as_ref()
                        .context("missing prepared party actions")?
                        .techniques,
                    temporary_weapons: unison_weapons.get(&slot).unwrap_or(&empty_weapons),
                    short_weapon: row.actor.equipment.dagger_reach,
                },
            );
        }
        let immune_targets = rows
            .iter()
            .zip(ids)
            .filter_map(|(row, &id)| {
                (row.actor.side == resonance_battle::Side::Enemy
                    && row.profile.traits.immune_to_unison)
                    .then_some(id)
            })
            .collect();
        let unison = if unison_members.len() < 2 {
            None
        } else {
            Some(battle::unison::prepare_host(
                &self.unison,
                &self.unison_plan,
                &unison_members,
                immune_targets,
                ex_sources,
                resources,
                bindings,
            )?)
        };
        Ok(unison)
    }

    pub(super) fn elemental_variants(
        &self,
        rows: &[ActorRow<'_>],
    ) -> Result<Vec<(TechniqueId, resonance_battle::Element, TechniqueId, u16)>> {
        let selected_artes = rows
            .iter()
            .flat_map(|row| {
                row.setup
                    .techniques
                    .iter()
                    .map(|technique| technique.catalogue)
            })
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
        ids: &[ActorId],
        resources: &mut Resources<'_>,
    ) -> Result<(
        Option<resonance_battle::DefenseSystemDefinition>,
        Vec<resonance_battle::HostedParticipant>,
    )> {
        let defense_members: Vec<_> = rows
            .iter()
            .zip(ids)
            .filter_map(|(row, &actor)| match &row.source {
                model::ModelSource::Enemy(slot) => {
                    let key = &self.enemies.resources[usize::from(*slot)].key;
                    self.defense_system
                        .contains(key)
                        .then_some((actor, key.clone()))
                }
                _ => None,
            })
            .collect();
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
                hosted_participants.push(resonance_battle::HostedParticipant {
                    actor: ids[self.party_actors.len() + slot],
                    host: ids[self.party_actors.len()],
                    anchor: resonance_battle::MeleeAnchor {
                        group: None,
                        resource: model.resource,
                        bone: bone.try_into()?,
                    },
                    release,
                    released_hurt: [
                        model::common_motion(row.model.as_deref(), MotionRole::Hurt),
                        model::motion(row.model.as_deref(), 4).or_else(|| {
                            model::common_motion(row.model.as_deref(), MotionRole::Hurt)
                        }),
                    ],
                });
            }
        }
        Ok((defense_system, hosted_participants))
    }
}
