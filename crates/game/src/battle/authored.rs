//! Shared party/enemy preparation of real named actions and projectile graphs.
use crate::prelude::*;
use resonance_battle as engine;
use resonance_content::{action as source, battle_action::ActionPose, battle_normal::Event, sound};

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

#[test]
fn shared_technique_binds_only_the_selected_users_tracks() -> Result<()> {
    use resonance_content::battle_rules::ProfileKey;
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
    let selected = |key| {
        action
            .technique_tracks(Some(&key))
            .map(|tracks| tracks.slots())
    };
    observe!("named action profile";
        selected(ProfileKey::new("battle/profiles/lloyd")?) => Some([35, 36, 37].into());
        selected(ProfileKey::new("battle/profiles/zelos")?) => Some([34].into());
    );
    let equips = |key| {
        action
            .technique_tracks(Some(&key))
            .unwrap()
            .equips_skill_weapon()
    };
    assert!(equips(ProfileKey::new("battle/profiles/lloyd")?));
    assert!(!equips(ProfileKey::new("battle/profiles/zelos")?));
    Ok(())
}

/// Shared by every spawn of a rig. Only equipment and combat state are per spawn.
pub(super) type MotionBindings = BTreeMap<engine::ResourceId, ModelClips>;

#[derive(Default)]
pub(super) struct ModelClips {
    motions: super::model::Motions,
    slots: BTreeMap<source::Key, BTreeMap<String, u16>>,
    pub(super) overrides: BTreeMap<source::Key, BTreeMap<u16, u16>>,
}

impl super::encounter::resources::Resources<'_> {
    pub(super) fn install_motions<'a>(
        &mut self,
        model: Option<&mut engine::ModelDefinition>,
        actions: impl IntoIterator<Item = &'a source::Key>,
        slots: Option<&source::MotionSlots>,
        empty: &BTreeSet<u16>,
    ) -> Result<()> {
        let Some(model) = model else {
            for key in actions {
                self.actions
                    .get(key)?
                    .motions
                    .is_empty()
                    .require_with(|| format!("action {key} requires a model"))?;
            }
            return Ok(());
        };
        // A reserve supplies the same rig and action set to every enemy spawn.
        if let Some(bank) = self.authored_motions.get(&model.resource) {
            for (&slot, motion) in &bank.motions {
                model
                    .motions
                    .get(&slot)
                    .is_none_or(|old| Arc::ptr_eq(old, motion))
                    .require("action motion slot is occupied")?;
                model.motions.insert(slot, Arc::clone(motion));
            }
            return Ok(());
        }
        let bank = self.authored_motions.entry(model.resource).or_default();
        let rig =
            std::cell::LazyCell::new(|| resonance_content::Geometry::for_skeleton(&model.skeleton));
        let mut sources = resonance_content::MotionSources::new();
        for key in actions {
            let action = self.actions.get(key)?;
            if action.motions.is_empty() {
                continue;
            }
            let used = slots.and_then(|slots| slots.get(key));
            for (name, motion) in &action.motions {
                let original = used
                    .map(|_| resonance_content::battle_motion::slot(name))
                    .transpose()?;
                if let (Some(slots), Some(id)) = (used, original)
                    && !slots.contains(&id)
                {
                    continue;
                }
                let slot = next_motion_slot(model.motions.keys().next_back().copied(), empty)?;
                let prepared =
                    decode_motion(self.files, &mut sources, &rig, &model.skeleton, motion)
                        .with_context(|| {
                            format!("action {key} motion {name} file {}", motion.file)
                        })?;
                if let Some(original) = original {
                    bank.overrides
                        .entry(key.clone())
                        .or_default()
                        .insert(original, slot);
                    model.weapon_motion_slots.insert(slot, original);
                } else {
                    bank.slots
                        .entry(key.clone())
                        .or_default()
                        .insert(name.clone(), slot);
                }
                bank.motions.insert(slot, Arc::clone(&prepared));
                model.motions.insert(slot, prepared);
            }
        }
        Ok(())
    }

    fn local_motion(
        &self,
        model: &engine::ModelDefinition,
        owner: &source::Key,
        name: &str,
    ) -> Result<u16> {
        self.authored_motions
            .get(&model.resource)
            .and_then(|bank| bank.slots.get(owner)?.get(name))
            .copied()
            .with_context(|| format!("action {owner} has no bound motion {name}"))
    }
}

fn decode_motion(
    files: &resonance_content::prepared::Files,
    sources: &mut resonance_content::MotionSources,
    rig: &Arc<resonance_content::Geometry>,
    skeleton: &resonance_content::animation::Skeleton,
    motion: &source::Motion,
) -> Result<Arc<resonance_content::animation::Motion>> {
    let mut decode = |name: &str| {
        let file = files.resolve(name)?.motion()?;
        resonance_content::animation::Bank::capture(sources, &file, &files.read(name)?)?
            .named(file.clip.as_deref())
    };
    let mut prepared = decode(&motion.file)?.bind_shared(rig, &motion.joints)?;
    if let Some(reference) = &motion.reference {
        let base = decode(&reference.file)
            .with_context(|| format!("reference motion {}", reference.file))?
            .bind(&rig.bone_names, &Default::default())?;
        prepared = Arc::new(
            prepared
                .resolve_reference(skeleton, &base, reference.frame)
                .with_context(|| format!("reference motion {}", reference.file))?,
        );
    }
    prepared.validate(skeleton)?;
    Ok(prepared)
}

use super::normal::Audio;
#[cfg(test)]
use super::normal::feedback;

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
                .copied()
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
        let clip = |name: String| {
            self.local_motion(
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
        let binding = super::normal::Track {
            model,
            empty: &|_| false,
            manual_trails: true,
            voices,
        };
        for (at, event) in &track.events {
            binding.push(
                self,
                &mut events,
                (*at, event),
                Self::hit,
                |resources, line| {
                    let (key, role) = match line {
                        Audio::Effect(key) => (key, sound::Role::Effect),
                        Audio::Voice(key) => (key, sound::Role::ActionVoice),
                    };
                    resources.named_sound(key, role).map(Some)
                },
                |resources| {
                    Ok(match event {
                        Event::Projectile {
                            member,
                            hit,
                            feedback,
                        } => engine::AttackEvent::projectile(resources.projectile(
                            member,
                            hit.as_ref(),
                            feedback.as_ref(),
                        )?),
                        Event::Effect(key) => engine::AttackEvent::ActionEffect {
                            appearance: resources.named_effect(key)?,
                            origin: engine::AttackOrigin::ActorRoot,
                        },
                        _ => anyhow::bail!("local actions do not support emit_projectile"),
                    })
                },
            )?;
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
        let pose = |pose: &ActionPose<String>| -> Result<_> {
            let model = model.context("action pose has no owner model")?;
            let pose = pose
                .clone()
                .try_map(|name| self.local_motion(model, key, &name))?;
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
