//! Parameters for the native Defense System coordination controller.
use anyhow::Result;
use std::collections::BTreeSet;

pub const PATH: &str = "battle/defense-system.jsonc";

#[cfg(any(test, feature = "test-support"))]
mod tests;
#[cfg(feature = "test-support")]
pub use tests::fixture;

#[symphonia_script::asset(strict, PartialEq)]
#[derive(symphonia_script::TryMap)]
pub struct Definition<Enemy = u8, Audio = u16, Parts = Components<Enemy>> {
    pub core: FixedMember<Enemy>,
    pub repair: FixedMember<Enemy>,
    pub parts: Parts,
    pub deployment: Deployment,
    pub repair_cycle: RepairCycle,
    #[asset_schema(as = "crate::sound::EffectKey<Audio>")]
    pub repair_sound: Audio,
    pub repair_sound_priority: u8,
    pub messages: Messages,
    /// Maintained camera restriction in degrees; not an extracted original table.
    pub camera_yaw_limits: [f32; 2],
}

/// Formation roles become bound actors and body attachments at encounter setup.
#[symphonia_script::asset(strict, PartialEq)]
pub struct Components<Enemy> {
    pub orbit: Enemy,
    pub orbit_count: u8,
    pub arm: Enemy,
    /// Exact GLB joint names in formation arm order.
    pub arm_joints: [String; 4],
}

#[symphonia_script::asset(strict, Copy, PartialEq)]
#[derive(symphonia_script::TryMap)]
pub struct FixedMember<Enemy = u8> {
    pub enemy: Enemy,
    pub position: [f32; 3],
    pub heading: f32,
}

#[symphonia_script::asset(strict, Copy, PartialEq)]
pub struct Deployment {
    #[serde(with = "crate::battle_motion")]
    pub clip: u16,
    pub ticks: u16,
    pub hp_percent: u8,
    pub rate: f32,
    pub blend: u8,
}

#[symphonia_script::asset(strict, Copy, PartialEq, Eq)]
pub struct RepairCycle {
    pub self_ticks: u16,
    pub repeat_ticks: u16,
    pub orbit_ticks: u16,
    pub self_percent: u8,
    pub orbit_percent: u8,
    /// Divide the core's initial defense before multiplying while repair is unavailable.
    pub defense_divisor: u8,
    pub defense_multiplier: u8,
}

#[symphonia_script::asset(strict, PartialEq, Eq)]
pub struct Messages {
    pub automatic: String,
    pub orbit: String,
    pub deployment: String,
    pub duration: u16,
}

impl<Enemy, Audio> Definition<Enemy, Audio> {
    pub fn enemies(&self) -> [&Enemy; 4] {
        let parts = &self.parts;
        [
            &self.core.enemy,
            &self.repair.enemy,
            &parts.orbit,
            &parts.arm,
        ]
    }
}

impl<Enemy: PartialEq + Clone, Audio> Definition<Enemy, Audio> {
    pub fn contains(&self, enemy: impl std::borrow::Borrow<Enemy>) -> bool {
        self.enemies().contains(&enemy.borrow())
    }
    pub fn fixed_member(
        &self,
        enemy: impl std::borrow::Borrow<Enemy>,
    ) -> Option<FixedMember<Enemy>> {
        [&self.core, &self.repair]
            .into_iter()
            .find(|member| &member.enemy == enemy.borrow())
            .cloned()
    }
}
impl Definition {
    pub fn validate(&self) -> Result<()> {
        requirements! {
            "invalid native Defense System member identity" =>
                self.enemies().iter().all(|&&id| usize::from(id) < crate::monster::MONSTER_COUNT);
            "missing native Defense System repair sound" => self.repair_sound != 0;
        }
        self.validate_rules()
    }
}
impl<Enemy: Ord, Audio> Definition<Enemy, Audio> {
    pub fn validate_rules(&self) -> Result<()> {
        let ids = self.enemies();
        let parts = &self.parts;
        requirements! {
            "Defense System members must be distinct" =>
                ids.into_iter().collect::<BTreeSet<_>>().len() == ids.len();
            "Defense System exceeds formation capacity" => (1..=2).contains(&parts.orbit_count);
            "invalid Defense System attachment slots" =>
                parts.arm_joints.iter().collect::<BTreeSet<_>>().len() == 4,
                parts.arm_joints
                    .iter()
                    .all(|joint| !joint.is_empty() && !joint.chars().any(char::is_control));
        }
        self.validate_controller()
    }
}

impl<Enemy, Audio, Parts> Definition<Enemy, Audio, Parts> {
    pub fn validate_controller(&self) -> Result<()> {
        for member in [&self.core, &self.repair] {
            requirements!("invalid Defense System fixed placement" =>
                member.position.into_iter().all(f32::is_finite), member.heading.is_finite()
            );
        }
        let deployment = self.deployment;
        let cycle = self.repair_cycle;
        let messages = &self.messages;
        requirements! {
            "invalid Defense System repair cycle" =>
                cycle.self_ticks > 0, cycle.orbit_ticks > 0,
                (1..=100).contains(&cycle.self_percent),
                (1..=100).contains(&cycle.orbit_percent),
                cycle.defense_divisor > 0, cycle.defense_multiplier <= cycle.defense_divisor;
            "invalid Defense System messages" =>
                messages.duration > 0,
                [&messages.automatic, &messages.orbit, &messages.deployment]
                    .into_iter()
                    .all(|text| !text.trim().is_empty() && !text.contains('\0'));
        }
        requirements!("invalid Defense System deployment" =>
            deployment.ticks > 0,
            (1..=100).contains(&deployment.hp_percent),
            deployment.rate.is_finite(), deployment.rate > 0.
        );
        let [start, end] = self.camera_yaw_limits;
        requirements!("invalid Defense System camera limits" =>
            start.is_finite(), end.is_finite(), start >= 0., start < end, end <= 360.
        );
        Ok(())
    }
}
