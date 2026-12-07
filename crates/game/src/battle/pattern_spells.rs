//! Bind stored and resident spell patterns to the release clock.
use super::{
    ActionResources, EffectResource,
    stored_spells::{self, CONTACT_INITIALIZATION_TICKS, SpellScene, TRANSITION_TICKS},
};
use anyhow::{Context, Result, ensure};
use resonance_battle::{PreparedSpell, SpellEffect, SpellEffectPlacement, SpellOrigin};
use resonance_content::battle_scene::{PatternContact, PatternEffect, PatternPolicy, PatternSpell};

pub(super) fn prepare(
    selected: &SpellScene,
    pattern: &PatternSpell,
    banks: &[(u8, &EffectResource)],
    resources: &mut stored_spells::SpellResources<'_>,
) -> Result<PreparedSpell> {
    let scene = &selected.choreography;
    let bank = selected.bank.as_ref();
    let mut spell = stored_spells::scene_spell(scene, pattern.origin)?;
    let active = TRANSITION_TICKS + stored_spells::ACTIVE_START_TICKS;
    use resonance_battle::{SpellPolicy, SpellStartup};
    spell.policy = match pattern.policy {
        PatternPolicy::Static => SpellPolicy::Static,
        PatternPolicy::TransferRecovery { .. } => {
            anyhow::bail!("transfer recovery requires a support spell")
        }
        PatternPolicy::CasterPose { tick, lift, .. } => SpellPolicy::CasterPose {
            tick: active + tick,
            gesture: None,
            lift: lift.map(|lift| resonance_battle::SpellLift {
                rise_speed: lift.rise_speed,
                rise_until: active + lift.rise_until,
                fall_tick: active + lift.fall_tick,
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
                tick: at,
                member: appearance,
                placement: SpellEffectPlacement::Scene([0.; 3]),
                deferred: pattern.startup_deferred,
                heading_offset: Some(pattern.heading_offset),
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
    spell.heading_offset = heading_offset;
    let (sin, cos) = heading_offset.to_radians().sin_cos();
    for (shot, contact) in spell.projectiles.iter_mut().zip(contacts) {
        let [x, y, z] = contact.offset;
        let offset = [x * cos + z * sin, y, z * cos - x * sin];
        shot.origin_offset = offset;
        shot.launch = contact.aim;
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
                tick: shot.at - CONTACT_INITIALIZATION_TICKS,
                member: resources.effect_member(bank, member)?,
                placement: SpellEffectPlacement::Scene(offset),
                deferred: true,
                heading_offset: Some(heading_offset),
            });
        }
    }
    for event in effects {
        spell.effects.push(SpellEffect {
            tick: match event.tick {
                Some(tick) => active
                    .checked_add(tick)
                    .context("spell effect tick overflow")?,
                None => active
                    .checked_sub(1)
                    .context("missing effect initialization tick")?,
            },
            member: resources.effect_member(bank, event.member)?,
            placement: event.placement,
            deferred: event.deferred,
            heading_offset: event.heading_offset,
        });
    }
    spell.effects.sort_by_key(|effect| effect.tick);
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use resonance_battle::ResourceId;
    use resonance_battle::SpellLaunch;
    use resonance_content::{battle_scene::SpellRecipe, prepared::Files};
    use std::sync::Arc;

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
                &EffectResource::empty(1),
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

    pub(in crate::battle) enum Entry {
        Scene,
        Pattern,
    }
    use Entry::{Pattern, Scene};
    use resonance_content::diagnostics::Diagnostics;

    pub(in crate::battle) struct Cooked {
        files: Files,
        recoil: resonance_content::battle_recoil::Table,
        scene: SpellScene,
        effects: ActionResources,
        diagnostics: Diagnostics,
    }

    impl Cooked {
        pub(in crate::battle) fn load(id: u16) -> Result<Self> {
            use resonance_content::{battle_scene::document, resources::NativeBindings};
            let library = crate::battle::fixtures::installed_assets()?;
            let mut snapshot = library.snapshot();
            snapshot.read(
                resonance_content::battle_recoil::PATH,
                resonance_content::preparation::JSON_LIMIT,
            )?;
            let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
            let key = library
                .document::<NativeBindings<document::Definition>>(document::TECHNIQUES)?
                .target(id.into())?;
            let (scene, source_bank) =
                document::capture(&mut snapshot, key, &diagnostics, &|| false)?;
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
            Ok(Self {
                recoil: resonance_content::battle_rules::recoil(&files)?,
                files,
                scene: SpellScene {
                    choreography: Arc::new(scene),
                    bank: Arc::new(bank),
                },
                effects: Default::default(),
                diagnostics: Diagnostics::new(true),
            })
        }

        /// Keep edited scene input but start every preparation with empty effect bindings.
        pub(in crate::battle) fn compile(&mut self, entry: Entry) -> Result<PreparedSpell> {
            let bank = self.scene.bank.as_ref();
            self.effects = Default::default();
            let bindings = &mut stored_spells::SpellResources {
                files: &self.files,
                recoil: &self.recoil,
                effects: &mut self.effects,
                sound: &mut |sound| Ok(Some(sound)),
                common: bank,
                techniques: bank,
            };
            match entry {
                Scene => stored_spells::prepare(&self.scene, bindings),
                Pattern => {
                    let scene = &self.scene.choreography;
                    let Some(SpellRecipe::FixedPattern(pattern)) = &scene.spell_recipe else {
                        anyhow::bail!("missing fixed pattern")
                    };
                    pattern.validate_scene(scene)?;
                    super::prepare(
                        &self.scene,
                        pattern,
                        &[(0, bank), (2, bank), (6, bank)],
                        bindings,
                    )
                }
            }
        }

        fn pattern(&mut self) -> &mut PatternSpell {
            let row = Arc::make_mut(&mut self.scene.choreography);
            let Some(SpellRecipe::FixedPattern(pattern)) = &mut row.spell_recipe else {
                panic!("missing fixed pattern")
            };
            pattern
        }

        pub(in crate::battle) fn check_effects(&self) -> Result<()> {
            self.effects.prepare_effects(
                &Default::default(),
                &mut |_| Ok(None),
                &self.diagnostics,
            )?;
            Ok(())
        }
    }

    #[test]
    #[ignore = "requires cooked Sacrifice at RESONANCE_TEST_ASSETS"]
    fn sacrifice_uses_custom_speed_and_repeated_contact_rows() -> Result<()> {
        let mut fixture = Cooked::load(270)?;
        let pattern = fixture.pattern();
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
        let spell = fixture.compile(Scene)?;
        let resonance_battle::SpellPolicy::CasterPose {
            tick,
            lift: Some(lift),
            ..
        } = spell.policy
        else {
            anyhow::bail!("missing prepared lift")
        };
        assert_eq!(lift.lift_height(tick), 180.);
        assert_eq!(
            spell
                .effects
                .iter()
                .map(|effect| effect.tick)
                .collect::<Vec<_>>(),
            [61, 61, lift.rise_until, lift.rise_until + 1]
        );
        let [first, second, third] = spell.projectiles.as_slice() else {
            anyhow::bail!("expected three Sacrifice contacts")
        };
        observe!("shared projectile definition";
            Arc::ptr_eq(&first.definition, &third.definition);
            third.at => second.at;
            third.at => TRANSITION_TICKS + stored_spells::ACTIVE_START_TICKS + 198 + 1;
            third.origin_offset => [0., 20., 0.];
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires cooked Sacred Light at RESONANCE_TEST_ASSETS"]
    fn sacred_light_retains_live_aim_without_a_duplicate_creation_effect() -> Result<()> {
        let mut fixture = Cooked::load(263)?;
        let spell = fixture.compile(Pattern)?;
        assert_eq!(spell.projectiles.len(), 1);
        assert!(matches!(spell.projectiles[0].launch, SpellLaunch::Live));
        assert_eq!(spell.effects.len(), 1);
        fixture.check_effects()
    }

    #[test]
    #[ignore = "requires a full current cook at RESONANCE_TEST_ASSETS"]
    fn prepared_pattern_uses_changed_content_and_rejects_missing_dependencies() -> Result<()> {
        let mut fixture = Cooked::load(252)?;
        let mut rules = resonance_content::battle_rules::recoil(&fixture.files)?;
        rules.guard_speed += 1.;
        let guard_speed = rules.guard_speed;
        fixture.recoil = rules;
        let baseline = fixture.compile(Pattern)?;
        let contact = baseline.projectiles[0].definition.contact.as_ref().unwrap();
        assert_eq!(contact.hit.recoil.guard_speed, guard_speed);
        fixture.check_effects()?;
        assert!(!fixture.diagnostics.has_errors());
        Arc::make_mut(&mut fixture.scene.choreography).duration += 10;
        let pattern = fixture.pattern();
        pattern.heading_offset = 90.;
        pattern.contacts[0].tick += 3;
        pattern.contacts[0].offset = [100., 0., 0.];
        pattern.contacts[0].effect_members = vec![pattern.startup_member];
        let altered = fixture.compile(Pattern)?;
        observe!("edited spell timing";
            altered.duration => baseline.duration + 10;
            altered.camera.unwrap().duration => baseline.camera.unwrap().duration + 10;
            altered.projectiles[0].at => baseline.projectiles[0].at + 3;
            altered.projectiles[0].origin_offset[0].abs() < 0.00001;
            altered.projectiles[0].origin_offset[2] => -100.;
            altered.effects[1].member => altered.effects[0].member;
            altered.effects[1].tick + CONTACT_INITIALIZATION_TICKS => altered.projectiles[0].at;
            matches!(altered.projectiles[0].launch, SpellLaunch::Captured);
            altered.heading_offset => 90.;
        );
        fixture.pattern().contacts[0].effect_members = vec![u16::MAX];
        fixture.compile(Pattern)?;
        assert!(fixture.check_effects().is_err());
        Arc::make_mut(&mut fixture.scene.choreography)
            .projectiles
            .clear();
        assert!(fixture.compile(Pattern).is_err());
        Ok(())
    }
}
