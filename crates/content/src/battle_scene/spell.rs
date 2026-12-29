//! Stored spell parameters and portrait schedules.
use super::Scene;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SpellRecipe {
    FixedPattern(PatternSpell),
    Summon(super::SummonSpell),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct CasterLift {
    /// World units per active tick. The descent uses the same speed.
    pub rise_speed: f32,
    pub rise_until: u16,
    pub fall_tick: u16,
}

impl CasterLift {
    pub fn lift_height(&self, gesture_tick: u16) -> f32 {
        self.rise_speed * (f32::from(self.rise_until) - f32::from(gesture_tick))
    }

    fn validate(&self, gesture_tick: u16, lifetime: u16) -> Result<()> {
        let rise = self.rise_until.saturating_sub(gesture_tick);
        ensure!(
            rise > 0
                && self.fall_tick >= self.rise_until
                && u32::from(self.fall_tick) + u32::from(rise) <= u32::from(lifetime)
                && self.rise_speed > 0.
                && self.lift_height(gesture_tick).is_finite(),
            "invalid caster lift"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct PatternSpell {
    pub origin: PatternOrigin,
    pub heading_offset: f32,
    pub startup_member: u16,
    pub startup_deferred: bool,
    pub contacts: Vec<PatternContact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<PatternEffect>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub policy: PatternPolicy,
    /// Use the shared battle and technique banks for slots 0 and 1.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub resident_banks: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_sound: Option<(crate::sound::Key, u8)>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub hide_primary_weapons: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cutin: Option<PatternCutin>,
    /// A timed utility scene can stop opponents without creating a contact.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub opponent_stop_ticks: u16,
    /// Active scene tick when the timed effect starts. It may outlive the scene.
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub opponent_stop_at: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct PatternCutin {
    pub tick: u16,
    pub duration: u16,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub hold_ticks: u16,
    /// Lines use the same active-scene clock as the portrait and contacts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub voices: Vec<(u16, crate::sound::Key)>,
    /// Replace the concealed initial caption with (active tick, text, duration).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reveal: Option<(u16, String, u16)>,
    /// Delay the ordinary localized action name until (active tick, duration).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deferred_notice: Option<(u16, u16)>,
    /// An enemy can trigger the portrait and cinematic hold without speaking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enemy_portrait: Option<EnemyPortrait>,
    /// By default only a party caster can speak these lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enemy_speaker: Option<crate::battle_enemy::document::Key>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EnemyPortrait {
    Shared,
    /// Use the second cut-in image except for the named enemy, who uses the first.
    Alternate {
        except: crate::battle_enemy::document::Key,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", deny_unknown_fields, rename_all = "snake_case")]
pub enum PatternOrigin {
    Caster,
    CasterRoot,
    /// Available on tick zero, independent of stored scene initialization.
    FixedAtRelease {
        position: [f32; 3],
    },
    /// Capture the ground point immediately, offset toward the caster.
    GroundAtRelease {
        toward_caster: f32,
    },
    /// Capture after the opening transition, before the scene's startup effect.
    SceneGround {
        toward_caster: f32,
    },
    SceneTargetRoot,
    SceneCasterRoot,
    SceneCasterCenter,
    SceneTarget {
        minimum_height: f32,
    },
    /// Target root X/Z, with twice its world-space center height added to root Y.
    SceneAboveTarget,
    SceneCasterAhead {
        distance: f32,
        height: f32,
    },
    SceneCasterRing {
        distance: f32,
        minimum_height: f32,
    },
    SceneFixed {
        position: [f32; 3],
    },
    SceneTargetPlane {
        height: f32,
        toward_caster: f32,
        body_center: bool,
    },
    /// Bind the scene to its target; each contact samples the current body center.
    FollowingTarget,
    /// Body center selected on the update after release, then retained.
    Target,
    /// Ground point selected on the update after release, then retained.
    TargetGround,
}

impl PatternOrigin {
    pub fn waits_for_target(self) -> bool {
        matches!(self, Self::Target | Self::TargetGround)
    }

    pub fn waits_for_scene(self) -> bool {
        matches!(
            self,
            Self::SceneGround { .. }
                | Self::SceneCasterCenter
                | Self::SceneCasterRoot
                | Self::SceneTargetRoot
                | Self::SceneTarget { .. }
                | Self::SceneAboveTarget
                | Self::SceneCasterAhead { .. }
                | Self::SceneCasterRing { .. }
                | Self::SceneFixed { .. }
                | Self::SceneTargetPlane { .. }
                | Self::FollowingTarget
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(rename_all = "snake_case")]
pub enum PatternPlacement {
    /// Offset rotated by the retained scene heading.
    Scene([f32; 3]),
    /// Capture the caster's ground position and heading when the effect begins.
    CasterGround,
    /// Snapshot the caster's feet or recipient's center with the actor's scale.
    CasterRoot,
    RecipientCenter,
    CasterCenter,
    TargetCenter,
    EnemyCenters,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PatternPolicy {
    #[default]
    Static,
    TrackGround {
        start: u16,
        end: u16,
        speed: f32,
    },
    CasterPose {
        tick: u16,
        gesture: crate::battle_action::ActionPose,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lift: Option<CasterLift>,
    },
    CaptureRecipient {
        at: u16,
        radius: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct PatternEffect {
    /// Omit for initialization, one update before active tick zero in a stored scene.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick: Option<u16>,
    pub member: u16,
    pub placement: PatternPlacement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading_offset: Option<f32>,
    pub deferred: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct PatternContact {
    /// Active callback tick. The projectile visits collision one tick later.
    pub tick: u16,
    pub projectile: u8,
    /// Omit to use the projectile's primary hit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_variant: Option<u8>,
    #[serde(default)]
    pub aim: PatternAim,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effect_members: Vec<u16>,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub offset: [f32; 3],
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub height_offset: f32,
    /// Overrides the projectile's velocity. Omit when using forward_cone aim.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub velocity: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub departure_animation: Option<crate::battle_effect::ModelAnimation>,
}

impl PatternContact {
    pub fn new(tick: u16, projectile: u8, hit_variant: Option<u8>) -> Self {
        Self {
            tick,
            projectile,
            hit_variant,
            aim: PatternAim::Live,
            effect_members: Vec::new(),
            offset: [0.; 3],
            height_offset: 0.,
            velocity: None,
            departure_animation: None,
        }
    }

    pub(crate) fn validate_aim(&self) -> Result<()> {
        ensure!(
            self.velocity.is_none() || !matches!(self.aim, PatternAim::ForwardCone { .. }),
            "spell contact at tick {} cannot set velocity with forward_cone aim",
            self.tick
        );
        Ok(())
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PatternAim {
    Captured,
    #[default]
    Live,
    AtHeight(f32),
    CasterAbove {
        center_height_scale: f32,
        height_offset: f32,
    },
    ForwardCone {
        minimum_dot: f32,
        vertical_limit: f32,
    },
}

impl SpellRecipe {
    pub fn cutin(&self) -> Option<&PatternCutin> {
        match self {
            Self::FixedPattern(pattern) => pattern.cutin.as_ref(),
            Self::Summon(_) => None,
        }
    }

    pub fn validate<W>(&self, scene: &Scene<W>) -> Result<()> {
        if let Some(cutin) = self.cutin() {
            let portrait = scene
                .cutin
                .as_ref()
                .context("spell recipe portrait is missing")?;
            let alternate = matches!(cutin.enemy_portrait, Some(EnemyPortrait::Alternate { .. }));
            ensure!(
                portrait.images.len() == 1 + usize::from(alternate),
                "spell recipe requires one image per portrait"
            );
        }
        match self {
            Self::FixedPattern(pattern) => pattern.validate_scene(scene),
            Self::Summon(summon) => {
                ensure!(!summon.contacts.is_empty(), "empty summon contact schedule");
                for contact in &summon.contacts {
                    // Arrival is tick zero. A callback at duration still launches before cleanup.
                    ensure!(
                        contact.tick <= scene.duration,
                        "summon contact exceeds lifetime"
                    );
                    validate_projectile(scene, contact.projectile.into(), contact.hit_variant)?;
                }
                Ok(())
            }
        }
    }
}

impl PatternCutin {
    fn validate(&self, lifetime: u16) -> Result<()> {
        ensure!(
            lifetime <= 3600 && self.tick < lifetime && self.duration > 0,
            "invalid spell portrait schedule"
        );
        ensure!(
            self.voices.iter().all(|(tick, _)| *tick < lifetime)
                && self.voices.windows(2).all(|pair| pair[0].0 < pair[1].0),
            "invalid spell voice schedule"
        );
        ensure!(
            self.reveal.as_ref().is_none_or(|(tick, title, duration)| {
                *duration > 0
                    && *tick < lifetime
                    && !title.is_empty()
                    && !title.chars().any(char::is_control)
            }),
            "invalid spell title reveal"
        );
        ensure!(
            self.deferred_notice.is_none_or(|(tick, duration)| {
                self.reveal.is_none() && tick < lifetime && duration > 0
            }),
            "invalid deferred spell notice"
        );
        Ok(())
    }
}

impl PatternSpell {
    pub fn new(origin: PatternOrigin) -> Self {
        Self {
            origin,
            heading_offset: 0.,
            startup_member: 1,
            startup_deferred: true,
            contacts: Vec::new(),
            effects: Vec::new(),
            policy: PatternPolicy::Static,
            resident_banks: false,
            contact_sound: None,
            hide_primary_weapons: false,
            cutin: None,
            opponent_stop_at: 0,
            opponent_stop_ticks: 0,
        }
    }

    pub fn validate_scene<W>(&self, scene: &Scene<W>) -> Result<()> {
        self.validate(scene.duration)?;
        for contact in &self.contacts {
            validate_projectile(scene, contact.projectile.into(), contact.hit_variant)?;
        }
        Ok(())
    }

    fn validate(&self, lifetime: u16) -> Result<()> {
        ensure!(
            (46..=3600).contains(&lifetime),
            "invalid pattern spell lifetime"
        );
        ensure!(
            self.heading_offset.is_finite() && self.heading_offset.abs() <= 360.,
            "invalid pattern spell heading"
        );
        match self.origin {
            PatternOrigin::SceneGround { toward_caster } => ensure!(
                toward_caster.is_finite() && (0. ..=10000.).contains(&toward_caster),
                "invalid pattern spell ground offset"
            ),
            PatternOrigin::SceneFixed { position } => validate_point(position)?,
            _ => {}
        }
        if let Some(cutin) = &self.cutin {
            cutin.validate(lifetime)?;
        }
        match self.policy {
            PatternPolicy::Static => {}
            PatternPolicy::TrackGround { start, end, .. } => ensure!(
                start < end && end <= lifetime,
                "invalid spell tracking interval"
            ),
            PatternPolicy::CasterPose { tick, lift, .. } => {
                ensure!(tick < lifetime, "caster gesture exceeds lifetime");
                if let Some(lift) = lift {
                    lift.validate(tick, lifetime)?;
                }
            }
            PatternPolicy::CaptureRecipient { at, .. } => {
                ensure!(at < lifetime, "recipient capture exceeds lifetime");
            }
        }
        ensure!(
            self.effects
                .iter()
                .all(|effect| effect.tick.is_none_or(|tick| tick < lifetime)),
            "pattern effect exceeds lifetime"
        );
        ensure!(
            self.opponent_stop_ticks <= lifetime
                && self.opponent_stop_at < lifetime
                && (self.opponent_stop_at == 0 || self.opponent_stop_ticks > 0),
            "invalid opponent stop schedule"
        );
        ensure!(
            self.contacts.len() <= 64,
            "invalid pattern spell contact count"
        );
        ensure!(
            self.contacts
                .windows(2)
                .all(|pair| pair[0].tick <= pair[1].tick),
            "spell contacts are out of order"
        );
        for contact in &self.contacts {
            ensure!(
                contact.tick < lifetime,
                "pattern spell contact exceeds lifetime"
            );
            contact.validate_aim()?;
            validate_point(contact.offset)?;
        }
        Ok(())
    }
}

fn validate_projectile<W>(scene: &Scene<W>, row: usize, hit_variant: Option<u8>) -> Result<()> {
    let projectile = scene
        .projectiles
        .get(row)
        .context("spell recipe projectile is missing")?;
    projectile.hit(hit_variant.map(usize::from))?;
    Ok(())
}

fn validate_point(point: [f32; 3]) -> Result<()> {
    ensure!(
        point
            .iter()
            .all(|value| value.is_finite() && value.abs() <= 100000.),
        "invalid pattern spell point"
    );
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn pattern() -> PatternSpell {
        let mut pattern = PatternSpell::new(PatternOrigin::SceneGround { toward_caster: 1. });
        pattern.heading_offset = 20.;
        pattern.contacts.push(PatternContact {
            aim: PatternAim::Captured,
            effect_members: vec![2],
            ..PatternContact::new(15, 1, Some(0))
        });
        pattern
    }

    fn read_scene(entry: &serde_json::Value) -> Result<()> {
        super::super::document::read(
            &super::super::document::Key::new("battle/scenes/test")?,
            &crate::diagnostics::Diagnostics::new(true),
            crate::media::plain(|path| match path {
                "battle/scenes/test/scene.jsonc" => Ok(serde_json::to_vec(entry)?.into()),
                "battle/scenes/test/effects.jsonc" => Ok(b"{}".as_slice().into()),
                _ => anyhow::bail!("missing fixture document: {path}"),
            }),
        )?;
        Ok(())
    }

    #[test]
    fn caster_lift_requires_finite_speed_and_room_to_land() -> Result<()> {
        let mut attack = CasterLift {
            rise_speed: 1.5,
            rise_until: 40,
            fall_tick: 70,
        };
        attack.validate(10, 100)?;
        assert_eq!(attack.lift_height(10), 45.);
        assert!(attack.validate(9, 100).is_err());
        assert!(attack.validate(40, 100).is_err());
        for speed in [0., -1., f32::NAN, f32::MAX] {
            attack.rise_speed = speed;
            assert!(attack.validate(10, 100).is_err());
        }
        Ok(())
    }

    #[test]
    fn fixed_pattern_can_keep_recovery_without_attacking() -> Result<()> {
        let entry = serde_json::json!({
            "duration": 100,
            "spell_recipe": {
                "kind": "fixed_pattern", "origin": {"kind": "scene_fixed", "position": [0, 0, 0]},
                "heading_offset": 0, "startup_member": 0, "startup_deferred": true,
                "contacts": []
            },
            "recovery": {
                "ticks": [30], "duration": 1, "origin": "center",
                "targets": {"kind": "living_allies"},
                "benefits": [{"kind": "hp", "percent": 75}]
            }
        });
        read_scene(&entry)
    }

    #[test]
    fn tracking_and_capture_use_active_scene_ticks() {
        let mut recipe = pattern();
        let track = |start, end| PatternPolicy::TrackGround {
            start,
            end,
            speed: 1.,
        };
        let capture = |at| PatternPolicy::CaptureRecipient { at, radius: 1. };
        for policy in [track(0, 100), capture(0), capture(99)] {
            recipe.policy = policy;
            assert!(recipe.validate(100).is_ok(), "{policy:?}");
        }
        for policy in [
            track(10, 10),
            track(11, 10),
            track(0, 101),
            track(0, u16::MAX),
            capture(100),
            capture(u16::MAX),
        ] {
            recipe.policy = policy;
            assert!(recipe.validate(100).is_err(), "{policy:?}");
        }
    }

    #[test]
    fn forward_cone_supplies_its_own_velocity_for_stored_and_resident_contacts() -> Result<()> {
        let mut stored = pattern();
        let mut resident: crate::battle_projectile::ResidentSpell =
            serde_json::from_value(serde_json::json!({
                "duration": 100, "origin": {"kind": "caster"}, "contacts": [],
                "hits": [{"kind": "magic", "power": "normal"}]
            }))?;
        let cone = PatternAim::ForwardCone {
            minimum_dot: 0.5,
            vertical_limit: 0.35,
        };
        let velocity = Some([1., 0., 0.]);
        for (aim, velocity, valid) in [
            (cone, None, true),
            (cone, velocity, false),
            (PatternAim::Live, velocity, true),
        ] {
            stored.contacts[0].aim = aim;
            stored.contacts[0].velocity = velocity;
            resident.contacts.clone_from(&stored.contacts);
            assert_eq!(stored.validate(100).is_ok(), valid);
            assert_eq!(resident.validate().is_ok(), valid);
        }
        Ok(())
    }

    #[test]
    fn fixed_pattern_rejects_invalid_timing_and_nonfinite_geometry() {
        let mut recipe = pattern();
        assert!(recipe.validate(100).is_ok());
        recipe.contacts.push(recipe.contacts[0].clone());
        assert!(recipe.validate(100).is_ok());
        recipe.contacts[1].tick -= 1;
        assert!(recipe.validate(100).is_err());
        recipe.contacts[1].tick = 100;
        assert!(recipe.validate(100).is_err());
        recipe.contacts[1].tick -= 1;
        assert!(recipe.validate(100).is_ok());
        recipe.contacts[0].offset[2] = f32::NAN;
        assert!(recipe.validate(100).is_err());
        recipe.contacts[0].offset[2] = 0.;
        recipe.heading_offset = f32::INFINITY;
        assert!(recipe.validate(100).is_err());
    }

    #[test]
    fn scene_reader_validates_projectile_bindings_and_effect_dependencies() {
        let mut entry = serde_json::json!({
            "effects": "battle/scenes/test/effects.jsonc", "duration": 100,
        });
        assert!(read_scene(&entry).is_ok());
        entry["spell_recipe"] = serde_json::to_value(SpellRecipe::FixedPattern(pattern())).unwrap();
        let error = format!("{:#}", read_scene(&entry).unwrap_err());
        assert!(error.contains("projectile is missing"), "{error}");
        entry.as_object_mut().unwrap().remove("spell_recipe");
        entry["effects"] = "missing-effects.json".into();
        let error = format!("{:#}", read_scene(&entry).unwrap_err());
        assert!(error.contains("missing fixture document"), "{error}");
    }

    pub(crate) fn summon_scene() -> serde_json::Value {
        serde_json::json!({
            "duration": 100, "effects": "battle/scenes/test/effects.jsonc",
            "stage_color": [64, 64, 64], "camera": {"minimum_distance": 10, "minimum_elevation": 0},
            "spell_recipe": {
                "kind": "summon", "title": "Spirit", "origin": {"kind": "world"},
                "entry_effect": 1, "entry_sound": "audio/sounds/entry",
                "focus_distance": 10, "focus_ticks": 1, "focus_world": true,
                "blessing": "speed", "blessing_ticks": [1, 2],
                "blessing_radius": 1, "blessing_flash": [0, 0, 0], "effects": [],
                "contacts": [
                    {"tick": 100, "projectile": 0, "point": "world", "heading": "caster"},
                    {"tick": 0, "projectile": 0, "point": "world", "heading": "caster",
                     "hit_variant": 1}
                ]
            },
            "projectiles": [{
                "projectile": {
                    "velocity": [0, 0, 0], "motion": {},
                    "birth_effect": {"bank": 0, "member": 0},
                    "ground_effect": {"bank": 0, "member": 0},
                    "trail_effect": {"bank": 0, "member": 0},
                    "contact": {
                        "shape": {"kind": "box"}, "recoil_direction": "travel",
                        "radius": 1, "height": 1
                    }
                },
                "default_hit": 1, "hits": [null, {"kind": "magic", "power": "normal"}]
            }]
        })
    }

    #[test]
    fn summon_checks_callback_ticks_and_selected_hits() -> Result<()> {
        let mut entry = summon_scene();
        read_scene(&entry)?;
        entry["spell_recipe"]["contacts"][1]["hit_variant"] = 0.into();
        let error = format!("{:#}", read_scene(&entry).unwrap_err());
        assert!(error.contains("no contact variant 0"), "{error}");
        entry["spell_recipe"]["contacts"][1]["hit_variant"] = 1.into();
        entry["projectiles"][0]["default_hit"] = 0.into();
        assert!(read_scene(&entry).is_err());
        entry["projectiles"][0]["default_hit"] = 1.into();
        for tick in [101, u16::MAX] {
            entry["spell_recipe"]["contacts"][0]["tick"] = tick.into();
            assert!(read_scene(&entry).is_err());
        }
        entry["spell_recipe"]["contacts"] = serde_json::json!([]);
        assert!(read_scene(&entry).is_err());
        Ok(())
    }
}
