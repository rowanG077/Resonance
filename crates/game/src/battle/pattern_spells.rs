//! Bind stored and resident spell patterns to the release clock.
use super::{
    ActionResources, EffectResource,
    encounter::EncounterScene,
    stored_spells::{self, CONTACT_INITIALIZATION_TICKS, TRANSITION_TICKS},
};
use anyhow::{Context, Result, ensure};
use resonance_battle::{
    PreparedSpell, SpellEffect, SpellEffectPlacement, SpellLaunch, SpellOrigin,
};
use resonance_content::battle_scene::{
    PatternAim, PatternContact, PatternEffect, PatternPolicy, PatternSpell,
};

pub(super) fn prepare(
    selected: &EncounterScene<EffectResource>,
    pattern: &PatternSpell,
    banks: &[(u8, &EffectResource)],
    resources: &mut stored_spells::SpellResources<'_>,
) -> Result<PreparedSpell> {
    let scene = &selected.choreography;
    let bank = &selected.bank;
    let mut spell = stored_spells::scene_spell(scene, pattern.origin)?;
    let active = TRANSITION_TICKS + stored_spells::ACTIVE_START_TICKS;
    use resonance_battle::{SpellPolicy, SpellStartup};
    spell.policy = match pattern.policy {
        PatternPolicy::Static => SpellPolicy::Static,
        PatternPolicy::CasterPose { tick, lift, .. } => SpellPolicy::CasterPose {
            at: active + tick,
            pose: None,
            lift: lift.map(|lift| resonance_battle::SpellLift {
                height: lift.lift_height(tick),
                rise_until: active + lift.rise_until,
                fall_at: active + lift.fall_tick,
            }),
        },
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
            benefits: vec![resonance_battle::SpellBenefit::Stop(
                pattern.opponent_stop_ticks,
            )],
            targets: resonance_battle::RecoveryTargets::LivingOpponents,
            effect: None,
            effect_placement: Default::default(),
            flash: None,
        });
    }
    if pattern.startup_member != 0 {
        let appearance = resources
            .effects
            .effect_member(bank, pattern.startup_member)?;
        let at = TRANSITION_TICKS + 1;
        // A tracking emitter stays attached to the moving scene or recipient.
        if pattern.origin == SpellOrigin::FollowingTarget
            || !matches!(pattern.policy, PatternPolicy::Static)
        {
            spell.startup.push((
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
    spell.projectiles =
        selected.scheduled_projectiles(resources, active, launches(&pattern.contacts), banks)?;
    place(
        &mut spell,
        active,
        pattern.heading_offset,
        &pattern.contacts,
        &pattern.effects,
        bank,
        resources.effects,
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
                ensure!(
                    !projectile.motion.aim_at_target && projectile.motion.bone_direction.is_none(),
                    "spell contact at tick {} cannot set velocity for projectile {} with aim_at_target or bone_direction",
                    contact.tick,
                    contact.projectile
                );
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
            at: match event.tick {
                Some(tick) => active
                    .checked_add(tick)
                    .context("spell effect tick overflow")?,
                None => active
                    .checked_sub(1)
                    .context("missing effect initialization tick")?,
            },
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
    use crate::battle::recoil;
    use resonance_battle::ResourceId;
    use resonance_content::{battle_scene::SpellRecipe, prepared::Files};
    use std::{path::PathBuf, sync::Arc};

    #[test]
    fn contact_velocity_requires_a_projectile_that_uses_it() -> Result<()> {
        use resonance_battle::{ProjectileBoneDirection, ProjectileDefinition, SpellProjectile};

        let launch = |aim_at_target, bone_direction, velocity| -> Result<_> {
            let mut projectile = ProjectileDefinition::default();
            projectile.motion.aim_at_target = aim_at_target;
            projectile.motion.bone_direction = bone_direction;
            let mut spell = PreparedSpell::new(SpellOrigin::Caster, 10);
            spell
                .projectiles
                .push(SpellProjectile::new(5, Arc::new(projectile)));
            let mut contact = PatternContact::new(4, 2, None);
            contact.velocity = velocity;
            place(
                &mut spell,
                0,
                0.,
                &[contact],
                &[],
                &EffectResource {
                    resource: ResourceId(1),
                    bank: None,
                    members: Vec::new(),
                    models: Default::default(),
                },
                &mut ActionResources::default(),
            )?;
            Ok(spell.projectiles[0].definition.velocity)
        };
        let velocity = [1., 2., 3.];
        assert_eq!(launch(false, None, Some(velocity))?, velocity);
        let bones = ProjectileBoneDirection { from: 1, to: 2 };
        for (target, direction) in [(true, None), (false, Some(bones))] {
            launch(target, direction, None)?;
            let error = launch(target, direction, Some(velocity)).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("tick 4 cannot set velocity for projectile 2")
            );
        }
        Ok(())
    }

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
            selected,
            pattern,
            &[(0, bank), (2, bank), (6, bank)],
            &mut stored_spells::SpellResources {
                files,
                recoil,
                effects: resources,
                sound: &mut |sound| Ok(Some(sound)),
            },
        )
    }

    pub(crate) fn cooked_scene(id: u16) -> Result<(Files, EncounterScene<EffectResource>)> {
        use resonance_content::{battle_scene::document, resources::NativeBindings};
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
        let key = library
            .document::<NativeBindings<document::Definition>>(document::TECHNIQUES)?
            .target(id.into())?;
        let (scene, source_bank) = document::capture(&mut snapshot, key, &diagnostics, &|| false)?;
        let source_bank = source_bank.with_context(|| format!("missing effects for {key}"))?;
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
    #[ignore = "requires cooked Sacrifice at RESONANCE_TEST_ASSETS"]
    fn sacrifice_uses_custom_speed_and_repeated_contact_rows() -> Result<()> {
        let (files, mut selected) = cooked_scene(270)?;
        let scene = Arc::make_mut(&mut selected.choreography);
        let Some(SpellRecipe::FixedPattern(pattern)) = &mut scene.spell_recipe else {
            anyhow::bail!("missing Sacrifice recipe")
        };
        let PatternPolicy::CasterPose {
            lift: Some(lift), ..
        } = &mut pattern.policy
        else {
            anyhow::bail!("missing Sacrifice lift")
        };
        lift.rise_speed = 1.5;
        let burst = lift.rise_until;
        pattern.effects[2].tick = Some(burst + 1);
        pattern.contacts.push(PatternContact {
            offset: [0., 20., 0.],
            ..PatternContact::new(198, 1, Some(0))
        });
        let spell = stored_spells::prepare(
            &files,
            &recoil::Parameters::load(&files)?,
            &selected,
            &selected.bank,
            &selected.bank,
            &mut ActionResources::default(),
            &mut |sound| Ok(Some(sound)),
        )?;
        let resonance_battle::SpellPolicy::CasterPose {
            lift: Some(lift), ..
        } = spell.policy
        else {
            anyhow::bail!("missing prepared lift")
        };
        assert_eq!(lift.height, 180.);
        assert_eq!(
            spell
                .effects
                .iter()
                .map(|effect| effect.at)
                .collect::<Vec<_>>(),
            [61, 61, lift.rise_until, lift.rise_until + 1]
        );
        let [first, second, third] = spell.projectiles.as_slice() else {
            anyhow::bail!("expected three Sacrifice contacts")
        };
        assert!(Arc::ptr_eq(&first.definition, &third.definition));
        assert_eq!(third.at, second.at);
        assert_eq!(
            third.at,
            TRANSITION_TICKS + stored_spells::ACTIVE_START_TICKS + 198 + 1
        );
        assert_eq!(third.origin_offset, [0., 20., 0.]);
        Ok(())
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
