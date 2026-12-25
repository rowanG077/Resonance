//! Resolve shared recoil parameters from the encounter snapshot.
use anyhow::{Context, Result};
use resonance_battle::{RecoilProfile, VerticalRecoil};
use resonance_content::{battle_profile::RecoilWeight, battle_recoil, prepared::Files};

pub struct Parameters {
    source: battle_recoil::Table,
}

impl Parameters {
    pub fn from_table(source: battle_recoil::Table) -> Self {
        Self { source }
    }

    pub fn load(files: &Files) -> Result<Self> {
        Ok(Self::from_table(resonance_content::battle_rules::recoil(
            files,
        )?))
    }

    pub(super) fn hit<E, S>(
        &self,
        hit: &resonance_content::battle_action::ActionHit<E, S>,
    ) -> Result<resonance_battle::RecoilRule> {
        Ok(resonance_battle::RecoilRule {
            impulse: *self
                .source
                .impulses
                .get(usize::from(hit.recoil))
                .context("missing action recoil impulse")?,
            delay: hit.recoil_delay,
            knock_down: hit.knock_down,
            launch: hit.launch,
            lift_guard: hit.lift_guard,
            guard_speed: self.source.guard_speed,
            suppression_distance: self.source.suppression_distance,
        })
    }

    pub(super) fn guard_recovery(&self) -> battle_recoil::GuardRecovery {
        self.source.guard_recovery
    }

    /// Resolve the saved position choice, using the cooked bonus for its default.
    pub fn guard_recovery_bonus(
        &self,
        position: u8,
        character: &resonance_content::characters::Key,
    ) -> Result<u8> {
        if position == 0 {
            Ok(self
                .source
                .default_guard_recovery_bonuses
                .get(character)
                .copied()
                .unwrap_or(self.source.guard_recovery.bonus(0)))
        } else {
            Ok(self.source.guard_recovery.bonus(position))
        }
    }

    /// Translate actor weight and defensive traits into recoil behavior.
    pub fn profile(
        &self,
        weight: RecoilWeight,
        traits: &resonance_content::battle_profile::ProfileTraits,
    ) -> RecoilProfile {
        RecoilProfile {
            vertical: match weight {
                RecoilWeight::Light => VerticalRecoil::Scale(self.source.light_vertical_scale),
                RecoilWeight::Heavy => VerticalRecoil::Scale(self.source.heavy_vertical_scale),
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
}
