use super::*;

impl Assets {
    pub(super) fn accessories(
        &self,
        art: &mut Artwork<'_>,
        rows: &[ActorRow<'_>],
        ids: &[ActorId],
        colette_has_wings: bool,
    ) -> Result<Vec<super::super::ModelAccessory>> {
        let Artwork {
            handles, models, ..
        } = art;
        let mut accessories: Vec<_> = self
            .party_actors
            .iter()
            .enumerate()
            .find(|(_, input)| {
                self.native_role(&input.character)
                    .is_ok_and(|role| role == Some(Character::Colette))
                    && colette_has_wings
            })
            .filter(|(slot, _)| rows[*slot].model.is_some())
            .map(|(slot, input)| -> Result<_> {
                let (wings, render) = render::wings(
                    &self.files,
                    &input.source,
                    ids[slot],
                    handles.resource(),
                    self.common_effects
                        .as_deref()
                        .context("wing sparkle effects are missing")?,
                )?;
                models.push(render);
                Ok(wings)
            })
            .transpose()?
            .into_iter()
            .collect();
        for (slot, row) in rows.iter().enumerate() {
            let model::ModelSource::Enemy(enemy) = row.source else {
                continue;
            };
            let Some(body) = &row.model else { continue };
            let input = &self.enemy_inputs[usize::from(enemy)];
            let Some(source) = &input.model else {
                continue;
            };
            for binding in &source.source.attached_models {
                let wing = input
                    .effects
                    .as_ref()
                    .and_then(|bank| bank.art.as_ref())
                    .and_then(|art| art.models.get(&binding.model_slot))
                    .with_context(|| format!("enemy {enemy} attached model is not prepared"))?;
                let (accessory, render) = render::prepare_accessory(
                    &self.files,
                    &wing.layers,
                    &body.skeleton,
                    ids[slot],
                    handles.resource(),
                    if binding.wing_layers {
                        render::AccessoryStyle::EnemyWings
                    } else {
                        render::AccessoryStyle::Ordinary
                    },
                    binding,
                )?;
                accessories.push(accessory);
                models.push(render);
            }
        }
        Ok(accessories)
    }

    pub(super) fn enemy_openings(
        &self,
        rows: &[ActorRow<'_>],
        ids: &[ActorId],
        sources: &[model::ModelSource],
        presentation_effects: &PresentationEffects,
        resources: &mut Resources<'_>,
    ) -> Result<(
        Vec<resonance_battle::EnemyPresentation>,
        Vec<resonance_battle::EnemyConversation>,
    )> {
        let voices = resources.voices;
        let sound = &mut *resources.sound;
        let mut enemy_presentations = Vec::new();
        let mut enemy_conversations = Vec::new();
        for (index, source) in sources.iter().enumerate() {
            let model::ModelSource::Enemy(enemy) = source else {
                continue;
            };
            if let Some(mut presentation) = self.enemy_inputs[usize::from(*enemy)]
                .definition
                .presentation
                .clone()
            {
                use resonance_content::battle_enemy::{EntranceCue, Opening};
                if let Some(conversation) = presentation.conversation.take()
                    && let Some(conversation) =
                        prepare_conversation(&conversation, sources, ids, index, |source, line| {
                            voices.absolute_keyed(source.clone(), line, &mut *sound)
                        })?
                {
                    enemy_conversations.push(conversation);
                }
                let speaker_source = match &presentation.opening {
                    Some(Opening::Entrance(entrance)) => entrance
                        .staging
                        .as_ref()
                        .map(|staging| model::ModelSource::Party(staging.character.clone())),
                    _ => None,
                };
                let speaker = speaker_source
                    .as_ref()
                    .and_then(|speaker| sources.iter().position(|source| source == speaker))
                    .filter(|&slot| !rows[slot].setup.battle_form)
                    .map(|slot| ids[slot]);
                if speaker_source.is_some() && speaker.is_none() {
                    presentation.opening = match &presentation.opening {
                        Some(Opening::Entrance(entrance)) => entrance
                            .staging
                            .as_ref()
                            .and_then(|staging| staging.fallback.clone())
                            .map(Opening::Voice),
                        _ => None,
                    };
                }
                let speaker_model =
                    speaker.and_then(|speaker| rows[speaker.index()].model.as_ref());
                if let Some(Opening::Entrance(entrance)) = &presentation.opening {
                    for (_, cue) in &entrance.cues {
                        match cue {
                            EntranceCue::Pose { clip, .. } => ensure!(
                                rows[index]
                                    .model
                                    .as_ref()
                                    .is_some_and(|model| model.motions.contains_key(clip)),
                                "entrance pose is absent"
                            ),
                            EntranceCue::PartyPose { clip, .. } => ensure!(
                                speaker_model.is_some_and(|model| model.motions.contains_key(clip)),
                                "entrance speaker pose is absent"
                            ),
                            _ => {}
                        }
                    }
                }
                let own_voices = voices.available_voices(source)?.is_some();
                let speaker_voices = speaker_source
                    .as_ref()
                    .filter(|_| speaker.is_some())
                    .map(|source| voices.available_voices(source))
                    .transpose()?
                    .flatten()
                    .is_some();
                match &mut presentation.opening {
                    Some(Opening::Voice(voice)) if !own_voices => voice.sound = None,
                    Some(Opening::Entrance(entrance)) => {
                        entrance.cues.retain(|(_, cue)| match cue {
                            EntranceCue::Voice(_) => own_voices,
                            EntranceCue::PartyVoice(_) => speaker_voices,
                            _ => true,
                        })
                    }
                    _ => {}
                }
                let presentation = presentation.try_map(
                    Ok,
                    |key| {
                        sound(voices.sound(&key, resonance_content::sound::Role::ActionVoice)?)?
                            .context("required entrance sound was suppressed")
                    },
                    |effect| {
                        let resource = presentation_effects
                            .get(&effect.bank)
                            .context("entrance effect bank was not captured")?;
                        resources.prepared.effect_member(resource, effect.program)
                    },
                )?;
                enemy_presentations.push(resonance_battle::EnemyPresentation {
                    actor: ids[index],
                    definition: presentation,
                    model: rows[index]
                        .model
                        .as_ref()
                        .context("enemy presentation model absent")?
                        .resource,
                    speaker,
                    speaker_model: speaker_model.map(|model| model.resource),
                });
            }
        }
        Ok((enemy_presentations, enemy_conversations))
    }

    pub(super) fn entry_voice(
        &self,
        rows: &[ActorRow<'_>],
        ids: &[ActorId],
        level_difference: i8,
        cosmetic_random: &mut Random,
        resources: &mut Resources<'_>,
    ) -> Result<()> {
        let voices = resources.voices;
        let party = &self.party;
        if self.enemies.settings.entry_voice && self.events.is_none() {
            let mut choices = Vec::new();
            let major = rows
                .iter()
                .skip(self.party_actors.len())
                .any(|row| row.profile.size.wide_camera());
            for (index, row) in rows[..self.party_actors.len()].iter().enumerate() {
                if !row.actor.available() || row.actor.hp == 0 {
                    continue;
                }
                let Some(profile) = &voices.profile(row.source.clone())?.voices else {
                    continue;
                };
                for line in battle::voice::entry_lines(
                    profile,
                    party.battles.previous_formation.as_ref() == Some(self.setup.formation()?),
                    major,
                    self.party_actors.len(),
                    self.enemies.spawns.len(),
                    i32::from(level_difference),
                ) {
                    if let Some(voice) = voices.absolute_keyed(
                        row.source.clone(),
                        line.as_ref(),
                        &mut *resources.sound,
                    )? {
                        choices.push((ids[index], voice));
                    }
                }
            }
            if !choices.is_empty() {
                let index = usize::from(cosmetic_random.next_u16()) % choices.len();
                resources.feedback.entry_voice = Some(choices.swap_remove(index));
            }
        }

        Ok(())
    }

    pub(super) fn render_effects(
        &self,
        action_resources: &battle::ActionResources,
        common_id: ResourceId,
        techniques_id: ResourceId,
        tints: Option<&resonance_content::battle_effect::Tints>,
    ) -> Result<(
        Vec<super::super::RenderEffect>,
        Option<(ResourceId, Arc<resonance_battle::ParticleDefinition>)>,
    )> {
        let stun_particle = self
            .common_effects
            .as_ref()
            .map(|source| {
                self.files.diagnostics().attempt(
                    "stun bird artwork",
                    source
                        .named_particle(resonance_content::battle_effect::document::STUN_BIRD)
                        .map(|(member, data)| {
                            (
                                common_id,
                                Arc::new(resonance_battle::ParticleDefinition {
                                    member: u16::from(member),
                                    model: None,
                                    data: data.clone(),
                                }),
                            )
                        }),
                )
            })
            .transpose()?
            .flatten();
        let effects = action_resources
            .effects
            .values()
            .filter_map(|effect| effect.bank.as_ref().map(|source| (effect, source)))
            .map(|(effect, source)| {
                let mut render = render::effects(
                    effect.resource,
                    source,
                    &effect.members,
                    // Elemental attack, casting and seal feedback use resident banks.
                    // Other banks retain the palettes selected by their programs.
                    tints.filter(|_| {
                        effect.resource == common_id || effect.resource == techniques_id
                    }),
                    self.files.diagnostics(),
                )?;
                if effect.resource == common_id
                    && let Some((_, particle)) = &stun_particle
                {
                    render.members.insert(particle.member);
                }
                Ok(render)
            })
            .collect::<Result<_>>()?;
        Ok((effects, stun_particle))
    }

    pub(super) fn head_anchors(
        &self,
        rows: &[ActorRow<'_>],
    ) -> Result<Vec<resonance_battle::HeadAnchor>> {
        rows.iter()
            .map(|row| {
                let anchor = &row.profile.head_anchor;
                let bone = if let Some(model) = &row.model {
                    self.files
                        .diagnostics()
                        .attempt(
                            "battle head anchor",
                            (|| {
                                let bone =
                                    model.skeleton.bone(&anchor.bone).with_context(|| {
                                        format!("head joint {:?} is missing", anchor.bone)
                                    })?;
                                u8::try_from(bone).context("head joint exceeds u8")
                            })(),
                        )?
                        .unwrap_or(0)
                } else {
                    0
                };
                Ok(resonance_battle::HeadAnchor {
                    bone,
                    offset: anchor.offset,
                })
            })
            .collect()
    }
}
