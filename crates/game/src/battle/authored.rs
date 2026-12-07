//! Shared party/enemy preparation of real named actions and projectile graphs.
use anyhow::{Context, Result, ensure};
use resonance_battle as engine;
use resonance_content::{
    action as source, battle_action::ActionPose, battle_normal::Event, battle_rules::ProfileKey,
    prepared::Files, sound,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// Empty model slots are intentional no-ops on every other action.
fn next_motion_slot(last: Option<u16>, empty: &BTreeSet<u16>) -> Result<u16> {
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

/// A fighter can borrow a skill's portrait or effects without its weapon rig.
pub(super) fn equips_skill_weapon(action: &source::Definition, profile: &ProfileKey) -> bool {
    use resonance_content::battle_martial::Presentation;
    let Some((track, alternate)) = action.technique_tracks(Some(profile)) else {
        return false;
    };
    std::iter::once(track)
        .chain(alternate)
        .flat_map(|row| row.presentation.iter().flatten())
        .any(|(_, event)| matches!(event, Presentation::EquipSkillWeapon))
}

/// A shared action can carry clips for several incompatible skeletons.
fn technique_slots(action: &source::Definition, profile: &ProfileKey) -> Option<BTreeSet<u16>> {
    let (track, alternate) = action.technique_tracks(Some(profile))?;
    let mut slots = BTreeSet::new();
    for row in std::iter::once(track).chain(alternate) {
        slots.extend(row.pose_sequence.iter().map(|step| step.pose.clip));
        slots.extend(row.finish_pose.map(|pose| pose.clip));
        slots.extend(row.callbacks.landing.map(|landing| landing.pose.clip));
        for event in row.all_events() {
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
    observe!("named action profile";
        selected(ProfileKey::new("battle/profiles/lloyd")?) => Some([35, 36, 37].into());
        selected(ProfileKey::new("battle/profiles/zelos")?) => Some([34].into());
    );
    let equips = |key| equips_skill_weapon(&action, &key);
    assert!(equips(ProfileKey::new("battle/profiles/lloyd")?));
    assert!(!equips(ProfileKey::new("battle/profiles/zelos")?));
    Ok(())
}

/// Action-local clips are allocated within a model. Rebinding the same
/// resource must recover its earlier slots, even on a fresh instance.
#[derive(Default)]
pub struct MotionBindings(BTreeMap<engine::ResourceId, ModelClips>);

#[derive(Default)]
struct ModelClips {
    last: Option<u16>,
    actions:
        BTreeMap<source::Key, BTreeMap<String, (u16, Arc<resonance_content::animation::Motion>)>>,
}
impl MotionBindings {
    /// The caller's scene model is cloned before action-local clips are installed.
    pub fn bind(
        &mut self,
        files: &Files,
        owner: &source::Key,
        action: &source::Definition,
        profile: Option<&ProfileKey>,
        null_motions: &BTreeSet<u16>,
        model: &mut Arc<engine::ModelDefinition>,
    ) -> Result<()> {
        if action.motions.is_empty() {
            return Ok(());
        }
        let used = profile.and_then(|key| technique_slots(action, key));
        let model = Arc::make_mut(model);
        let bank = self.0.entry(model.resource).or_default();
        bank.last = bank.last.max(model.motions.keys().next_back().copied());
        let clips = bank.actions.entry(owner.clone()).or_default();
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
            let original = used
                .as_ref()
                .map(|_| resonance_content::battle_motion::slot(name))
                .transpose()?;
            if let (Some(slots), Some(slot)) = (&used, original)
                && !slots.contains(&slot)
            {
                continue;
            }
            let (slot, prepared) = if let Some((slot, motion)) = clips.get(name) {
                ensure!(
                    model
                        .motions
                        .get(slot)
                        .is_none_or(|current| Arc::ptr_eq(current, motion)),
                    "action motion slot is occupied"
                );
                (*slot, Arc::clone(motion))
            } else {
                let slot = next_motion_slot(bank.last, null_motions)?;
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
                bank.last = Some(slot);
                clips.insert(name.clone(), (slot, Arc::clone(&prepared)));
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
    ) -> Result<BTreeMap<u16, u16>> {
        let mut slots = BTreeMap::new();
        if let Some(clips) = self
            .0
            .get(&model.resource)
            .and_then(|bank| bank.actions.get(owner))
        {
            for (name, (clip, _)) in clips {
                slots.insert(resonance_content::battle_motion::slot(name)?, *clip);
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
            .get(&model.resource)
            .and_then(|bank| bank.actions.get(owner)?.get(name))
            .map(|(slot, _)| *slot)
            .with_context(|| format!("action {owner} has no bound motion {name}"))
    }
}

use super::normal::{Audio, feedback};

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
    let bind = |line| {
        Ok(match line {
            Audio::Effect(line) => {
                assert_eq!(line, &key);
                Some(Sound::Named(7))
            }
            Audio::Voice(line) => {
                assert_eq!(line, &key);
                None
            }
        })
    };
    assert!(matches!(
        feedback(&cue, true, bind)?,
        Some(AttackEvent::Sound {
            sound: Some(Sound::Named(7)),
            priority: 3,
        })
    ));
    let Some(AttackEvent::WeightedVoice { choice, .. }) = feedback(&weighted, true, bind)? else {
        panic!("missing weighted voice draw")
    };
    resonance_content::observe!(choice.sounds => [None; 2], choice.first_chance => 30);
    Ok(())
}

impl super::encounter::resources::Resources<'_> {
    fn named_effect(&mut self, reference: &source::EffectRef) -> Result<engine::EffectAppearance> {
        let key = &reference.bank;
        self.prepared.effect_member(
            self.scenes
                .authored
                .get(key)
                .with_context(|| format!("uncaptured action effect {key}"))?,
            reference.member(self.files.catalogue()?)?,
        )
    }

    fn named_sound(&mut self, key: &sound::Key, role: sound::Role) -> Result<engine::Sound> {
        (self.sound)(self.voices.sound(key, role)?)?.context("required action sound was suppressed")
    }

    fn optional_effect(
        &mut self,
        source: &Option<source::EffectRef>,
    ) -> Result<Option<engine::EffectAppearance>> {
        source
            .as_ref()
            .map(|key| self.named_effect(key))
            .transpose()
    }
    fn effect_sound(&mut self, source: &Option<sound::Key>) -> Result<Option<engine::Sound>> {
        source
            .as_ref()
            .map(|key| self.named_sound(key, sound::Role::Effect))
            .transpose()
    }

    fn hit(&mut self, source: &source::Hit) -> Result<engine::HitRule> {
        let mut hit = super::hit::rules(source, &self.rules.recoil)?;
        hit.effect = self.optional_effect(&source.effect)?;
        hit.sound = self.effect_sound(&source.sound)?;
        Ok(hit)
    }
    fn feedback(&mut self, source: &source::Feedback) -> Result<engine::ProjectileContactFeedback> {
        Ok(engine::ProjectileContactFeedback {
            appearance: self.named_effect(&source.effect)?,
            on_guard: source.on_guard,
            sound: self.effect_sound(&source.sound)?,
        })
    }
    pub(super) fn projectile(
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
            let feedback = feedback_override.take().or(refs.feedback.as_ref());
            let trail = match &refs.trail {
                Some((key, interval)) => Some((self.named_effect(key)?, *interval)),
                None => None,
            };
            let effects = engine::ProjectileEffects {
                trail,
                ground: self.optional_effect(&refs.ground)?,
                contact: feedback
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
            let birth = self.optional_effect(&refs.birth)?;
            rebound = Some(Arc::new(engine::ProjectileDefinition::from_document(
                doc,
                refs.offset,
                hit,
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
        let motions = &self.authored_motions;
        let clip = |name: String| {
            motions.slot(
                model.context("action pose has no owner model")?,
                owner,
                &name,
            )
        };
        let mut track = source.clone().try_map(
            |event| event.try_map(Ok, Ok, Ok, Ok, Ok, Ok, clip),
            |step| step.try_map(clip),
        )?;
        let duration = |clip| Some(model?.motions.get(&clip)?.duration_frames);
        append_poses(
            &track.pose_sequence,
            &mut track.events,
            duration,
            false,
            Vec::new(),
        )?;
        // Preserve explicit commands before sequence poses on ties.
        track.events.sort_by_key(|(at, _)| *at);
        let mut events = Vec::new();
        for (at, event) in &track.events {
            let event = match event {
                Event::Pose(pose) => engine::AttackEvent::Pose(
                    super::model::action_pose(model, *pose)
                        .context("action motion is not prepared")?,
                ),
                Event::Contact(_) | Event::Throw { .. } => {
                    super::normal::weapon_event(event, model, true, *at, &mut events, |hit| {
                        self.hit(hit)
                    })?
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
                other => {
                    let Some(event) = feedback(other, voices, |line| {
                        let (key, role) = match line {
                            Audio::Effect(key) => (key, sound::Role::Effect),
                            Audio::Voice(key) => (key, sound::Role::ActionVoice),
                        };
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
        let origin = match spell.origin {
            source::Origin::Caster => engine::SpellOrigin::Caster,
            source::Origin::CasterRoot => engine::SpellOrigin::CasterRoot,
            source::Origin::Target { toward_caster } => {
                engine::SpellOrigin::GroundAtRelease { toward_caster }
            }
            source::Origin::Fixed { position } => engine::SpellOrigin::FixedAtRelease { position },
        };
        let mut release = engine::PreparedSpell::new(origin, spell.duration);
        for shot in &spell.projectiles {
            release.projectiles.push(engine::SpellProjectile {
                at: shot.at,
                definition: self.projectile(&shot.projectile, None, None)?,
                origin_offset: shot.offset,
                launch: engine::SpellLaunch::Live,
            });
        }
        for (at, key) in &spell.effects {
            release.effects.push(engine::SpellEffect {
                tick: *at,
                member: self.named_effect(key)?,
                placement: engine::SpellEffectPlacement::Scene([0.; 3]),
                deferred: false,
                heading_offset: Some(0.),
            });
        }
        for (at, key) in &spell.sounds {
            release
                .sounds
                .push((*at, self.named_sound(key, sound::Role::Effect)?));
        }
        release.recovery = super::stored_recovery::timeline(spell, aim);
        Ok(release)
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
        let voices = self.voices.available_voices(actor)?.is_some();
        let release_voice = spell
            .voice
            .as_ref()
            .filter(|_| voices)
            .map(|key| self.named_sound(key, sound::Role::ActionVoice))
            .transpose()?;
        let motions = &self.authored_motions;
        let pose = |pose: &ActionPose<String>| -> Result<_> {
            let model = model.context("action pose has no owner model")?;
            let pose = pose
                .clone()
                .try_map(|name| motions.slot(model, key, &name))?;
            super::model::action_pose(Some(model), pose).context("action motion is not prepared")
        };
        Ok(engine::CastingDefinition {
            release_voice,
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
