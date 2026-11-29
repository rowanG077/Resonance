//! Stored spells share scene preparation and independent release timing.
use super::{ActionResources, EffectResource, encounter::EncounterScene, recoil};
use anyhow::{Context, Result};
use resonance_battle::{PreparedSpell, SpellOrigin};
use resonance_content::{battle_scene, prepared::Files};
use std::{collections::BTreeMap, sync::Arc};
use symphonia_constants::{BattleSequenceId, TechniqueId};

const SCENES: [(TechniqueId, BattleSequenceId); 41] = [
    (
        TechniqueId::SummonCorrine,
        BattleSequenceId::SummonCorrineAndSummonHeart,
    ),
    (
        TechniqueId::SummonHeart,
        BattleSequenceId::SummonCorrineAndSummonHeart,
    ),
    (TechniqueId::Spread, BattleSequenceId::Spread),
    (TechniqueId::TidalWave, BattleSequenceId::TidalWave),
    (TechniqueId::DreadedWave, BattleSequenceId::DreadedWave),
    (TechniqueId::Atlas, BattleSequenceId::Atlas),
    (TechniqueId::EarthBite, BattleSequenceId::EarthBite),
    (TechniqueId::DarkSphere, BattleSequenceId::DarkSphere),
    (TechniqueId::AquaLaser, BattleSequenceId::AquaLaser),
    (TechniqueId::AirThrustGenis, BattleSequenceId::AirThrust),
    (TechniqueId::Cyclone, BattleSequenceId::Cyclone),
    (TechniqueId::AirBlade, BattleSequenceId::AirBlade),
    (TechniqueId::GroundDasher, BattleSequenceId::GroundDasher),
    (TechniqueId::GravityWell, BattleSequenceId::GravityWell),
    (TechniqueId::RagingMist, BattleSequenceId::RagingMist),
    (TechniqueId::PrismSword, BattleSequenceId::PrismSword),
    (TechniqueId::BloodyLance, BattleSequenceId::BloodyLance),
    (TechniqueId::HolyLance, BattleSequenceId::HolyLance),
    (TechniqueId::Heal, BattleSequenceId::Heal),
    (TechniqueId::Cure, BattleSequenceId::Cure),
    (TechniqueId::AcidRain, BattleSequenceId::AcidRain),
    (TechniqueId::Purify, BattleSequenceId::Purify),
    (TechniqueId::Restore, BattleSequenceId::Restore),
    (TechniqueId::Nullify, BattleSequenceId::Nullify),
    (TechniqueId::AntiMagic, BattleSequenceId::AntiMagic),
    (TechniqueId::Acuteness, BattleSequenceId::Acuteness),
    (TechniqueId::Keenness, BattleSequenceId::Keenness),
    (TechniqueId::FieldBarrier, BattleSequenceId::FieldBarrier),
    (TechniqueId::Permaguard, BattleSequenceId::Permaguard),
    (TechniqueId::HealingStream, BattleSequenceId::HealingStream),
    (TechniqueId::HealingWind, BattleSequenceId::HealingWind),
    (TechniqueId::HealingCircle, BattleSequenceId::HealingCircle),
    (TechniqueId::Resurrection, BattleSequenceId::Resurrection),
    (TechniqueId::Revitalize, BattleSequenceId::Revitalize),
    (TechniqueId::Revive, BattleSequenceId::Revive),
    (TechniqueId::Photon, BattleSequenceId::Photon),
    (TechniqueId::AngelFeathers, BattleSequenceId::AngelFeathers),
    (TechniqueId::EruptionGenis, BattleSequenceId::Eruption),
    (TechniqueId::Stalagmite, BattleSequenceId::Stalagmite),
    (TechniqueId::GraveGenis, BattleSequenceId::Grave),
    (TechniqueId::Nurse, BattleSequenceId::Nurse),
];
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
    lifetime: u16,
) -> Result<PreparedSpell> {
    Ok(PreparedSpell {
        transition_ticks: TRANSITION_TICKS,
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

impl EncounterScene<EffectResource> {
    /// Spell callbacks can launch the same projectile repeatedly. Resolve each
    /// row and hit variant once; individual launches retain their own timing.
    pub(super) fn scheduled_projectiles(
        &self,
        files: &Files,
        recoil: &recoil::Parameters,
        resources: &mut ActionResources,
        contacts: impl Iterator<Item = (u16, usize, Option<usize>)>,
        banks: &[(u8, &EffectResource)],
    ) -> Result<Vec<resonance_battle::SpellProjectile>> {
        use std::collections::btree_map::Entry;
        let mut definitions = BTreeMap::new();
        contacts
            .map(|(tick, row, variant)| {
                let definition = match definitions.entry((row, variant)) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => {
                        let source = self
                            .choreography
                            .projectiles
                            .get(row)
                            .with_context(|| format!("missing spell projectile {row}"))?;
                        let hit = match variant {
                            Some(index) => source.hit_variant(index)?,
                            None => source.hit()?,
                        };
                        entry.insert(resources.scene_projectile(
                            files,
                            &source.projectile,
                            hit,
                            recoil,
                            &self.bank,
                            banks,
                        )?)
                    }
                };
                Ok(resonance_battle::SpellProjectile::new(
                    TRANSITION_TICKS + ACTIVE_START_TICKS + tick + CONTACT_INITIALIZATION_TICKS,
                    Arc::clone(definition),
                ))
            })
            .collect()
    }
}

pub fn scene(catalogue: u16) -> Option<u16> {
    let catalogue = canonical(TechniqueId::try_from(catalogue).ok()?);
    SCENES
        .iter()
        .chain(&super::elemental_spells::SCENES)
        .chain(&super::colette_spells::SCENES)
        .find_map(|&(key, scene)| (key == catalogue).then_some(scene.raw()))
}

fn canonical(catalogue: TechniqueId) -> TechniqueId {
    match catalogue {
        TechniqueId::AirThrustZelosAndKratos => TechniqueId::AirThrustGenis,
        TechniqueId::EruptionZelosAndKratos => TechniqueId::EruptionGenis,
        TechniqueId::GraveZelosAndKratos => TechniqueId::GraveGenis,
        TechniqueId::JudgmentKratos => TechniqueId::JudgmentColetteAndZelos,
        _ => catalogue,
    }
}

pub fn prepare(
    files: &Files,
    recoil: &recoil::Parameters,
    catalogue: u16,
    selected: &EncounterScene<EffectResource>,
    common: &EffectResource,
    techniques: &EffectResource,
    resources: &mut ActionResources,
) -> Result<PreparedSpell> {
    let catalogue = canonical(TechniqueId::try_from(catalogue)?);
    let scene = selected.choreography.as_ref();
    let bank = &selected.bank;
    scene.validate()?;
    if let Some(recipe) = &scene.spell_recipe {
        return super::pattern_spells::prepare(files, recoil, selected, recipe, resources);
    }
    if super::colette_spells::SCENES
        .iter()
        .any(|&(key, _)| key == catalogue)
    {
        return super::colette_spells::prepare(files, recoil, catalogue, scene, bank, resources);
    }
    if matches!(
        catalogue,
        TechniqueId::SummonCorrine | TechniqueId::SummonHeart
    ) {
        return super::corrine::prepare(files, recoil, scene, bank, common, techniques, resources);
    }
    if super::elemental_spells::SCENES
        .iter()
        .any(|&(key, _)| key == catalogue)
    {
        return super::elemental_spells::prepare(files, recoil, catalogue, selected, resources);
    }
    if catalogue == TechniqueId::Nurse {
        return super::nurse::prepare(scene, bank, resources);
    }
    if matches!(
        catalogue,
        TechniqueId::Heal
            | TechniqueId::Cure
            | TechniqueId::AcidRain
            | TechniqueId::Purify
            | TechniqueId::Restore
            | TechniqueId::Nullify
            | TechniqueId::AntiMagic
            | TechniqueId::Acuteness
            | TechniqueId::Keenness
            | TechniqueId::FieldBarrier
            | TechniqueId::Permaguard
            | TechniqueId::HealingStream
            | TechniqueId::HealingWind
            | TechniqueId::HealingCircle
            | TechniqueId::Resurrection
            | TechniqueId::Revitalize
            | TechniqueId::Revive
    ) {
        return super::stored_recovery::prepare(catalogue, scene, bank, techniques, resources);
    }
    if catalogue == TechniqueId::PrismSword {
        return super::prism::prepare(files, recoil, scene, bank, resources);
    }
    if matches!(catalogue, TechniqueId::BloodyLance | TechniqueId::HolyLance) {
        return super::lance::prepare(files, recoil, scene, bank, resources);
    }
    if catalogue == TechniqueId::AngelFeathers {
        return angel_feathers(files, scene, bank, resources, recoil);
    }
    super::ground_pulse::prepare(files, recoil, catalogue, selected, resources)
}

fn angel_feathers(
    files: &Files,
    scene: &battle_scene::Scene,
    bank: &EffectResource,
    resources: &mut ActionResources,
    recoil: &recoil::Parameters,
) -> Result<PreparedSpell> {
    const EMISSION_HEIGHT: f32 = 240.;
    let source = scene
        .projectiles
        .get(1)
        .context("missing Angel Feathers projectile")?;
    let rule = source.hit()?;
    let startup = resources.effect_member(bank, 1)?;
    let template = resources.scene_projectile(
        files,
        &source.projectile,
        rule,
        recoil,
        bank,
        &[(0, bank), (6, bank)],
    )?;
    let mut projectiles = Vec::with_capacity(3);
    for (at, velocity) in [
        (22, [-0.3, -0.2, 0.5]),
        (30, [0.1, 0.3, 0.5]),
        (38, [0.3, -0.2, 0.5]),
    ] {
        let mut projectile = (*template).clone();
        projectile.velocity = velocity;
        projectile.offset[1] += EMISSION_HEIGHT;
        projectile.validate()?;
        projectiles.push(resonance_battle::SpellProjectile::new(
            TRANSITION_TICKS + at + 1,
            Arc::new(projectile),
        ));
    }
    Ok(PreparedSpell {
        projectiles,
        startup: Some((
            TRANSITION_TICKS + 1,
            resonance_battle::SpellStartup::DeferredEffect(startup),
        )),
        ..scene_spell(scene, SpellOrigin::CasterRoot, scene.duration)?
    })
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
