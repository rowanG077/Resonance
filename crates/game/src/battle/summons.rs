//! Resolve a summon scene's editable timeline against the active effect and sound banks.
use super::{ActionResources, EffectResource, recoil, stored_spells, voice};
use anyhow::{Context, Result};
use resonance_battle::{
    PreparedSpell, PreparedSummon, Sound, SpellOrigin, SummonContact, SummonEffect,
    SummonEntryDefinition,
};
use resonance_content::{
    battle_scene::SummonSpell,
    prepared::Files,
    sound::{Key, Role},
};
use std::{
    collections::{BTreeMap, btree_map::Entry},
    sync::Arc,
};

pub struct EffectBanks<'a> {
    pub common: &'a EffectResource,
    pub techniques: &'a EffectResource,
    pub voices: &'a voice::Resolver<'a>,
}

pub(super) fn prepare(
    files: &Files,
    recoil: &recoil::Parameters,
    recipe: &SummonSpell,
    selected: &super::encounter::EncounterScene<EffectResource>,
    EffectBanks {
        common,
        techniques,
        voices,
    }: EffectBanks<'_>,
    resources: &mut ActionResources,
    sound: &mut impl FnMut(voice::Sound) -> Result<Option<Sound>>,
) -> Result<PreparedSpell> {
    let scene = &selected.choreography;
    let bank = &selected.bank;
    let mut effects = Vec::new();
    for event in &recipe.effects {
        effects.push(SummonEffect {
            at: event.tick,
            appearance: resources.effect_member(bank, event.member)?,
            point: event.point,
            heading: event.heading,
        });
    }
    let mut bindings = stored_spells::SpellResources {
        files,
        recoil,
        effects: resources,
        sound,
    };
    let mut projectiles = BTreeMap::new();
    let mut contacts = Vec::new();
    for event in &recipe.contacts {
        let projectile = match projectiles.entry((event.projectile, event.hit_variant)) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let row = scene
                    .projectiles
                    .get(usize::from(event.projectile))
                    .context("missing summon contact")?;
                let hit = match event.hit_variant {
                    Some(index) => row.hit_variant(index.into())?,
                    None => row.hit()?,
                };
                entry.insert(bindings.projectile(
                    &row.projectile,
                    hit,
                    bank,
                    &[(0, common), (1, techniques), (2, bank), (6, bank)],
                )?)
            }
        };
        contacts.push(SummonContact {
            // Scene callbacks create contacts after this update's projectile pass.
            at: event.tick + 1,
            projectile: Arc::clone(projectile),
            point: event.point,
            heading: event.heading,
        });
    }
    let mut schedule = |events: &[(u16, Key)], role| -> Result<_> {
        let mut resolved = Vec::new();
        for (tick, key) in events {
            if let Some(clip) = sound(voices.sound(key, role)?)? {
                resolved.push((*tick, clip));
            }
        }
        Ok(resolved)
    };
    let summon = PreparedSummon {
        origin: recipe.origin,
        effects,
        contacts,
        voices: schedule(&recipe.voices, Role::ActionVoice)?,
        sounds: schedule(&recipe.sounds, Role::Effect)?,
        entry: SummonEntryDefinition {
            effect: resources.effect_member(common, recipe.entry_effect)?,
            sound: sound(voices.sound(&recipe.entry_sound, Role::Effect)?)?,
        },
        scale: 1.,
        title: recipe.title.clone(),
        focus_distance: recipe.focus_distance,
        focus_ticks: recipe.focus_ticks,
        focus_world: recipe.focus_world,
        blessing: recipe
            .blessing
            .try_map(|member| resources.effect_member(techniques, member))?,
        blessing_ticks: recipe.blessing_ticks,
        blessing_radius: recipe.blessing_radius,
        blessing_flash: recipe.blessing_flash,
    };
    Ok(PreparedSpell {
        summon: Some(Arc::new(summon)),
        stage_tint: stored_spells::stage_tint(
            Some(scene.stage_color.context("missing summon stage color")?),
            scene.duration,
        )?,
        camera: stored_spells::scene_camera(
            Some(scene.camera.context("missing summon camera bounds")?),
            scene.duration,
        )?,
        // Active(0) and cleanup follow the initialization update.
        ..PreparedSpell::new(SpellOrigin::CasterRoot, scene.duration + 2)
    })
}
