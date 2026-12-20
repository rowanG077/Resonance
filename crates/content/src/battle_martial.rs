//! Party melee techniques with resolved gameplay timelines.
use crate::battle_action::Command as Op;
use crate::prelude::*;
use crate::{
    battle_action::{ActionHit, ActionPose, AttackOrigin},
    battle_normal::Event,
    battle_voice::Sound,
};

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
    mut preceding_contacts: u16,
) -> Result<()> {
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
            Event::Command(Op::Move { .. } | Op::Gravity(_)) if *at == 0 => {
                holds.first().map_or(0, |(_, blend)| u16::from(*blend))
            }
            Event::Pose(_) => pose_tick(*at, holds)?,
            Event::Command(Op::AnimationRate(_)) => animation_rate_tick(*at, holds)?,
            _ if *at == 0 => 0,
            _ => gameplay_tick(*at, 0, holds)?,
        };
    }
    Ok(())
}

#[symphonia_script::asset(sparse, symphonia_script::TryMap)]
#[serde(
    bound(deserialize = "E: Deserialize<'de>, V: Deserialize<'de>"),
    deny_unknown_fields
)]
pub struct Attack<E = Event, V = Sound> {
    #[required]
    pub duration: u16,
    pub chain_at: Option<u16>,
    /// The extra time before a less experienced user can chain the attack.
    pub chain_delay: Option<ChainDelay>,
    /// Skip the automatic ribbon on contact when the track owns its trails.
    pub manual_trails: bool,
    pub rearm_on_blend: bool,
    #[required]
    pub recovery: u16,
    #[serde(flatten)]
    pub callbacks: Callbacks,
    /// Explicit callback choreography shares the attack's source clock.
    pub presentation: Option<Vec<(u16, Presentation)>>,
    #[required]
    pub events: Vec<(u16, E)>,
    pub shots: Vec<Salvo>,
    pub hammer: Option<Hammer>,
    /// Only unconverted source clocks count blend holds against gameplay.
    pub blend_timing: bool,
    pub pose_sequence: Vec<PoseStep>,
    /// This pose waits for the floor at the end of the track. Gravity changes live in events.
    pub finish_pose: Option<ActionPose>,
    pub lucky_alternate: Option<LuckyAlternate>,
    pub steal: Option<Steal<E, V>>,
}

/// Party and enemy actions share the same contact and seal handlers.
#[symphonia_script::asset(sparse, Default)]
pub struct Callbacks {
    pub effect: Option<u16>,
    /// Resolve startup and melee contact effects from the selected stored skill.
    pub skill_effects: bool,
    pub landing: Option<Landing>,
    pub shockwaves: Vec<Shockwave>,
    pub contact_burst: Option<ContactBurst>,
    pub seal: Option<Seal>,
}

impl Callbacks {
    /// A secondary contact can supply its own feedback and reaction.
    pub fn hit_rules(&self) -> impl Iterator<Item = &ActionHit> {
        let landing = match self.landing.as_ref().map(|row| &row.kind) {
            Some(LandingKind::Chain { projectile, .. }) => projectile.as_ref(),
            _ => None,
        };
        let shots = match &self.seal {
            Some(Seal::Stat { pinion, .. }) => pinion.as_slice(),
            Some(Seal::Cyclone { projectiles, .. }) => projectiles,
            _ => &[],
        };
        landing
            .into_iter()
            .chain(shots.iter().map(|(_, shot)| shot))
            .map(|shot| &shot.hit)
            .chain(self.shockwaves.iter().map(|pulse| &pulse.hit))
            .chain(self.contact_burst.iter().map(|burst| &burst.hit))
    }

    pub(crate) fn sounds(&self) -> impl Iterator<Item = Sound> {
        self.hit_rules().filter_map(|hit| hit.sound.map(Sound::Cue))
    }

    /// A seal or burst is timed by its own callback. Shockwaves use the actor's clock.
    pub fn releases_mut(&mut self) -> impl Iterator<Item = &mut u16> {
        let bursts = self.contact_burst.iter_mut().map(|burst| &mut burst.at);
        bursts.chain(self.seal.iter_mut().flat_map(Seal::times_mut))
    }

    pub fn validate_duration(&self, end: u16) -> Result<()> {
        let check = |field, i, at| {
            (at <= end)
                .require_with(|| format!("{field}[{i}] at tick {at} exceeds final tick {end}"))
        };
        if let Some(burst) = &self.contact_burst {
            check("contact_burst", 0, burst.at)?;
        }
        if let Some(mut seal) = self.seal {
            for (i, &mut at) in seal.times_mut().enumerate() {
                check("seal", i, at)?;
            }
        }
        for (i, wave) in self.shockwaves.iter().enumerate() {
            check("shockwaves", i, wave.at)?;
        }
        Ok(())
    }

    pub(crate) fn validate(&self, path: &str) -> Result<()> {
        self.seal
            .is_none_or(|mut seal| seal.times_mut().is_sorted())
            .require_with(|| format!("{path}.seal follow-up precedes the first release"))
    }
}

/// Follow-ups on the same action clock as the martial attack's launches.
#[symphonia_script::asset(kind, strict, omit_none, Copy)]
pub enum Seal {
    Stat {
        at: u16,
        condition: crate::battle_conditions::Condition,
        percent: i16,
        duration: crate::battle_conditions::Duration,
        effect: u16,
        /// Absolute seals skip the luck comparison.
        chance: Option<SealChance>,
        pinion: Option<(u16, CallbackProjectile)>,
    },
    Drain {
        at: u16,
        vital: crate::battle_conditions::RecoveryKind,
        percent: u8,
        ex_bonus: u16,
    },
    RecoveryDown {
        at: u16,
        effects: [u16; 2],
        duration: crate::battle_conditions::Duration,
    },
    Cyclone {
        marker: u16,
        capture: CycloneCapture,
        projectiles: [(u16, CallbackProjectile); 2],
        effects: [u16; 2],
    },
}

#[symphonia_script::asset(Copy)]
pub struct SealChance {
    pub base_percent: u16,
    pub luck_divisor: u16,
}

impl Seal {
    fn times_mut(&mut self) -> impl Iterator<Item = &mut u16> {
        let (at, next) = match self {
            Self::Stat { at, pinion, .. } => (at, pinion.as_mut().map(|(next, _)| next)),
            Self::Cyclone {
                projectiles: [(at, _), (next, _)],
                ..
            } => (at, Some(next)),
            Self::RecoveryDown { at, .. } | Self::Drain { at, .. } => (at, None),
        };
        std::iter::once(at).chain(next)
    }
}

/// A resident projectile with the hit selected by its release.
#[symphonia_script::asset(strict, Copy)]
pub struct CallbackProjectile {
    pub member: u16,
    pub hit: ActionHit,
}

#[symphonia_script::asset(Copy)]
pub struct CycloneCapture {
    pub radius: f32,
    pub resisted_from: crate::battle_profile::Size,
}

#[symphonia_script::asset(
    sparse(image, costume_images, hold_ticks),
    snake_case,
    strict,
    PartialEq
)]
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
        image: u8,
        costume_images: BTreeMap<crate::costumes::Key, u8>,
        duration: u16,
        hold_ticks: u16,
    },
    EquipSkillWeapon,
    WeaponVisibility {
        slot: crate::battle_action::WeaponSlot,
        visible: bool,
    },
    RestoreWeapons,
}

impl crate::action::TechniqueTrack {
    /// Include the success branch even when the current actor never takes it.
    pub fn all_events(&self) -> impl Iterator<Item = &crate::action::TechniqueEvent> {
        self.events
            .iter()
            .chain(self.steal.iter().flat_map(|branch| &branch.success_events))
            .map(|(_, event)| event)
    }

    /// Named timeline cues and voices are already indexed by the resource graph.
    pub fn sounds(&self) -> impl Iterator<Item = Sound> + '_ {
        let mut cues = Vec::new();
        if let Some(bonus) = self.steal.as_ref().and_then(|steal| steal.bonus.as_ref()) {
            cues.extend(bonus.hit.sound);
        }
        if let Some(LandingKind::Dive { sound, .. }) =
            self.callbacks.landing.map(|landing| landing.kind)
        {
            cues.push(sound);
        }
        for salvo in &self.shots {
            cues.extend(salvo.projectile.hit.sound);
            if let Fire::Rebound(burst) = salvo.fire {
                cues.extend(burst.projectile.hit.sound);
            }
        }
        if let Some(hammer) = &self.hammer {
            cues.push(hammer.impact_sound);
            cues.extend(hammer.fallback.hit.sound);
            cues.extend(
                hammer
                    .variants
                    .iter()
                    .filter_map(|variant| variant.projectile.hit.sound),
            );
            if let HammerPattern::Ring { opening_hit, .. } = &hammer.pattern {
                cues.extend(opening_hit.sound);
            }
        }
        self.all_events()
            .flat_map(|event| event.feedback_sounds())
            .chain(self.callbacks.sounds())
            .chain(cues.into_iter().map(Sound::Cue))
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

#[symphonia_script::asset(symphonia_script::TryMap)]
#[serde(bound = "M: crate::battle_motion::Label")]
pub struct PoseStep<M = u16> {
    pub start: PoseStart,
    pub pose: ActionPose<M>,
}

#[symphonia_script::asset(snake_case, Copy)]
pub enum PoseStart {
    At(u16),
    AfterPrevious,
}

#[symphonia_script::asset(Copy, PartialEq, Eq)]
pub struct ProjectileFeedback {
    pub effect: u16,
    pub sound: u16,
    pub on_guard: bool,
}

/// A stationary box released at an elapsed tick, relative to the attacker's facing.
#[symphonia_script::asset(strict)]
pub struct Shockwave {
    pub at: u16,
    pub offset: [f32; 3],
    pub size: f32,
    pub lifetime: u32,
    pub hit: crate::battle_action::ActionHit,
}

#[symphonia_script::asset]
pub struct ChainDelay {
    pub minimum_proficiency: u8,
    pub ticks: u16,
}

/// A projectile released at the first connected hit. The impact effect
/// is independent of the projectile's own birth effect.
#[symphonia_script::asset(strict, omit_none)]
pub struct ContactBurst {
    pub at: u16,
    pub hit: crate::battle_action::ActionHit,
    pub effect: Option<u16>,
    pub projectile: BurstProjectile,
}

#[symphonia_script::asset(snake_case, Copy)]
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
#[symphonia_script::asset(Copy)]
pub struct Landing {
    pub pose: ActionPose,
    pub settle: u16,
    pub kind: LandingKind,
}

#[symphonia_script::asset(snake_case, strict, omit_none, Copy)]
pub enum LandingKind {
    /// Finish all strikes before waiting for the ground.
    AfterStrikes,
    /// Use the airborne track instead of the main track when already in the air.
    Dive { sound: u16, airborne: u8 },
    /// The landing opens the chain window and can release a projectile.
    Chain {
        effect: u16,
        projectile: Option<CallbackProjectile>,
    },
}

/// Aimed throws retain the attacker's heading at release.
#[symphonia_script::asset(sparse(origin, offset, heading), strict, Copy)]
pub struct Launch {
    pub at: u16,
    pub origin: AttackOrigin,
    pub offset: [f32; 3],
    pub heading: f32,
}

/// Bind the hit once per projectile, even when it fires many times.
#[symphonia_script::asset(strict)]
pub struct Salvo {
    pub projectile: CallbackProjectile,
    pub fire: Fire,
    pub launches: Vec<Launch>,
}

#[symphonia_script::asset(snake_case, strict, Copy)]
pub enum Fire {
    Volley,
    Rebound(ShotBurst),
    Burst {
        effect: u8,
    },
    Scatter {
        position_range: std::num::NonZeroU16,
        position_step: f32,
    },
    Opening {
        lifetime: u32,
    },
    Sweep {
        forward: f32,
        ground: bool,
    },
}

impl Salvo {
    pub(crate) fn validate(&self, path: &str, index: usize) -> Result<()> {
        let path = || format!("{path}.shots[{index}].launches");
        (!self.launches.is_empty() && self.launches.is_sorted_by_key(|row| row.at))
            .require_with(|| format!("{} needs ordered release times", path()))?;
        if matches!(self.fire, Fire::Opening { .. } | Fire::Sweep { .. })
            && let Some(i) = self.launches.iter().position(|row| {
                row.origin != AttackOrigin::ActorRoot || row.offset != [0.; 3] || row.heading != 0.
            })
        {
            anyhow::bail!("{}[{i}] cannot aim an opening or sweep", path());
        }
        Ok(())
    }
}

#[symphonia_script::asset(strict, Copy)]
pub struct ShotBurst {
    pub projectile: CallbackProjectile,
    pub effect: u8,
}

/// Roll once before elemental substitution. On success, play the alternate track.
#[symphonia_script::asset(strict, Copy)]
pub struct LuckyAlternate {
    pub minimum_uses: u16,
    /// Divide the user's luck by this value to get the success percentage.
    pub luck_divisor: std::num::NonZeroU16,
    pub alternate: u8,
}

/// Repeated hammer contacts share one template. Each pattern owns its motion.
#[symphonia_script::asset(sparse(variants), strict)]
pub struct Hammer {
    pub times: Vec<u16>,
    pub pattern: HammerPattern,
    pub member: u16,
    pub fallback: HammerShot,
    /// Try in order for each projectile, stopping at the first successful roll.
    pub variants: Vec<ProjectileVariant>,
    pub impact_effect: u16,
    pub impact_sound: u16,
}

#[symphonia_script::asset(strict)]
pub struct HammerShot {
    pub birth_effect: u8,
    pub hit: crate::battle_action::ActionHit,
}

#[symphonia_script::asset(strict, symphonia_script::TryMap)]
pub struct ProjectileVariant<P = HammerShot> {
    pub when: ProjectileCondition,
    pub projectile: P,
}

#[symphonia_script::asset(kind, strict, Copy)]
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

#[symphonia_script::asset(kind, strict)]
pub enum HammerPattern {
    Volley {
        offset: [f32; 3],
        forward: f32,
        jitter: f32,
    },
    Ring {
        count: u8,
        jitter_range: std::num::NonZeroU16,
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
#[symphonia_script::asset(sparse(gald), omit_none, symphonia_script::TryMap)]
#[serde(bound(deserialize = "E: Deserialize<'de>, V: Deserialize<'de>"))]
pub struct Steal<E = Event, V = Sound> {
    pub success_voice: Option<V>,
    pub failure_voice: Option<V>,
    pub gald: bool,
    pub attempt_at: u16,
    /// Subtract luck divided by this value from the roll against the monster's steal chance.
    pub luck_divisor: std::num::NonZeroU16,
    pub success_duration: u16,
    pub success_events: Vec<(u16, E)>,
    /// Omit to skip both the bonus roll and its projectiles.
    pub bonus: Option<StealBonus>,
}

#[symphonia_script::asset]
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

#[symphonia_script::asset(Copy)]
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
        use serde_json::json;
        crate::check::unreadable::<super::LandingKind>(&json!({
            "dive":{"sound":7,"airborne":1,"elemental":[2,3]}
        }));
        crate::check::unreadable::<super::LuckyAlternate>(&json!({
            "minimum_uses":200,"luck_divisor":8,"alternate":2,"ice":1
        }));
    }

    #[test]
    fn landing_ring_selects_its_own_callback_hit() -> anyhow::Result<()> {
        use super::{Attack, LandingKind};
        let track: Attack = serde_json::from_value(serde_json::json!({
            "duration":12,"recovery":3,"events":[],
            "landing":{"pose":{"clip":"landing"},"settle":3,
                "kind":{"chain":{"effect":16,"projectile":{"member":7,
                    "hit":{"kind":"slash","power":"normal","sound":8}}}}}
        }))?;
        let LandingKind::Chain {
            projectile: Some(shot),
            ..
        } = track.callbacks.landing.unwrap().kind
        else {
            panic!("missing landing ring")
        };
        crate::observe!("landing projectile";
            shot.member => 7;
            shot.hit.sound => Some(8);
        );
        for invalid in [
            serde_json::json!({"member":7}),
            serde_json::json!({"member":7,"hit":3}),
        ] {
            crate::check::unreadable::<super::CallbackProjectile>(&invalid);
        }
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
    fn technique_audio_discovers_native_feedback_on_both_steal_outcomes() -> anyhow::Result<()> {
        use super::*;
        use serde_json::json;
        let hit = |sound| json!({"kind":"slash","power":"normal","sound":sound});
        let mut attack: crate::action::TechniqueTrack = serde_json::from_value(json!({
            "duration":10,"recovery":0,
            "events":[[0,{"voice":"audio/sounds/call"}],
                [0,{"weighted_voice":{"sounds":[null,"audio/sounds/chance"],"first_chance":25}}],
                [1,{"projectile":{"member":0,"hit":hit(2),"feedback":{"effect":0,"sound":3,"on_guard":false}}}]],
            "shots":[{"projectile":{"member":1,"hit":hit(4)},"launches":[{"at":0}],
                "fire":{"rebound":{"projectile":{"member":2,"hit":hit(5)},"effect":2}}}],
            "hammer":{"member":7,"times":[1,2],
                "pattern":{"kind":"volley","offset":[0,0,0],"forward":1,"jitter":1},
                "fallback":{"birth_effect":15,"hit":hit(6)},
                "variants":[
                    {"when":{"kind":"luck","minimum_uses":200,"luck_divisor":8},
                        "projectile":{"birth_effect":17,"hit":hit(8)}},
                    {"when":{"kind":"element","minimum_uses":200,"element":"ice","one_in":4},
                        "projectile":{"birth_effect":16,"hit":hit(7)}}],
                "impact_effect":0,"impact_sound":9},
            "steal":{"attempt_at":0,"luck_divisor":10,"success_duration":10,
                "success_voice":"audio/sounds/success","failure_voice":"audio/sounds/failure",
                "success_events":[[0,{"sound":{"cue":"audio/sounds/loot","priority":2}}],[0,{"voice":"audio/sounds/take"}],
                    [1,{"projectile":{"member":0,"hit":hit(20),"feedback":{"effect":0,"sound":0,"on_guard":false}}}]],
                "bonus":{"at":1,"member":7,"effect":14,"hit":hit(11),
                    "odds":{"minimum_uses":200,"base_percent":10,"luck_divisor":10,"max_count":3},
                    "offset":[0,0,0],"forward_speed":0,"velocity_jitter":[0,0,0]}},
            "shockwaves":[
                {"at":1,"hit":hit(12),"offset":[0,20,40],"lifetime":2,"size":90.0},
                {"at":3,"hit":hit(13),"offset":[0,20,80],"lifetime":1,"size":60.0}
            ],
            "contact_burst":{"at":1,"hit":hit(14),"projectile":{"cylinder":{"lifetime":2,"radius":100.0,"height":50.0}},"effect":108}
        }))?;
        let feedback: std::collections::BTreeSet<_> = attack.sounds().collect();
        let expected = (2..=9).chain(11..=14).chain([20]).map(Sound::Cue).collect();
        assert_eq!(feedback, expected);

        attack.steal.as_mut().unwrap().bonus = None;
        assert!(!attack.sounds().any(|sound| sound == Sound::Cue(11)));
        attack.hammer.as_mut().unwrap().pattern = HammerPattern::Ring {
            count: 10,
            jitter_range: 50.try_into()?,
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
            crate::check::unreadable::<TechniqueEvent>(&event);
        }
        let theft = json!({"duration":10,"recovery":0,"events":[],"steal":{
            "attempt_at":0,"luck_divisor":10,"success_duration":10,
            "success_events":[],"failure_voice":{"stream":2}
        }});
        crate::check::unreadable::<TechniqueTrack>(&theft);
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
    use crate::{
        action,
        animation::{
            self,
            Interpolation::Step,
            Skeleton,
            fixture::{clip, keys},
        },
        library::tests::{Fixture, expect_failure},
        resources::{Key, Resource},
    };
    use serde_json::{Value, from_value, json};

    fn action_document() -> Value {
        json!({
            "motions": {"strike": {"file": "battle/artes/example/motion.glb", "joints": {}}},
            "execution": {
                "kind": "martial", "duration": 20, "chain_at": 16, "recovery": 4,
                "events": [[0, {"effect": "battle/effects/example#main"}], [6, {"move":{"forward": 2.0}}]],
                "pose_sequence": [{"start": {"at": 0}, "pose": {"clip": "strike"}}]
            }
        })
    }

    #[test]
    fn authored_actions_preserve_generic_timeline_and_resources() -> Result<()> {
        let fixture = Fixture::new();
        let document = action_document();
        crate::check::install! { fixture, "base";
            "battle/artes/example/action.jsonc" => value(&document);
            "battle/effects/example/effect.jsonc" => json {"programs":{"main":[]}};
        }
        let library = fixture.open(&[])?;
        let action = library.entry(&action::Key::new("battle/artes/example")?)?;
        assert_eq!(serde_json::to_value(action)?, document);
        for frame in [-1., f32::NAN, f32::INFINITY] {
            let mut invalid = action.clone();
            invalid.motions.get_mut("strike").unwrap().reference = Some(action::MotionReference {
                file: "battle/artes/example/reference.glb".into(),
                frame,
            });
            assert!(invalid.validate().is_err());
        }
        Ok(())
    }

    #[test]
    fn local_motion_actions_reject_model_slot_track_fields() -> Result<()> {
        let hit = json!({"kind": "slash", "power": {"percent": 100}});
        let recipes = [
            ("finish_pose", json!({"clip": "slot-110"})),
            (
                "lucky_alternate",
                json!({"minimum_uses": 200, "luck_divisor": 8, "alternate": 2}),
            ),
            (
                "steal",
                json!({
                    "attempt_at": 2, "luck_divisor": 4, "success_duration": 10,
                    "success_events": [[2, {"reaction_armor": 18}]]
                }),
            ),
            (
                "shockwaves",
                json!([{"at":4,"hit":hit,"offset":[0,20,40],"lifetime":2,"size":90.0}]),
            ),
            (
                "contact_burst",
                json!({"at":2,"hit":hit,"projectile":{"cylinder":{"lifetime":2,"radius":100.0,"height":50.0}},"effect":108}),
            ),
            (
                "shots",
                json!([{"projectile":{"member":1,"hit":hit},"fire":"volley","launches":[{"at":4}]}]),
            ),
        ];
        for (field, value) in recipes {
            let mut native = json!({"duration":20,"recovery":4,"events":[]});
            native[field] = value.clone();
            let _: Attack = from_value(native)?;
            let mut document = action_document();
            document["execution"][field] = value;
            let error = from_value::<action::Definition>(document).unwrap_err();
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
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/ghost-wolf");
        let fixture = Fixture::new();
        let reference_path = "_packed/lloyd.glb";
        let idle = "battle/party/lloyd/default/motions#idle";
        crate::check::install! { fixture, "base";
            "characters/lloyd/character.jsonc" => json {"name":"Lloyd"};
            "characters/lloyd/learning.jsonc" => json {};
            "audio/sounds/speech/btlstr/line-0094/sound.jsonc" => json {
                "kind":"voice", "source":{"silence":{"frames":1,"sample_rate":22050,"channels":1}}
            };
            "audio/sounds/effects/btl/effect-058/sound.jsonc" => json {"kind":"effect","file":"fixture.flac"};
            "battle/party/lloyd.collection.jsonc" => json {(idle): {"source":reference_path, "clip":"Reference"}};
            "battle/unison.jsonc" => json {
                "host":{"placement":[[-1,0,0],[1,0,0],[0,0,-1],[0,0,1]], "minimum_distance":1,
                    "short_weapon_penalty":0,"restore_height":0,"windup_rate":1,"windup_color":[255,255,255],
                    "entry_recovery":30,"combination_recovery":20,
                    "prelude":{"duration":76,"first_x":0,"spacing":1,"camera_eye":[0,0,1],"camera_target":[0,0,0],"color":[255,255,255]}},
                "members":{}, "combinations":[]
            };
        }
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
        let mut sprites = json!({});
        for (x, image) in imported_artwork.iter().enumerate() {
            sprites[*image] = json!({"source":sheet, "region":[x,0,1,1]});
            assert!(!root.join(crate::media::loose_path(image, "ktx2")?).exists());
        }
        fixture.base("sprites.collection.jsonc", sprites);
        fixture.write(
            &format!("base/{sheet}"),
            &resonance_formats::ktx2::encode_rgba8(8, 1, &[255; 32])?,
        );
        let translation = [10., 20., 30.];
        let scale = [2., 3., 4.];
        let reference = clip(
            30.,
            [animation::NodeTrack {
                translation: Some(keys(Step, [0.], [translation])),
                scale: Some(keys(Step, [0.], [scale])),
                ..animation::NodeTrack::new(Default::default())
            }],
        );
        let mut bank = animation::BankWriter::default();
        bank.push("Reference", &reference, &Skeleton::single("mo6-hips"))?;
        fixture.write(&format!("base/{reference_path}"), &bank.finish()?.remove(0));
        let library = fixture.open_packages(&[root])?;
        let key = Key::<crate::arte::document::Entry>::new("battle/artes/ghost-wolf")?;
        let technique = library.entry(&key)?;
        let learning =
            library.entry::<crate::characters::Learning>(&Key::new("characters/lloyd")?)?;
        let unison = library.document::<crate::battle_rules::Unison>("battle/unison.jsonc")?;
        crate::observe!("Ghost Wolf";
            technique.text.as_ref().unwrap().name => "Ghost Wolf";
            learning[&key] => 260000;
            unison.ingredient(&key).unwrap().0 => &key;
        );
        let mut snapshot = library.snapshot();
        let captured = action::capture(&mut snapshot, &technique.action)?;
        let action = library.entry(&technique.action)?;
        let action::Execution::Martial(attack) = &action.execution else {
            anyhow::bail!("Ghost Wolf is not a martial action")
        };
        for (name, motion) in &action.motions {
            let bytes = snapshot.read(&motion.file, crate::preparation::ASSET_LIMIT)?;
            let glb = gltf::Gltf::from_slice(&bytes)?;
            // Distributable clips contain only curves, no hierarchy, rest transforms,
            // model artwork or external payloads.
            crate::observe!(name;
                glb.skins().len() => 0;
                glb.meshes().len() => 0;
                glb.images().len() => 0;
                glb.materials().len() => 0;
                glb.textures().len() => 0;
                glb.nodes().all(|node| node.children().len() == 0
                    && node.transform().matrix() == animation::Transform::default().matrix());
                glb.buffers().all(|buffer| matches!(buffer.source(), gltf::buffer::Source::Bin));
            );
            let joints = glb
                .nodes()
                .map(|n| n.name().unwrap().to_owned())
                .collect::<Vec<_>>();
            let motion = animation::NamedMotion::decode(&bytes)?;
            let bound = motion.bind(&joints, &Default::default())?;
            assert!(!bound.tracks.is_empty());
            let reference = action.motions[name]
                .reference
                .as_ref()
                .context("missing explicit reference")?;
            assert_eq!(reference.file, idle);
            let selected = snapshot.resolve(&reference.file)?.motion()?;
            assert_eq!(selected.clip.as_deref(), Some("Reference"));
            assert!(snapshot.contains_key(&reference.file));
            let skeleton = Skeleton::roots(&joints);
            let pose = animation::Bank::parse(
                &snapshot.read(&reference.file, crate::preparation::ASSET_LIMIT)?,
            )?
            .named(selected.clip.as_deref())?
            .bind(&joints, &Default::default())?;
            let restored = bound.resolve_reference(&skeleton, &pose, reference.frame)?;
            let hips = joints
                .iter()
                .position(|name| name == "mo6-hips")
                .context("authored hips missing")?;
            for frame in [0., bound.duration_frames] {
                let delta = skeleton.sample_trs(&bound, frame)?[hips];
                let actual = skeleton.sample_trs(&restored, frame)?[hips];
                for (restored, offset, base) in [
                    (actual.translation, delta.translation, translation),
                    (actual.scale, delta.scale, scale),
                ] {
                    for axis in 0..3 {
                        assert!(
                            (restored[axis] - offset[axis] - base[axis]).abs() < 0.0001,
                            "{name} frame {frame}, axis {axis}"
                        );
                    }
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
        std::fs::remove_file(fixture.path(&format!("base/{reference_path}")))?;
        expect_failure(
            action::capture(&mut library.snapshot(), &technique.action),
            &[reference_path],
        );
        for (_, effect) in library.catalogue::<action::Effect>()?.iter() {
            for template in &effect.0.actors {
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
