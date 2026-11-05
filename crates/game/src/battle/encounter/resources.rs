//! Resolve action resources for this encounter.
use crate::battle::{self, ActionResources, EffectResource, model::ModelSource};
use anyhow::{Context, Result};
use resonance_battle::{ArteScene, ModelDefinition, Sound};
use resonance_content::{action, arte::AdmissionFlash, battle_effect, prepared::Files};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use symphonia_constants::{BattleCue, CommonEffect};

pub(in crate::battle) type SelectedActions =
    resonance_content::resources::Catalogue<action::Definition>;

pub(crate) struct Resources<'a> {
    pub files: &'a Files,
    pub menus: Option<&'a resonance_content::menu_data::MenuData>,
    pub costumes:
        BTreeMap<&'a resonance_content::characters::Key, &'a resonance_content::costumes::Key>,
    pub enemies: &'a [super::EnemyResource],
    pub catalogue: &'a resonance_content::arte::Catalogue,
    pub recoil: &'a battle::recoil::Parameters,
    pub party_null_motions: BTreeMap<resonance_content::characters::Key, &'a BTreeSet<u16>>,
    pub projectiles: &'a resonance_content::battle_projectile::Table,
    pub item_policies: Arc<BTreeMap<u16, resonance_battle::item::Policy>>,
    pub tints: Option<&'a battle_effect::Tints>,
    pub voices: &'a battle::voice::Resolver<'a>,
    pub common: EffectResource,
    pub techniques: EffectResource,
    pub authored_effects: BTreeMap<resonance_content::action::EffectKey, EffectResource>,
    pub(in crate::battle) actions: &'a SelectedActions,
    pub authored_motions: &'a battle::authored::MotionBindings,
    pub unison_scenes: BTreeMap<
        resonance_content::battle_scene::document::Key,
        super::EncounterScene<Option<EffectResource>>,
    >,
    pub enemy_effects: BTreeMap<u8, EffectResource>,
    pub arte_scenes: BTreeMap<ArteScene, super::EncounterScene<Option<EffectResource>>>,
    pub skill_weapons: BTreeMap<
        (resonance_content::characters::Key, u16),
        Vec<Arc<resonance_battle::WeaponDefinition>>,
    >,
    pub prepared: ActionResources,
    pub feedback: &'a mut battle::feedback::Feedback,
    pub spells: BTreeMap<u16, Arc<resonance_battle::PreparedSpell>>,
    pub sound: &'a mut dyn FnMut(Sound) -> Result<Option<Sound>>,
}

impl Resources<'_> {
    pub(super) fn prepare(&mut self) -> Result<()> {
        self.prepared.effect(self.common.clone())?;
        for bank in std::iter::once(&self.techniques).chain(self.enemy_effects.values()) {
            if !bank.members.is_empty() {
                self.prepared.effect(bank.clone())?;
            }
        }
        Ok(())
    }

    pub fn arte_handle(&self, key: &resonance_content::arte::document::Key) -> Result<u16> {
        Ok(u16::try_from(self.catalogue.entries().resolve(key)?)?)
    }
    pub(super) fn party(
        &mut self,
        form: Option<(usize, &resonance_content::menu_data::BattleForm)>,
        model: Option<&ModelDefinition>,
        input: &super::assets::PartyInput,
        bindings: &mut battle::ActionDefinitions,
    ) -> Result<PartyActions> {
        use resonance_content::{action::Execution, battle_normal::document::Role};
        let null_motions = &input.source.null_motions;
        let character = &input.character;
        let source = ModelSource::Party(character.clone());
        let member = self.voices.party_table().member(character)?;
        let mut normals = Vec::new();
        for role in Role::ALL {
            let normal = &member.normal_attacks[&role];
            let selected = self
                .actions
                .get(&normal.action)
                .context("uncaptured normal action")?;
            let attack = match &selected.execution {
                Execution::Normal { track } => {
                    self.prepare_normal(&source, track, model, null_motions)?
                }
                Execution::Martial(track) => {
                    self.local_attack(&source, &normal.action, track, model)?
                }
                _ => anyhow::bail!("directional normal requires a martial action"),
            };
            let action = battle::ActionDefinition::normal(attack, role, normal);
            normals.push(resonance_battle::NormalControl::bind(
                normal,
                bindings.insert(action),
            ));
        }
        let techniques = self.prepare_techniques(
            character,
            model,
            &input.action_profile,
            form,
            self.catalogue.learned_by(character)?,
            bindings,
        )?;
        if let Some((_, form)) = form {
            for link in &form.overlimit_links {
                let output = self.arte_handle(&link.finisher)?;
                anyhow::ensure!(
                    techniques.get(&output).is_some_and(|&action| matches!(
                        bindings[action].execution,
                        battle::ActionExecution::Attack(_)
                    )),
                    "battle form finisher {} must be a martial action",
                    link.finisher
                );
                for key in &link.after {
                    let id = self.arte_handle(key)?;
                    anyhow::ensure!(
                        techniques.get(&id).is_some_and(|&action| matches!(
                            &bindings[action].execution,
                            battle::ActionExecution::Attack(attack) if attack.chain_at.is_some()
                        )),
                        "battle form follow-up source {key} must be a martial action with chain_at"
                    );
                }
            }
        }
        Ok(PartyActions {
            normals: normals
                .try_into()
                .map_err(|_| anyhow::anyhow!("invalid normal count"))?,
            techniques,
        })
    }

    /// An encounter binds the repertoire. A menu preview binds the selected arte alone.
    pub(super) fn prepare_techniques(
        &mut self,
        character: &resonance_content::characters::Key,
        model: Option<&ModelDefinition>,
        profile: &resonance_content::battle_rules::ProfileKey,
        form: Option<(usize, &resonance_content::menu_data::BattleForm)>,
        keys: &[resonance_content::arte::document::Key],
        bindings: &mut battle::ActionDefinitions,
    ) -> Result<BTreeMap<u16, battle::ActionKey>> {
        use resonance_content::action::Execution;
        let source = ModelSource::Party(character.clone());
        let null_motions = self
            .party_null_motions
            .get(character)
            .copied()
            .context("missing party motion bindings")?;
        let member = self.voices.party_table().member(character)?;
        let guard = match form {
            Some((_, form)) => Some(&form.guard),
            None => member.special_guard.as_ref().map(|guard| &guard.arte),
        };
        let mut techniques = BTreeMap::new();
        let entries = self.catalogue.entries();
        for key in keys {
            let (handle, entry) = entries.lookup(key)?;
            let selected = self
                .actions
                .get(&entry.action)
                .with_context(|| format!("uncaptured arte action {}", entry.action))?;
            let cost = u16::from(entry.rules.tp_cost);
            let core = u16::try_from(handle)?;
            let special_guard = guard == Some(key);
            anyhow::ensure!(
                !special_guard
                    || matches!(
                        selected.execution,
                        Execution::Martial(_) | Execution::Technique { .. }
                    ),
                "special guard {key} must be a martial action"
            );
            let cutin = if let Some((owner, form)) = form
                && let Some(cutin) = form.cutins.get(key)
            {
                Some((
                    ArteScene::Form {
                        arte: core,
                        owner: owner.try_into()?,
                    },
                    cutin,
                ))
            } else {
                None
            };
            let mut feedback = None;
            let mut action = match &selected.execution {
                Execution::Unavailable => continue,
                Execution::Cast { release } => {
                    let mut cast = self.casting(&source, key, release, model, null_motions)?;
                    if let Some((scene, cutin)) = cutin {
                        anyhow::ensure!(
                            cutin.duration > 0 && cutin.at < cast.release.duration,
                            "invalid spell cut-in timing for {key}"
                        );
                        Arc::make_mut(&mut cast.release).cutin =
                            Some(resonance_battle::SpellCutin {
                                scene,
                                at: cutin.at,
                                duration: cutin.duration,
                                enemy_image: None,
                                hold_ticks: 0,
                                deferred_notice: None,
                                reveal: None,
                            });
                    }
                    feedback = Some(self.casting_feedback(&source, key, &mut cast)?);
                    battle::ActionDefinition {
                        normal: None,
                        tp_cost: cost,
                        execution: battle::ActionExecution::Casting(Arc::new(cast)),
                    }
                }
                Execution::Technique { .. } => {
                    let (track, alternate) = selected
                        .technique_tracks(Some(profile))
                        .context("missing party technique")?;
                    let motions = self.authored_motions.overrides(
                        model.context("missing martial action model")?,
                        &entry.action,
                        selected,
                    )?;
                    let technique = battle::martial::Technique {
                        owner: character,
                        motions: &motions,
                        catalogue: core,
                        alternate,
                    };
                    technique.prepare(self, model, track.clone(), cost)?
                }
                Execution::Martial(track) => battle::ActionDefinition::attack(
                    self.local_attack(&source, &entry.action, track, model)?,
                    cost,
                ),
                _ => anyhow::bail!("arte action is not an ordinary martial or spell recipe"),
            };
            if let battle::ActionExecution::Attack(attack) = &mut action.execution {
                let local = matches!(selected.execution, Execution::Martial(_));
                if special_guard || cutin.is_some() {
                    use battle::martial::Guard;
                    let guard = match (special_guard, &member.special_guard) {
                        (true, Some(profile)) if &profile.arte == key => {
                            Some(Guard::profile(self, &source, profile)?)
                        }
                        (true, _) => Some(Guard::Plain),
                        (false, _) => None,
                    };
                    super::form::apply_attack(attack, guard.as_ref(), cutin)
                        .with_context(|| format!("preparing {key}"))?;
                }
                if local {
                    battle::martial::default_notice(&mut attack.events);
                }
            }
            let action = bindings.insert(action);
            if let Some(feedback) = feedback {
                self.feedback.casting.insert(action, feedback);
            }
            if !special_guard
                && let Some(flash) =
                    battle::contact_feedback::admission(self.tints, entry.rules.admission_flash)
            {
                self.feedback.admission_flashes.insert(action, flash);
            }
            let ring = match entry.rules.admission_flash {
                Some(AdmissionFlash::Advanced) => Some(CommonEffect::AdvancedAdmission),
                Some(AdmissionFlash::Arcane) => Some(CommonEffect::ArcaneAdmission),
                _ => None,
            };
            if let Some(member) = ring
                && self.common.bank.is_some()
            {
                let ring = self.common_effect(member)?;
                self.feedback.admission_rings.insert(action, ring);
            }
            techniques.insert(core, action);
        }
        Ok(techniques)
    }

    /// Resolve a spell once, independently of whether an actor chants or releases it directly.
    fn spell(
        &mut self,
        technique: u16,
        release: &action::Release,
    ) -> Result<Arc<resonance_battle::PreparedSpell>> {
        if let Some(spell) = self.spells.get(&technique) {
            return Ok(Arc::clone(spell));
        }
        let (_, arte) = self.catalogue.entries().entry(usize::from(technique))?;
        let mut bindings = battle::stored_spells::SpellResources {
            files: self.files,
            recoil: self.recoil,
            common: &self.common,
            techniques: &self.techniques,
            effects: &mut self.prepared,
            sound: self.sound,
        };
        let spell = match release {
            action::Release::Timeline(spell) => {
                self.timeline_release(spell, arte.rules.capabilities.target)?
            }
            action::Release::Resident { spell } => {
                battle::resident_spells::prepare(self.projectiles, spell, &mut bindings)?
            }
            action::Release::Support { spell } => battle::support_spells::prepare(
                spell,
                &arte.rules,
                self.tints,
                bindings.techniques,
                bindings.common,
                bindings.effects,
            )?,
            action::Release::Scene { scene } => {
                let scene = self
                    .arte_scenes
                    .get(&ArteScene::Spell(technique))
                    .with_context(|| format!("missing spell scene {scene} for arte {technique}"))?
                    .map_bank(|bank| bank.clone().context("spell scene needs an effect bank"))?;
                use resonance_content::battle_scene::SpellRecipe;
                if let Some(SpellRecipe::Summon(recipe)) = &scene.choreography.spell_recipe {
                    battle::summons::prepare(recipe, &scene, self.voices, &mut bindings)?
                } else {
                    let mut prepared = battle::stored_spells::prepare(&scene, &mut bindings)?;
                    if let Some(SpellRecipe::FixedPattern(pattern)) =
                        &scene.choreography.spell_recipe
                        && let Some((sound, priority)) = &pattern.contact_sound
                        && let Some(sound) = (bindings.sound)(
                            self.voices
                                .sound(sound, resonance_content::sound::Role::Effect)?,
                        )?
                    {
                        prepared.contact_sound = Some((sound, *priority));
                    }
                    prepared
                }
            }
        };
        let spell = Arc::new(spell);
        self.spells.insert(technique, Arc::clone(&spell));
        Ok(spell)
    }

    pub(crate) fn casting_feedback(
        &mut self,
        source: &ModelSource,
        key: &resonance_content::arte::document::Key,
        cast: &mut resonance_battle::CastingDefinition,
    ) -> Result<battle::feedback::CastingFeedback> {
        let transition_ticks = cast.release.transition_ticks;
        let core = self.arte_handle(key)?;
        let rule = self.catalogue.definition(key)?;
        cast.threat = Some(resonance_battle::CastingThreat {
            offensive: rule.capabilities.offensive,
            element: rule.element,
        });
        let lines =
            self.voices
                .casting_lines(source, key, rule, cast.release_voice, &mut self.sound)?;
        let lead = |(_, ticks): (Sound, u16)| {
            u32::from(ticks) + u32::from(resonance_content::battle_profile::INCANTATION_TAIL_TICKS)
        };
        cast.incantation_lead = lines.chant.map(lead);
        cast.self_incantation_lead = lines.self_chant.map(lead);
        cast.fallback_incantation_lead = lines.fallback.map(lead);
        let [chant_effect, release] = rule.casting.effects.members();
        let opening = (transition_ticks > 0).then(|| rule.casting.effects.opening_member());
        Ok(battle::feedback::CastingFeedback {
            catalogue: resonance_battle::TechniqueId(core),
            deferred_notice: cast
                .release
                .cutin
                .as_ref()
                .is_some_and(|portrait| portrait.deferred_notice.is_some()),
            chant_voice: lines.chant.map(|(sound, _)| sound),
            self_chant_voice: lines.self_chant.map(|(sound, _)| sound),
            fallback_voice: lines.fallback.map(|(sound, _)| sound),
            release_voice: lines.release,
            start_sound: (self.sound)(Sound::from(BattleCue::CastingStart))?,
            release_sound: (self.sound)(Sound::Cue(if transition_ticks > 0 {
                BattleCue::StoredSpellRelease.raw()
            } else {
                BattleCue::SpellRelease.raw()
            }))?,
            chant_effect: self.common_effect(chant_effect)?,
            charged_effect: self.common_effect(CommonEffect::ChargedSpell)?,
            stored_effect: self.common_effect(CommonEffect::SkillReady)?,
            release_effect: self.common_effect(release)?,
            opening_effect: opening
                .map(|member| self.common_effect(member))
                .transpose()?,
            tint: self
                .tints
                .and_then(|tints| tints.effect(usize::from(rule.element_index())))
                .unwrap_or_default(),
        })
    }

    /// The cached choreography can be shared by a party caster and several enemies.
    /// Bind scene gestures, portraits and fixed lines only on the caster's copy.
    pub(in crate::battle) fn cast_spell(
        &mut self,
        source: &battle::model::ModelSource,
        technique: u16,
        release: &action::Release,
        motion: Option<(&ModelDefinition, &BTreeSet<u16>)>,
    ) -> Result<Arc<resonance_battle::PreparedSpell>> {
        use battle::stored_spells;
        use resonance_content::battle_scene::{EnemyPortrait, PatternPolicy, SpellRecipe};
        let mut spell = self.spell(technique, release)?;
        let recipe = self
            .arte_scenes
            .get(&ArteScene::Spell(technique))
            .and_then(|scene| scene.choreography.spell_recipe.as_ref());
        if let Some((model, empty)) = motion
            && let Some(SpellRecipe::FixedPattern(pattern)) = recipe
            && let PatternPolicy::CasterPose { gesture, .. } = &pattern.policy
            && !empty.contains(&gesture.clip)
            && let resonance_battle::SpellPolicy::CasterPose { pose, .. } =
                &mut Arc::make_mut(&mut spell).policy
        {
            *pose = Some(
                model
                    .action_pose(*gesture)
                    .context("caster gesture is not prepared")?,
            );
        }
        let Some(cutin) = recipe.and_then(SpellRecipe::cutin) else {
            return Ok(spell);
        };
        let start = stored_spells::TRANSITION_TICKS + stored_spells::ACTIVE_START_TICKS;
        let (enemy_image, speaks) = match source {
            ModelSource::Party(_) if !self.voices.transformed(source) => (None, true),
            ModelSource::Enemy(index) => {
                let enemy = &self.enemies[usize::from(*index)].key;
                let image = cutin
                    .enemy_portrait
                    .as_ref()
                    .map(|portrait| match portrait {
                        EnemyPortrait::Shared => 0,
                        EnemyPortrait::Alternate { except } => u8::from(except != enemy),
                    });
                (image, cutin.enemy_speaker.as_ref() == Some(enemy))
            }
            _ => return Ok(spell),
        };
        if enemy_image.is_some() || matches!(source, ModelSource::Party(_)) {
            Arc::make_mut(&mut spell).cutin = Some(resonance_battle::SpellCutin {
                at: start + cutin.tick,
                scene: ArteScene::Spell(technique),
                enemy_image,
                duration: cutin.duration,
                hold_ticks: cutin.hold_ticks,
                deferred_notice: cutin
                    .deferred_notice
                    .map(|(tick, duration)| (start + tick, duration)),
                reveal: cutin
                    .reveal
                    .as_ref()
                    .map(|(tick, text, duration)| (start + tick, text.clone(), *duration)),
            });
        }
        if !speaks {
            return Ok(spell);
        }
        for (tick, key) in &cutin.voices {
            if let Some(line) =
                self.voices
                    .absolute_keyed(source.clone(), Some(key), &mut self.sound)?
            {
                Arc::make_mut(&mut spell).voices.push((start + tick, line));
            }
        }
        Ok(spell)
    }

    pub(crate) fn casting(
        &mut self,
        source: &ModelSource,
        key: &resonance_content::arte::document::Key,
        release: &action::Release,
        model: Option<&ModelDefinition>,
        null_motions: &BTreeSet<u16>,
    ) -> Result<resonance_battle::CastingDefinition> {
        use resonance_content::battle_scene::SpellRecipe;

        let core = self.arte_handle(key)?;
        let entry = self.catalogue.entries().get(key)?;
        let rule = &entry.rules;
        if let action::Release::Timeline(spell) = release {
            let prepared = self.spell(core, release)?;
            return self.timeline_cast(
                source,
                &entry.action,
                model,
                spell,
                rule.capabilities.target,
                prepared,
            );
        }
        let profile = self.voices.profile(source.clone())?;
        let body_motion = !profile.traits.body_motion_disabled;
        let scene_motion = body_motion || matches!(source, ModelSource::Party(_));
        let motion = model
            .filter(|_| scene_motion)
            .map(|model| (model, null_motions));
        let spell = self.cast_spell(source, core, release, motion)?;
        let mut cast = resonance_battle::CastingDefinition {
            profile_ticks: profile.casting.base_ticks,
            spell_ticks: rule.cast_time_adjustment,
            fixed_timing: rule.casting.fixed_timing,
            recovery: u32::try_from(rule.recovery_ticks).context("negative casting recovery")?,
            ..resonance_battle::CastingDefinition::new(rule.capabilities.target, spell)
        };

        let recipe = self
            .arte_scenes
            .get(&ArteScene::Spell(core))
            .and_then(|scene| scene.choreography.spell_recipe.as_ref());
        if let Some(SpellRecipe::FixedPattern(pattern)) = recipe {
            cast.hide_primary_weapons =
                pattern.hide_primary_weapons && cast.release.transition_ticks > 0;
        }
        if let ModelSource::Party(owner) = source {
            if let Some(model) = model
                && body_motion
            {
                cast.chant = self
                    .voices
                    .party_table()
                    .member(owner)?
                    .chant_sequence
                    .iter()
                    .map(|&(at, pose)| {
                        Ok((
                            at,
                            battle::model::action_pose(Some(model), pose)
                                .context("chant motion is not prepared")?,
                        ))
                    })
                    .collect::<Result<_>>()?;
            }
            // Party summons supply a complete release animation.
            if cast.release.summon.is_some() {
                return Ok(cast);
            }
        }
        if cast.release.transition_ticks > 0 && cast.release.summon.is_none() {
            if scene_motion {
                cast.release_pose = stored_cast_pose(
                    model.context("stored spell requires its caster model")?,
                    profile.casting,
                    null_motions,
                    cast.release.transition_ticks,
                )?;
            }
        } else {
            cast.release_pose = anticipated_cast_pose(model, profile.casting, body_motion)?;
        }
        Ok(cast)
    }

    pub(crate) fn common_effect(
        &mut self,
        member: CommonEffect,
    ) -> Result<resonance_battle::EffectAppearance> {
        self.prepared.effect_member(&self.common, member.raw())
    }
}

/// Definition keys are produced alongside the actor's action metadata.
pub(super) struct PartyActions {
    pub normals: [resonance_battle::NormalControl; 7],
    pub techniques: BTreeMap<u16, battle::ActionKey>,
}

/// Automatic casters begin their resident release gesture before payment.
fn anticipated_cast_pose(
    model: Option<&ModelDefinition>,
    poses: resonance_content::battle_profile::Casting,
    body_motion: bool,
) -> Result<resonance_battle::CastReleasePose> {
    let release = if let Some(model) = model
        && body_motion
        && model.reactions.cast.is_some()
    {
        const RELEASE_START_UPDATES: f32 = 4.;
        let pose = poses.release();
        anyhow::ensure!(
            pose.rate.is_finite() && pose.rate > 0.,
            "casting release rate must be positive"
        );
        let mut release = battle::model::action_pose(Some(model), pose)
            .context("casting release pose is not prepared")?;
        release.start = RELEASE_START_UPDATES * pose.rate;
        Some(release)
    } else {
        None
    };
    Ok(resonance_battle::CastReleasePose::Anticipated {
        release,
        release_loop_start: poses.release_loop_start,
    })
}

/// Both actor kinds use the same opening-to-release schedule for stored spells.
fn stored_cast_pose(
    model: &ModelDefinition,
    poses: resonance_content::battle_profile::Casting,
    null_motions: &BTreeSet<u16>,
    transition_ticks: u16,
) -> Result<resonance_battle::CastReleasePose> {
    // Empty poses retain ownership so the current animation keeps advancing.
    if null_motions.contains(&poses.opening_clip) && null_motions.contains(&poses.release_clip) {
        return Ok(resonance_battle::CastReleasePose::Scene {
            opening: None,
            release: None,
            release_loop_start: 0.,
            at: 0,
        });
    }
    let bind = |pose: resonance_content::battle_action::ActionPose| -> Result<_> {
        battle::model::action_pose(Some(model), pose).context("stored spell pose is not prepared")
    };
    let opening = (!null_motions.contains(&poses.opening_clip))
        .then(|| bind(poses.opening()))
        .transpose()?;
    let release = bind(poses.release())?;
    let duration = model.motions[&release.motion.clip].duration_frames;
    anyhow::ensure!(
        poses.release_loop_start.is_finite()
            && (0.0..=duration).contains(&poses.release_loop_start),
        "invalid stored spell release loop"
    );
    let release_ticks = (duration / release.rate) as u16 + u16::from(release.blend);
    Ok(resonance_battle::CastReleasePose::Scene {
        opening,
        release: Some(release),
        release_loop_start: poses.release_loop_start,
        at: transition_ticks.saturating_sub(release_ticks),
    })
}
