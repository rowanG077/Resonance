//! Bind stored and resident spell patterns to the release clock.
use super::{
    ActionResources, EffectResource,
    encounter::EncounterScene,
    recoil,
    stored_spells::{self, CONTACT_INITIALIZATION_TICKS, TRANSITION_TICKS},
};
use anyhow::{Context, Result};
use resonance_battle::{
    PreparedSpell, SpellEffect, SpellEffectPlacement, SpellLaunch, SpellOrigin,
};
use resonance_content::{
    battle_scene::{PatternAim, PatternContact, PatternEffect, PatternPolicy, PatternSpell},
    prepared::Files,
};

pub(super) fn prepare(
    files: &Files,
    recoil: &recoil::Parameters,
    selected: &EncounterScene<EffectResource>,
    pattern: &PatternSpell,
    banks: &[(u8, &EffectResource)],
    resources: &mut ActionResources,
) -> Result<PreparedSpell> {
    let scene = &selected.choreography;
    let bank = &selected.bank;
    let mut spell = stored_spells::scene_spell(scene, pattern.origin)?;
    let active = TRANSITION_TICKS + stored_spells::ACTIVE_START_TICKS;
    use resonance_battle::{SpellPolicy, SpellStartup};
    spell.policy = match pattern.policy {
        PatternPolicy::Static => SpellPolicy::Static,
        PatternPolicy::TrackGround { start, end, speed } => SpellPolicy::TrackGround {
            start: active + start,
            end: active + end,
            speed,
        },
        PatternPolicy::CaptureRecipient { at, radius } => SpellPolicy::CaptureRecipient {
            at: active + at,
            radius,
        },
    };
    if pattern.opponent_stop_ticks != 0 {
        spell.recovery.push(resonance_battle::SpellRecovery {
            at: TRANSITION_TICKS + stored_spells::ACTIVE_START_TICKS + pattern.opponent_stop_at,
            duration: 1,
            benefit: resonance_battle::SpellBenefit::Stop(pattern.opponent_stop_ticks),
            targets: resonance_battle::RecoveryTargets::LivingOpponents,
            effect: None,
            effect_placement: Default::default(),
            flash: None,
        });
    }
    if pattern.startup_member != 0 {
        let appearance = resources.effect_member(bank, pattern.startup_member)?;
        let at = TRANSITION_TICKS + 1;
        // A tracking emitter stays attached to the moving scene or recipient.
        if pattern.origin == SpellOrigin::FollowingTarget
            || !matches!(pattern.policy, PatternPolicy::Static)
        {
            spell.startup = Some((
                at,
                if pattern.startup_deferred {
                    SpellStartup::DeferredEffect(appearance)
                } else {
                    SpellStartup::Effect(appearance)
                },
            ));
        } else {
            spell.effects.push(SpellEffect {
                at,
                appearance,
                placement: SpellEffectPlacement::Scene([0.; 3]),
                deferred: pattern.startup_deferred,
                captured_heading_offset: Some(pattern.heading_offset),
            });
        }
    }
    spell.projectiles = selected.scheduled_projectiles(
        files,
        recoil,
        resources,
        launches(&pattern.contacts),
        banks,
    )?;
    place(
        &mut spell,
        active,
        pattern.heading_offset,
        &pattern.contacts,
        &pattern.effects,
        bank,
        resources,
    )?;
    Ok(spell)
}

pub(super) fn launches(
    contacts: &[PatternContact],
) -> impl Iterator<Item = (u16, usize, Option<usize>)> {
    contacts.iter().map(|contact| {
        (
            contact.tick,
            usize::from(contact.projectile),
            contact.hit_variant.map(usize::from),
        )
    })
}

pub(super) fn place(
    spell: &mut PreparedSpell,
    active: u16,
    heading_offset: f32,
    contacts: &[PatternContact],
    effects: &[PatternEffect],
    bank: &EffectResource,
    resources: &mut ActionResources,
) -> Result<()> {
    let (sin, cos) = heading_offset.to_radians().sin_cos();
    for (shot, contact) in spell.projectiles.iter_mut().zip(contacts) {
        let [x, y, z] = contact.offset;
        let offset = [x * cos + z * sin, y, z * cos - x * sin];
        shot.origin_offset = offset;
        shot.launch = match contact.aim {
            PatternAim::CasterAbove {
                center_height_scale,
                height_offset,
            } => SpellLaunch::CasterAbove {
                center_height_scale,
                height_offset,
            },
            PatternAim::Captured => SpellLaunch::Captured(heading_offset),
            PatternAim::Live => SpellLaunch::Live,
            PatternAim::AtHeight(height) => SpellLaunch::AtHeight(height),
            PatternAim::ForwardCone {
                minimum_dot,
                vertical_limit,
            } => SpellLaunch::ForwardCone {
                minimum_dot,
                vertical_limit,
            },
        };
        if contact.velocity.is_some()
            || contact.height_offset != 0.
            || contact.departure_animation.is_some()
        {
            let projectile = std::sync::Arc::make_mut(&mut shot.definition);
            if let Some(velocity) = contact.velocity {
                projectile.velocity = velocity;
            }
            projectile.offset[1] += contact.height_offset;
            if let Some(animation) = contact.departure_animation {
                projectile.effects.departure_animation = Some(animation);
            }
            projectile.validate()?;
        }
        for &member in &contact.effect_members {
            spell.effects.push(SpellEffect {
                at: shot.at - CONTACT_INITIALIZATION_TICKS,
                appearance: resources.effect_member(bank, member)?,
                placement: SpellEffectPlacement::Scene(offset),
                deferred: true,
                captured_heading_offset: Some(heading_offset),
            });
        }
    }
    for event in effects {
        spell.effects.push(SpellEffect {
            at: active
                .checked_add(event.tick)
                .context("spell effect tick overflow")?,
            appearance: resources.effect_member(bank, event.member)?,
            placement: event.placement,
            deferred: event.deferred,
            captured_heading_offset: event.heading_offset,
        });
    }
    spell.effects.sort_by_key(|effect| effect.at);
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    fn prepare(
        files: &Files,
        recoil: &recoil::Parameters,
        selected: &EncounterScene<EffectResource>,
        pattern: &PatternSpell,
        resources: &mut ActionResources,
    ) -> Result<PreparedSpell> {
        pattern.validate_scene(&selected.choreography)?;
        let bank = &selected.bank;
        super::prepare(
            files,
            recoil,
            selected,
            pattern,
            &[(0, bank), (2, bank), (6, bank)],
            resources,
        )
    }
    use anyhow::Context;
    use resonance_battle::ResourceId;
    use resonance_content::battle_scene::SpellRecipe;
    use std::{path::PathBuf, sync::Arc};

    pub(crate) fn cooked_scene(id: u16) -> Result<(Files, EncounterScene<EffectResource>)> {
        let root = PathBuf::from(
            std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?,
        );
        let library = resonance_content::library::Library::open(&root, &[])?;
        let mut snapshot = library.snapshot();
        snapshot.read(
            resonance_content::battle_recoil::PATH,
            resonance_content::preparation::JSON_LIMIT,
        )?;
        let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
        let (scene, source_bank) = resonance_content::battle_scene::document::capture(
            &mut snapshot,
            resonance_content::battle_scene::document::Kind::Technique,
            id,
            &diagnostics,
            &|| false,
        )?;
        let files = Files::from_snapshot(snapshot, || false, diagnostics)?;
        let bank = EffectResource {
            resource: ResourceId(1),
            members: Vec::new(),
            models: source_bank
                .art
                .iter()
                .flat_map(|art| &art.models)
                .map(|(&slot, part)| {
                    Ok((
                        slot,
                        super::super::model::effect(
                            &files,
                            part,
                            ResourceId(100 + u32::from(slot)),
                            false,
                        )?,
                    ))
                })
                .collect::<Result<_>>()?,
            bank: Some(Arc::new(source_bank)),
        };
        Ok((
            files,
            EncounterScene {
                choreography: Arc::new(scene),
                bank,
            },
        ))
    }

    #[test]
    #[ignore = "requires cooked Sacred Light at RESONANCE_TEST_ASSETS"]
    fn sacred_light_retains_live_aim_without_a_duplicate_creation_effect() -> Result<()> {
        let (files, selected) = cooked_scene(263)?;
        let mut resources = ActionResources::default();
        let Some(SpellRecipe::FixedPattern(pattern)) = &selected.choreography.spell_recipe else {
            anyhow::bail!("missing Sacred Light recipe")
        };
        let spell = prepare(
            &files,
            &recoil::Parameters::load(&files)?,
            &selected,
            pattern,
            &mut resources,
        )?;
        assert_eq!(spell.projectiles.len(), 1);
        assert!(matches!(spell.projectiles[0].launch, SpellLaunch::Live));
        assert_eq!(spell.effects.len(), 1);
        resources.prepare_effects(
            &Default::default(),
            &mut |_| Ok(None),
            &resonance_content::diagnostics::Diagnostics::new(true),
        )?;
        Ok(())
    }

    #[test]
    #[ignore = "requires a full current cook at RESONANCE_TEST_ASSETS"]
    fn prepared_pattern_uses_changed_content_and_rejects_missing_dependencies() -> Result<()> {
        let (files, mut selected) = cooked_scene(252)?;
        let mut rules = resonance_content::battle_rules::recoil(&files)?;
        let guard_speed = rules.guard_speed + 1.;
        rules.guard_speed = guard_speed;
        let recoil = recoil::Parameters::from_table(rules);
        let mut resources = ActionResources::default();
        let Some(SpellRecipe::FixedPattern(pattern)) = &selected.choreography.spell_recipe else {
            anyhow::bail!("missing Ray recipe")
        };
        let baseline = prepare(&files, &recoil, &selected, pattern, &mut resources)?;
        let contact = baseline.projectiles[0].definition.contact.as_ref().unwrap();
        assert_eq!(contact.hit.reaction.recoil.guard_speed, guard_speed);
        let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
        resources.prepare_effects(&Default::default(), &mut |_| Ok(None), &diagnostics)?;
        assert!(!diagnostics.has_errors());
        let mut pattern = pattern.clone();
        Arc::make_mut(&mut selected.choreography).duration += 10;
        pattern.heading_offset = 90.;
        pattern.contacts[0].tick += 3;
        pattern.contacts[0].offset = [100., 0., 0.];
        pattern.contacts[0].effect_members = vec![pattern.startup_member];
        let altered = prepare(
            &files,
            &recoil,
            &selected,
            &pattern,
            &mut ActionResources::default(),
        )?;
        assert_eq!(altered.duration, baseline.duration + 10);
        assert_eq!(
            altered.camera.unwrap().duration,
            baseline.camera.unwrap().duration + 10
        );
        assert_eq!(altered.projectiles[0].at, baseline.projectiles[0].at + 3);
        assert!(altered.projectiles[0].origin_offset[0].abs() < 0.00001);
        assert_eq!(altered.projectiles[0].origin_offset[2], -100.);
        assert_eq!(altered.effects[1].appearance, altered.effects[0].appearance);
        assert_eq!(
            altered.effects[1].at + CONTACT_INITIALIZATION_TICKS,
            altered.projectiles[0].at
        );
        assert!(matches!(
            altered.projectiles[0].launch,
            SpellLaunch::Captured(90.)
        ));
        pattern.contacts[0].effect_members = vec![u16::MAX];
        let mut invalid = ActionResources::default();
        prepare(&files, &recoil, &selected, &pattern, &mut invalid)?;
        assert!(
            invalid
                .prepare_effects(&Default::default(), &mut |_| Ok(None), &diagnostics)
                .is_err()
        );
        Arc::make_mut(&mut selected.choreography)
            .projectiles
            .clear();
        assert!(
            prepare(
                &files,
                &recoil,
                &selected,
                &pattern,
                &mut ActionResources::default()
            )
            .is_err()
        );
        Ok(())
    }
}
