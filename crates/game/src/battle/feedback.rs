//! Optional scene resources. None of these participate in battle admission or gameplay.
use resonance_battle::{
    ActionId, Activity, ActorId, BattleFrame, CastPhase, Cue, EffectAppearance, EffectFollow,
    EffectRequest, MotionBinding, RescueKind, Sound, TechniqueId, VoicePriority, VoiceTiming,
};
use std::{borrow::Cow, collections::BTreeMap};

#[derive(Default, Clone)]
pub struct Feedback {
    pub captions: std::sync::Arc<resonance_content::battle_ui::Captions>,
    pub actors: Vec<ActorFeedback>,
    pub casting: BTreeMap<resonance_battle::ActionKey, CastingFeedback>,
    /// Catalogue names for actions outside the party's learned-technique list.
    pub action_catalogues: BTreeMap<resonance_battle::ActionKey, TechniqueId>,
    pub unison_ready: Option<Sound>,
    pub overlimit_sound: Option<Sound>,
    pub hammer: Option<EffectAppearance>,
    pub takeoff: Option<EffectAppearance>,
    pub skill_ready: Option<EffectAppearance>,
    pub counter: Option<EffectAppearance>,
    pub entry_voice: Option<(ActorId, Sound)>,
    pub target_changed: Option<Sound>,
    pub result_advancement: Option<EffectAppearance>,
    pub result_advancement_sound: Option<Sound>,
    pub acquisition: Option<EffectAppearance>,
    pub acquisition_sound: Option<Sound>,
    pub items: Option<super::items::Feedback>,
    pub contact_art: Option<super::contact_feedback::ContactArt>,
    pub contact_audio: Option<super::contact_audio::ContactAudio>,
    pub admission_flashes: BTreeMap<resonance_battle::ActionKey, [u8; 3]>,
    pub admission_rings: BTreeMap<resonance_battle::ActionKey, EffectAppearance>,
    pub recovery_tint: Option<[u8; 3]>,
    pub self_cure_notice: Option<String>,
    pub rescue_names: [String; 5],
    pub rescues: Vec<RescueFeedback>,
    pub breakfalls: Vec<Option<BreakfallFeedback>>,
    pub death: Option<super::death::Feedback>,
    pub landing: Option<EffectAppearance>,
}

#[derive(Clone)]
pub struct CastingFeedback {
    pub catalogue: TechniqueId,
    pub deferred_notice: bool,
    pub chant_voice: Option<Sound>,
    pub self_chant_voice: Option<Sound>,
    pub fallback_voice: Option<Sound>,
    pub release_voice: Option<Sound>,
    pub start_sound: Option<Sound>,
    pub release_sound: Option<Sound>,
    pub chant_effect: EffectAppearance,
    pub charged_effect: EffectAppearance,
    pub stored_effect: EffectAppearance,
    pub release_effect: EffectAppearance,
    pub opening_effect: Option<EffectAppearance>,
    pub tint: resonance_content::battle_effect::EffectTint,
}

/// Speech joins the actor's channel at the event. Effects and sounds can wait
/// until the scene has processed the remaining gameplay events.
pub struct CastCues {
    pub voice: Option<Cue>,
    pub effect: Option<Cue>,
    pub sound: Option<Cue>,
    pub announce: bool,
}

impl CastingFeedback {
    pub fn resolve(
        &self,
        frame: &BattleFrame,
        actor: ActorId,
        source: Option<ActionId>,
        phase: CastPhase,
        healing_target_lost: Option<Sound>,
    ) -> Option<CastCues> {
        let owner = &frame.actors[actor.index()];
        let casting = matches!(owner.activity, Activity::Casting { .. });
        let mut appearance = None;
        let mut sound = None;
        let mut voice = None;
        match phase {
            CastPhase::Chanting => {
                if !casting && owner.activity != Activity::Recovering {
                    return None;
                }
                appearance = Some(self.chant_effect);
            }
            CastPhase::Charged => appearance = Some(self.charged_effect),
            CastPhase::Stored => appearance = Some(self.stored_effect),
            CastPhase::SceneOpening => appearance = Some(self.opening_effect?),
            CastPhase::Released => appearance = Some(self.release_effect),
            _ if !casting => return None,
            CastPhase::Started => sound = self.start_sound,
            CastPhase::Incantation => voice = self.chant_voice,
            CastPhase::SelfIncantation => voice = self.self_chant_voice,
            CastPhase::FallbackIncantation { .. } => voice = self.fallback_voice,
            CastPhase::HealingTargetLost { .. } => voice = healing_target_lost,
        }
        let announce = phase == CastPhase::SceneOpening
            || (phase == CastPhase::Released && self.opening_effect.is_none());
        if announce {
            sound = self.release_sound;
            voice = self.release_voice;
        }
        // The summon's entrance supplies its own release effect and sound.
        if phase == CastPhase::Released && frame.summon.and_then(|s| s.owner) == Some(actor) {
            appearance = None;
            sound = None;
        }
        let effect = appearance.map(|appearance| {
            let (origin, follow) = if phase == CastPhase::Chanting {
                (owner.position, EffectFollow::Actor(actor))
            } else {
                (owner.effect_origin(), EffectFollow::Center(actor))
            };
            let request = EffectRequest {
                owner: actor,
                target: actor,
                appearance,
                origin,
                heading: owner.heading,
                follow: Some(follow),
                scale: owner.effect_scale,
                tint: if phase == CastPhase::Stored {
                    Default::default()
                } else {
                    self.tint
                },
            };
            if phase == CastPhase::SceneOpening {
                Cue::InitializedEffect(request)
            } else {
                Cue::Effect(request)
            }
        });
        let position = owner.audio_position();
        Some(CastCues {
            effect,
            announce,
            sound: sound.map(|sound| Cue::Sound {
                actor,
                sound,
                position,
                priority: 1,
            }),
            voice: voice.map(|sound| Cue::Voice {
                actor,
                action: source,
                sound,
                position,
                priority: VoicePriority::Action,
                centered: false,
                timing: match phase {
                    CastPhase::FallbackIncantation { .. } | CastPhase::HealingTargetLost { .. } => {
                        VoiceTiming::IfIdle
                    }
                    _ => VoiceTiming::Immediate,
                },
            }),
        })
    }

    pub fn notice_duration(&self) -> u16 {
        const RESIDENT_SPELL_TICKS: u16 = 90;
        const STORED_SPELL_TICKS: u16 = 315;
        if self.opening_effect.is_some() {
            STORED_SPELL_TICKS
        } else {
            RESIDENT_SPELL_TICKS
        }
    }
}

#[derive(Default, Clone)]
pub struct ActorFeedback {
    pub acquisition_motion: Option<MotionBinding>,
    pub acquisition_voice: Option<Sound>,
    pub overlimit: Option<OverLimitFeedback>,
    pub overlimit_voice: Option<Sound>,
    pub technique_command: Option<Sound>,
    pub aid_received: Option<Sound>,
    pub healing_target_lost: Option<Sound>,
    pub taunt: Option<Sound>,
    pub charge: Option<Sound>,
    pub charge_failed: Option<Sound>,
    pub backstep: Option<Sound>,
    pub knockdown: Option<Sound>,
}

#[derive(Clone)]
pub struct OverLimitFeedback {
    pub appearance: EffectAppearance,
    pub bone: u8,
    pub scale: f32,
}

#[derive(Clone)]
pub struct BreakfallFeedback {
    pub effect: EffectAppearance,
    pub voice: Option<Sound>,
    pub sound: Option<Sound>,
}

#[derive(Clone)]
pub struct RescueFeedback {
    pub motion: Option<MotionBinding>,
    pub expression: Option<[u8; 4]>,
    pub appearance: EffectAppearance,
    pub sound: Option<Sound>,
}

impl Feedback {
    pub fn notice(&self, cue: &Cue) -> Option<(ActorId, Cow<'_, str>)> {
        use resonance_battle::{MartialNotice, item::Stolen};
        let (actor, text) = match *cue {
            Cue::MartialNotice { actor, ref kind } => {
                let labels = &self.captions;
                let title = match kind {
                    MartialNotice::TossHammer => &labels.toss_hammer,
                    MartialNotice::Stole(loot) => {
                        let prefix = &labels.stole;
                        let currency = &labels.stolen_gald;
                        let text = match loot {
                            Stolen::Item(name) => format!("{prefix} {name}"),
                            Stolen::Gald(amount) => format!("{prefix} {amount} {currency}"),
                            Stolen::ItemAndGald(name, amount) => {
                                format!("{prefix} {name} + {amount} {currency}")
                            }
                        };
                        return Some((actor, Cow::Owned(text)));
                    }
                };
                (actor, title.as_str())
            }
            Cue::SelfCured { actor } => (actor, self.self_cure_notice.as_deref()?),
            Cue::Rescued { actor, kind } => (
                actor,
                self.rescue_names[match kind {
                    RescueKind::AngelTear => 0,
                    RescueKind::Revive => 1,
                    RescueKind::Resurrect => 2,
                    RescueKind::Ring => 3,
                    RescueKind::Doll(_) => 4,
                }]
                .as_str(),
            ),
            _ => return None,
        };
        (!text.is_empty()).then_some((actor, Cow::Borrowed(text)))
    }
}
