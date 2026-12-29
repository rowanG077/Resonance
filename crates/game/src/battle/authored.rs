//! Shared party/enemy preparation of real named actions and projectile graphs.
use anyhow::{Context, Result, ensure};
use resonance_battle as engine;
use resonance_content::{
    action::{self as source, TechniqueTrack as Attack},
    battle_action::ActionPose,
    battle_normal::Event,
    battle_rules::ProfileKey,
    prepared::Files,
    sound,
};
use std::{collections::BTreeMap, sync::Arc};

/// Empty model slots are intentional no-ops on every other action.
fn next_motion_slot(last: Option<u16>, empty: &std::collections::BTreeSet<u16>) -> Result<u16> {
    last.map_or(Some(0), |slot| slot.checked_add(1))
        .and_then(|start| (start..=u16::MAX).find(|slot| !empty.contains(slot)))
        .context("scene motion slots exhausted")
}

#[test]
fn local_motion_slots_preserve_empty_model_slots() -> Result<()> {
    let empty = [110, 111, u16::MAX].into();
    assert_eq!(next_motion_slot(Some(109), &empty)?, 112);
    assert!(next_motion_slot(Some(u16::MAX - 1), &empty).is_err());
    Ok(())
}

/// Motion loading and battle preparation must select the same owner's tracks.
pub(super) fn technique_tracks<'a>(
    action: &'a source::Definition,
    profile: &ProfileKey,
) -> Option<(&'a Attack, Option<&'a Attack>)> {
    use resonance_content::battle_martial::LandingKind;
    let source::Execution::Technique {
        track,
        variants,
        alternates,
        ..
    } = &action.execution
    else {
        return None;
    };
    let track = variants.get(profile).unwrap_or(track);
    let alternate = match track.landing.map(|landing| landing.kind) {
        Some(LandingKind::Dive { airborne, .. }) => Some(airborne),
        _ => track.lucky_alternate.map(|choice| choice.alternate),
    };
    Some((track, alternate.and_then(|id| alternates.get(&id))))
}

/// A fighter can borrow a skill's portrait or effects without its weapon rig.
pub(super) fn equips_skill_weapon(action: &source::Definition, profile: &ProfileKey) -> bool {
    use resonance_content::battle_martial::Presentation;
    let Some((track, alternate)) = technique_tracks(action, profile) else {
        return false;
    };
    std::iter::once(track)
        .chain(alternate)
        .flat_map(|row| row.presentation.iter().flatten())
        .any(|(_, event)| matches!(event, Presentation::EquipSkillWeapon))
}

/// A shared action can carry clips for several incompatible skeletons.
fn technique_slots(
    action: &source::Definition,
    profile: &ProfileKey,
) -> Option<std::collections::BTreeSet<u16>> {
    let (track, alternate) = technique_tracks(action, profile)?;
    let mut slots = std::collections::BTreeSet::new();
    for row in std::iter::once(track).chain(alternate) {
        slots.extend(row.pose_sequence.iter().map(|step| step.pose.clip));
        slots.extend(row.finish_pose.map(|pose| pose.clip));
        slots.extend(row.landing.map(|landing| landing.pose.clip));
        for (_, event) in row
            .events
            .iter()
            .chain(row.steal.iter().flat_map(|steal| &steal.success_events))
        {
            if let Event::Pose(pose) = event {
                slots.insert(pose.clip);
            }
        }
    }
    Some(slots)
}

#[test]
fn shared_technique_binds_only_the_selected_users_tracks() -> Result<()> {
    let action: source::Definition = serde_json::from_value(serde_json::json!({
        "execution":{"kind":"technique",
            "track":{"duration":20,"recovery":3,"events":[[0,{"pose":{"clip":"slot-34"}}]]},
            "variants":{"battle/profiles/lloyd":{
                "duration":20,"recovery":3,"events":[[0,{"pose":{"clip":"slot-35"}}]],
                "landing":{"pose":{"clip":"slot-36"},"settle":3,"kind":{"dive":{"sound":2,"airborne":1}}}
            }},
            "alternates":{"1":{"duration":15,"recovery":3,"events":[[0,{"pose":{"clip":"slot-37"}}]],
                "presentation":[[0,"equip_skill_weapon"]]}}
        }
    }))?;
    let selected = |key| technique_slots(&action, &key);
    assert_eq!(
        selected(ProfileKey::new("battle/profiles/lloyd")?),
        Some([35, 36, 37].into())
    );
    assert_eq!(
        selected(ProfileKey::new("battle/profiles/zelos")?),
        Some([34].into())
    );
    let equips = |key| equips_skill_weapon(&action, &key);
    assert!(equips(ProfileKey::new("battle/profiles/lloyd")?));
    assert!(!equips(ProfileKey::new("battle/profiles/zelos")?));
    Ok(())
}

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
        profile: Option<&ProfileKey>,
        null_motions: &std::collections::BTreeSet<u16>,
        model: &mut Arc<engine::ModelDefinition>,
    ) -> Result<()> {
        if action.motions.is_empty() {
            return Ok(());
        }
        let used = profile.and_then(|key| technique_slots(action, key));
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
            let original = if let Some(slots) = &used {
                let slot = resonance_content::battle_motion::slot(name)?;
                if !slots.contains(&slot) {
                    continue;
                }
                Some(slot)
            } else {
                None
            };
            let key = (model.resource, owner.clone(), name.clone());
            let (slot, prepared) = if let Some((slot, motion)) = self.0.get(&key) {
                ensure!(
                    model
                        .motions
                        .get(slot)
                        .is_none_or(|current| Arc::ptr_eq(current, motion)),
                    "action motion slot is occupied"
                );
                (*slot, Arc::clone(motion))
            } else {
                let last = model
                    .motions
                    .keys()
                    .copied()
                    .chain(
                        self.0
                            .iter()
                            .filter(|(key, _)| key.0 == model.resource)
                            .map(|(_, (slot, _))| *slot),
                    )
                    .max();
                let slot = next_motion_slot(last, null_motions)?;
                let decoded = decode(&motion.file).with_context(|| {
                    format!("action {owner} motion {name} file {}", motion.file)
                })?;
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
                self.0.insert(key, (slot, Arc::clone(&prepared)));
                (slot, prepared)
            };
            model.motions.insert(slot, prepared);
            if let Some(original) = original {
                model.weapon_motion_slots.insert(slot, original);
            }
        }
        Ok(())
    }
    pub(super) fn overrides(
        &self,
        model: &engine::ModelDefinition,
        owner: &source::Key,
        action: &source::Definition,
    ) -> Result<BTreeMap<u16, u16>> {
        let mut slots = BTreeMap::new();
        for name in action.motions.keys() {
            if let Some(&(clip, _)) = self.0.get(&(model.resource, owner.clone(), name.clone())) {
                slots.insert(resonance_content::battle_motion::slot(name)?, clip);
            }
        }
        Ok(slots)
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

/// Direct cues and voice takes use the same named resources on both martial timelines.
pub(super) fn audio_or_movement<H, E, P, F>(
    event: &Event<H, E, sound::Key, sound::Key, P, F>,
    voices: bool,
    mut bind: impl FnMut(&sound::Key, sound::Role) -> Result<Option<engine::Sound>>,
) -> Result<Option<engine::AttackEvent>> {
    if let Event::Sound { cue, priority } = event {
        return Ok(Some(engine::AttackEvent::Sound {
            sound: bind(cue, sound::Role::Effect)?,
            priority: *priority,
        }));
    }
    let voice = voices.then_some(|key: &sound::Key| bind(key, sound::Role::ActionVoice));
    super::normal::voice_or_movement(event, voice)
}

#[test]
fn technique_audio_keeps_effect_priority_and_silent_voice_draws() -> Result<()> {
    use engine::{AttackEvent, Sound};
    use resonance_content::battle_voice::Choice;
    let key = sound::Key::new("audio/sounds/fixture")?;
    let cue = source::TechniqueEvent::Sound {
        cue: key.clone(),
        priority: 3,
    };
    let weighted = source::TechniqueEvent::WeightedVoice(Choice {
        sounds: [None, Some(key.clone())],
        first_chance: 30,
    });
    let bind = |line: &sound::Key, role| {
        assert_eq!(line, &key);
        Ok(match role {
            sound::Role::Effect => Some(Sound::Named(7)),
            sound::Role::ActionVoice => None,
            sound::Role::RecordedVoice => panic!("unexpected recorded voice restriction"),
        })
    };
    assert!(matches!(
        audio_or_movement(&cue, true, bind)?,
        Some(AttackEvent::Sound {
            sound: Some(Sound::Named(7)),
            priority: 3,
        })
    ));
    let Some(AttackEvent::WeightedVoice { choice, .. }) = audio_or_movement(&weighted, true, bind)?
    else {
        panic!("missing weighted voice draw")
    };
    assert_eq!(choice.sounds, [None; 2]);
    assert_eq!(choice.first_chance, 30);
    Ok(())
}

impl super::encounter::resources::Resources<'_> {
    fn named_effect(&mut self, reference: &source::EffectRef) -> Result<engine::EffectAppearance> {
        let key = &reference.bank;
        self.prepared.effect_member(
            self.authored_effects
                .get(key)
                .with_context(|| format!("uncaptured action effect {key}"))?,
            reference.member(self.files.catalogue()?)?,
        )
    }

    fn named_sound(&mut self, key: &sound::Key, role: sound::Role) -> Result<engine::Sound> {
        (self.sound)(self.voices.sound(key, role)?)?.context("required action sound was suppressed")
    }

    fn hit(&mut self, source: &source::Hit) -> Result<engine::HitRule> {
        let mut hit = super::hit::rules(source, self.recoil)?;
        hit.effect = source
            .effect
            .as_ref()
            .map(|key| self.named_effect(key))
            .transpose()?;
        hit.sound = source
            .sound
            .as_ref()
            .map(|key| self.named_sound(key, sound::Role::Effect))
            .transpose()?;
        Ok(hit)
    }
    fn feedback(&mut self, source: &source::Feedback) -> Result<engine::ProjectileContactFeedback> {
        Ok(engine::ProjectileContactFeedback {
            appearance: self.named_effect(&source.effect)?,
            on_guard: source.on_guard,
            sound: source
                .sound
                .as_ref()
                .map(|key| self.named_sound(key, sound::Role::Effect))
                .transpose()?,
        })
    }
    fn projectile(
        &mut self,
        key: &source::ProjectileKey,
        mut hit_override: Option<&source::Hit>,
        mut feedback_override: Option<&source::Feedback>,
    ) -> Result<Arc<engine::ProjectileDefinition>> {
        let catalogue = self.files.catalogue::<source::Projectile>()?;
        let chain = source::Projectile::rebound_chain(catalogue, key)?;
        let mut bindings = Vec::with_capacity(chain.len());
        for (_, doc) in chain {
            let refs = &doc.bindings;
            // Only the root uses the event overrides. Bind the selected hit
            // once so contact rules still apply and rebounds keep their own hit.
            let source = hit_override.take().unwrap_or(&refs.hit);
            let hit = self.hit(source)?;
            let effects = engine::ProjectileEffects {
                trail: refs
                    .trail
                    .as_ref()
                    .map(|(key, interval)| -> Result<_> {
                        Ok((self.named_effect(key)?, *interval))
                    })
                    .transpose()?,
                ground: refs
                    .ground
                    .as_ref()
                    .map(|key| self.named_effect(key))
                    .transpose()?,
                contact: feedback_override
                    .take()
                    .or(refs.feedback.as_ref())
                    .map(|feedback| self.feedback(feedback))
                    .transpose()?,
                ..Default::default()
            };
            bindings.push((doc, hit, source.cooldown, effects));
        }
        // Bind on the way back from the last rebound, keeping each child's birth effects first.
        let mut rebound = None;
        for (doc, hit, cooldown, mut effects) in bindings.into_iter().rev() {
            effects.rebound_projectile = rebound;
            let refs = &doc.bindings;
            let birth = refs
                .birth
                .as_ref()
                .map(|key| self.named_effect(key))
                .transpose()?;
            rebound = Some(Arc::new(engine::ProjectileDefinition::from_document(
                doc,
                refs.offset,
                hit,
                cooldown,
                birth,
                effects,
            )));
        }
        let root = rebound.context("missing selected projectile")?;
        root.validate()?;
        Ok(root)
    }
    pub(super) fn local_attack(
        &mut self,
        actor: &super::model::ModelSource,
        owner: &source::Key,
        source: &source::Martial,
        model: Option<&engine::ModelDefinition>,
    ) -> Result<engine::PreparedAttack> {
        use super::martial::authored::append_poses;
        let voices = self.voices.available_voices(actor)?.is_some();
        let motions = self.authored_motions;
        let clip = |name: String| {
            motions.slot(
                model.context("action pose has no owner model")?,
                owner,
                &name,
            )
        };
        let mut timeline = source
            .events
            .iter()
            .cloned()
            .map(|(at, event)| Ok((at, event.try_map_motion(clip)?)))
            .collect::<Result<Vec<_>>>()?;
        let poses = source
            .pose_sequence
            .iter()
            .map(|step| {
                Ok(resonance_content::battle_martial::PoseStep {
                    start: step.start,
                    pose: step.pose.clone().try_map(clip)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        append_poses(
            &poses,
            &mut timeline,
            |clip| {
                model?
                    .motions
                    .get(&clip)
                    .map(|motion| motion.duration_frames)
            },
            false,
            Vec::new(),
        )?;
        // Preserve explicit commands before sequence poses on ties.
        timeline.sort_by_key(|(at, _)| *at);
        let mut events = Vec::new();
        for (at, event) in &timeline {
            let event = match event {
                Event::Pose(pose) => engine::AttackEvent::Pose(
                    super::model::action_pose(model, *pose)
                        .context("action motion is not prepared")?,
                ),
                Event::Contact(contact) => {
                    super::normal::contact_event(contact, model, self.hit(&contact.hit)?)?
                }
                Event::Projectile {
                    member,
                    hit,
                    feedback,
                } => engine::AttackEvent::projectile(self.projectile(
                    member,
                    hit.as_ref(),
                    feedback.as_ref(),
                )?),
                Event::Effect(key) => engine::AttackEvent::ActionEffect {
                    appearance: self.named_effect(key)?,
                    origin: engine::AttackOrigin::ActorRoot,
                },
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
                other => {
                    let Some(event) = audio_or_movement(other, voices, |key, role| {
                        self.named_sound(key, role).map(Some)
                    })?
                    else {
                        continue;
                    };
                    event
                }
            };
            events.push((*at, event));
        }
        Ok(engine::PreparedAttack {
            events,
            rearm_on_blend: source.rearm_on_blend,
            recovery: source.recovery,
            chain_at: source.chain_at,
            ..engine::PreparedAttack::new(source.duration)
        })
    }
    /// An enemy attack may release the spell without performing its caster's gestures.
    pub(super) fn timeline_release(
        &mut self,
        spell: &source::Spell,
        aim: resonance_content::arte::TechniqueTarget,
    ) -> Result<engine::PreparedSpell> {
        let projectiles = spell
            .projectiles
            .iter()
            .map(|shot| {
                Ok(engine::SpellProjectile {
                    at: shot.at,
                    definition: self.projectile(&shot.projectile, None, None)?,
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
                    appearance: self.named_effect(key)?,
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
                targets: super::stored_recovery::recipient(aim),
                benefits: vec![super::stored_recovery::benefit(*benefit)],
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
        Ok(engine::PreparedSpell {
            sounds: spell
                .sounds
                .iter()
                .map(|(at, key)| Ok((*at, self.named_sound(key, sound::Role::Effect)?)))
                .collect::<Result<_>>()?,
            projectiles,
            effects,
            recovery,
            ..engine::PreparedSpell::new(origin, spell.duration)
        })
    }

    pub(super) fn timeline_cast(
        &mut self,
        actor: &super::model::ModelSource,
        key: &source::Key,
        model: Option<&engine::ModelDefinition>,
        spell: &source::Spell,
        aim: resonance_content::arte::TechniqueTarget,
        release: Arc<engine::PreparedSpell>,
    ) -> Result<engine::CastingDefinition> {
        let motions = self.authored_motions;
        let pose = |pose: &ActionPose<String>| -> Result<_> {
            let model = model.context("action pose has no owner model")?;
            let pose = pose
                .clone()
                .try_map(|name| motions.slot(model, key, &name))?;
            super::model::action_pose(Some(model), pose).context("action motion is not prepared")
        };
        let voices = self.voices.available_voices(actor)?.is_some();
        Ok(engine::CastingDefinition {
            release_voice: spell
                .voice
                .as_ref()
                .filter(|_| voices)
                .map(|key| self.named_sound(key, sound::Role::ActionVoice))
                .transpose()?,
            duration_override: Some(u32::from(spell.cast_ticks)),
            fixed_timing: spell.fixed_timing,
            profile_ticks: i16::try_from(spell.cast_ticks)?,
            recovery: u32::from(spell.recovery_ticks),
            chant: spell
                .chant
                .iter()
                .map(|(at, value)| Ok((*at, pose(value)?)))
                .collect::<Result<_>>()?,
            release_pose: engine::CastReleasePose::Authored(
                spell.release_pose.as_ref().map(pose).transpose()?,
            ),
            ..engine::CastingDefinition::new(aim, release)
        })
    }
}
