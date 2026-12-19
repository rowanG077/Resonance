//! Resolve native action resources for this encounter.
use crate::battle::{self, ActionResources, EffectResource};
use anyhow::{Context, Result};
use resonance_battle::{ModelDefinition, Sound};
use resonance_content::{action, arte::AdmissionFlash, battle_effect, prepared::Files};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use symphonia_constants::BattleCue;
use symphonia_constants::CommonEffect;
use symphonia_constants::TechniqueEffect;
use symphonia_constants::{ResidentSpellId, SupportSpellId, TechniqueId};

pub(in crate::battle) struct SelectedAction {
    pub definition: action::Definition,
    pub native_enemy: Option<Arc<resonance_content::battle_action::EnemyExecution>>,
}

pub(in crate::battle) type SelectedActions = BTreeMap<action::Key, SelectedAction>;

pub(crate) struct Resources<'a> {
    pub files: &'a Files,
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
    pub current_source: Option<battle::model::ModelSource>,
    pub current_arte: Option<resonance_content::arte::document::Key>,
    pub unison_scenes: BTreeMap<
        resonance_content::battle_scene::document::Key,
        super::EncounterScene<Option<EffectResource>>,
    >,
    pub enemy_effects: BTreeMap<u8, EffectResource>,
    pub spell_scenes: BTreeMap<u16, super::EncounterScene<EffectResource>>,
    pub skill_scenes: BTreeMap<u16, super::EncounterScene<EffectResource>>,
    pub skill_weapons: BTreeMap<
        (resonance_content::characters::Key, u16),
        Vec<Arc<resonance_battle::WeaponDefinition>>,
    >,
    pub prepared: ActionResources,
    pub feedback: &'a mut battle::feedback::Feedback,
    pub spells: BTreeMap<
        (u16, Option<resonance_content::arte::document::Key>),
        Arc<resonance_battle::PreparedSpell>,
    >,
    pub sound: &'a mut dyn FnMut(Sound) -> Result<Option<Sound>>,
}

impl Resources<'_> {
    pub(super) fn prepare(&mut self) -> Result<()> {
        self.prepared.effect(self.common.clone())?;
        if !self.techniques.members.is_empty() {
            self.prepared.effect(self.techniques.clone())?;
        }
        Ok(())
    }

    pub fn source(&self) -> Result<battle::model::ModelSource> {
        self.current_source
            .clone()
            .context("action has no selected owner")
    }
    pub fn party_owner(&self) -> Result<&resonance_content::characters::Key> {
        match &self.current_source {
            Some(battle::model::ModelSource::Party(owner)) => Ok(owner),
            _ => anyhow::bail!("native party action requires a selected party owner"),
        }
    }
    pub fn rule(&self) -> Result<&resonance_content::arte::Definition> {
        self.catalogue.definition(
            self.current_arte
                .as_ref()
                .context("native arte has no selected metadata")?,
        )
    }
    pub fn native_arte(&self, original: u16) -> Result<resonance_content::arte::document::Key> {
        self.files
            .library()
            .context("battle namespace missing")?
            .native_key::<resonance_content::arte::document::Entry>(u32::from(original))
    }
    pub fn authored(
        &mut self,
        key: &action::Key,
        definition: &action::Definition,
        model: Option<&ModelDefinition>,
        tp_cost: u16,
    ) -> Result<battle::ActionDefinition> {
        let source = self.source()?;
        let voices_enabled = self.voices.available_voices(&source)?.is_some();
        self.with_authored(key, model, |context| {
            context.voices = voices_enabled;
            context.prepare(definition, tp_cost)
        })
    }
    pub(in crate::battle) fn with_authored<T>(
        &mut self,
        key: &action::Key,
        model: Option<&ModelDefinition>,
        prepare: impl FnOnce(&mut battle::authored::Context<'_>) -> Result<T>,
    ) -> Result<T> {
        let voices = self.voices;
        let sound = &mut self.sound;
        let mut bind_sound = |key: &resonance_content::sound::Key, role| {
            sound(voices.sound(key, role)?)?.context("required action sound was suppressed")
        };
        let effects = &self.authored_effects;
        let prepared = &mut self.prepared;
        let mut bind_effect = |key: &resonance_content::action::EffectKey| {
            prepared.effect_member(
                effects
                    .get(key)
                    .with_context(|| format!("uncaptured action effect {key}"))?,
                0,
            )
        };
        prepare(&mut battle::authored::Context {
            files: self.files,
            owner: key,
            model,
            motions: self.authored_motions,
            recoil: self.recoil,
            sound: &mut bind_sound,
            effect: &mut bind_effect,
            voices: false,
        })
    }
    pub(super) fn party(
        &mut self,
        character: &resonance_content::characters::Key,
        model: Option<&ModelDefinition>,
        null_motions: &BTreeSet<u16>,
        form: Option<&resonance_content::menu_data::BattleForm>,
        bindings: &mut battle::ActionDefinitions,
    ) -> Result<PartyActions> {
        use resonance_content::{action::Execution, battle_normal::document::Role};
        let source = battle::model::ModelSource::Party(character.clone());
        self.current_source = Some(source.clone());
        let original = self.voices.original_role(&source)?;
        let member = self.voices.party_table().member(character)?;
        let voices_enabled = self.voices.available_voices(&source)?.is_some();
        let mut normals = Vec::new();
        self.current_arte = None;
        for role in Role::ALL {
            let normal = &member.normal_attacks[&role];
            let selected = self
                .actions
                .get(&normal.action)
                .context("uncaptured normal action")?;
            let mut action = match &selected.definition.execution {
                Execution::NativeNormal {
                    original_character,
                    role: source_role,
                } => {
                    anyhow::ensure!(
                        original == Some(*original_character),
                        "native normal role differs from character provenance"
                    );
                    let attack = self
                        .voices
                        .party_table()
                        .native_normal(*original_character, *source_role)?;
                    battle::normal::prepare_native(
                        &battle::normal::Resources {
                            voices_enabled,
                            model,
                            recoil: self.recoil,
                            common: &self.common,
                            tints: self.tints,
                        },
                        attack,
                        role,
                        &mut self.prepared,
                        &mut self.sound,
                    )?
                }
                Execution::Martial(_) => {
                    self.authored(&normal.action, &selected.definition, model, 0)?
                }
                _ => anyhow::bail!("directional normal requires a martial action"),
            };
            action.normal = Some(role);
            if let battle::ActionExecution::Attack(attack) = &mut action.execution {
                attack.chain_retry_at = normal.chain_retry_at;
            }
            normals.push(resonance_battle::NormalControl::bind(
                normal,
                bindings.insert(action),
            ));
        }
        let mut techniques = BTreeMap::new();
        let entries = self.catalogue.entries();
        for key in self.catalogue.learned_by(character)? {
            self.current_arte = Some(key.clone());
            let entry = entries.get(key)?;
            let selected = self
                .actions
                .get(&entry.action)
                .with_context(|| format!("uncaptured arte action {}", entry.action))?;
            let cost = u16::from(entry.rules.tp_cost);
            let core = u16::try_from(entries.resolve(key)?)?;
            let form_guard = form.is_some_and(|f| &f.guard == key);
            anyhow::ensure!(
                !form_guard || matches!(selected.definition.execution, Execution::Martial(_)),
                "battle form guard {key} must be a martial action"
            );
            let (action, special_guard) = match selected.definition.execution {
                Execution::NativeRecipe { original_arte } => {
                    let original =
                        original.context("native arte recipe requires explicit character role")?;
                    let Some(technique) = battle::martial::technique(original, original_arte)
                    else {
                        continue;
                    };
                    let action = if technique.is_spell() {
                        let (mut cast, feedback) =
                            self.casting(source.clone(), key, original_arte, None)?;
                        const PRAYER_GESTURE: u16 = 80;
                        if matches!(
                            cast.release.policy,
                            resonance_battle::SpellPolicy::CasterPose { .. }
                        ) && !null_motions.contains(&PRAYER_GESTURE)
                        {
                            let motion = battle::model::motion(model, PRAYER_GESTURE)
                                .context("native prayer gesture is not prepared")?;
                            if let resonance_battle::SpellPolicy::CasterPose { pose, .. } =
                                &mut Arc::make_mut(&mut Arc::make_mut(&mut cast).release).policy
                            {
                                *pose = Some(resonance_battle::AttackPose {
                                    motion,
                                    start: 0.,
                                    end: None,
                                    repeat: true,
                                    rate: 0.5,
                                    blend: 12,
                                });
                            }
                        }
                        let profile = self.voices.profile(source.clone())?;
                        if let Some(model) = model
                            && !profile.traits.body_motion_disabled
                        {
                            Arc::make_mut(&mut cast).chant = self
                                .voices
                                .party_table()
                                .member(character)?
                                .chant_sequence
                                .iter()
                                .map(|&(at, pose)| {
                                    Ok((
                                        at,
                                        battle::model::action_pose(Some(model), pose)
                                            .context("native chant motion is not prepared")?,
                                    ))
                                })
                                .collect::<Result<_>>()?;
                        }
                        if cast.release.transition_ticks > 0 && cast.release.summon.is_none() {
                            Arc::make_mut(&mut cast).release_pose = stored_cast_pose(
                                model.context("stored spell requires caster model")?,
                                profile.casting,
                                null_motions,
                                cast.release.transition_ticks,
                            )?;
                            Arc::make_mut(&mut cast).hide_primary_weapons = original
                                == battle::party::Character::Colette
                                && original_arte == TechniqueId::HolyJudgment.raw();
                        } else if cast.release.summon.is_none() {
                            Arc::make_mut(&mut cast).release_pose = anticipated_cast_pose(
                                model,
                                profile.casting,
                                !profile.traits.body_motion_disabled,
                            )?;
                        }
                        let action = bindings.insert(battle::ActionDefinition {
                            normal: None,
                            tp_cost: cost,
                            execution: battle::ActionExecution::Casting(cast),
                        });
                        self.feedback.casting.insert(action, feedback);
                        action
                    } else {
                        bindings.insert(technique.prepare(self, model)?)
                    };
                    (action, technique.is_special_guard())
                }
                Execution::Martial(_) | Execution::Spell(_) => {
                    let mut action =
                        self.authored(&entry.action, &selected.definition, model, cost)?;
                    let feedback = if let battle::ActionExecution::Casting(cast) =
                        &mut action.execution
                    {
                        let (mut feedback, lead) = self.casting_feedback(
                            source.clone(),
                            key,
                            cast.release.transition_ticks,
                        )?;
                        let cast = Arc::make_mut(cast);
                        cast.incantation_lead = lead;
                        cast.threat = Some(resonance_battle::CastingThreat {
                            offensive: entry.rules.capabilities.offensive,
                            element: entry.rules.element,
                        });
                        if cast.release_voice.is_some() {
                            feedback.release_voice = None;
                        }
                        Some(feedback)
                    } else {
                        if let battle::ActionExecution::Attack(attack) = &mut action.execution {
                            if form_guard {
                                attack
                                    .events
                                    .insert(0, (0, resonance_battle::AttackEvent::SpecialGuard));
                            }
                            if let Some(cutin) = form.and_then(|f| f.cutins.get(key)) {
                                anyhow::ensure!(
                                    cutin.duration > 0 && cutin.at < attack.end_at,
                                    "invalid cut-in timing for {key}"
                                );
                                let index =
                                    attack.events.partition_point(|(at, _)| *at <= cutin.at);
                                attack.events.insert(
                                    index,
                                    (
                                        cutin.at,
                                        resonance_battle::AttackEvent::Cutin {
                                            catalogue: resonance_battle::TechniqueId(core),
                                            duration: cutin.duration,
                                        },
                                    ),
                                );
                            }
                            attack.events.insert(0, battle::martial::ARTE_NOTICE);
                        }
                        None
                    };
                    let action = bindings.insert(action);
                    if let Some(feedback) = feedback {
                        self.feedback.casting.insert(action, feedback);
                    }
                    (action, form_guard)
                }
                _ => anyhow::bail!("arte action is not an ordinary martial or spell recipe"),
            };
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
        self.current_arte = None;
        Ok(PartyActions {
            normals: normals
                .try_into()
                .map_err(|_| anyhow::anyhow!("invalid normal count"))?,
            techniques,
        })
    }

    /// Resolve a spell once, independently of whether an actor chants or releases it directly.
    pub(crate) fn spell(&mut self, technique: u16) -> Result<Arc<resonance_battle::PreparedSpell>> {
        Ok(
            if let Some(spell) = self.spells.get(&(technique, self.current_arte.clone())) {
                Arc::clone(spell)
            } else {
                let id = TechniqueId::try_from(technique)?;
                let mut spell = if matches!(
                    id,
                    TechniqueId::FirstAidRaine | TechniqueId::FirstAidZelosAndKratos
                ) {
                    battle::first_aid::prepare(&self.techniques, &mut self.prepared)?
                } else if let Some(spell) = ResidentSpellId::for_technique(id) {
                    battle::resident_spells::prepare(
                        self.files,
                        self.recoil,
                        self.projectiles,
                        spell,
                        &self.techniques,
                        &mut self.prepared,
                        &mut self.sound,
                    )?
                } else if let Some(spell) = SupportSpellId::for_technique(id) {
                    battle::support_spells::prepare(
                        spell,
                        self.projectiles,
                        &self.techniques,
                        &mut self.prepared,
                    )?
                } else if battle::enchant_seals::supports(id) {
                    battle::enchant_seals::prepare(
                        self.rule()?.element,
                        &self.techniques,
                        self.tints.context("missing elemental seal colors")?,
                        &mut self.prepared,
                    )?
                } else if let Some(scene) = battle::summons::scene(technique) {
                    battle::summons::prepare(
                        self.files,
                        self.recoil,
                        technique,
                        self.spell_scenes
                            .get(&scene)
                            .context("missing summon scene artwork")?,
                        battle::summons::EffectBanks {
                            common: &self.common,
                            techniques: &self.techniques,
                        },
                        &mut self.prepared,
                        &mut self.sound,
                    )?
                } else if let Some(scene) = battle::stored_spells::scene(technique) {
                    battle::stored_spells::prepare(
                        self.files,
                        self.recoil,
                        technique,
                        self.spell_scenes
                            .get(&scene)
                            .context("missing stored spell scene artwork")?,
                        &self.common,
                        &self.techniques,
                        &mut self.prepared,
                    )?
                } else {
                    anyhow::bail!("spell {technique} is not prepared")
                };
                if id == TechniqueId::FreezeLancer {
                    spell.sound =
                        (self.sound)(battle::voice::Sound::from(BattleCue::FreezeLancer))?;
                }
                for pulse in &mut spell.recovery {
                    if matches!(pulse.benefit, resonance_battle::SpellBenefit::Resurrect(_)) {
                        pulse.effect = Some((
                            self.common_effect(CommonEffect::Revival)?,
                            Default::default(),
                        ));
                        pulse.effect_placement =
                            resonance_battle::RecoveryEffectPlacement::RecipientFacingCenter;
                    }
                }
                if let Some(tints) = self.tints {
                    use resonance_battle::{
                        SpellBenefit,
                        conditions::{Buff, Condition},
                    };
                    const FULL_BRIGHT_FLASH: [u8; 3] = [128; 3];
                    for pulse in &mut spell.recovery {
                        pulse.flash = match pulse.benefit {
                            SpellBenefit::Cure(_) => Some(tints.actors.recovery),
                            SpellBenefit::Stat {
                                condition: Condition::AttackUp,
                                ..
                            } => Some(tints.actors.buff),
                            SpellBenefit::Stat {
                                condition: Condition::DefenseUp,
                                ..
                            } => Some(tints.actors.debuff),
                            _ => None,
                        }
                        .map(|color| color[..3].try_into().unwrap())
                        .or(pulse.flash);
                        if matches!(pulse.benefit, SpellBenefit::Buff(Buff::HolySong)) {
                            pulse.flash = Some(FULL_BRIGHT_FLASH);
                        }
                    }
                }
                let spell = Arc::new(spell);
                self.spells
                    .insert((technique, self.current_arte.clone()), Arc::clone(&spell));
                spell
            },
        )
    }

    fn casting_feedback(
        &mut self,
        source: battle::model::ModelSource,
        key: &resonance_content::arte::document::Key,
        transition_ticks: u16,
    ) -> Result<(battle::feedback::CastingFeedback, Option<u32>)> {
        let core = u16::try_from(
            self.files
                .catalogue::<resonance_content::arte::document::Entry>()?
                .resolve(key)?,
        )?;
        let rule = self.catalogue.definition(key)?;
        let chant = self.voices.chant(source.clone(), key, &mut self.sound)?;
        let chant_voice = chant.map(|(sound, _)| sound);
        const INCANTATION_TAIL_TICKS: u32 = 20;
        let incantation_lead = chant.map(|(_, ticks)| u32::from(ticks) + INCANTATION_TAIL_TICKS);
        let release_voice =
            self.voices
                .technique(source, key, battle::voice::Phase::Release, &mut self.sound)?;
        let [chant, release] = rule.casting.effects.members();
        let opening = (transition_ticks > 0).then(|| rule.casting.effects.opening_member());
        let feedback = battle::feedback::CastingFeedback {
            catalogue: resonance_battle::TechniqueId(core),
            chant_voice,
            release_voice,
            start_sound: (self.sound)(Sound::from(BattleCue::CastingStart))?,
            release_sound: (self.sound)(Sound::Cue(if transition_ticks > 0 {
                BattleCue::StoredSpellRelease.raw()
            } else {
                BattleCue::SpellRelease.raw()
            }))?,
            chant_effect: self.common_effect(chant)?,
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
        };
        Ok((feedback, incantation_lead))
    }

    pub(crate) fn casting(
        &mut self,
        source: battle::model::ModelSource,
        key: &resonance_content::arte::document::Key,
        technique: u16,
        cast_ticks: Option<u32>,
    ) -> Result<(
        Arc<resonance_battle::CastingDefinition>,
        battle::feedback::CastingFeedback,
    )> {
        let spell = self.spell(technique)?;
        let (feedback, incantation_lead) =
            self.casting_feedback(source.clone(), key, spell.transition_ticks)?;
        let rule = self.catalogue.definition(key)?;
        let profile = self.voices.profile(source.clone())?;
        Ok((
            Arc::new(resonance_battle::CastingDefinition {
                release_voice: None,
                armor: None,
                incantation_lead,
                chant: vec![],
                duration: cast_ticks.unwrap_or_else(|| {
                    (i64::from(profile.casting.base_ticks) + i64::from(rule.cast_time_adjustment))
                        .max(0) as u32
                }),
                profile_ticks: profile.casting.base_ticks,
                spell_ticks: rule.cast_time_adjustment,
                fixed_timing: rule.casting.fixed_timing,
                recovery: u32::try_from(rule.recovery_ticks)
                    .context("negative casting recovery")?,
                release_pose: Default::default(),
                hide_primary_weapons: false,
                release: spell,
                threat: Some(resonance_battle::CastingThreat {
                    offensive: rule.capabilities.offensive,
                    element: rule.element,
                }),
            }),
            feedback,
        ))
    }

    pub(crate) fn common_effect(
        &mut self,
        member: CommonEffect,
    ) -> Result<resonance_battle::EffectAppearance> {
        self.prepared.effect_member(&self.common, member.raw())
    }

    pub(crate) fn technique_effect(
        &mut self,
        member: TechniqueEffect,
    ) -> Result<resonance_battle::EffectAppearance> {
        self.prepared.effect_member(&self.techniques, member.raw())
    }
}

/// Definition keys are produced alongside the actor's action metadata.
pub(super) struct PartyActions {
    pub normals: [resonance_battle::NormalControl; 7],
    pub techniques: BTreeMap<u16, battle::ActionKey>,
}

/// Automatic casters begin their resident release gesture before payment.
pub(crate) fn anticipated_cast_pose(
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
pub(crate) fn stored_cast_pose(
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
