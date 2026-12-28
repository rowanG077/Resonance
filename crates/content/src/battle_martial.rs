//! Party melee techniques with resolved gameplay timelines.
use crate::{
    battle_action::{ActionHit, ActionPose},
    battle_normal::Event,
    battle_voice::Sound,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A pose waits for the full duration of every earlier blend.
pub fn pose_tick(at: u16, holds: &[(u16, u8)]) -> Result<u16> {
    let hold: u32 = holds
        .iter()
        .filter(|(start, _)| *start < at)
        .map(|(_, blend)| u32::from(*blend))
        .sum();
    (u32::from(at) + hold)
        .try_into()
        .context("martial timeline exceeds limit")
}

/// A native speed change follows its sample. The model applies rate requests
/// before stepping, so schedule the change on the following update.
pub fn animation_rate_tick(at: u16, holds: &[(u16, u8)]) -> Result<u16> {
    pose_tick(at, holds)?
        .checked_add(1)
        .context("martial animation rate exceeds timeline limit")
}

/// Resolve a gameplay event after earlier melee completions and animation blends.
/// Pose blend ages are authored times, before any holds have been applied.
pub fn gameplay_tick(
    raw_at: u16,
    preceding_contacts: u16,
    pose_blends: &[(u16, u8)],
) -> Result<u16> {
    let mut at = u32::from(raw_at) + u32::from(preceding_contacts);
    let mut pose_delay = 0;
    for &(start, blend) in pose_blends {
        if start == 0 {
            at += u32::from(blend);
        } else if u32::from(start) + pose_delay < at {
            at += u32::from(blend.saturating_sub(1));
        }
        pose_delay += u32::from(blend);
    }
    at.try_into()
        .context("martial gameplay timeline exceeds limit")
}

/// Imported and editable techniques differ in how they name cues and voices.
pub type TrackEvent<S, V> = Event<ActionHit, u16, S, V>;

/// Import converts fixed tracks immediately. For clip-relative tracks this
/// same conversion runs once when the acting model's clips are available.
pub fn elapse_events<S, V>(
    events: &mut [(u16, TrackEvent<S, V>)],
    holds: &[(u16, u8)],
) -> Result<()> {
    let mut preceding_contacts = 0;
    for (at, event) in events {
        *at = match event {
            Event::Contact(_) => {
                let elapsed = gameplay_tick(*at, preceding_contacts, holds)?;
                preceding_contacts = preceding_contacts
                    .checked_add(1)
                    .context("too many martial contacts")?;
                elapsed
            }
            Event::Projectile { .. } | Event::EmitProjectile { .. } => {
                gameplay_tick(*at, preceding_contacts, holds)?
            }
            Event::Forward(_) | Event::Vertical(_) | Event::Gravity(_) if *at == 0 => {
                holds.first().map_or(0, |(_, blend)| u16::from(*blend))
            }
            Event::Pose(_) => pose_tick(*at, holds)?,
            Event::AnimationRate(_) => animation_rate_tick(*at, holds)?,
            _ if *at == 0 => 0,
            _ => gameplay_tick(*at, 0, holds)?,
        };
    }
    Ok(())
}

#[derive(
    Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema, symphonia_script::TryMap,
)]
#[serde(
    bound(deserialize = "E: Deserialize<'de>, V: Deserialize<'de>"),
    deny_unknown_fields
)]
pub struct Attack<E = Event, V = Sound> {
    pub duration: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain_at: Option<u16>,
    /// The extra time before a less experienced user can chain the attack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain_delay: Option<ChainDelay>,
    /// Skip the automatic ribbon on contact when the track owns its trails.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub manual_trails: bool,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub rearm_on_blend: bool,
    pub recovery: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<u16>,
    /// Resolve startup and melee contact effects from the selected stored skill.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub skill_effects: bool,
    /// Explicit callback choreography shares the attack's source clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation: Option<Vec<(u16, Presentation)>>,
    pub events: Vec<(u16, E)>,
    #[asset_schema(as = "BTreeMap<u8, crate::battle_action::ActionHit>")]
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "read_slots"
    )]
    pub callback_hits: BTreeMap<u8, crate::battle_action::ActionHit>,
    /// Elapsed releases of projectiles constructed by the action callback.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub launches: Vec<Launch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shots: Option<Shots>,
    /// Only unconverted source clocks count blend holds against gameplay.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub blend_timing: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pose_sequence: Vec<PoseStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// This pose waits for the floor at the end of the track. Gravity changes live in events.
    pub finish_pose: Option<ActionPose>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landing: Option<Landing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lucky_alternate: Option<LuckyAlternate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hammer: Option<Hammer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steal: Option<Steal<E, V>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shockwaves: Vec<Shockwave>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_burst: Option<ContactBurst>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seal: Option<Seal>,
}

/// Follow-ups on the same action clock as the martial attack's launches.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Seal {
    Stat {
        condition: crate::battle_conditions::Condition,
        percent: i16,
        duration: crate::battle_conditions::Duration,
        effect: u16,
        /// Absolute seals skip the luck comparison.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chance: Option<SealChance>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pinion: Option<CallbackProjectile>,
    },
    Drain {
        vital: crate::battle_conditions::RecoveryKind,
        percent: u8,
        ex_bonus: u16,
    },
    RecoveryDown {
        effects: [u16; 2],
        duration: crate::battle_conditions::Duration,
    },
    Cyclone {
        marker: u16,
        capture: CycloneCapture,
        projectiles: [CallbackProjectile; 2],
        effects: [u16; 2],
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct SealChance {
    pub base_percent: u16,
    pub luck_divisor: u16,
}

/// A resident projectile and its hit slot in the track's `callback_hits`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct CallbackProjectile {
    pub member: u16,
    pub hit: u8,
}

impl CallbackProjectile {
    pub fn hit_rule(self, hits: &BTreeMap<u8, ActionHit>) -> Result<&ActionHit> {
        hits.get(&self.hit).with_context(|| {
            format!(
                "missing callback hit {} for projectile {}",
                self.hit, self.member
            )
        })
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct CycloneCapture {
    pub radius: f32,
    pub resisted_from: crate::battle_profile::Size,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Presentation {
    /// A localized callback caption replaces the usual opening arte notice.
    Notice {
        text: String,
        duration: u16,
    },
    SkillEffect {
        member: u16,
        #[serde(default)]
        bone: Option<String>,
    },
    StageTint {
        color: [u8; 3],
        duration: u16,
    },
    Camera {
        bounds: crate::battle_scene::CameraBounds,
        duration: u16,
    },
    Cutin {
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        image: u8,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        costume_images: BTreeMap<crate::costumes::Key, u8>,
        duration: u16,
        #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
        hold_ticks: u16,
    },
    EquipSkillWeapon,
    WeaponVisibility {
        slot: crate::battle_action::WeaponSlot,
        visible: bool,
    },
    RestoreWeapons,
}

impl Attack {
    pub fn sounds(&self) -> impl Iterator<Item = Sound> + '_ {
        self.sounds_with(Event::sounds, |voice| Some(*voice))
    }
}

impl crate::action::TechniqueTrack {
    /// Named timeline cues and voices are already indexed by the resource graph.
    pub fn sounds(&self) -> impl Iterator<Item = Sound> + '_ {
        self.sounds_with(Event::feedback_sounds, |_| None)
    }
}

impl<E, V> Attack<E, V> {
    fn sounds_with<'a, I: Iterator<Item = Sound> + 'a>(
        &'a self,
        event_sounds: impl Fn(&'a E) -> I + 'a,
        voice: impl Fn(&V) -> Option<Sound>,
    ) -> impl Iterator<Item = Sound> + 'a {
        let mut extra = Vec::new();
        let hits = self
            .callback_hits
            .values()
            .chain(self.shockwaves.iter().map(|pulse| &pulse.hit))
            .chain(self.contact_burst.iter().map(|burst| &burst.hit));
        extra.extend(hits.filter_map(|hit| hit.sound).map(Sound::Cue));
        if let Some(LandingKind::Dive { sound, .. }) = self.landing.map(|landing| landing.kind) {
            extra.push(Sound::Cue(sound));
        }
        if let Some(hammer) = &self.hammer {
            extra.push(Sound::Cue(hammer.impact_sound));
            extra.extend(hammer.fallback.hit.sound.map(Sound::Cue));
            extra.extend(
                hammer
                    .variants
                    .iter()
                    .filter_map(|variant| variant.projectile.hit.sound)
                    .map(Sound::Cue),
            );
            if let HammerPattern::Ring { opening_hit, .. } = &hammer.pattern {
                extra.extend(opening_hit.sound.map(Sound::Cue));
            }
        }
        if let Some(steal) = &self.steal {
            extra.extend(steal.success_voice.as_ref().and_then(&voice));
            extra.extend(steal.failure_voice.as_ref().and_then(voice));
            extra.extend(
                steal
                    .success_events
                    .iter()
                    .flat_map(|(_, event)| event_sounds(event)),
            );
            if let Some(bonus) = &steal.bonus {
                extra.extend(bonus.hit.sound.map(Sound::Cue));
            }
        }
        self.events
            .iter()
            .flat_map(move |(_, event)| event_sounds(event))
            .chain(extra)
    }
}

// Internally tagged actions buffer JSON keys as strings before reading the track.
pub(crate) fn read_slots<'de, D, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<BTreeMap<u8, T>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    BTreeMap::<String, T>::deserialize(deserializer)?
        .into_iter()
        .map(|(slot, hit)| {
            slot.parse()
                .map(|slot| (slot, hit))
                .map_err(serde::de::Error::custom)
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(bound = "M: crate::battle_motion::Label")]
pub struct PoseStep<M = u16> {
    pub start: PoseStart,
    pub pose: ActionPose<M>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum PoseStart {
    At(u16),
    AfterPrevious,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
pub struct ProjectileFeedback {
    pub effect: u16,
    pub sound: u16,
    pub on_guard: bool,
}

/// A stationary box released at an elapsed tick, relative to the attacker's facing.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Shockwave {
    pub at: u16,
    pub offset: [f32; 3],
    pub size: f32,
    pub lifetime: u32,
    pub hit: crate::battle_action::ActionHit,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ChainDelay {
    pub minimum_proficiency: u8,
    pub ticks: u16,
}

/// A projectile released at the first connected hit. The impact effect
/// is independent of the projectile's own birth effect.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ContactBurst {
    pub hit: crate::battle_action::ActionHit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<u16>,
    pub projectile: BurstProjectile,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum BurstProjectile {
    Cylinder {
        lifetime: u32,
        radius: f32,
        height: f32,
    },
    Resident {
        member: u16,
        birth: u8,
    },
}

/// A separate pose played on reaching the floor, before idle recovery.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Landing {
    pub pose: ActionPose,
    pub settle: u16,
    pub kind: LandingKind,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum LandingKind {
    /// Finish all strikes before waiting for the ground.
    AfterStrikes,
    /// Use the airborne track instead of the main track when already in the air.
    Dive { sound: u16, airborne: u8 },
    /// The landing opens the chain window and can release a projectile.
    Chain {
        effect: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        projectile: Option<CallbackProjectile>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Launch {
    pub at: u16,
    /// Local placement for volleys and secondary rain shots.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub offset: [f32; 3],
    /// Heading adjustment for volleys and secondary rain shots.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub heading: f32,
    /// Select a timed volley burst or a scattered rain shot.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub secondary: bool,
}

pub(crate) fn validate_launches(
    path: &str,
    launches: &[Launch],
    shots: Option<Shots>,
    hammer: Option<&HammerPattern>,
    seal: Option<Seal>,
    contact_burst: bool,
) -> Result<()> {
    // Seals and contact bursts share the first release. Only volleys,
    // sweeps and rain consume a variable number of release times.
    let fixed = match seal {
        Some(
            Seal::Stat {
                pinion: Some(_), ..
            }
            | Seal::Cyclone { .. },
        ) => 2,
        Some(_) => 1,
        None => usize::from(contact_burst),
    };
    ensure!(
        hammer.is_none() || shots.is_none(),
        "{path}: hammer cannot share launches with shots"
    );
    if shots.is_some() || matches!(hammer, Some(HammerPattern::Volley { .. })) {
        ensure!(
            launches.len() >= fixed.max(1),
            "{path}.launches needs at least {} release times",
            fixed.max(1)
        );
    } else {
        let count = if hammer.is_some() { 2 } else { fixed };
        ensure!(
            launches.len() == count,
            "{path}.launches expected {count} release times, got {}",
            launches.len()
        );
    }
    let secondary = match shots {
        Some(Shots::Volley { burst, .. }) => burst.is_some_and(|burst| !burst.rebound),
        Some(Shots::Rain { .. }) => true,
        Some(Shots::Sweep { .. }) | None => false,
    };
    for (index, launch) in launches.iter().enumerate() {
        ensure!(
            index == 0 || launches[index - 1].at <= launch.at,
            "{path}.launches[{index}] precedes the previous launch"
        );
        ensure!(
            !launch.secondary || secondary,
            "{path}.launches[{index}].secondary requires rain or a non-rebound volley burst"
        );
        if !launch.secondary && !matches!(shots, Some(Shots::Volley { .. })) {
            ensure!(
                launch.offset == [0.; 3],
                "{path}.launches[{index}].offset requires a volley or a secondary rain shot"
            );
            ensure!(
                launch.heading == 0.,
                "{path}.launches[{index}].heading requires a volley or a secondary rain shot"
            );
        }
    }
    Ok(())
}

/// Resident projectiles for a timed launch track. Hit zero belongs to the
/// primary shot and hit one to its burst or the scattered rain.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shots {
    Volley {
        member: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        burst: Option<ShotBurst>,
    },
    Sweep {
        member: u16,
        forward: f32,
        ground: bool,
    },
    Rain {
        opening: u16,
        opening_lifetime: u32,
        member: u16,
        position_range: u16,
        position_step: f32,
    },
}

/// A blockable burst released on a secondary launch or on each rebound.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ShotBurst {
    pub member: u16,
    pub effect: u8,
    pub rebound: bool,
}

/// Roll once before elemental substitution. On success, play the alternate track.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct LuckyAlternate {
    pub minimum_uses: u16,
    /// Divide the user's luck by this value to get the success percentage.
    pub luck_divisor: std::num::NonZeroU16,
    pub alternate: u8,
}

/// Repeated hammer contacts share one template. Each pattern owns its motion.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Hammer {
    pub pattern: HammerPattern,
    pub member: u16,
    pub fallback: HammerShot,
    /// Try in order for each projectile, stopping at the first successful roll.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<ProjectileVariant>,
    pub impact_effect: u16,
    pub impact_sound: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct HammerShot {
    pub birth_effect: u8,
    pub hit: crate::battle_action::ActionHit,
}

#[derive(
    Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema, symphonia_script::TryMap,
)]
#[serde(deny_unknown_fields)]
pub struct ProjectileVariant<P = HammerShot> {
    pub when: ProjectileCondition,
    pub projectile: P,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProjectileCondition {
    Luck {
        minimum_uses: u16,
        luck_divisor: std::num::NonZeroU16,
    },
    Element {
        minimum_uses: u16,
        element: crate::menu_data::Element,
        one_in: std::num::NonZeroU16,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum HammerPattern {
    Volley {
        offset: [f32; 3],
        forward: f32,
        jitter: f32,
    },
    Ring {
        count: u8,
        jitter_range: u16,
        offset: [f32; 3],
        step: f32,
        radians: f32,
        speed: f32,
        speed_jitter: f32,
        lift: f32,
        lift_jitter: f32,
        opening_member: u16,
        opening_hit: crate::battle_action::ActionHit,
    },
}

/// Item Thief changes only its remaining track after a successful transaction.
#[derive(
    Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema, symphonia_script::TryMap,
)]
#[serde(bound(deserialize = "E: Deserialize<'de>, V: Deserialize<'de>"))]
pub struct Steal<E = Event, V = Sound> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success_voice: Option<V>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_voice: Option<V>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gald: bool,
    pub attempt_at: u16,
    /// Subtract luck divided by this value from the roll against the monster's steal chance.
    pub luck_divisor: std::num::NonZeroU16,
    pub success_duration: u16,
    pub success_events: Vec<(u16, E)>,
    /// Omit to skip both the bonus roll and its projectiles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bonus: Option<StealBonus>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct StealBonus {
    pub at: u16,
    pub odds: StealBonusOdds,
    pub member: u16,
    pub effect: u8,
    pub hit: crate::battle_action::ActionHit,
    pub offset: [f32; 3],
    pub forward_speed: f32,
    pub velocity_jitter: [f32; 3],
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct StealBonusOdds {
    pub minimum_uses: u16,
    pub base_percent: u8,
    pub luck_divisor: std::num::NonZeroU16,
    /// A successful roll releases one through this many projectiles.
    pub max_count: std::num::NonZeroU8,
}

#[cfg(test)]
mod tests {
    use super::gameplay_tick;

    #[test]
    fn static_elemental_selectors_are_rejected() {
        use serde_json::{from_value, json};
        assert!(
            from_value::<super::LandingKind>(json!({
                "dive":{"sound":7,"airborne":1,"elemental":[2,3]}
            }))
            .is_err()
        );
        assert!(
            from_value::<super::LuckyAlternate>(json!({
                "minimum_uses":200,"luck_divisor":8,"alternate":2,"ice":1
            }))
            .is_err()
        );
    }

    #[test]
    fn landing_ring_selects_its_own_callback_hit() -> anyhow::Result<()> {
        use super::{Attack, LandingKind};
        let mut track: Attack = serde_json::from_value(serde_json::json!({
            "duration":12,"recovery":3,"events":[],
            "callback_hits":{"1":{"kind":"slash","power":"normal","sound":4},
                             "3":{"kind":"slash","power":"normal","sound":8}},
            "landing":{"pose":{"clip":"landing"},"settle":3,
                "kind":{"chain":{"effect":16,"projectile":{"member":7,"hit":3}}}}
        }))?;
        let LandingKind::Chain {
            projectile: Some(shot),
            ..
        } = track.landing.unwrap().kind
        else {
            panic!("missing landing ring")
        };
        assert_eq!(shot.member, 7);
        assert_eq!(shot.hit_rule(&track.callback_hits)?.sound, Some(8));
        track.callback_hits.remove(&3);
        assert!(shot.hit_rule(&track.callback_hits).is_err());
        Ok(())
    }

    #[test]
    fn dive_requires_only_its_airborne_track() -> anyhow::Result<()> {
        use crate::{
            action::{Definition, Execution},
            resources::Resource,
        };
        let mut action: Definition = serde_json::from_value(serde_json::json!({"execution":{
            "kind":"technique",
            "track":{"duration":12, "recovery":3, "events":[],
                "landing":{"pose":{"clip":"landing"}, "settle":3,
                    "kind":{"dive":{"sound":7,"airborne":5}}}},
            "alternates":{"5":{"duration":8,"recovery":3,"events":[]}}
        }}))?;
        action.validate()?;
        let Execution::Technique { alternates, .. } = &mut action.execution else {
            unreachable!()
        };
        alternates.clear();
        let error = action.validate().unwrap_err().to_string();
        assert!(
            error.contains("missing airborne dive alternate 5"),
            "{error}"
        );
        Ok(())
    }

    #[test]
    fn audio_discovery_includes_contacts_and_alternate_action_branches() -> anyhow::Result<()> {
        use super::*;
        use serde_json::json;
        let hit = |sound| json!({"kind":"slash","power":"normal","sound":sound});
        let mut attack: Attack = serde_json::from_value(json!({
            "duration":10,"recovery":0,
            "events":[[0,{"voice":{"cue":1}}],
                [0,{"weighted_voice":{"sounds":[null,{"stream":17}],"first_chance":25}}],
                [1,{"projectile":{"member":0,"hit":hit(2),"feedback":{"effect":0,"sound":3,"on_guard":false}}}]],
            "callback_hits":{"0":hit(4),"1":hit(5)},
            "hammer":{"member":7,
                "pattern":{"kind":"volley","offset":[0,0,0],"forward":1,"jitter":1},
                "fallback":{"birth_effect":15,"hit":hit(6)},
                "variants":[
                    {"when":{"kind":"luck","minimum_uses":200,"luck_divisor":8},
                        "projectile":{"birth_effect":17,"hit":hit(8)}},
                    {"when":{"kind":"element","minimum_uses":200,"element":"ice","one_in":4},
                        "projectile":{"birth_effect":16,"hit":hit(7)}}],
                "impact_effect":0,"impact_sound":9},
            "steal":{"attempt_at":0,"luck_divisor":10,"success_duration":10,
                "success_voice":{"stream":18},"failure_voice":{"stream":19},
                "success_events":[[0,{"sound":{"cue":10,"priority":2}}],[0,{"voice":{"stream":15}}],
                    [1,{"projectile":{"member":0,"hit":hit(20),"feedback":{"effect":0,"sound":0,"on_guard":false}}}]],
                "bonus":{"at":1,"member":7,"effect":14,"hit":hit(11),
                    "odds":{"minimum_uses":200,"base_percent":10,"luck_divisor":10,"max_count":3},
                    "offset":[0,0,0],"forward_speed":0,"velocity_jitter":[0,0,0]}},
            "shockwaves":[
                {"at":1,"hit":hit(12),"offset":[0,20,40],"lifetime":2,"size":90.0},
                {"at":3,"hit":hit(13),"offset":[0,20,80],"lifetime":1,"size":60.0}
            ],
            "contact_burst":{"hit":hit(14),"projectile":{"cylinder":{"lifetime":2,"radius":100.0,"height":50.0}},"effect":108}
        }))?;
        let observed: std::collections::BTreeSet<_> = attack.sounds().collect();
        let expected = (1..=14)
            .map(Sound::Cue)
            .chain([Sound::Cue(20)])
            .chain([15, 17, 18, 19].map(Sound::Stream))
            .collect();
        assert_eq!(observed, expected);

        fn named<T>(_: T) -> Result<crate::sound::Key> {
            crate::sound::Key::new("audio/sounds/example")
        }
        let technique: crate::action::TechniqueTrack = attack.clone().try_map(
            |event| event.try_map(Ok, Ok, named, named, Ok, Ok, Ok),
            named,
        )?;
        let feedback: std::collections::BTreeSet<_> = technique.sounds().collect();
        let expected = (2..=9).chain(11..=14).chain([20]).map(Sound::Cue).collect();
        assert_eq!(feedback, expected);

        attack.steal.as_mut().unwrap().bonus = None;
        assert!(!attack.sounds().any(|sound| sound == Sound::Cue(11)));
        attack.hammer.as_mut().unwrap().pattern = HammerPattern::Ring {
            count: 10,
            jitter_range: 50,
            offset: [0.; 3],
            step: 0.,
            radians: 0.,
            speed: 0.,
            speed_jitter: 0.,
            lift: 0.,
            lift_jitter: 0.,
            opening_member: 13,
            opening_hit: serde_json::from_value(hit(16))?,
        };
        let observed: std::collections::BTreeSet<_> = attack.sounds().collect();
        assert!(observed.contains(&Sound::Cue(16)));
        Ok(())
    }

    #[test]
    fn authored_techniques_reject_native_timeline_audio() {
        use crate::action::{TechniqueEvent, TechniqueTrack};
        use serde_json::json;

        for event in [
            json!({"sound":{"cue":7,"priority":1}}),
            json!({"voice":{"stream":5}}),
            json!({"weighted_voice":{"sounds":[null,{"cue":3}],"first_chance":25}}),
            json!({"voice_choice":{"options":[{"stream":4}]}}),
        ] {
            assert!(serde_json::from_value::<TechniqueEvent>(event).is_err());
        }
        let theft = json!({"duration":10,"recovery":0,"events":[],"steal":{
            "attempt_at":0,"luck_divisor":10,"success_duration":10,
            "success_events":[],"failure_voice":{"stream":2}
        }});
        assert!(serde_json::from_value::<TechniqueTrack>(theft).is_err());
    }

    #[test]
    fn gameplay_waits_for_crossed_blends_but_not_simultaneous_admissions() {
        let poses = [(0, 4), (14, 4), (28, 2), (48, 4), (60, 3)];
        assert_eq!(gameplay_tick(0, 0, &poses).unwrap(), 4);
        assert_eq!(gameplay_tick(48, 3, &poses).unwrap(), 62);
        assert_eq!(gameplay_tick(25, 0, &[(0, 4), (25, 4)]).unwrap(), 29);
        assert_eq!(gameplay_tick(29, 3, &[(0, 4)]).unwrap(), 36);
        // Commands run before a newly selected pose starts its blend.
        let poses = [(0, 2), (11, 4), (27, 4), (42, 2)];
        assert_eq!(gameplay_tick(28, 0, &poses).unwrap(), 33);
        assert_eq!(gameplay_tick(29, 0, &poses).unwrap(), 37);
    }
}

#[cfg(test)]
mod authored_tests {
    use super::*;

    fn action_document() -> serde_json::Value {
        serde_json::json!({
            "motions": {"strike": {"file": "battle/artes/example/motion.glb", "joints": {}}},
            "execution": {
                "kind": "martial", "duration": 20, "chain_at": 16, "recovery": 4,
                "events": [[0, {"effect": "battle/effects/example#main"}], [6, {"forward": 2.0}]],
                "pose_sequence": [{"start": {"at": 0}, "pose": {"clip": "strike"}}]
            }
        })
    }

    #[test]
    fn authored_actions_preserve_generic_timeline_and_resources() -> Result<()> {
        let root = tempfile::tempdir()?;
        let document = action_document();
        for (path, value) in [
            (
                crate::library::DESCRIPTOR,
                serde_json::json!({
                "version":crate::library::VERSION,"game":crate::library::GAME}),
            ),
            ("battle/artes/example/action.jsonc", document.clone()),
            (
                "battle/effects/example/effect.jsonc",
                serde_json::json!({"programs":{"main":[]}}),
            ),
        ] {
            let path = root.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::write(path, serde_json::to_vec(&value)?)?;
        }
        let library = crate::library::Library::open(root.path(), &[])?;
        let action = library
            .catalogue::<crate::action::Definition>()?
            .get(&crate::action::Key::new("battle/artes/example")?)?;
        assert_eq!(serde_json::to_value(action)?, document);
        for frame in [-1., f32::NAN, f32::INFINITY] {
            let mut invalid = action.clone();
            invalid.motions.get_mut("strike").unwrap().reference =
                Some(crate::action::MotionReference {
                    file: "battle/artes/example/reference.glb".into(),
                    frame,
                });
            assert!(crate::resources::Resource::validate(&invalid).is_err());
        }
        Ok(())
    }

    #[test]
    fn local_motion_actions_reject_model_slot_track_fields() -> Result<()> {
        let hit = serde_json::json!({"kind": "slash", "power": {"percent": 100}});
        let recipes = [
            ("finish_pose", serde_json::json!({"clip": "slot-110"})),
            (
                "lucky_alternate",
                serde_json::json!({"minimum_uses": 200, "luck_divisor": 8, "alternate": 2}),
            ),
            (
                "steal",
                serde_json::json!({
                    "attempt_at": 2, "luck_divisor": 4, "success_duration": 10,
                    "success_events": [[2, {"reaction_armor": 18}]]
                }),
            ),
            (
                "shockwaves",
                serde_json::json!([{"at":4,"hit":hit,"offset":[0,20,40],"lifetime":2,"size":90.0}]),
            ),
            (
                "contact_burst",
                serde_json::json!({"hit":hit,"projectile":{"cylinder":{"lifetime":2,"radius":100.0,"height":50.0}},"effect":108}),
            ),
            ("callback_hits", serde_json::json!({"0": hit})),
        ];
        for (field, value) in recipes {
            let mut native = serde_json::json!({"duration":20,"recovery":4,"events":[]});
            native[field] = value.clone();
            let _: Attack = serde_json::from_value(native)?;
            let mut document = action_document();
            document["execution"][field] = value;
            let error = serde_json::from_value::<crate::action::Definition>(document).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains(&format!("unknown field `{field}`")),
                "unexpected rejection for {field}: {error}"
            );
        }
        Ok(())
    }

    #[test]
    fn ghost_wolf_assets_are_editable_with_imported_artwork() -> Result<()> {
        use crate::{
            action,
            library::{DESCRIPTOR, Descriptor, Library},
            resources::Key,
        };
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/ghost-wolf");
        let base = tempfile::tempdir()?;
        let publish = |path: &str, value: serde_json::Value| -> Result<()> {
            let path = base.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap())?;
            Ok(std::fs::write(path, serde_json::to_vec(&value)?)?)
        };
        publish(
            DESCRIPTOR,
            serde_json::to_value(Descriptor {
                version: crate::library::VERSION,
                game: crate::library::GAME.into(),
            })?,
        )?;
        publish(
            "characters/lloyd/character.jsonc",
            serde_json::json!({"name":"Lloyd"}),
        )?;
        publish("characters/lloyd/learning.jsonc", serde_json::json!({}))?;
        publish(
            "audio/sounds/speech/btlstr/line-0094/sound.jsonc",
            serde_json::json!({
                "kind":"voice", "source":{"silence":{"frames":1,"sample_rate":22050,"channels":1}}
            }),
        )?;
        publish(
            "audio/sounds/effects/btl/effect-058/sound.jsonc",
            serde_json::json!({"kind":"effect","file":"fixture.flac"}),
        )?;
        publish(
            "battle/unison.jsonc",
            serde_json::json!({
                "host":{"placement":[[0,0,0],[0,0,0],[0,0,0],[0,0,0]], "minimum_distance":1,
                    "short_weapon_penalty":0,"restore_height":0,"windup_rate":1,"windup_color":[255,255,255],
                    "entry_recovery":30,"combination_recovery":20,
                    "prelude":{"duration":76,"first_x":0,"spacing":1,"camera_eye":[0,0,1],"camera_target":[0,0,0],"color":[255,255,255]}},
                "members":{}, "combinations":[]
            }),
        )?;
        let imported_artwork = [
            "battle/arenas/tethealla-base-2/effects/sprites#ray",
            "battle/effects/common/sprites#opaque",
            "battle/effects/common/sprites#streak",
            "battle/effects/techniques/sprites#glint",
            "battle/effects/techniques/sprites#halo",
            "battle/effects/techniques/sprites#spiral",
            "battle/effects/techniques/sprites#vapor",
            "battle/effects/techniques/sprites#wisp",
        ];
        // Change the sheet layout completely. Each named page occupies one pixel.
        let sheet = "_packed/test.ktx2";
        let mut sprites = serde_json::json!({});
        for (x, image) in imported_artwork.iter().enumerate() {
            sprites[*image] = serde_json::json!({"source":sheet, "region":[x,0,1,1]});
            assert!(!root.join(crate::media::loose_path(image, "ktx2")?).exists());
        }
        publish("sprites.collection.jsonc", sprites)?;
        std::fs::create_dir_all(base.path().join("_packed"))?;
        std::fs::write(
            base.path().join(sheet),
            resonance_asset_writer::ktx2::encode_rgba8(8, 1, &[255; 32])?,
        )?;
        let reference_path = "_packed/lloyd.glb";
        publish(
            "battle/party/lloyd.collection.jsonc",
            serde_json::json!({
                "battle/party/lloyd/default/motions#idle": {
                    "source": reference_path, "clip": "Reference"
                }
            }),
        )?;
        let path = base.path().join(reference_path);
        std::fs::create_dir_all(path.parent().unwrap())?;
        let mut node = crate::animation::NodeTrack::new(Default::default());
        node.translation = Some(crate::animation::Channel {
            interpolation: crate::animation::Interpolation::Step,
            times: vec![0.],
            values: vec![[10., 20., 30.]],
        });
        node.scale = Some(crate::animation::Channel {
            interpolation: crate::animation::Interpolation::Step,
            times: vec![0.],
            values: vec![[2., 3., 4.]],
        });
        let reference = crate::animation::Motion {
            duration_frames: 30.,
            tracks: vec![crate::animation::Track {
                bone: 0,
                nodes: vec![node.into()],
            }],
        };
        let mut bank = crate::animation::BankWriter::default();
        bank.push(
            "Reference",
            &reference,
            &crate::animation::Skeleton::single("mo6-hips"),
        )?;
        std::fs::write(path, bank.finish()?.remove(0))?;
        let library = Library::open_paths(base.path(), std::slice::from_ref(&root))?;
        let key = Key::new("battle/artes/ghost-wolf")?;
        let technique = library
            .catalogue::<crate::arte::document::Entry>()?
            .get(&key)?;
        assert_eq!(technique.text["name"], "Ghost Wolf");
        assert_eq!(
            library
                .catalogue::<crate::characters::Learning>()?
                .get(&Key::new("characters/lloyd")?)?[&key],
            260000
        );
        let unison = library.document::<crate::battle_rules::Unison>("battle/unison.jsonc")?;
        assert_eq!(unison.ingredient(&key).unwrap().0, &key);
        let mut snapshot = library.snapshot();
        let captured = action::capture(&mut snapshot, &technique.action, &|| false)?;
        let action = captured.definition;
        let action::Execution::Martial(attack) = &action.execution else {
            anyhow::bail!("Ghost Wolf is not a martial action")
        };
        for (name, motion) in &action.motions {
            let bytes = snapshot.read(&motion.file, crate::preparation::ASSET_LIMIT)?;
            let glb = gltf::Gltf::from_slice(&bytes)?;
            assert!(
                glb.skins().len() == 0
                    && glb.meshes().len() == 0
                    && glb.images().len() == 0
                    && glb.materials().len() == 0
                    && glb.textures().len() == 0,
                "the distributable motion must not bundle game models or artwork"
            );
            assert!(
                glb.nodes().all(|node| node.children().len() == 0
                    && node.transform().matrix()
                        == crate::animation::Transform::default().matrix()),
                "the distributable motion must not bundle native hierarchy or rest transforms"
            );
            assert!(
                glb.buffers()
                    .all(|buffer| matches!(buffer.source(), gltf::buffer::Source::Bin)),
                "the distributable motion must not reference external payloads"
            );
            let motion = crate::animation::NamedMotion::decode(&bytes)?;
            let bound = motion.bind(&motion.joints, &Default::default())?;
            assert!(!bound.tracks.is_empty());
            let reference = action.motions[name]
                .reference
                .as_ref()
                .context("missing explicit reference")?;
            assert_eq!(reference.file, "battle/party/lloyd/default/motions#idle");
            let selected = snapshot.resolve(&reference.file)?.motion()?;
            assert_eq!(selected.clip.as_deref(), Some("Reference"));
            assert!(snapshot.contains_key(&reference.file));
            let skeleton = crate::animation::Skeleton {
                bones: motion
                    .joints
                    .iter()
                    .map(|name| crate::animation::Skeleton::single(name).bones.remove(0))
                    .collect(),
            };
            let pose = crate::animation::Bank::parse(
                &snapshot.read(&reference.file, crate::preparation::ASSET_LIMIT)?,
            )?
            .named(selected.clip.as_deref())?
            .bind(&motion.joints, &Default::default())?;
            let restored = bound.resolve_reference(&skeleton, &pose, reference.frame)?;
            let hips = motion
                .joints
                .iter()
                .position(|name| name == "mo6-hips")
                .context("authored hips missing")?;
            for frame in [0., bound.duration_frames] {
                let delta = skeleton.sample(&bound, frame)?.local[hips];
                let actual = skeleton.sample(&restored, frame)?.local[hips];
                for axis in 0..3 {
                    assert!(
                        (actual.translation[axis]
                            - delta.translation[axis]
                            - [10., 20., 30.][axis])
                            .abs()
                            < 0.0001
                    );
                    assert!(
                        (actual.scale[axis] - delta.scale[axis] - [2., 3., 4.][axis]).abs()
                            < 0.0001
                    );
                }
            }
            let (at, pose) = attack
                .events
                .iter()
                .find_map(|(at, event)| match event {
                    action::Event::Pose(pose) if pose.clip == *name => Some((*at, pose)),
                    _ => None,
                })
                .context("authored motion is not played by the action")?;
            assert!(!pose.repeat && pose.rate > 0.);
            let end = pose.end.unwrap_or(bound.duration_frames);
            assert!(end <= bound.duration_frames);
            let playback_updates = (end - pose.start) / pose.rate;
            let available_updates = f32::from(attack.duration - at - u16::from(pose.blend));
            assert!(
                (playback_updates - available_updates).abs() < 1.001,
                "the authored performance and its gameplay timeline must finish together"
            );
        }
        let pages = captured
            .effects
            .values()
            .filter_map(|bank| bank.art.as_ref())
            .flat_map(|art| art.textures.values().flatten())
            .flat_map(|texture| &texture.images)
            .map(|image| {
                assert!(snapshot.contains_key(&image.path));
                image.region.unwrap()
            })
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(pages.len(), imported_artwork.len());
        std::fs::remove_file(base.path().join(reference_path))?;
        let error = action::capture(&mut library.snapshot(), &technique.action, &|| false)
            .err()
            .context("missing reference must fail capture")?;
        assert!(format!("{error:#}").contains(reference_path));
        for (_, effect) in library.catalogue::<action::Effect>()?.iter() {
            for template in &effect.0.templates {
                template.particle()?.validate()?;
            }
        }
        assert!(
            captured
                .effects
                .values()
                .map(|bank| bank.programs.len())
                .sum::<usize>()
                >= 3
        );
        Ok(())
    }
}

#[cfg(test)]
#[path = "battle_martial/document/tests.rs"]
mod native_codec_tests;
