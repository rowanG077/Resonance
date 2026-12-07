//! Resolve action resources for this encounter.
use crate::battle::{self, ActionResources, EffectResource, model::ModelSource};
use anyhow::{Context, Result};
use resonance_battle::{
    ArteScene, CastReleasePose, CastingDefinition, ModelDefinition, PreparedSpell, Sound,
    SpellCutin,
};
use resonance_content::{
    action::{self, Release},
    arte::{
        AdmissionFlash, Catalogue,
        document::{Entry, Key as ArteKey},
    },
    battle_effect,
    battle_scene::SpellRecipe,
    prepared::Files,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use symphonia_constants::{BattleCue, CommonEffect};

pub(in crate::battle) type SelectedActions =
    resonance_content::resources::Catalogue<action::Definition>;

/// A named arte, its catalogue handle and rules are resolved together.
/// Actor binding, spell caches and feedback all consume this same selection.
#[derive(Clone, Copy)]
pub(in crate::battle) struct Arte<'a> {
    pub id: u16,
    pub key: &'a ArteKey,
    pub entry: &'a Entry,
}

impl<'a> Arte<'a> {
    pub fn resolve(catalogue: &'a Catalogue, key: &'a ArteKey) -> Result<Self> {
        let (id, entry) = catalogue.entries().lookup(key)?;
        Ok(Self {
            id: id.try_into()?,
            key,
            entry,
        })
    }
}

/// Multiple named actions and scenes may reference the same physical
/// bank. Keep the model bindings shared until a member is requested.
pub(in crate::battle) type SharedBank = Arc<EffectResource>;
type ArteScenes = BTreeMap<ArteScene, super::EncounterScene<Option<SharedBank>>>;

fn spell_recipe(scenes: &ArteScenes, id: u16) -> Option<&SpellRecipe> {
    scenes
        .get(&ArteScene::Spell(id))?
        .choreography
        .spell_recipe
        .as_ref()
}

/// A thrown weapon belongs to its local skill bank when one was selected.
/// Otherwise the actor uses the resident techniques bank.
pub(super) fn weapon_bank<'a>(
    scenes: &'a ArteScenes,
    techniques: &'a EffectResource,
    skill: Option<u16>,
) -> Option<&'a EffectResource> {
    match skill {
        Some(id) => scenes.get(&ArteScene::Skill(id))?.bank.as_deref(),
        None => Some(techniques),
    }
}

pub(crate) struct Resources<'a> {
    pub files: &'a Files,
    pub encounter: Option<&'a super::Assets>,
    pub rules: &'a resonance_content::battle_rules::Captured,
    pub item_policies: resonance_battle::item::Policies,
    pub voices: &'a battle::voice::Resolver<'a>,
    pub common: EffectResource,
    pub techniques: SharedBank,
    pub(in crate::battle) scenes: super::assets::SceneBanks<SharedBank>,
    pub(in crate::battle) actions: &'a SelectedActions,
    pub authored_motions: battle::authored::MotionBindings,
    pub enemy_effects: Vec<EffectResource>,
    pub definitions: battle::ActionDefinitions,
    pub prepared: ActionResources,
    pub feedback: battle::feedback::Feedback,
    pub spells: BTreeMap<u16, Arc<PreparedSpell>>,
    pub sound: &'a mut dyn FnMut(Sound) -> Result<Option<Sound>>,
}

impl Resources<'_> {
    pub(in crate::battle) fn voice(
        &mut self,
        actor: &ModelSource,
        key: Option<&resonance_content::sound::Key>,
    ) -> Result<Option<Sound>> {
        self.voices.absolute_keyed(actor, key, &mut self.sound)
    }

    pub(super) fn prepare(&mut self) -> Result<()> {
        self.prepared.effect(self.common.clone())?;
        for bank in std::iter::once(self.techniques.as_ref()).chain(&self.enemy_effects) {
            if !bank.members.is_empty() {
                self.prepared.effect(bank.clone())?;
            }
        }
        Ok(())
    }

    pub fn arte_handle(&self, key: &ArteKey) -> Result<u16> {
        Ok(u16::try_from(
            self.rules.techniques.entries().resolve(key)?,
        )?)
    }
    /// Both detached previews and live rosters bind one resolved arte at a time.
    pub(super) fn prepare_technique(
        &mut self,
        performer: battle::martial::Performer<'_>,
        model: Option<&ModelDefinition>,
        arte: Arte<'_>,
    ) -> Result<Option<battle::ActionKey>> {
        use resonance_content::action::Execution;
        let source = performer.source;
        let form = performer.form;
        let key = arte.key;
        let entry = arte.entry;
        let guard = match form {
            Some((_, form)) => Some(&form.guard),
            None => performer.guard.map(|guard| &guard.arte),
        };
        let selected = self
            .actions
            .get(&entry.action)
            .with_context(|| format!("uncaptured arte action {}", entry.action))?;
        let cost = u16::from(entry.rules.tp_cost);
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
                    arte: arte.id,
                    owner: owner.try_into()?,
                },
                cutin,
            ))
        } else {
            None
        };
        let action = if let Execution::Cast { release } = &selected.execution {
            let mut cast = self.casting(source, arte, release, model, performer.null_motions)?;
            if let Some((scene, cutin)) = cutin {
                anyhow::ensure!(
                    cutin.duration > 0 && cutin.at < cast.release.duration,
                    "invalid spell cut-in timing for {key}"
                );
                Arc::make_mut(&mut cast.release).cutin = Some(SpellCutin {
                    scene,
                    at: cutin.at,
                    duration: cutin.duration,
                    enemy_image: None,
                    hold_ticks: 0,
                    deferred_notice: None,
                    reveal: None,
                });
            }
            self.register_cast(source, Some(arte), cast, cost, None)?
        } else {
            let mut attack = match &selected.execution {
                Execution::Unavailable => return Ok(None),
                Execution::Technique { .. } => {
                    let (track, alternate) = selected
                        .technique_tracks(Some(performer.profile))
                        .context("missing party technique")?;
                    let model = model.context("missing martial action model")?;
                    let motions = self.authored_motions.overrides(model, &entry.action)?;
                    let technique = battle::martial::Technique {
                        performer,
                        model,
                        motions: &motions,
                        catalogue: arte.id,
                        alternate,
                    };
                    technique.prepare(self, track.clone(), cost)?
                }
                Execution::Martial(track) => {
                    self.local_attack(source, &entry.action, track, model)?
                }
                _ => anyhow::bail!("arte action is not an ordinary martial or spell recipe"),
            };
            if special_guard || cutin.is_some() {
                use battle::martial::Guard;
                let guard = match (special_guard, performer.guard) {
                    (true, Some(profile)) if &profile.arte == key => {
                        Some(Guard::profile(self, source, profile)?)
                    }
                    (true, _) => Some(Guard::Plain),
                    (false, _) => None,
                };
                super::form::apply_attack(&mut attack, guard.as_ref(), cutin)
                    .with_context(|| format!("preparing {key}"))?;
            }
            if matches!(selected.execution, Execution::Martial(_)) {
                battle::martial::default_notice(&mut attack.events);
            }
            self.definitions
                .insert(battle::ActionDefinition::attack(attack, cost))
        };
        let admission = entry.rules.admission_flash;
        let ring = match admission {
            Some(AdmissionFlash::Advanced) => Some(CommonEffect::AdvancedAdmission),
            Some(AdmissionFlash::Arcane) => Some(CommonEffect::ArcaneAdmission),
            _ => None,
        };
        let ring = ring
            .filter(|_| self.common.bank.is_some())
            .map(|member| self.common_effect(member))
            .transpose()?;
        let flash = admission.filter(|_| !special_guard).and_then(|kind| {
            let colors = &self.feedback.tints.as_ref()?.admission_colors;
            let [r, g, b, _] = match kind {
                AdmissionFlash::Basic => colors.basic,
                AdmissionFlash::Advanced => colors.advanced,
                AdmissionFlash::Arcane => colors.arcane,
            };
            Some([r, g, b])
        });
        let feedback = self.feedback.register(action, arte.id);
        feedback.flash = flash;
        feedback.ring = ring;
        Ok(Some(action))
    }

    /// Resolve a spell once, independently of whether an actor chants or releases it directly.
    fn spell(&mut self, arte: Arte<'_>, release: &Release) -> Result<Arc<PreparedSpell>> {
        let technique = arte.id;
        if let Some(spell) = self.spells.get(&technique) {
            return Ok(Arc::clone(spell));
        }
        let arte = arte.entry;
        let mut bindings = battle::stored_spells::SpellResources {
            files: self.files,
            recoil: &self.rules.recoil,
            common: &self.common,
            techniques: &self.techniques,
            effects: &mut self.prepared,
            sound: self.sound,
        };
        let spell = match release {
            Release::Timeline(spell) => {
                self.timeline_release(spell, arte.rules.capabilities.target)?
            }
            Release::Resident { spell } => {
                battle::resident_spells::prepare(&self.rules.projectiles, spell, &mut bindings)?
            }
            Release::Support { spell } => battle::support_spells::prepare(
                spell,
                &arte.rules,
                self.feedback.tints.as_deref(),
                bindings.techniques,
                bindings.common,
                bindings.effects,
            )?,
            Release::Scene { scene } => {
                let scene = self
                    .scenes
                    .artes
                    .get(&ArteScene::Spell(technique))
                    .with_context(|| format!("missing spell scene {scene} for arte {technique}"))?
                    .clone()
                    .try_map(|bank| bank.context("spell scene needs an effect bank"))?;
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

    /// An enemy can also cast an unlisted timeline with no catalogue
    /// feedback. Its threat must be inferred from the damaging projectiles.
    pub(in crate::battle) fn register_cast(
        &mut self,
        source: &ModelSource,
        arte: Option<Arte<'_>>,
        mut cast: CastingDefinition,
        tp_cost: u16,
        enemy_voice: Option<Sound>,
    ) -> Result<battle::ActionKey> {
        let feedback = if let Some(arte) = arte {
            Some((
                arte.id,
                self.casting_feedback(source, arte, &mut cast, enemy_voice)?,
            ))
        } else {
            cast.threat = battle::enemy::projectile_threat(cast.aim, &cast.release);
            None
        };
        let key = self.definitions.insert(battle::ActionDefinition {
            normal: None,
            tp_cost,
            execution: battle::ActionExecution::Casting(Arc::new(cast)),
        });
        if let Some((id, feedback)) = feedback {
            self.feedback.register(key, id).cast = Some(Box::new(feedback));
        }
        Ok(key)
    }

    fn casting_feedback(
        &mut self,
        source: &ModelSource,
        arte: Arte<'_>,
        cast: &mut CastingDefinition,
        enemy_voice: Option<Sound>,
    ) -> Result<battle::feedback::CastingFeedback> {
        let transition_ticks = cast.release.transition_ticks;
        let rule = &arte.entry.rules;
        cast.threat = Some(resonance_battle::CastingThreat {
            offensive: rule.capabilities.offensive,
            element: rule.element,
        });
        let lines = self.voices.casting_lines(
            source,
            arte.key,
            rule,
            cast.release_voice,
            &mut self.sound,
        )?;
        let lead = |(_, ticks): (Sound, u16)| {
            u32::from(ticks) + u32::from(resonance_content::battle_profile::INCANTATION_TAIL_TICKS)
        };
        cast.incantation_lead = lines.chant.map(lead);
        cast.self_incantation_lead = lines.self_chant.map(lead);
        cast.fallback_incantation_lead = lines.fallback.map(lead);
        let [chant_effect, release] = rule.casting.effects.members();
        let opening = (transition_ticks > 0).then(|| rule.casting.effects.opening_member());
        Ok(battle::feedback::CastingFeedback {
            deferred_notice: cast
                .release
                .cutin
                .as_ref()
                .is_some_and(|portrait| portrait.deferred_notice.is_some()),
            chant_voice: lines.chant.map(|(sound, _)| sound),
            self_chant_voice: lines.self_chant.map(|(sound, _)| sound),
            fallback_voice: lines.fallback.map(|(sound, _)| sound),
            release_voice: enemy_voice.or(lines.release),
            start_sound: (self.sound)(Sound::from(BattleCue::CastingStart))?,
            release_sound: self.release_cue(transition_ticks > 0)?,
            chant_effect: self.common_effect(chant_effect)?,
            charged_effect: self.common_effect(CommonEffect::ChargedSpell)?,
            stored_effect: self.common_effect(CommonEffect::SkillReady)?,
            release_effect: self.common_effect(release)?,
            opening_effect: opening
                .map(|member| self.common_effect(member))
                .transpose()?,
            tint: self.element_tint(rule.element_index()),
        })
    }

    pub(in crate::battle) fn release_cue(&mut self, stored: bool) -> Result<Option<Sound>> {
        (self.sound)(Sound::from(if stored {
            BattleCue::StoredSpellRelease
        } else {
            BattleCue::SpellRelease
        }))
    }

    pub(in crate::battle) fn element_tint(&self, element: u8) -> battle_effect::EffectTint {
        self.feedback
            .tints
            .as_deref()
            .and_then(|tints| tints.effect(usize::from(element)))
            .unwrap_or_default()
    }

    /// The cached choreography can be shared by a party caster and several enemies.
    /// Bind scene gestures, portraits and fixed lines only on the caster's copy.
    pub(in crate::battle) fn cast_spell(
        &mut self,
        source: &ModelSource,
        arte: Arte<'_>,
        release: &Release,
        motion: Option<(&ModelDefinition, &BTreeSet<u16>)>,
    ) -> Result<Arc<PreparedSpell>> {
        use battle::stored_spells;
        use resonance_content::battle_scene::{EnemyPortrait, PatternPolicy};
        let technique = arte.id;
        let mut spell = self.spell(arte, release)?;
        let recipe = spell_recipe(&self.scenes.artes, technique);
        if let Some((model, empty)) = motion
            && let Some(SpellRecipe::FixedPattern(pattern)) = recipe
            && let PatternPolicy::CasterPose { gesture, .. } = &pattern.policy
            && !empty.contains(&gesture.clip)
            && let resonance_battle::SpellPolicy::CasterPose { gesture: pose, .. } =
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
                let enemy = &self
                    .encounter
                    .context("missing enemy roster")?
                    .enemies
                    .resources[usize::from(*index)]
                .resource
                .key;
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
            Arc::make_mut(&mut spell).cutin = Some(SpellCutin {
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
            if let Some(line) = self
                .voices
                .absolute_keyed(source, Some(key), &mut self.sound)?
            {
                Arc::make_mut(&mut spell).voices.push((start + tick, line));
            }
        }
        Ok(spell)
    }

    pub(in crate::battle) fn casting(
        &mut self,
        source: &ModelSource,
        arte: Arte<'_>,
        release: &Release,
        model: Option<&ModelDefinition>,
        null_motions: &BTreeSet<u16>,
    ) -> Result<CastingDefinition> {
        let entry = arte.entry;
        let rule = &entry.rules;
        if let Release::Timeline(spell) = release {
            let prepared = self.spell(arte, release)?;
            return self.timeline_cast(
                source,
                &entry.action,
                model,
                spell,
                rule.capabilities.target,
                prepared,
            );
        }
        let profile = self.voices.profile(source)?;
        let body_motion = !profile.traits.body_motion_disabled;
        let scene_motion = body_motion || matches!(source, ModelSource::Party(_));
        let motion = model
            .filter(|_| scene_motion)
            .map(|model| (model, null_motions));
        let spell = self.cast_spell(source, arte, release, motion)?;
        let mut cast = CastingDefinition {
            profile_ticks: profile.casting.base_ticks,
            spell_ticks: rule.cast_time_adjustment,
            fixed_timing: rule.casting.fixed_timing,
            recovery: u32::try_from(rule.recovery_ticks).context("negative casting recovery")?,
            ..CastingDefinition::new(rule.capabilities.target, spell)
        };

        if let Some(SpellRecipe::FixedPattern(pattern)) = spell_recipe(&self.scenes.artes, arte.id)
        {
            cast.hide_primary_weapons =
                pattern.hide_primary_weapons && cast.release.transition_ticks > 0;
        }
        if let ModelSource::Party(owner) = source {
            if let Some(model) = model
                && body_motion
            {
                let owner = self.voices.party_table().member(owner)?;
                for &(at, pose) in &owner.chant_sequence {
                    let pose = model
                        .action_pose(pose)
                        .context("chant motion is not prepared")?;
                    cast.chant.push((at, pose));
                }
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

/// Automatic casters begin their resident release gesture before payment.
fn anticipated_cast_pose(
    model: Option<&ModelDefinition>,
    poses: resonance_content::battle_profile::Casting,
    body_motion: bool,
) -> Result<CastReleasePose> {
    let release = if let Some(model) = model
        && body_motion
        && model.reactions.cast.is_some()
    {
        const RELEASE_START_UPDATES: f32 = 4.;
        let pose = poses.release;
        anyhow::ensure!(
            pose.rate.is_finite() && pose.rate > 0.,
            "casting release rate must be positive"
        );
        let mut release = model
            .action_pose(pose)
            .context("casting release pose is not prepared")?;
        release.start = RELEASE_START_UPDATES * pose.rate;
        Some(CastReleasePose::gesture(release, poses.release_loop_start))
    } else {
        None
    };
    Ok(CastReleasePose::Anticipated(release))
}

/// Both actor kinds use the same opening-to-release schedule for stored spells.
fn stored_cast_pose(
    model: &ModelDefinition,
    poses: resonance_content::battle_profile::Casting,
    null_motions: &BTreeSet<u16>,
    transition_ticks: u16,
) -> Result<CastReleasePose> {
    // Empty poses retain ownership so the current animation keeps advancing.
    if null_motions.contains(&poses.opening.clip) && null_motions.contains(&poses.release.clip) {
        return Ok(CastReleasePose::Scene {
            opening: None,
            release: None,
            at: 0,
        });
    }
    let bind = |pose: resonance_content::battle_action::ActionPose| -> Result<_> {
        model
            .action_pose(pose)
            .context("stored spell pose is not prepared")
    };
    let opening = (!null_motions.contains(&poses.opening.clip))
        .then(|| bind(poses.opening))
        .transpose()?;
    let release = bind(poses.release)?;
    let duration = model.motions[&release.clip.clip].duration_frames;
    anyhow::ensure!(
        poses.release_loop_start.is_finite()
            && (0.0..=duration).contains(&poses.release_loop_start),
        "invalid stored spell release loop"
    );
    let release_ticks = (duration / release.rate) as u16 + u16::from(release.blend);
    Ok(CastReleasePose::Scene {
        opening: opening.map(|pose| CastReleasePose::gesture(pose, 0.)),
        release: Some(CastReleasePose::gesture(release, poses.release_loop_start)),
        at: transition_ticks.saturating_sub(release_ticks),
    })
}
