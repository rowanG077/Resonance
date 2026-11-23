use super::*;

impl Assets {
    pub(super) fn accessories(
        &self,
        art: &mut Artwork<'_>,
        rows: &[ActorRow<'_>],
        colette_has_wings: bool,
    ) -> Result<Vec<super::super::ModelAccessory>> {
        let mut accessories = Vec::new();
        let mut wings = colette_has_wings;
        for row in rows {
            let input = match &row.owner {
                Owner::Party(fighter) => {
                    let input = fighter.input;
                    if wings && input.role == Some(Character::Colette) {
                        wings = false;
                        if row.model.is_some() {
                            let bank = self
                                .common_effects
                                .as_deref()
                                .context("wing sparkle effects are missing")?;
                            accessories.push(art.wings(&input.source, row.id, bank)?);
                        }
                    }
                    continue;
                }
                Owner::Enemy { input, .. } => input,
            };
            let Some(body) = &row.model else { continue };
            let enemy = input.slot;
            let Some(source) = &input.model else { continue };
            for binding in &source.source.attached_models {
                let wing = input
                    .effects
                    .as_ref()
                    .and_then(|bank| bank.art.as_ref())
                    .and_then(|art| art.models.get(&binding.model_slot))
                    .with_context(|| format!("enemy {enemy} attached model is not prepared"))?;
                accessories.push(art.accessory(
                    &wing.layers,
                    &body.skeleton,
                    row.id,
                    if binding.wing_layers {
                        render::AccessoryStyle::EnemyWings
                    } else {
                        render::AccessoryStyle::Ordinary
                    },
                    binding,
                )?);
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
        use resonance_content::battle_enemy::{EntranceCue, Opening};
        for (index, row) in rows.iter().enumerate() {
            let Owner::Enemy { input, .. } = &row.owner else {
                continue;
            };
            let Some(mut presentation) = input.definition.presentation.clone() else {
                continue;
            };
            if let Some(conversation) = presentation.conversation.take()
                && let Some(conversation) =
                    prepare_conversation(&conversation, sources, ids, index, |source, line| {
                        voices.absolute_keyed(source.clone(), line, &mut *sound)
                    })?
            {
                enemy_conversations.push(conversation);
            }
            let mut speaker = None;
            if let Some(Opening::Entrance(entrance)) = &presentation.opening
                && let Some(stage) = &entrance.staging
            {
                let source = model::ModelSource::Party(stage.character.clone());
                speaker = sources
                    .iter()
                    .position(|v| *v == source)
                    .filter(|&i| !rows[i].setup.battle_form)
                    .map(|i| ids[i]);
                if speaker.is_none() {
                    presentation.opening = stage.fallback.clone().map(Opening::Voice);
                }
            }
            let speaker_model = speaker.and_then(|id| rows[id.index()].model.as_ref());
            let model = row.model.as_ref();
            if let Some(Opening::Entrance(entrance)) = &presentation.opening {
                for (_, cue) in &entrance.cues {
                    match cue {
                        EntranceCue::Pose { clip, .. } => ensure!(
                            model.is_some_and(|model| model.motions.contains_key(clip)),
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
            let own_voices = voices.available_voices(&sources[index])?.is_some();
            let speaker_voices = if let Some(id) = speaker {
                voices.available_voices(&sources[id.index()])?.is_some()
            } else {
                false
            };
            match &mut presentation.opening {
                Some(Opening::Voice(voice)) if !own_voices => voice.sound = None,
                Some(Opening::Entrance(entrance)) => entrance.cues.retain(|(_, cue)| match cue {
                    EntranceCue::Voice(_) => own_voices,
                    EntranceCue::PartyVoice(_) => speaker_voices,
                    _ => true,
                }),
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
                actor: row.id,
                definition: presentation,
                model: model.context("enemy presentation model absent")?.resource,
                speaker,
                speaker_model: speaker_model.map(|model| model.resource),
            });
        }
        Ok((enemy_presentations, enemy_conversations))
    }

    pub(super) fn entry_voice(
        &self,
        rows: &[ActorRow<'_>],
        level_difference: i8,
        cosmetic_random: &mut Random,
        resources: &mut Resources<'_>,
    ) -> Result<()> {
        let voices = resources.voices;
        let party = &self.party;
        if !self.enemies.settings.entry_voice || self.events.is_some() {
            return Ok(());
        }
        let mut choices = Vec::new();
        let major = rows
            .iter()
            .skip(self.party_actors.len())
            .any(|row| row.profile.size.wide_camera());
        for row in &rows[..self.party_actors.len()] {
            if !row.actor.available() || row.actor.hp == 0 {
                continue;
            }
            let Some(profile) = &voices.profile(row.source())?.voices else {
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
                if let Some(voice) =
                    voices.absolute_keyed(row.source(), line.as_ref(), &mut *resources.sound)?
                {
                    choices.push((row.id, voice));
                }
            }
        }
        if !choices.is_empty() {
            let index = usize::from(cosmetic_random.next_u16()) % choices.len();
            resources.feedback.entry_voice = Some(choices.swap_remove(index));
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
        use resonance_content::battle_effect::document::STUN_BIRD;
        let diagnostics = self.files.diagnostics();
        let mut stun_particle = None;
        if let Some(bank) = &self.common_effects
            && let Some((member, data)) =
                diagnostics.attempt("stun bird artwork", bank.named_particle(STUN_BIRD))?
        {
            let particle = resonance_battle::ParticleDefinition {
                member: u16::from(member),
                model: None,
                data: data.clone(),
            };
            stun_particle = Some((common_id, Arc::new(particle)));
        }
        let mut effects =
            render::selected_effects(action_resources, tints, diagnostics, |id, _| {
                id == common_id || id == techniques_id
            })?;
        if let Some((_, particle)) = &stun_particle
            && let Some(render) = effects.iter_mut().find(|r| r.resource == common_id)
        {
            render.members.insert(particle.member);
        }
        Ok((effects, stun_particle))
    }

    pub(super) fn head_anchors(
        &self,
        rows: &[ActorRow<'_>],
    ) -> Result<Vec<resonance_battle::HeadAnchor>> {
        let mut anchors = Vec::with_capacity(rows.len());
        for row in rows {
            let anchor = &row.profile.head_anchor;
            let mut bone = 0;
            if let Some(model) = &row.model {
                let joint = model
                    .skeleton
                    .bone(&anchor.bone)
                    .with_context(|| format!("head joint {:?} is missing", anchor.bone))
                    .and_then(|id| u8::try_from(id).context("head joint exceeds u8"));
                bone = self
                    .files
                    .diagnostics()
                    .attempt("battle head anchor", joint)?
                    .unwrap_or(0);
            }
            anchors.push(resonance_battle::HeadAnchor {
                bone,
                offset: anchor.offset,
            });
        }
        Ok(anchors)
    }
}
