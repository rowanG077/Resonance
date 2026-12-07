use crate::{HitRule, Movement};
use anyhow::{Context, Result, ensure};
use resonance_content::requirements;
use resonance_content::{
    battle_action::RecoilRequest,
    battle_profile::{ProfileTraits, RecoilWeight},
    battle_recoil::Table,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RecoilKind {
    #[default]
    Normal,
    Down,
    Launched,
    LandingLaunch,
    SettledLaunch,
}

impl RecoilKind {
    pub(crate) fn contact(self) -> bool {
        self != Self::Normal
    }
    pub(crate) fn launching(self) -> bool {
        matches!(self, Self::Launched | Self::LandingLaunch)
    }
    pub(crate) fn breakfall_allowed(self) -> bool {
        self == Self::Down || self.launching()
    }
    pub(crate) fn land(&mut self) {
        if *self == Self::Launched {
            *self = Self::LandingLaunch;
        }
    }
    pub(crate) fn finish_impact(&mut self) {
        *self = if *self == Self::LandingLaunch {
            Self::SettledLaunch
        } else {
            Self::Normal
        };
    }
}

state_record! {
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct RecoilRule {
        fn default() -> Self {}
        pub impulse: [f32; 2],
        pub guard_speed: f32 = 3.,
        /// Prepared planar range for the controlled leader's contact suppression.
        pub suppression_distance: f32,
    }
}

impl RecoilRule {
    pub fn resolve(table: &Table, request: RecoilRequest) -> Result<Self> {
        Ok(Self {
            impulse: *table
                .impulses
                .get(usize::from(request))
                .context("missing action recoil impulse")?,
            guard_speed: table.guard_speed,
            suppression_distance: table.suppression_distance,
        })
    }

    pub fn validate(&self) -> Result<()> {
        requirements! {
            "invalid recoil impulse" =>
                self.impulse.iter().all(|v| v.is_finite()), self.guard_speed.is_finite();
            "invalid recoil suppression distance" =>
                self.suppression_distance.is_finite(), self.suppression_distance >= 0.;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VerticalRecoil {
    Unchanged,
    Scale(f32),
    Grounded,
}

state_record! {
    /// Prepared actor properties; a grounded actor also cannot launch.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct RecoilProfile {
        fn default() -> Self {}
        pub vertical: VerticalRecoil = VerticalRecoil::Unchanged,
        pub can_knock_down: bool = true,
        pub can_launch: bool = true,
        pub clear_pending: bool,
    }
}

impl RecoilProfile {
    /// Resolve defensive traits once, using the same table as the hit impulses.
    pub fn resolve(table: &Table, weight: RecoilWeight, traits: &ProfileTraits) -> Self {
        Self {
            vertical: match weight {
                RecoilWeight::Light => VerticalRecoil::Scale(table.light_vertical_scale),
                RecoilWeight::Heavy => VerticalRecoil::Scale(table.heavy_vertical_scale),
                RecoilWeight::Grounded => VerticalRecoil::Grounded,
                RecoilWeight::Normal => VerticalRecoil::Unchanged,
            },
            can_knock_down: !traits.knockdown_immune,
            can_launch: !traits.knockdown_immune
                && !traits.launch_immune
                && weight != RecoilWeight::Grounded,
            clear_pending: traits.clear_pending_on_hit,
        }
    }

    pub fn validate(&self) -> Result<()> {
        if let VerticalRecoil::Scale(scale) = self.vertical {
            ensure!(scale.is_finite(), "invalid recoil scale");
        }
        Ok(())
    }
}

/// Actor-owned pending motion; it has no action/task lifetime of its own.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Recoil {
    pub kind: RecoilKind,
    pub pending: [f32; 2],
    pub delay: u8,
}

impl Recoil {
    /// Called after the contact's immunity/capture gates. `suppressed` is the
    /// controlled-actor proximity rule, not a global immunity. A permitted knock
    /// down or launch overrides it. The return controls copying the hit direction.
    pub fn start(
        &mut self,
        movement: &mut Movement,
        rule: HitRule,
        profile: RecoilProfile,
        guarded: bool,
        suppressed: bool,
    ) -> bool {
        let mut allowed = !suppressed;
        self.kind = RecoilKind::Normal;
        if rule.knock_down && profile.can_knock_down {
            self.kind = RecoilKind::Down;
            allowed = true;
        }
        if rule.launch && profile.can_launch {
            self.kind = RecoilKind::Launched;
            allowed = true;
        }
        self.pending = rule.recoil.impulse;
        if !allowed {
            self.pending[0] = 0.;
        }
        self.delay = rule.recoil_delay;
        [movement.forward, movement.vertical] = if self.delay == 0 {
            self.pending
        } else {
            [0.; 2]
        };
        match profile.vertical {
            VerticalRecoil::Unchanged => {}
            VerticalRecoil::Scale(scale) => {
                movement.vertical *= scale;
                self.pending[1] *= scale;
            }
            VerticalRecoil::Grounded => {
                movement.vertical = 0.;
                self.pending[1] = 0.;
            }
        }
        if guarded && !rule.lift_guard {
            movement.vertical = 0.;
            if allowed {
                movement.forward = rule.recoil.guard_speed;
                self.kind = RecoilKind::Normal;
            }
        }
        if profile.clear_pending {
            self.pending = [0.; 2];
            self.kind = RecoilKind::Normal;
        }
        allowed
    }

    /// The hurt controller calls this before testing local hit-stop. On the
    /// release update, pending speeds become live even if integration is held.
    pub fn advance_delay(&mut self, movement: &mut Movement) {
        if self.delay != 0 {
            self.delay -= 1;
            if self.delay == 0 {
                [movement.forward, movement.vertical] = self.pending;
            }
        }
    }
}

#[cfg(test)]
mod tests;
