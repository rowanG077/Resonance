//! Stored spells share scene preparation and independent release timing.
use super::{ActionResources, EffectResource, encounter::EncounterScene};
use anyhow::{Context, Result};
use resonance_battle::{PreparedSpell, Sound, SpellCamera, SpellOrigin, StageTint};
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
    Ok(PreparedSpell {
        transition_ticks: TRANSITION_TICKS,
        reservation: scene.spell_reservation,
        caster_protection: scene.caster_protection,
        ..framed_spell(scene, origin, TRANSITION_TICKS + SCENE_BOUNDARY_TICKS)?
    })
}

/// Camera and color return before the active scene ends, independent of transition and cleanup.
pub(super) fn framed_spell(
    scene: &battle_scene::Scene,
    origin: SpellOrigin,
    extra_ticks: u16,
) -> Result<PreparedSpell> {
    let interval = |before_end| {
        scene
            .duration
            .checked_sub(before_end)
            .filter(|&ticks| ticks > 0)
    };
    let tint = StageTint {
        color: scene.stage_color.context("scene stage color is missing")?,
        duration: interval(30).context("scene is too short for its color channel")?,
    };
    let bounds = scene.camera.context("scene camera bounds are missing")?;
    bounds.validate()?;
    let camera = SpellCamera {
        bounds,
        duration: interval(45).context("scene is too short for its camera interval")?,
    };
    let duration = scene
        .duration
        .checked_add(extra_ticks)
        .context("scene duration overflow")?;
    Ok(PreparedSpell {
        stage_tint: Some(tint),
        camera: Some(camera),
        ..PreparedSpell::new(origin, duration)
    })
}

pub struct SpellResources<'a> {
    pub files: &'a Files,
    pub recoil: &'a resonance_content::battle_recoil::Table,
    pub effects: &'a mut ActionResources,
    pub sound: &'a mut dyn FnMut(Sound) -> Result<Option<Sound>>,
    pub common: &'a EffectResource,
    pub techniques: &'a EffectResource,
}

impl SpellResources<'_> {
    /// Bind the selected hit once, before sharing this projectile across launches.
    pub(super) fn projectile(
        &mut self,
        source: &resonance_content::battle_projectile::Projectile,
        rule: &resonance_content::battle_action::ActionHit,
        bank: &EffectResource,
        banks: &[(u8, &EffectResource)],
    ) -> Result<Arc<resonance_battle::ProjectileDefinition>> {
        let hit = self
            .effects
            .native_hit(rule, self.recoil, self.sound, Some(bank))?;
        self.effects.projectile(self.files, source, hit, banks)
    }
}

/// A spell or summon can launch the same projectile repeatedly.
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
            let at = active
                .checked_add(tick)
                .and_then(|at| at.checked_add(CONTACT_INITIALIZATION_TICKS))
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

pub type SpellScene = EncounterScene<Arc<EffectResource>>;

impl SpellScene {
    pub(super) fn scheduled_projectiles(
        &self,
        resources: &mut SpellResources<'_>,
        active: u16,
        contacts: impl Iterator<Item = (u16, usize, Option<usize>)>,
        banks: &[(u8, &EffectResource)],
    ) -> Result<Vec<resonance_battle::SpellProjectile>> {
        schedule(active, contacts, |row, variant| {
            let source = self
                .choreography
                .projectiles
                .get(row)
                .with_context(|| format!("missing spell projectile {row}"))?;
            let hit = source.hit(variant)?;
            resources.projectile(&source.projectile, hit, &self.bank, banks)
        })
    }
}

pub fn prepare(selected: &SpellScene, bindings: &mut SpellResources<'_>) -> Result<PreparedSpell> {
    let scene = selected.choreography.as_ref();
    let bank = selected.bank.as_ref();
    let (common, techniques) = (bindings.common, bindings.techniques);
    scene.validate()?;
    use battle_scene::SpellRecipe;
    let mut spell = match &scene.spell_recipe {
        Some(SpellRecipe::FixedPattern(pattern)) => {
            let banks = if pattern.resident_banks {
                &[(0, common), (1, techniques), (2, bank), (6, bank)][..]
            } else {
                &[(0, bank), (2, bank), (6, bank)][..]
            };
            super::pattern_spells::prepare(selected, pattern, banks, bindings)?
        }
        Some(SpellRecipe::Summon(_)) => anyhow::bail!("summon requires its arrival sequence"),
        None => {
            let recovery = scene
                .recovery
                .first()
                .context("missing stored spell choreography")?;
            scene_spell(scene, recovery.scene_origin())?
        }
    };
    super::stored_recovery::attach(
        &mut spell,
        &scene.recovery,
        bank,
        common,
        techniques,
        bindings.effects,
    )?;
    for path in &scene.effect_paths {
        spell.effect_paths.push(resonance_battle::SpellEffectPath {
            at: TRANSITION_TICKS + 1,
            appearance: bindings.effects.effect_member(bank, path.member)?,
            positions: path.positions.clone().into(),
        });
    }
    Ok(spell)
}
