//! Resolve native action resources for this encounter.
use crate::battle::{self, ActionResources, EffectResource};
use anyhow::{Context, Result};
use resonance_battle::{ModelDefinition, Sound};
use resonance_content::{action, arte::AdmissionFlash, battle_effect, prepared::Files};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use symphonia_constants::{BattleCue, CommonEffect};

pub(in crate::battle) struct SelectedAction {
    pub definition: action::Definition,
    pub native_enemy: Option<Arc<resonance_content::battle_action::EnemyExecution>>,
}

pub(in crate::battle) type SelectedActions = BTreeMap<action::Key, SelectedAction>;

pub(super) enum NativeTechnique<'a> {
    Spell(u16),
    Martial(&'a resonance_content::battle_martial::Attack),
}

/// Capture and execution must agree about which learned entries have a track.
/// Unused prototype rows in the source learning lists have no prepared action.
pub(super) fn native_technique<'a>(
    profiles: &'a resonance_content::battle_profile::Table,
    character: battle::party::Character,
    original: u16,
    rules: &resonance_content::arte::Definition,
) -> Option<NativeTechnique<'a>> {
    if rules.capabilities.spell {
        rules.casting.action.map(NativeTechnique::Spell)
    } else {
        profiles
            .martial_attack(original, character as u8)
            .ok()
            .map(NativeTechnique::Martial)
    }
}

pub(crate) struct Resources<'a> {
    pub files: &'a Files,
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
        let files = self.files;
        let mut bind_effect = |reference: &action::EffectRef| {
            let owner = &reference.bank;
            let member = reference.member(files.catalogue()?)?;
            prepared.effect_member(
                effects
                    .get(owner)
                    .with_context(|| format!("uncaptured action effect {owner}"))?,
                member,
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
        let techniques = self.prepare_techniques(
            character,
            model,
            null_motions,
            form,
            self.catalogue.learned_by(character)?,
            bindings,
        )?;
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
        null_motions: &BTreeSet<u16>,
        form: Option<&resonance_content::menu_data::BattleForm>,
        keys: &[resonance_content::arte::document::Key],
        bindings: &mut battle::ActionDefinitions,
    ) -> Result<BTreeMap<u16, battle::ActionKey>> {
        use resonance_content::action::Execution;
        let source = battle::model::ModelSource::Party(character.clone());
        self.current_source = Some(source.clone());
        let original = self.voices.original_role(&source)?;
        let member = self.voices.party_table().member(character)?;
        let profile_guard = member.special_guard.clone().filter(|_| form.is_none());
        let mut techniques = BTreeMap::new();
        let entries = self.catalogue.entries();
        for key in keys {
            self.current_arte = Some(key.clone());
            let entry = entries.get(key)?;
            let selected = self
                .actions
                .get(&entry.action)
                .with_context(|| format!("uncaptured arte action {}", entry.action))?;
            let cost = u16::from(entry.rules.tp_cost);
            let core = u16::try_from(entries.resolve(key)?)?;
            let guard = profile_guard.as_ref().filter(|guard| &guard.arte == key);
            let form_guard = form.is_some_and(|f| &f.guard == key);
            let special_guard = guard.is_some() || form_guard;
            anyhow::ensure!(
                !form_guard || matches!(selected.definition.execution, Execution::Martial(_)),
                "battle form guard {key} must be a martial action"
            );
            let action = match selected.definition.execution {
                Execution::NativeRecipe { original_arte } => {
                    let original =
                        original.context("native arte recipe requires explicit character role")?;
                    let Some(technique) = native_technique(
                        self.voices.party_table(),
                        original,
                        original_arte,
                        &entry.rules,
                    ) else {
                        continue;
                    };
                    match technique {
                        NativeTechnique::Spell(scene) => {
                            let (mut cast, feedback) =
                                self.casting(source.clone(), key, original_arte, None)?;
                            use resonance_content::battle_scene::SpellRecipe;
                            let recipe = self
                                .spell_scenes
                                .get(&scene)
                                .and_then(|scene| scene.choreography.spell_recipe.as_ref());
                            if let Some(SpellRecipe::Prayer { gesture, .. }) = recipe
                                && !null_motions.contains(&gesture.clip)
                                && let resonance_battle::SpellPolicy::CasterPose { pose, .. } =
                                    &mut Arc::make_mut(&mut Arc::make_mut(&mut cast).release).policy
                            {
                                *pose = Some(
                                    battle::model::action_pose(model, *gesture)
                                        .context("prayer gesture is not prepared")?,
                                );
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
                                Arc::make_mut(&mut cast).hide_primary_weapons = matches!(recipe,Some(SpellRecipe::FixedPattern(p)) if p.hide_primary_weapons);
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
                        }
                        NativeTechnique::Martial(track) => {
                            let technique = battle::martial::Technique {
                                catalogue: original_arte,
                                elemental: self.catalogue.elemental_base(entry).is_some(),
                            };
                            bindings.insert(technique.prepare(
                                self,
                                model,
                                track.clone(),
                                guard,
                                cost,
                            )?)
                        }
                    }
                }
                Execution::Martial(_) | Execution::Spell(_) => {
                    let mut action =
                        self.authored(&entry.action, &selected.definition, model, cost)?;
                    let feedback = if let battle::ActionExecution::Casting(cast) =
                        &mut action.execution
                    {
                        let cast = Arc::make_mut(cast);
                        let mut feedback = self.casting_feedback(source.clone(), key, cast)?;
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
                            if special_guard {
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
                                            image: 0,
                                            duration: cutin.duration,
                                            hold_ticks: 0,
                                        },
                                    ),
                                );
                            }
                            battle::martial::default_notice(&mut attack.events);
                        }
                        None
                    };
                    let action = bindings.insert(action);
                    if let Some(feedback) = feedback {
                        self.feedback.casting.insert(action, feedback);
                    }
                    action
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
        Ok(techniques)
    }

    /// Resolve a spell once, independently of whether an actor chants or releases it directly.
    pub(crate) fn spell(&mut self, technique: u16) -> Result<Arc<resonance_battle::PreparedSpell>> {
        Ok(
            if let Some(spell) = self.spells.get(&(technique, self.current_arte.clone())) {
                Arc::clone(spell)
            } else {
                let action = self
                    .rule()?
                    .casting
                    .action
                    .context("missing spell action")?;
                let spell = if let Some(spell) = self.projectiles.resident_spells.get(&action) {
                    battle::resident_spells::prepare(
                        self.files,
                        self.recoil,
                        self.projectiles,
                        spell,
                        &self.techniques,
                        &mut self.prepared,
                        &mut self.sound,
                    )?
                } else if let Some(spell) = self.projectiles.support_spells.get(&action) {
                    battle::support_spells::prepare(
                        spell,
                        self.rule()?.element,
                        self.tints,
                        &self.techniques,
                        &self.common,
                        &mut self.prepared,
                    )?
                } else {
                    let scene = self.spell_scenes.get(&action).with_context(|| {
                        format!("missing spell scene {action} for arte {technique}")
                    })?;
                    use resonance_content::battle_scene::SpellRecipe;
                    if let Some(SpellRecipe::Summon(recipe)) = &scene.choreography.spell_recipe {
                        battle::summons::prepare(
                            self.files,
                            self.recoil,
                            recipe,
                            scene,
                            battle::summons::EffectBanks {
                                common: &self.common,
                                techniques: &self.techniques,
                                voices: self.voices,
                            },
                            &mut self.prepared,
                            &mut self.sound,
                        )?
                    } else {
                        let mut prepared = battle::stored_spells::prepare(
                            self.files,
                            self.recoil,
                            scene,
                            &self.common,
                            &self.techniques,
                            &mut self.prepared,
                        )?;
                        if let Some(SpellRecipe::FixedPattern(pattern)) =
                            &scene.choreography.spell_recipe
                            && let Some((sound, priority)) = &pattern.contact_sound
                            && let Some(sound) = (self.sound)(
                                self.voices
                                    .sound(sound, resonance_content::sound::Role::Effect)?,
                            )?
                        {
                            prepared.contact_sound = Some((sound, *priority));
                        }
                        prepared
                    }
                };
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
        cast: &mut resonance_battle::CastingDefinition,
    ) -> Result<battle::feedback::CastingFeedback> {
        let transition_ticks = cast.release.transition_ticks;
        let core = u16::try_from(
            self.files
                .catalogue::<resonance_content::arte::document::Entry>()?
                .resolve(key)?,
        )?;
        let rule = self.catalogue.definition(key)?;
        let chant = self.voices.chant(source.clone(), key, &mut self.sound)?;
        let self_chant = if rule.capabilities.target == resonance_battle::TechniqueTarget::Ally {
            self.voices
                .self_chant(source.clone(), key, &mut self.sound)?
        } else {
            None
        };
        let fallback = if rule.casting.fallback_when_idle
            && let Some((_, ticks)) = chant
        {
            self.voices
                .fallback_chant(source.clone(), key, ticks, &mut self.sound)?
        } else {
            None
        };
        let lead = |(_, ticks): (Sound, u16)| {
            u32::from(ticks) + u32::from(resonance_content::battle_profile::INCANTATION_TAIL_TICKS)
        };
        cast.incantation_lead = chant.map(lead);
        cast.self_incantation_lead = self_chant.map(lead);
        cast.fallback_incantation_lead = fallback.map(lead);
        let release_voice =
            self.voices
                .technique(source, key, battle::voice::Phase::Release, &mut self.sound)?;
        let [chant_effect, release] = rule.casting.effects.members();
        let opening = (transition_ticks > 0).then(|| rule.casting.effects.opening_member());
        Ok(battle::feedback::CastingFeedback {
            catalogue: resonance_battle::TechniqueId(core),
            deferred_notice: cast
                .release
                .cutin
                .as_ref()
                .is_some_and(|portrait| portrait.deferred_notice.is_some()),
            chant_voice: chant.map(|(sound, _)| sound),
            self_chant_voice: self_chant.map(|(sound, _)| sound),
            fallback_voice: fallback.map(|(sound, _)| sound),
            release_voice,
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
    /// Bind portraits and fixed character lines only on the caster's copy.
    fn cast_spell(
        &mut self,
        source: &battle::model::ModelSource,
        technique: u16,
    ) -> Result<Arc<resonance_battle::PreparedSpell>> {
        use battle::{model::ModelSource, stored_spells};
        use resonance_content::battle_scene::{EnemyPortrait, SpellRecipe};
        let mut spell = self.spell(technique)?;
        let recipe = self
            .rule()?
            .casting
            .action
            .and_then(|id| self.spell_scenes.get(&id))
            .and_then(|scene| scene.choreography.spell_recipe.as_ref());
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
                catalogue: resonance_battle::TechniqueId(technique),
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
        source: battle::model::ModelSource,
        key: &resonance_content::arte::document::Key,
        technique: u16,
        cast_ticks: Option<u32>,
    ) -> Result<(
        Arc<resonance_battle::CastingDefinition>,
        battle::feedback::CastingFeedback,
    )> {
        let spell = self.cast_spell(&source, technique)?;
        let rule = self.catalogue.definition(key)?;
        let profile = self.voices.profile(source.clone())?;
        let mut cast = resonance_battle::CastingDefinition {
            release_voice: None,
            armor: None,
            incantation_lead: None,
            self_incantation_lead: None,
            fallback_incantation_lead: None,
            chant: vec![],
            duration_override: cast_ticks,
            profile_ticks: profile.casting.base_ticks,
            spell_ticks: rule.cast_time_adjustment,
            fixed_timing: rule.casting.fixed_timing,
            recovery: u32::try_from(rule.recovery_ticks).context("negative casting recovery")?,
            release_pose: Default::default(),
            hide_primary_weapons: false,
            release: spell,
            threat: Some(resonance_battle::CastingThreat {
                offensive: rule.capabilities.offensive,
                element: rule.element,
            }),
        };
        let feedback = self.casting_feedback(source, key, &mut cast)?;
        Ok((Arc::new(cast), feedback))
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
