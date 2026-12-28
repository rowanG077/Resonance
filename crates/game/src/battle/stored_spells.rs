//! Stored spells share scene preparation and independent release timing.
use super::{ActionResources, EffectResource, encounter::EncounterScene, recoil};
use anyhow::{Context, Result};
use resonance_battle::{PreparedSpell, SpellOrigin};
use resonance_content::{battle_scene, prepared::Files};
use std::{collections::BTreeMap, sync::Arc};

pub const TRANSITION_TICKS: u16 = 60;
// Initialization follows the transition; active age zero follows initialization.
pub(super) const ACTIVE_START_TICKS: u16 = 2;
// Contacts begin on the update after their scheduled creation.
pub(super) const CONTACT_INITIALIZATION_TICKS: u16 = 1;
pub(super) const SCENE_BOUNDARY_TICKS: u16 = 3;

/// Stored scenes share their transition, framing, and cleanup interval.
pub(super) fn scene_spell(
    scene: &battle_scene::Scene,
    origin: SpellOrigin,
) -> Result<PreparedSpell> {
    let lifetime = scene.duration;
    Ok(PreparedSpell {
        transition_ticks: TRANSITION_TICKS,
        reservation: scene.spell_reservation,
        caster_protection: scene.caster_protection,
        stage_tint: stage_tint(scene.stage_color, lifetime)?,
        camera: scene_camera(scene.camera, lifetime)?,
        ..PreparedSpell::new(
            origin,
            lifetime
                .checked_add(TRANSITION_TICKS + SCENE_BOUNDARY_TICKS)
                .context("stored scene duration overflow")?,
        )
    })
}

impl ActionResources {
    /// Bind authored contact artwork and cooldown to a scene's projectile.
    pub(super) fn scene_projectile(
        &mut self,
        files: &Files,
        source: &resonance_content::battle_projectile::Projectile,
        rule: &resonance_content::battle_action::ActionHit,
        recoil: &recoil::Parameters,
        bank: &EffectResource,
        banks: &[(u8, &EffectResource)],
    ) -> Result<Arc<resonance_battle::ProjectileDefinition>> {
        let mut hit = super::hit::authored(rule, recoil)?;
        if let Some(member) = rule.effect {
            hit.effect = Some(self.effect_member(bank, member)?);
        }
        let mut projectile = self.projectile(files, source, hit, banks)?;
        Arc::make_mut(&mut projectile)
            .contact
            .as_mut()
            .context("scene projectile has no contact")?
            .cooldown = rule.cooldown;
        Ok(projectile)
    }
}

/// A stored or resident spell can launch the same projectile repeatedly.
/// Resolve each row and hit variant once, retaining each launch's own timing.
pub(super) fn schedule(
    active: u16,
    contacts: impl Iterator<Item = (u16, usize, Option<usize>)>,
    mut resolve: impl FnMut(usize, Option<usize>) -> Result<Arc<resonance_battle::ProjectileDefinition>>,
) -> Result<Vec<resonance_battle::SpellProjectile>> {
    use std::collections::btree_map::Entry;
    let mut definitions = BTreeMap::new();
    contacts
        .map(|(tick, row, variant)| {
            let at = (active + CONTACT_INITIALIZATION_TICKS)
                .checked_add(tick)
                .context("spell contact tick overflow")?;
            let definition = match definitions.entry((row, variant)) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(resolve(row, variant)?),
            };
            Ok(resonance_battle::SpellProjectile::new(
                at,
                Arc::clone(definition),
            ))
        })
        .collect()
}

impl EncounterScene<EffectResource> {
    pub(super) fn scheduled_projectiles(
        &self,
        files: &Files,
        recoil: &recoil::Parameters,
        resources: &mut ActionResources,
        contacts: impl Iterator<Item = (u16, usize, Option<usize>)>,
        banks: &[(u8, &EffectResource)],
    ) -> Result<Vec<resonance_battle::SpellProjectile>> {
        schedule(
            TRANSITION_TICKS + ACTIVE_START_TICKS,
            contacts,
            |row, variant| {
                let source = self
                    .choreography
                    .projectiles
                    .get(row)
                    .with_context(|| format!("missing spell projectile {row}"))?;
                let hit = match variant {
                    Some(index) => source.hit_variant(index)?,
                    None => source.hit()?,
                };
                resources.scene_projectile(
                    files,
                    &source.projectile,
                    hit,
                    recoil,
                    &self.bank,
                    banks,
                )
            },
        )
    }
}

pub fn prepare(
    files: &Files,
    recoil: &recoil::Parameters,
    selected: &EncounterScene<EffectResource>,
    common: &EffectResource,
    techniques: &EffectResource,
    resources: &mut ActionResources,
) -> Result<PreparedSpell> {
    let scene = selected.choreography.as_ref();
    let bank = &selected.bank;
    scene.validate()?;
    use battle_scene::SpellRecipe;
    let mut spell = match &scene.spell_recipe {
        Some(SpellRecipe::FixedPattern(pattern)) => {
            let banks = if pattern.resident_banks {
                &[(0, common), (1, techniques), (2, bank), (6, bank)][..]
            } else {
                &[(0, bank), (2, bank), (6, bank)][..]
            };
            super::pattern_spells::prepare(files, recoil, selected, pattern, banks, resources)?
        }
        Some(SpellRecipe::Prayer {
            tick,
            startup_member,
            sacrifice,
            ..
        }) => super::colette_spells::prayer(
            files,
            recoil,
            selected,
            *tick,
            *startup_member,
            sacrifice.as_ref(),
            resources,
        )?,
        Some(SpellRecipe::Summon(_)) => anyhow::bail!("summon requires its arrival sequence"),
        None => {
            let recovery = scene
                .recovery
                .as_ref()
                .context("missing stored spell choreography")?;
            scene_spell(scene, super::stored_recovery::origin(recovery))?
        }
    };
    if let Some(recovery) = &scene.recovery {
        super::stored_recovery::attach(&mut spell, recovery, bank, common, techniques, resources)?;
    }
    for path in &scene.effect_paths {
        spell.effect_paths.push(resonance_battle::SpellEffectPath {
            at: TRANSITION_TICKS + 1,
            appearance: resources.effect_member(bank, path.member)?,
            positions: path.positions.clone().into(),
        });
    }
    Ok(spell)
}

/// Active framing begins after the caster close-up and releases before scene cleanup.
pub(super) fn scene_camera(
    bounds: Option<battle_scene::CameraBounds>,
    lifetime: u16,
) -> Result<Option<resonance_battle::SpellCamera>> {
    const RESTORE_BEFORE_END: u16 = 45;
    let bounds = bounds.context("stored scene camera bounds are missing")?;
    bounds.validate()?;
    Ok(Some(resonance_battle::SpellCamera {
        bounds,
        duration: lifetime
            .checked_sub(RESTORE_BEFORE_END)
            .filter(|duration| *duration != 0)
            .context("stored scene is too short for its camera interval")?,
    }))
}

/// Scene color starts at initialization and begins returning before scene cleanup.
pub(super) fn stage_tint(
    color: Option<[u8; 3]>,
    lifetime: u16,
) -> Result<Option<resonance_battle::StageTint>> {
    const RESTORE_BEFORE_END: u16 = 30;
    Ok(Some(resonance_battle::StageTint {
        color: color.context("stored scene stage color is missing")?,
        duration: lifetime
            .checked_sub(RESTORE_BEFORE_END)
            .filter(|duration| *duration != 0)
            .context("stored scene is too short for its color channel")?,
    }))
}
