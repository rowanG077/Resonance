//! Party melee techniques with resolved gameplay timelines.
use crate::{battle_action::ActionPose, battle_normal::Event};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use symphonia_constants::MartialActionId;

/// Every common action is cooked independently of the characters using it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Catalogue {
    pub members: BTreeMap<u16, Member>,
    pub bindings: BTreeMap<u16, BTreeMap<u8, Binding>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Member {
    pub variants: BTreeMap<u8, crate::battle_scene::SceneAction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unsupported_reason: Option<String>,
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
pub struct Binding {
    pub member: u16,
    pub variant: u8,
}

impl Binding {
    pub fn enemy(member: u16) -> Self {
        Self {
            member,
            variant: u8::from(matches!(
                MartialActionId::try_from(member),
                Ok(MartialActionId::DemonFang
                    | MartialActionId::DoubleDemonFang
                    | MartialActionId::FierceDemonFang)
            )),
        }
    }
}

impl Catalogue {
    pub fn validate_bindings(&self) -> Result<()> {
        for rows in self.bindings.values() {
            for binding in rows.values() {
                let member = self
                    .members
                    .get(&binding.member)
                    .context("missing native martial member")?;
                if member.unsupported_reason.is_none() {
                    anyhow::ensure!(
                        member.variants.contains_key(&binding.variant),
                        "missing native martial variant {}",
                        binding.variant
                    );
                }
            }
        }
        Ok(())
    }

    pub fn attack(&self, catalogue: u16, character: u8) -> Result<&Attack> {
        let binding = self
            .bindings
            .get(&catalogue)
            .and_then(|characters| characters.get(&character))
            .with_context(|| {
                format!("missing martial binding {catalogue} for character {character}")
            })?;
        self.variant(*binding)
    }

    pub fn variant(&self, binding: Binding) -> Result<&Attack> {
        let member = self
            .members
            .get(&binding.member)
            .with_context(|| format!("missing common action {}", binding.member))?;
        if let Some(reason) = &member.unsupported_reason {
            bail!("common action {} is not prepared: {reason}", binding.member);
        }
        member
            .variants
            .get(&binding.variant)
            .with_context(|| {
                format!(
                    "missing common action {} variant {}",
                    binding.member, binding.variant
                )
            })?
            .prepared()
    }
}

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

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(bound(deserialize = "E: Deserialize<'de>"), deny_unknown_fields)]
pub struct Attack<E = Event> {
    pub duration: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain_at: Option<u16>,
    /// The extra time before a less experienced user can chain the attack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain_delay: Option<ChainDelay>,
    /// Skip the automatic ribbon on contact when the track owns its trails.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub manual_trails: bool,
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
        deserialize_with = "read_callback_hits"
    )]
    pub callback_hits: BTreeMap<u8, crate::battle_action::ActionHit>,
    /// Elapsed releases of projectiles constructed by the action callback.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub launches: Vec<Launch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shots: Option<Shots>,
    /// Model-dependent pose completion is resolved once during action preparation.
    /// These actions retain authored event, duration, and chaining timestamps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pose_sequence: Option<Vec<PoseStep>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// This pose waits for the floor at the end of the track. Gravity changes live in events.
    pub finish_pose: Option<ActionPose>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landing: Option<Landing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hammer: Option<Hammer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steal: Option<Steal<E>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fierce_fang: Option<FierceFang>,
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
        pinion: Option<SealProjectile>,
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
        projectiles: [SealProjectile; 2],
        effects: [u16; 2],
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct SealChance {
    pub base_percent: u16,
    pub luck_divisor: u16,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct SealProjectile {
    pub member: u16,
    pub hit: u8,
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
    pub fn sounds(&self) -> impl Iterator<Item = crate::battle_voice::Sound> + '_ {
        use crate::battle_voice::Sound;
        let mut extra = Vec::new();
        let hits = self
            .callback_hits
            .values()
            .chain(self.fierce_fang.iter().flat_map(|fang| &fang.hits))
            .chain(self.contact_burst.iter().map(|burst| &burst.hit));
        extra.extend(hits.filter_map(|hit| hit.sound).map(Sound::Cue));
        if let Some(LandingKind::Dive { sound, .. }) = self.landing.map(|landing| landing.kind) {
            extra.push(Sound::Cue(sound));
        }
        if let Some(hammer) = &self.hammer {
            extra.push(Sound::Cue(hammer.impact_sound));
            extra.extend(
                hammer
                    .hits
                    .iter()
                    .filter_map(|hit| hit.sound)
                    .map(Sound::Cue),
            );
            if let HammerPattern::Ring { opening_hit, .. } = &hammer.pattern {
                extra.extend(opening_hit.sound.map(Sound::Cue));
            }
        }
        if let Some(steal) = &self.steal {
            extra.extend(
                steal
                    .success_events
                    .iter()
                    .flat_map(|(_, event)| event.sounds()),
            );
            extra.extend(steal.bonus_hit.sound.map(Sound::Cue));
        }
        self.events
            .iter()
            .flat_map(|(_, event)| event.sounds())
            .chain(extra)
    }
}

// Internally tagged SceneAction buffers JSON keys as strings before reading Attack.
fn read_callback_hits<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<u8, crate::battle_action::ActionHit>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    BTreeMap::<String, crate::battle_action::ActionHit>::deserialize(deserializer)?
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

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct FierceFang {
    /// Ordinary shockwave and Earth projectile damage.
    pub hits: [crate::battle_action::ActionHit; 2],
    pub earth_projectile: u16,
    pub earth_effect: u16,
    pub finisher_recoil: u8,
    pub lifetime: u32,
    pub size: f32,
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
#[serde(rename_all = "snake_case")]
pub enum LandingKind {
    /// Finish all strikes before waiting for the ground.
    AfterStrikes,
    /// Select the dive track at takeoff. Elemental tracks are ground, air.
    Dive {
        sound: u16,
        airborne: Binding,
        elemental: [Binding; 2],
    },
    /// The landing opens the chain window and can release a projectile.
    Chain {
        effect: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        projectile: Option<u16>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Launch {
    pub at: u16,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub offset: [f32; 3],
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub heading: f32,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub secondary: bool,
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

/// Hammer contacts share one template; each launch pattern owns its motion.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Hammer {
    pub pattern: HammerPattern,
    pub member: u16,
    /// Plain, Ice, and Toss Hammer birth programs, in contact order.
    pub birth_effects: [u8; 3],
    /// Plain, Ice, and Toss Hammer contacts, in selection order.
    pub hits: [crate::battle_action::ActionHit; 3],
    pub impact_effect: u16,
    pub impact_sound: u16,
}

/// Repeated hammers roll separately for every projectile. A successful
/// Toss Hammer roll preempts the elemental roll.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct HammerOdds {
    pub minimum_uses: u16,
    pub toss_luck_divisor: u16,
    pub ice_element: crate::menu_data::Element,
    pub ice_one_in: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HammerPattern {
    Single {
        toss_luck_divisor: u16,
        ice: Binding,
        toss: Binding,
    },
    Volley {
        odds: HammerOdds,
        offset: [f32; 3],
        forward: f32,
        jitter: f32,
    },
    Ring {
        odds: HammerOdds,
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
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct Steal<E = Event> {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gald: bool,
    pub attempt_at: u16,
    pub bonus_at: u16,
    pub success_duration: u16,
    pub success_events: Vec<(u16, E)>,
    pub bonus_member: u16,
    pub bonus_effect: u8,
    pub bonus_hit: crate::battle_action::ActionHit,
    pub bonus_offset: [f32; 3],
    pub bonus_forward_speed: f32,
    pub bonus_velocity_jitter: [f32; 3],
}

#[cfg(test)]
mod tests {
    use super::gameplay_tick;

    #[test]
    fn audio_discovery_includes_contacts_and_alternate_action_branches() -> anyhow::Result<()> {
        use super::*;
        use crate::battle_voice::Sound;
        use serde_json::json;
        let hit = |sound| json!({"kind":"slash","power":"normal","sound":sound});
        let mut attack: Attack = serde_json::from_value(json!({
            "duration":10,"recovery":0,
            "events":[[0,{"voice":{"cue":1}}],
                [0,{"weighted_voice":{"sounds":[null,{"stream":17}],"first_chance":25}}],
                [1,{"projectile":{"member":0,"hit":hit(2),"feedback":{"effect":0,"sound":3,"on_guard":false}}}]],
            "callback_hits":{"0":hit(4),"1":hit(5)},
            "hammer":{"member":7,"birth_effects":[15,16,17],"pattern":{"kind":"single","toss_luck_divisor":8,
                "ice":{"member":40,"variant":1},"toss":{"member":40,"variant":2}},
                "hits":[hit(6),hit(7),hit(8)],"impact_effect":0,"impact_sound":9},
            "steal":{"attempt_at":0,"bonus_at":1,"success_duration":10,
                "success_events":[[0,{"sound":{"cue":10,"priority":2}}],[0,{"voice":{"stream":15}}]],
                "bonus_member":7,"bonus_effect":14,"bonus_hit":hit(11),
                "bonus_offset":[0,0,0],"bonus_forward_speed":0,"bonus_velocity_jitter":[0,0,0]},
            "fierce_fang":{"hits":[hit(12),hit(13)],"earth_projectile":9,"earth_effect":11,"finisher_recoil":7,"lifetime":2,"size":90.0},
            "contact_burst":{"hit":hit(14),"projectile":{"cylinder":{"lifetime":2,"radius":100.0,"height":50.0}},"effect":108}
        }))?;
        let observed: std::collections::BTreeSet<_> = attack.sounds().collect();
        let expected = (1..=14)
            .map(Sound::Cue)
            .chain([Sound::Stream(15), Sound::Stream(17)])
            .collect();
        assert_eq!(observed, expected);
        attack.hammer.as_mut().unwrap().pattern = HammerPattern::Ring {
            odds: HammerOdds {
                minimum_uses: 200,
                toss_luck_divisor: 16,
                ice_element: crate::menu_data::Element::Ice,
                ice_one_in: 4,
            },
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
    fn authored_actions_reject_native_recipes_without_changing_native_schema() -> Result<()> {
        let hit = serde_json::json!({"kind": "slash", "power": {"percent": 100}});
        let recipes = [
            ("finish_pose", serde_json::json!({"clip": "slot-110"})),
            (
                "hammer",
                serde_json::json!({
                    "member": 7, "birth_effects": [15, 16, 17],
                    "pattern": {"kind": "single", "toss_luck_divisor": 8,
                        "ice": {"member": 40, "variant": 1}, "toss": {"member": 40, "variant": 2}},
                    "hits": [hit.clone(), hit.clone(), hit.clone()],
                    "impact_effect": 0, "impact_sound": 60
                }),
            ),
            (
                "steal",
                serde_json::json!({
                    "attempt_at": 2, "bonus_at": 3, "success_duration": 10,
                    "success_events": [], "bonus_member": 7, "bonus_effect": 14,
                    "bonus_hit": hit.clone(), "bonus_offset": [0.0, 0.0, 0.0],
                    "bonus_forward_speed": 1.0, "bonus_velocity_jitter": [0.0, 0.0, 0.0]
                }),
            ),
            (
                "fierce_fang",
                serde_json::json!({"hits":[hit,hit],"earth_projectile":9,"earth_effect":11,"finisher_recoil":7,"lifetime":2,"size":90.0}),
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
