//! Prayer poses and bursts use the stored scene clock.
//! Party benefits are attached independently by stored_recovery.
use super::{
    ActionResources, EffectResource, encounter::EncounterScene, recoil, stored_recovery,
    stored_spells,
};
use anyhow::Result;
use resonance_battle::{
    PreparedSpell, SpellEffect, SpellEffectPlacement, SpellLift, SpellOrigin, SpellPolicy,
    SpellStartup,
};
use resonance_content::{battle_scene::SacrificeAttack, prepared::Files};

fn at(age: u16) -> u16 {
    stored_spells::TRANSITION_TICKS + stored_spells::ACTIVE_START_TICKS + age
}

pub(super) fn prayer(
    files: &Files,
    recoil: &recoil::Parameters,
    selected: &EncounterScene<EffectResource>,
    tick: u16,
    startup_member: u16,
    sacrifice: Option<&SacrificeAttack>,
    resources: &mut ActionResources,
) -> Result<PreparedSpell> {
    let scene = &selected.choreography;
    let bank = &selected.bank;
    let origin = scene
        .recovery
        .as_ref()
        .map_or(SpellOrigin::SceneCasterRoot, stored_recovery::origin);
    let mut spell = stored_spells::scene_spell(scene, origin)?;
    let startup = resources.effect_member(bank, startup_member)?;
    let initialization = stored_spells::TRANSITION_TICKS + 1;
    spell.policy = SpellPolicy::CasterPose {
        at: at(tick),
        pose: None,
        lift: sacrifice.map(|attack| SpellLift {
            // The caster rises at one world unit per active tick.
            height: f32::from(attack.burst_tick) - f32::from(tick),
            rise_until: at(attack.burst_tick),
            fall_at: at(attack.fall_tick),
        }),
    };
    let Some(attack) = sacrifice else {
        spell.startup = Some((initialization, SpellStartup::DeferredEffect(startup)));
        return Ok(spell);
    };
    spell.startup = Some((initialization, SpellStartup::CasterGroundEffect(startup)));
    for (tick, member, placement) in [
        (
            initialization,
            attack.caster_member,
            SpellEffectPlacement::CasterCenter,
        ),
        (
            at(attack.burst_tick),
            attack.enemy_member,
            SpellEffectPlacement::EnemyCenters,
        ),
        (
            at(attack.burst_tick),
            attack.burst_member,
            SpellEffectPlacement::CasterCenter,
        ),
    ] {
        spell.effects.push(SpellEffect {
            at: tick,
            appearance: resources.effect_member(bank, member)?,
            placement,
            deferred: true,
            captured_heading_offset: None,
        });
    }
    spell.projectiles = selected.scheduled_projectiles(
        files,
        recoil,
        resources,
        attack
            .contacts
            .iter()
            .enumerate()
            .map(|(i, &tick)| (tick, i + 1, Some(i))),
        &[(0, bank), (2, bank), (6, bank)],
    )?;
    Ok(spell)
}
