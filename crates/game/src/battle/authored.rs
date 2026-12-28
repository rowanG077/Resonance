//! Shared party/enemy preparation of real named actions and projectile graphs.
use anyhow::{Context as _, Result, bail, ensure};
use resonance_battle as engine;
use resonance_content::{
    action as source, battle_action::ActionPose, battle_normal::Event, prepared::Files, sound,
};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Default)]
pub struct MotionBindings(
    BTreeMap<
        (engine::ResourceId, source::Key, String),
        (u16, Arc<resonance_content::animation::Motion>),
    >,
);
impl MotionBindings {
    /// The caller's scene model is cloned before action-local clips are installed.
    pub fn bind(
        &mut self,
        files: &Files,
        owner: &source::Key,
        action: &source::Definition,
        model: &mut Arc<engine::ModelDefinition>,
    ) -> Result<()> {
        if action.motions.is_empty() {
            return Ok(());
        }
        let model = Arc::make_mut(model);
        let bones = model
            .skeleton
            .bones
            .iter()
            .map(|bone| bone.name.clone())
            .collect::<Vec<_>>();
        let mut sources = resonance_content::MotionSources::new();
        let mut decode = |reference: &str| {
            let selected = files.resolve(reference)?.motion()?;
            let bytes = files.read(reference)?;
            resonance_content::MotionSource::capture(&mut sources, &selected, &bytes)?
                .named(&selected)
        };
        for (name, motion) in &action.motions {
            let key = (model.resource, owner.clone(), name.clone());
            if let Some((slot, motion)) = self.0.get(&key) {
                ensure!(
                    model
                        .motions
                        .get(slot)
                        .is_none_or(|current| Arc::ptr_eq(current, motion)),
                    "action motion slot is occupied"
                );
                model.motions.insert(*slot, motion.clone());
                continue;
            }
            let slot = model
                .motions
                .keys()
                .copied()
                .chain(
                    self.0
                        .iter()
                        .filter(|(key, _)| key.0 == model.resource)
                        .map(|(_, (slot, _))| *slot),
                )
                .max()
                .map_or(Some(0), |slot| slot.checked_add(1))
                .context("scene motion slots exhausted")?;
            let decoded = decode(&motion.file)
                .with_context(|| format!("action {owner} motion {name} file {}", motion.file))?;
            let mut prepared = decoded.bind_shared(&bones, &motion.joints)?;
            if let Some(reference) = &motion.reference {
                let reference_motion = decode(&reference.file)
                    .with_context(|| format!("decode reference motion {}", reference.file))?
                    .bind(&bones, &Default::default())?;
                prepared = Arc::new(
                    prepared
                        .resolve_reference(&model.skeleton, &reference_motion, reference.frame)
                        .with_context(|| {
                            format!("action {owner} motion {name} reference {}", reference.file)
                        })?,
                );
            }
            prepared.validate(&model.skeleton)?;
            model.motions.insert(slot, prepared.clone());
            self.0.insert(key, (slot, prepared));
        }
        Ok(())
    }
    fn slot(
        &self,
        model: &engine::ModelDefinition,
        owner: &source::Key,
        name: &str,
    ) -> Result<u16> {
        self.0
            .get(&(model.resource, owner.clone(), name.to_owned()))
            .map(|(slot, _)| *slot)
            .with_context(|| format!("action {owner} has no bound motion {name}"))
    }
}

pub struct Context<'a> {
    pub files: &'a Files,
    pub owner: &'a source::Key,
    pub model: Option<&'a engine::ModelDefinition>,
    pub motions: &'a MotionBindings,
    pub recoil: &'a super::recoil::Parameters,
    pub sound: &'a mut dyn FnMut(&sound::Key, sound::Role) -> Result<engine::Sound>,
    pub effect: &'a mut dyn FnMut(&source::EffectRef) -> Result<engine::EffectAppearance>,
    pub voices: bool,
}
impl Context<'_> {
    fn local_motion(&self, name: &str) -> Result<u16> {
        self.motions.slot(
            self.model.context("action pose has no owner model")?,
            self.owner,
            name,
        )
    }
    fn local_pose(&self, pose: &ActionPose<String>) -> Result<ActionPose> {
        pose.clone().try_map(|name| self.local_motion(&name))
    }
    fn pose(&self, pose: ActionPose) -> Result<engine::AttackPose> {
        let duration = self
            .model
            .and_then(|model| model.motions.get(&pose.clip))
            .context("action motion is not prepared")?
            .duration_frames;
        ensure!(
            pose.start <= duration && pose.end.is_none_or(|end| end <= duration),
            "action pose exceeds its decoded motion"
        );
        super::model::action_pose(self.model, pose).context("action motion is not prepared")
    }
    fn hit(&mut self, source: &source::Hit) -> Result<engine::HitRule> {
        let mut hit = super::hit::rules(source, self.recoil)?;
        hit.effect = source
            .effect
            .as_ref()
            .map(|key| (self.effect)(key))
            .transpose()?;
        hit.sound = source
            .sound
            .as_ref()
            .map(|key| (self.sound)(key, sound::Role::Effect))
            .transpose()?;
        Ok(hit)
    }
    fn feedback(&mut self, source: &source::Feedback) -> Result<engine::ProjectileContactFeedback> {
        Ok(engine::ProjectileContactFeedback {
            appearance: (self.effect)(&source.effect)?,
            on_guard: source.on_guard,
            sound: source
                .sound
                .as_ref()
                .map(|key| (self.sound)(key, sound::Role::Effect))
                .transpose()?,
        })
    }
    pub fn projectile(
        &mut self,
        key: &source::ProjectileKey,
    ) -> Result<Arc<engine::ProjectileDefinition>> {
        let catalogue = self.files.catalogue::<source::Projectile>()?;
        let chain = source::Projectile::rebound_chain(catalogue, key)?;
        let mut bindings = Vec::with_capacity(chain.len());
        for (_, doc) in chain {
            let refs = &doc.bindings;
            let hit = self.hit(&refs.hit)?;
            let effects = engine::ProjectileEffects {
                trail: refs
                    .trail
                    .as_ref()
                    .map(|(key, interval)| -> Result<_> { Ok(((self.effect)(key)?, *interval)) })
                    .transpose()?,
                ground: refs.ground.as_ref().map(&mut self.effect).transpose()?,
                contact: refs
                    .feedback
                    .as_ref()
                    .map(|feedback| self.feedback(feedback))
                    .transpose()?,
                ..Default::default()
            };
            bindings.push((doc, hit, effects));
        }
        // Bind on the way back from the last rebound, keeping each child's birth effects first.
        let mut rebound = None;
        for (doc, hit, mut effects) in bindings.into_iter().rev() {
            effects.rebound_projectile = rebound;
            let refs = &doc.bindings;
            let birth = refs.birth.as_ref().map(&mut self.effect).transpose()?;
            rebound = Some(Arc::new(engine::ProjectileDefinition::from_document(
                doc,
                refs.offset,
                hit,
                refs.hit.cooldown,
                birth,
                effects,
            )));
        }
        let root = rebound.context("missing selected projectile")?;
        root.validate()?;
        Ok(root)
    }
    /// NativeRecipe is dispatched explicitly by the caller with its declared native role.
    pub fn prepare(
        &mut self,
        action: &source::Definition,
        tp_cost: u16,
    ) -> Result<engine::ActionDefinition> {
        use source::Execution;
        let execution = match &action.execution {
            Execution::NativeRecipe { .. }
            | Execution::NativeNormal { .. }
            | Execution::NativeUnisonOpener { .. }
            | Execution::NativeEnemy { .. } => {
                bail!("native recipe requires the declared native-role preparer")
            }
            Execution::Martial(attack) => engine::ActionExecution::Attack(self.martial(attack)?),
            Execution::Spell(spell) => {
                engine::ActionExecution::Casting(Arc::new(self.casting(spell)?))
            }
        };
        Ok(engine::ActionDefinition {
            normal: None,
            tp_cost,
            execution,
        })
    }
    fn martial(&mut self, source: &source::Martial) -> Result<engine::PreparedAttack> {
        use super::martial::authored::append_poses;
        use resonance_content::battle_martial::pose_tick;
        let mut timeline = source
            .events
            .iter()
            .cloned()
            .map(|(at, event)| Ok((at, event.try_map_motion(|name| self.local_motion(&name))?)))
            .collect::<Result<Vec<_>>>()?;
        let poses = source
            .pose_sequence
            .iter()
            .map(|step| {
                Ok(resonance_content::battle_martial::PoseStep {
                    start: step.start,
                    pose: self.local_pose(&step.pose)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let holds = append_poses(poses, &mut timeline, |clip| {
            self.model?
                .motions
                .get(&clip)
                .map(|motion| motion.duration_frames)
        })?;
        // Only the appended sequence poses use the blend clock. A stable sort
        // keeps explicit events in authored order before any same-tick poses.
        if !holds.is_empty() {
            for (at, _) in &mut timeline[source.events.len()..] {
                *at = pose_tick(*at, &holds)?;
            }
            timeline.sort_by_key(|(at, _)| *at);
        }
        let mut events = Vec::new();
        for (at, event) in &timeline {
            let event = match event {
                Event::Pose(pose) => engine::AttackEvent::Pose(self.pose(*pose)?),
                Event::Contact(contact) => {
                    let volume = super::hit::volume(contact, |attachments| {
                        self.model
                            .context("attached contact requires its owner model")?
                            .contact_anchors(attachments)
                    })?;
                    super::hit::contact(contact.duration, volume, self.hit(&contact.hit)?)
                }
                Event::Projectile {
                    member,
                    hit,
                    feedback,
                } => {
                    let mut projectile = self.projectile(member)?;
                    if let Some(hit) = hit {
                        let contact = Arc::make_mut(&mut projectile)
                            .contact
                            .as_mut()
                            .context("projectile override has no contact")?;
                        contact.replace_hit(self.hit(hit)?, hit.cooldown);
                    }
                    if let Some(feedback) = feedback {
                        Arc::make_mut(&mut projectile).effects.contact =
                            Some(self.feedback(feedback)?);
                    }
                    projectile.validate()?;
                    engine::AttackEvent::Projectile(projectile)
                }
                Event::Effect(key) => engine::AttackEvent::ActionEffect {
                    appearance: (self.effect)(key)?,
                    origin: engine::AttackOrigin::ActorRoot,
                },
                Event::Sound { cue, priority } => engine::AttackEvent::Sound {
                    sound: Some((self.sound)(cue, sound::Role::Effect)?),
                    priority: *priority,
                },
                Event::Voice(Some(key)) if self.voices => engine::AttackEvent::Voice {
                    sound: (self.sound)(key, sound::Role::ActionVoice)?,
                    priority: engine::VoicePriority::Action,
                },
                Event::WeightedVoice(choice) if self.voices => {
                    choice.validate()?;
                    engine::AttackEvent::WeightedVoice {
                        choice: choice
                            .clone()
                            .try_map(|key| (self.sound)(&key, sound::Role::ActionVoice))?,
                        priority: engine::VoicePriority::Action,
                    }
                }
                Event::VoiceChoice {
                    options,
                    elemental_change,
                    short_if_delayed,
                } if self.voices => {
                    anyhow::ensure!(!options.is_empty(), "attack voice has no options");
                    let mut voice = |key: &sound::Key| (self.sound)(key, sound::Role::ActionVoice);
                    engine::AttackEvent::VoiceChoice {
                        options: options
                            .iter()
                            .map(&mut voice)
                            .collect::<Result<Vec<_>>>()?
                            .into(),
                        elemental_change: *elemental_change,
                        short_if_delayed: short_if_delayed.as_ref().map(voice).transpose()?,
                    }
                }
                Event::Voice(_) | Event::VoiceChoice { .. } | Event::WeightedVoice(_) => continue,
                Event::Throw {
                    slot,
                    flight,
                    radius,
                    hit,
                } => engine::AttackEvent::Throw(Arc::new(super::normal::flight(
                    *slot,
                    *flight,
                    *radius,
                    self.hit(hit)?,
                ))),
                other => super::normal::movement_event(other)?,
            };
            events.push((*at, event));
        }
        Ok(engine::PreparedAttack {
            events,
            recovery: source.recovery,
            chain_at: source.chain_at,
            ..engine::PreparedAttack::new(source.duration)
        })
    }
    /// An enemy attack may release the spell without performing its caster's gestures.
    pub(super) fn release(&mut self, spell: &source::Spell) -> Result<Arc<engine::PreparedSpell>> {
        let projectiles = spell
            .projectiles
            .iter()
            .map(|shot| {
                Ok(engine::SpellProjectile {
                    at: shot.at,
                    definition: self.projectile(&shot.projectile)?,
                    origin_offset: shot.offset,
                    launch: engine::SpellLaunch::Live,
                })
            })
            .collect::<Result<_>>()?;
        let effects = spell
            .effects
            .iter()
            .map(|(at, key)| {
                Ok(engine::SpellEffect {
                    at: *at,
                    appearance: (self.effect)(key)?,
                    placement: engine::SpellEffectPlacement::Scene([0.; 3]),
                    deferred: false,
                    captured_heading_offset: Some(0.),
                })
            })
            .collect::<Result<_>>()?;
        let recovery = spell
            .benefits
            .iter()
            .map(|(at, benefit)| engine::SpellRecovery {
                at: *at,
                duration: 1,
                targets: engine::RecoveryTargets::Target,
                benefit: match *benefit {
                    source::Benefit::Hp { percent } => engine::SpellBenefit::Hp(percent),
                    source::Benefit::Tp { amount } => engine::SpellBenefit::Tp(amount),
                    source::Benefit::Haste { percent, updates } => {
                        engine::SpellBenefit::Haste { percent, updates }
                    }
                    source::Benefit::CureAll => {
                        engine::SpellBenefit::Cure(engine::conditions::Cure::All)
                    }
                },
                effect: None,
                effect_placement: Default::default(),
                flash: None,
            })
            .collect();
        let origin = match spell.origin {
            source::Origin::Caster => engine::SpellOrigin::Caster,
            source::Origin::CasterRoot => engine::SpellOrigin::CasterRoot,
            source::Origin::Target { toward_caster } => {
                engine::SpellOrigin::GroundAtRelease { toward_caster }
            }
            source::Origin::Fixed { position } => engine::SpellOrigin::FixedAtRelease { position },
        };
        Ok(Arc::new(engine::PreparedSpell {
            sounds: spell
                .sounds
                .iter()
                .map(|(at, key)| Ok((*at, (self.sound)(key, sound::Role::Effect)?)))
                .collect::<Result<_>>()?,
            projectiles,
            effects,
            recovery,
            ..engine::PreparedSpell::new(origin, spell.duration)
        }))
    }
    fn casting(&mut self, spell: &source::Spell) -> Result<engine::CastingDefinition> {
        let release = self.release(spell)?;
        let release_pose = engine::CastReleasePose::Authored(
            spell
                .release_pose
                .as_ref()
                .map(|pose| self.pose(self.local_pose(pose)?))
                .transpose()?,
        );
        Ok(engine::CastingDefinition {
            release_voice: spell
                .voice
                .as_ref()
                .filter(|_| self.voices)
                .map(|key| (self.sound)(key, sound::Role::ActionVoice))
                .transpose()?,
            armor: None,
            duration_override: Some(u32::from(spell.cast_ticks)),
            incantation_lead: None,
            self_incantation_lead: None,
            fallback_incantation_lead: None,
            fixed_timing: spell.fixed_timing,
            profile_ticks: i16::try_from(spell.cast_ticks)
                .context("casting ticks exceed supported range")?,
            spell_ticks: 0,
            recovery: u32::from(spell.recovery_ticks),
            chant: spell
                .chant
                .iter()
                .map(|(at, pose)| Ok((*at, self.pose(self.local_pose(pose)?)?)))
                .collect::<Result<_>>()?,
            release_pose,
            hide_primary_weapons: false,
            release,
            threat: None,
        })
    }
}
