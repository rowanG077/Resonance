//! Prayer poses and bursts use the stored scene clock.
//! Party benefits are attached independently by stored_recovery.
use super::{
    ActionResources, EffectResource, encounter::EncounterScene, pattern_spells, recoil,
    stored_recovery, stored_spells,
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
            height: attack.lift_height(tick),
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
        pattern_spells::launches(&attack.contacts),
        &[(0, bank), (2, bank), (6, bank)],
    )?;
    pattern_spells::place(
        &mut spell,
        at(0),
        0.,
        &attack.contacts,
        &[],
        bank,
        resources,
    )?;
    Ok(spell)
}

#[test]
#[ignore = "requires cooked Sacrifice at RESONANCE_TEST_ASSETS"]
fn sacrifice_uses_custom_speed_and_repeated_contact_rows() -> Result<()> {
    use resonance_content::battle_scene::{PatternContact, SpellRecipe};
    use std::sync::Arc;

    let (files, mut selected) = pattern_spells::tests::cooked_scene(270)?;
    let scene = Arc::make_mut(&mut selected.choreography);
    let Some(SpellRecipe::Prayer {
        sacrifice: Some(attack),
        ..
    }) = &mut scene.spell_recipe
    else {
        anyhow::bail!("missing Sacrifice recipe")
    };
    attack.rise_speed = 1.5;
    attack.contacts.push(PatternContact {
        offset: [0., 20., 0.],
        ..PatternContact::new(220, 1, Some(0))
    });
    let spell = stored_spells::prepare(
        &files,
        &recoil::Parameters::load(&files)?,
        &selected,
        &selected.bank,
        &selected.bank,
        &mut ActionResources::default(),
    )?;
    let SpellPolicy::CasterPose {
        lift: Some(lift), ..
    } = spell.policy
    else {
        anyhow::bail!("missing Sacrifice lift")
    };
    assert_eq!(lift.height, 180.);
    let [first, _, third] = spell.projectiles.as_slice() else {
        anyhow::bail!("expected three Sacrifice contacts")
    };
    assert!(Arc::ptr_eq(&first.definition, &third.definition));
    assert_eq!(third.at, at(220) + 1);
    assert_eq!(third.origin_offset, [0., 20., 0.]);
    Ok(())
}
