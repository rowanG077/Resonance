//! Optional scene resources. None of these participate in battle admission or gameplay.
mod player;
pub use player::Player;
#[cfg(test)]
mod tests;

use super::{model::ModelSource, voice::Resolver};
use resonance_battle::{
    ActionKey, Activity, ActorId, BattleFrame, CastPhase, Cue, EffectAppearance, EffectFollow,
    Element, MotionBinding, RescueKind, Sound, TechniqueId, VoicePriority, VoiceTiming,
};
use resonance_content::battle_effect::Tints;
use std::{borrow::Cow, collections::BTreeMap, sync::Arc};
use symphonia_constants::{BattleCue, CommonEffect};

#[derive(Default, Clone)]
pub struct Feedback {
    pub captions: Arc<resonance_content::battle_ui::Captions>,
    pub actors: Vec<ActorFeedback>,
    pub actions: BTreeMap<ActionKey, ActionFeedback>,
    pub common: Option<resonance_battle::ResourceId>,
    pub tints: Option<Arc<Tints>>,
    pub hammer: Option<EffectAppearance>,
    pub item_sound: Option<Sound>,
    pub entry_voice: Option<(ActorId, Sound)>,
    pub target_changed: Option<Sound>,
    pub result_advancement_sound: Option<Sound>,
    pub acquisition_sound: Option<Sound>,
    pub contact_audio: Option<super::contact_audio::ContactAudio>,
    pub self_cure_notice: Option<String>,
    pub rescue_names: [String; 5],
    pub defeat_sound: Option<Sound>,
}

#[derive(Clone)]
pub struct ActionFeedback {
    pub catalogue: TechniqueId,
    pub flash: Option<[u8; 3]>,
    pub ring: Option<EffectAppearance>,
    pub cast: Option<Box<CastingFeedback>>,
}

impl ActionFeedback {
    pub fn new(catalogue: TechniqueId) -> Self {
        Self {
            catalogue,
            flash: None,
            ring: None,
            cast: None,
        }
    }
}

#[derive(Clone)]
pub struct CastingFeedback {
    pub element: Option<Element>,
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
    pub notice: Option<Cue>,
}

impl CastingFeedback {
    pub fn resolve(
        &self,
        frame: &BattleFrame,
        event: &Cue,
        healing_target_lost: Option<Sound>,
    ) -> Option<CastCues> {
        let Cue::Casting {
            actor,
            source,
            phase,
            action,
        } = *event
        else {
            return None;
        };
        let owner = &frame.actors[actor];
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
            let mut request = appearance.centered(actor, owner);
            if phase == CastPhase::Chanting {
                request.origin = owner.position;
                request.follow = Some(EffectFollow::Actor(actor));
            }
            if phase != CastPhase::Stored {
                request.tint = self.tint;
                request.element = owner.spell_element(self.element);
            }
            if phase == CastPhase::SceneOpening {
                Cue::InitializedEffect(request)
            } else {
                Cue::Effect(request)
            }
        });
        let timing = match phase {
            CastPhase::FallbackIncantation { .. } | CastPhase::HealingTargetLost { .. } => {
                VoiceTiming::IfIdle
            }
            _ => VoiceTiming::Immediate,
        };
        Some(CastCues {
            effect,
            notice: (announce && !self.deferred_notice).then(|| Cue::Notice {
                actor,
                action,
                duration: self.notice_duration(),
            }),
            sound: sound.map(|sound| Cue::sound(actor, sound, owner.audio_position(), 1)),
            voice: voice.map(|sound| {
                owner.voice(actor, sound, VoicePriority::Action, source, false, timing)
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

// Group the one-line roles by speaker eligibility. Binding only eligible slots
// keeps silent and transformed profiles independent of unused voice assets.
macro_rules! reactions {
    (defeat [$($ko:ident),*] contact [$($hit:ident),*] party [$($party:ident),*] untransformed [$($normal:ident),*]) => {
        #[derive(Default, Clone)]
        pub struct ActorFeedback {
            pub hurt: [Option<Sound>; 2],
            pub alternate_enemy_defeated: Option<[Sound; 2]>,
            $(pub $ko: Option<Sound>,)*
            $(pub $hit: Option<Sound>,)*
            $(pub $party: Option<Sound>,)*
            $(pub $normal: Option<Sound>,)*
            pub stunned: Option<Sound>,
            pub rescue_motion: Option<MotionBinding>,
            pub rescue_expression: Option<[u8; 4]>,
            pub ally_defeated: [Option<Sound>; 2],
            pub mourners: Vec<ActorId>,
            pub breakfall: Option<BreakfallFeedback>,
            pub item_use_offset: [f32; 3],
            pub acquisition_motion: Option<MotionBinding>,
            pub acquisition_voice: Option<Sound>,
            pub overlimit: Option<OverLimitFeedback>,
            pub overlimit_voice: Option<Sound>,
            pub backstep: Option<Sound>,
            pub knockdown: Option<Sound>,
        }

        impl ActorFeedback {
            pub fn from_voices(
                voices: &Resolver<'_>,
                source: &ModelSource,
                sound: &mut dyn FnMut(Sound) -> anyhow::Result<Option<Sound>>,
            ) -> anyhow::Result<Self> {
                let mut actor = Self::default();
                let mut line = |key| voices.line(key, &mut *sound);
                let lines = voices.available_voices(source)?;
                let normal = !voices.transformed(source);
                if let Some(v) = lines {
                    actor.hurt = [line(v.hurt[0].as_ref())?, line(v.hurt[1].as_ref())?];
                    $(actor.$ko = line(v.$ko.as_ref())?;)*
                    if let Some([a, b]) = &v.alternate_enemy_defeated {
                        actor.alternate_enemy_defeated = line(Some(a))?
                            .zip(line(Some(b))?).map(|(a, b)| [a, b]);
                    }
                    $(actor.$hit = line(v.$hit.as_ref())?;)*
                    if normal {
                        actor.stunned = line(v.stunned.as_ref())?;
                    }
                }
                if let ModelSource::Party(character) = source {
                    let profile = voices.party_table().member(character)?;
                    actor.item_use_offset = profile.item_use_offset;
                    if let Some(v) = lines {
                        actor.acquisition_voice = line(v.acquisition.as_ref())?;
                        actor.overlimit_voice = line(profile.overlimit_voice.as_ref())?;
                        $(actor.$party = line(v.$party.as_ref())?;)*
                        if normal {
                            $(actor.$normal = line(v.$normal.as_ref())?;)*
                        }
                    }
                    actor.backstep = sound(Sound::from(BattleCue::Backstep))?;
                    actor.knockdown = sound(Sound::from(BattleCue::Knockdown))?;
                }
                Ok(actor)
            }
        }
    };
}

reactions! {
    defeat [defeat, alternate_defeat, enemy_defeated]
    contact [critical, guard, arte_guard_break,
        fifth_hit, half_hp, attack_nullified, weakness_exploited, interrupted_cast,
        alternate_interrupted_cast]
    party [technique_command, aid_received, healing_target_lost, taunt, item_use, item_for_ally]
    untransformed [item_discovery, charge, charge_failed]
}

#[derive(Clone)]
pub struct OverLimitFeedback {
    pub bone: u8,
    pub scale: f32,
}

#[derive(Clone)]
pub struct BreakfallFeedback {
    pub voice: Option<Sound>,
    pub sound: Option<Sound>,
}

impl Feedback {
    pub(super) fn register(&mut self, action: ActionKey, arte: u16) -> &mut ActionFeedback {
        self.actions
            .entry(action)
            .or_insert_with(|| ActionFeedback::new(TechniqueId(arte)))
    }

    pub fn cast(&self, action: ActionKey) -> Option<&CastingFeedback> {
        self.actions.get(&action)?.cast.as_deref()
    }

    /// Resolve common artwork by bank and member. Active equipment can
    /// change contact elements, so admit every neutral and elemental program.
    pub(super) fn prepare(
        banks: &mut super::EffectBanks,
        common: resonance_battle::ResourceId,
        tints: Option<Arc<Tints>>,
    ) -> anyhow::Result<Self> {
        use CommonEffect::*;
        let mut members = Vec::new();
        members.extend(
            [
                ItemUse,
                Defeat,
                Breakfall,
                LethalRescue,
                Revival,
                HolySong,
                Poison,
                OverLimit,
                OverLimitAura,
                ResultAdvancement,
                Acquisition,
                TakeoffLanding,
                SkillReady,
                Counter,
            ]
            .map(CommonEffect::raw),
        );
        if let Some(tints) = &tints {
            members.extend(
                [
                    Impact,
                    CompactImpact,
                    Guard,
                    RepeatedGuard,
                    Critical,
                    GuardBreak,
                    OverLimitContact,
                ]
                .map(CommonEffect::raw),
            );
            members.extend(
                tints.elements.all()[..=Element::ALL.len()]
                    .iter()
                    .map(|tint| tint.contact_effect)
                    .filter(|&key| key != 0)
                    .map(u16::from),
            );
        }
        for member in members {
            banks.effect_member(common, member)?;
        }
        Ok(Self {
            common: Some(common),
            tints,
            ..Default::default()
        })
    }

    pub fn effect(&self, effect: CommonEffect) -> Option<EffectAppearance> {
        Some(self.common?.effect(effect.raw()))
    }

    pub fn recovery_tint(&self) -> Option<[u8; 3]> {
        let [r, g, b, _] = self.tints.as_ref()?.actors.recovery;
        Some([r, g, b])
    }

    pub fn notice(&self, cue: &Cue) -> Option<(ActorId, Cow<'_, str>)> {
        use resonance_battle::item::Stolen;
        let (actor, text) = match *cue {
            Cue::Stole { actor, ref loot } => {
                let prefix = &self.captions.stole;
                let currency = &self.captions.stolen_gald;
                let text = match loot {
                    Stolen::Item(name) => format!("{prefix} {name}"),
                    Stolen::Gald(amount) => format!("{prefix} {amount} {currency}"),
                    Stolen::ItemAndGald(name, amount) => {
                        format!("{prefix} {name} + {amount} {currency}")
                    }
                };
                return Some((actor, Cow::Owned(text)));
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
