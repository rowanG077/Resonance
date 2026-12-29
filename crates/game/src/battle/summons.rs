//! Resolve a summon scene's editable timeline against the active effect and sound banks.
use super::{EffectResource, stored_spells, voice};
use anyhow::Result;
use resonance_battle::{
    PreparedSpell, PreparedSummon, SpellOrigin, SummonContact, SummonEffect, SummonEntryDefinition,
};
use resonance_content::{
    battle_scene::SummonSpell,
    sound::{Key, Role},
};
use std::sync::Arc;

pub(super) fn prepare(
    recipe: &SummonSpell,
    selected: &super::encounter::EncounterScene<EffectResource>,
    voices: &voice::Resolver<'_>,
    bindings: &mut stored_spells::SpellResources<'_>,
) -> Result<PreparedSpell> {
    let scene = &selected.choreography;
    let bank = &selected.bank;
    let (common, techniques) = (bindings.common, bindings.techniques);
    let mut effects = Vec::new();
    for event in &recipe.effects {
        effects.push(SummonEffect {
            at: event.tick,
            appearance: bindings.effects.effect_member(bank, event.member)?,
            point: event.point,
            heading: event.heading,
        });
    }
    let launches = recipe.contacts.iter().map(|event| {
        (
            event.tick,
            usize::from(event.projectile),
            event.hit_variant.map(usize::from),
        )
    });
    let contacts = selected
        .scheduled_projectiles(
            bindings,
            0,
            launches,
            &[(0, common), (1, techniques), (2, bank), (6, bank)],
        )?
        .into_iter()
        .zip(&recipe.contacts)
        .map(|(shot, event)| SummonContact {
            at: shot.at,
            projectile: shot.definition,
            point: event.point,
            heading: event.heading,
        })
        .collect();
    let mut schedule = |events: &[(u16, Key)], role| -> Result<_> {
        let mut resolved = Vec::new();
        for (tick, key) in events {
            if let Some(clip) = (bindings.sound)(voices.sound(key, role)?)? {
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
            effect: bindings
                .effects
                .effect_member(common, recipe.entry_effect)?,
            sound: (bindings.sound)(voices.sound(&recipe.entry_sound, Role::Effect)?)?,
        },
        scale: 1.,
        title: recipe.title.clone(),
        focus_distance: recipe.focus_distance,
        focus_ticks: recipe.focus_ticks,
        focus_world: recipe.focus_world,
        blessing: recipe
            .blessing
            .try_map(|member| bindings.effects.effect_member(techniques, member))?,
        blessing_ticks: recipe.blessing_ticks,
        blessing_radius: recipe.blessing_radius,
        blessing_flash: recipe.blessing_flash,
    };
    Ok(PreparedSpell {
        summon: Some(Arc::new(summon)),
        // Active(0) and cleanup follow the initialization update.
        ..stored_spells::framed_spell(scene, SpellOrigin::CasterRoot, 2)?
    })
}
