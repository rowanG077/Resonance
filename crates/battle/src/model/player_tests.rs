use super::*;
use crate::BattleClock;
use crate::WeaponSlot;
use crate::{
    ActorAvailability, BattleInput, BattleResult, EquipmentReplacement, ResourceId, Side,
    tests::{actor, models, prepare_actors},
};

#[cfg(feature = "test-support")]
#[test]
fn fixture_hidden_defeat_requires_death_and_ends_on_revival() -> Result<()> {
    let mut battle = crate::tests::prepared(vec![actor(Side::Enemy)], 1).finish()?;
    let mut models = models(
        battle.actors(),
        [Some(Arc::new(crate::tests::model_definition(
            7,
            [(0, 100.), (1, 100.)],
        )))],
    )?;
    let restore = ModelRequest::FixtureClock {
        actor: ActorId(0),
        loop_start: 0.,
        elapsed_updates: 0,
        secondary: None,
        defeated_hidden: true,
    };
    let mut frame = battle.publish(Vec::new());
    frame.model_requests.push(restore.clone());
    assert!(
        models
            .advance(&mut frame, BattleClock::Held, false)
            .is_err()
    );
    frame.actors[0].state.hp = 0;
    frame.actors[0].state.availability = ActorAvailability::Dead;
    frame.model_requests.push(ModelRequest::Play {
        actor: ActorId(0),
        motion: MotionBinding {
            model: ResourceId(7),
            clip: 1,
        },
        pose: Pose {
            blend: 0,
            ..Default::default()
        },
    });
    frame.model_requests.push(restore);
    for _ in 0..10 {
        frame.update += 1;
        models.advance(&mut frame, BattleClock::Running, false)?;
        assert!(!frame.models[0].visible);
        let model = models.models[0].as_ref().unwrap();
        assert!(matches!(
            model.animation.sampled_clips,
            super::SampledClips::Single(1)
        ));
        assert!(!model.in_results);
    }
    frame.actors[0].state.hp = 1;
    frame.actors[0].state.availability = ActorAvailability::Active;
    frame.update += 1;
    models.advance(&mut frame, BattleClock::Running, false)?;
    assert!(frame.models[0].visible);
    Ok(())
}

#[test]
fn spell_release_animates_caster_attachments_without_advancing_textures_or_peers() -> Result<()> {
    let mut battle = crate::tests::prepared(vec![actor(Side::Enemy); 2], 1).finish()?;
    let mut definition = crate::tests::model_definition(7, [(0, 100.)]);
    let initial = definition.initial;
    for (slot, playback) in [
        crate::WeaponPlayback::Local(initial),
        crate::WeaponPlayback::Owner {
            offset: 0,
            fallback: 0,
            initial,
        },
        crate::WeaponPlayback::Body { offset: 0, initial },
        crate::WeaponPlayback::Rigid,
    ]
    .into_iter()
    .enumerate()
    {
        definition
            .weapons
            .push(Arc::new(crate::WeaponDefinition::new(
                WeaponSlot(slot as u8),
                0,
                vec![crate::WeaponLayerDefinition {
                    resource: ResourceId(8 + slot as u32),
                    skeleton: definition.skeleton.clone(),
                    motions: definition.motions.clone(),
                    playback,
                    secondary_motion: vec![],
                    texture_animation: Some(crate::WeaponTextureAnimation::Scroll {
                        texture: 0,
                        initial: [0, 0],
                        step: [1, 0],
                    }),
                }],
                vec![],
            )?));
    }
    let mut models = models(battle.actors(), vec![Some(Arc::new(definition)); 2])?;
    let mut frame = battle.publish(Vec::new());
    models.advance(&mut frame, BattleClock::Held, false)?;
    let bodies = frame.models.clone();
    let attachments = frame.weapons.clone();
    for tick in 1..=3 {
        frame.update += 1;
        for _ in 0..2 {
            models.advance_with_release(
                &mut frame,
                BattleClock::SpellTransition,
                false,
                Some(ActorId(0)),
                &[],
            )?;
            assert_eq!(
                frame.models[0].frame,
                bodies[0].frame + tick as f32 * initial.rate
            );
            assert_eq!(frame.models[1].frame, bodies[1].frame);
            for (weapon, before) in frame.weapons.iter().zip(&attachments) {
                let expected = before.frame
                    + if weapon.owner == ActorId(0) && weapon.slot.is_some_and(|slot| slot.0 < 3) {
                        tick as f32 * initial.rate
                    } else {
                        0.
                    };
                assert_eq!(
                    weapon.frame, expected,
                    "attachment {:?} of {:?}",
                    weapon.slot, weapon.owner
                );
                assert_eq!(weapon.texture, before.texture);
            }
        }
    }
    frame.update += 1;
    models.advance(&mut frame, BattleClock::Running, false)?;
    for (weapon, before) in frame.weapons.iter().zip(&attachments) {
        let (texture, [u, v]) = before
            .texture
            .as_ref()
            .map(|t| (t.texture, t.offset))
            .unwrap();
        assert_eq!(
            weapon.texture.as_ref().map(|t| (t.texture, t.offset)),
            Some((texture, [u + 0.001, v]))
        );
    }
    Ok(())
}

#[test]
fn action_tint_restores_stage_color_during_hit_stop_but_not_global_pause() -> Result<()> {
    let mut battle = crate::tests::prepared(vec![actor(Side::Party)], 1).finish()?;
    let mut definition = crate::tests::model_definition(7, [(0, 100.)]);
    definition.tint = [61, 60, 58, 255];
    let mut models = models(battle.actors(), [Some(Arc::new(definition))])?;
    battle.model_requests.push(ModelRequest::Tint {
        actor: ActorId(0),
        color: [64, 0, 0],
    });
    let mut frame = battle.publish(Vec::new());
    frame.paused_actors.push(ActorId(0));
    models.advance(&mut frame, BattleClock::Held, false)?;
    assert_eq!(frame.models[0].tint, [64, 0, 0, 255]);
    for tick in 1_u8..=60 {
        frame.update += 1;
        models.advance(&mut frame, BattleClock::Running, false)?;
        let expected = [(64 - tick).max(61), tick.min(60), tick.min(58), 255];
        assert_eq!(frame.models[0].tint, expected);
        models.advance(&mut frame, BattleClock::Running, false)?;
        assert_eq!(frame.models[0].tint, expected);
    }
    assert!(models.models[0].as_ref().unwrap().tint_flash.is_none());
    Ok(())
}

#[test]
fn hit_stop_resumes_actor_before_model_playback() -> Result<()> {
    let step = |battle: &mut crate::Battle| -> Result<crate::BattleFrame> {
        let mut frame = battle.step(BattleInput::default())?;
        battle.advance_models(&mut frame, BattleClock::Running, false)?;
        Ok(frame)
    };
    let mut battle = prepare_actors(vec![actor(Side::Party), actor(Side::Enemy)], 1).finish()?;
    battle.set_models(models(
        battle.actors(),
        [
            Some(Arc::new(crate::tests::model_definition(7, [(0, 100.)]))),
            None,
        ],
    )?);
    battle.request_pose(
        ActorId(0),
        Some(MotionBinding {
            model: ResourceId(7),
            clip: 0,
        }),
        Pose {
            frame: 8.5,
            blend: 0,
            ..Default::default()
        },
    );
    assert_eq!(step(&mut battle)?.models[0].frame, 8.5);
    assert_eq!(step(&mut battle)?.models[0].frame, 9.);
    battle.actors[0].hit_stop = 2;
    battle.actors[0]
        .reaction
        .contact_feedback(crate::GuardResult::None);
    let origin = battle.actors[0].position;
    // The shake uses the preceding placement, even on a held animation update.
    for (expected, offset) in [(9., 0.), (9., 36.), (9., 0.), (9.5, 28.)] {
        let mut frame = step(&mut battle)?;
        assert_eq!(frame.models[0].frame, expected);
        assert_eq!(frame.models[0].world[3][0], origin[0] + offset);
        assert_eq!(frame.actors[0].position, origin);
        battle.advance_models(&mut frame, BattleClock::Running, false)?;
        assert_eq!(frame.models[0].frame, expected);
    }
    battle.actors[0].time_stop = 2;
    for expected in [9.5, 10.] {
        assert_eq!(step(&mut battle)?.models[0].frame, expected);
    }
    Ok(())
}

#[test]
fn equipment_publication_composes_available_art_without_blocking_stats() -> anyhow::Result<()> {
    let owner = ActorId(0);
    let prepared = prepare_actors(vec![actor(Side::Party)], 1);
    let mut model = Arc::new(crate::tests::model_definition(7, [(0, 100.)]));
    let body = Arc::make_mut(&mut model);
    body.weapon_fallbacks.insert(0, 0);
    body.skeleton.bones[0].name = "at01_hand".into();
    use resonance_content::battle_action::ContactAttachments::{BodyBone, Groups};
    let mut anchors = model.contact_anchors(&Groups(vec![0, 1]))?;
    anchors.extend(model.contact_anchors(&BodyBone(0))?);
    let part = |slot, resource, offset| {
        let mut skeleton = model.skeleton.clone();
        skeleton.bones[0].name = "at0".into();
        skeleton.bones[0].bind.translation[0] = offset;
        if slot == 0 {
            let mut tip = skeleton.bones[0].clone();
            tip.bind.translation[0] += 10.;
            skeleton.bones.push(tip);
        }
        Arc::new(crate::WeaponDefinition {
            slot: Some(WeaponSlot(slot)),
            attachment: Some(0),
            effect_interval: None,
            initially_visible: true,
            layers: vec![crate::WeaponLayerDefinition {
                texture_animation: None,
                resource,
                skeleton,
                motions: BTreeMap::new(),
                playback: crate::WeaponPlayback::Rigid,
                secondary_motion: vec![],
            }],
            links: vec![],
        })
    };
    let weapon = part(0, ResourceId(10), 30.);
    let shield = part(1, ResourceId(11), 20.);
    let temporary = part(0, ResourceId(12), 60.);
    let mut battle = prepared.finish()?;
    let mut models = crate::Models::new(
        battle.actors(),
        vec![Some(model.clone())],
        BTreeMap::from([
            ((owner, 0), vec![weapon.clone()]),
            ((owner, 1), vec![weapon]),
            ((owner, 2), vec![shield]),
        ]),
        resonance_content::diagnostics::Diagnostics::new(true),
    )?;
    let swing = Arc::new(crate::MeleeDefinition {
        volume: crate::MeleeVolume::Attached {
            anchors,
            shape: crate::HitShape::Sphere,
            radius: 1.,
            half_height: 0.,
        },
        hit: crate::tests::hit(),
        trail: None,
    });
    let mut probe = crate::tests::prepared(vec![actor(Side::Party)], 20);
    let attack = crate::tests::attack_mut(Arc::make_mut(&mut probe.resources.actions.entries[0]));
    attack.events.push((
        0,
        crate::AttackEvent::Contact {
            definition: swing,
            duration: 20,
        },
    ));
    let mut probe = probe.finish()?;
    probe.start_admitted_action(
        crate::ActionRequest {
            actor: owner,
            action: crate::ActionKey(0),
            target: owner,
        },
        &mut Vec::new(),
    )?;
    let mut sampled = |models: &Models| -> Result<Vec<f32>> {
        probe.set_models(models.clone());
        probe.step(BattleInput::default())?;
        let (_, sequence) = probe.sequences().next().unwrap();
        let window = sequence.melee.as_ref().unwrap();
        Ok(window
            .origins
            .iter()
            .map(|origin| {
                let crate::contact::Origin::FrozenBone(point, _) = origin else {
                    panic!()
                };
                point[0]
            })
            .collect())
    };
    // Slot 0 starts at the fallback hand. Slot 1 has a real body marker.
    // The final explicit body bone stays independent of either weapon.
    assert_eq!(sampled(&models)?, [0., 0., 0.]);
    for (weapon, arm, expected, positions) in [
        (Some(0), Some(2), vec![0, 1], vec![30., 40., 0., 20., 0.]),
        (Some(1), Some(2), vec![0, 1], vec![30., 40., 0., 20., 0.]),
        (Some(1), None, vec![0], vec![30., 40., 0., 0.]),
        (Some(99), Some(2), vec![1], vec![0., 0., 20., 0.]),
        (Some(99), None, vec![], vec![0., 0., 0.]),
    ] {
        battle.replace_equipment_batch(vec![EquipmentReplacement {
            actor: owner,
            attributes: battle.actors[0].equipment.clone(),
            conditions: battle.actors[0].conditions.clone(),
            equipment: Some([weapon, arm]),
        }])?;
        let mut frame = battle.publish(Vec::new());
        models.advance(&mut frame, crate::BattleClock::Held, false)?;
        if weapon == Some(99) {
            models.models[0]
                .as_mut()
                .unwrap()
                .weapon_visible(Some(WeaponSlot(0)), true)?;
        }
        assert_eq!(sampled(&models)?, positions);
        let slots: Vec<_> = frame.weapons.iter().map(|part| part.slot).collect();
        assert_eq!(
            slots,
            expected
                .into_iter()
                .map(|slot| Some(WeaponSlot(slot)))
                .collect::<Vec<_>>()
        );
    }
    let mut attributes = battle.actors[0].equipment.clone();
    attributes.stats.defense += 10;
    battle.replace_equipment_batch(vec![EquipmentReplacement {
        actor: owner,
        attributes: attributes.clone(),
        conditions: Default::default(),
        equipment: Some([Some(1), Some(2)]),
    }])?;
    assert_eq!(battle.actors[0].equipment, attributes);

    let mut frame = battle.publish(Vec::new());
    models.advance(&mut frame, BattleClock::Held, false)?;
    models.models[0]
        .as_mut()
        .unwrap()
        .weapon_visible(Some(WeaponSlot(0)), false)?;
    let ordinary = models.models[0].as_ref().unwrap().weapon_frames();
    // A companion can still be holding a normal attack when Unison saves its equipment.
    // Its temporary mask ends at staging, while ordinary visibility survives restoration.
    models.begin_draw_movement(std::slice::from_ref(&frame.actors[0].state), frame.update);
    frame.actors[0]
        .hidden_normal_weapons
        .insert(Some(WeaponSlot(1)));
    models.advance(&mut frame, BattleClock::Held, false)?;
    assert!(frame.weapons.iter().all(|weapon| !weapon.visible));
    // The ordinary hidden weapon stays hidden while the normal switches the other mesh.
    assert!(!frame.weapons[0].draw_visible());
    assert!(frame.weapons[1].draw_visible());
    models.advance(&mut frame, BattleClock::Held, false)?;
    assert!(frame.weapons[1].draw_visible());
    frame.update += 1;
    models.begin_draw_movement(std::slice::from_ref(&frame.actors[0].state), frame.update);
    frame.actors[0].hidden_normal_weapons.clear();
    models.advance(&mut frame, BattleClock::Held, false)?;
    assert!(frame.weapons[1].visible);
    assert!(!frame.weapons[1].draw_visible());
    let action = crate::ActionId(7);
    models.override_action_weapons(owner, crate::ActionId(6), std::slice::from_ref(&temporary))?;
    assert!(models.override_action_weapons(owner, action, &[]).is_err());
    models.begin_unison_weapons();
    assert_eq!(models.models[0].as_ref().unwrap().weapon_frames(), ordinary);
    frame.actors[0].hidden_normal_weapons.clear();
    // An ingredient may change visibility and equip a weapon before the combined role.
    models.override_action_weapons(owner, action, &[])?;
    models.override_action_weapons(owner, action, std::slice::from_ref(&temporary))?;
    assert_eq!(sampled(&models)?, [60., 70., 0., 20., 0.]);
    let shown = models.models[0].as_ref().unwrap().weapon_frames();
    assert_eq!(shown[0].resource, ResourceId(12));
    assert!(shown[0].visible);
    assert_eq!(shown[1], ordinary[1]);
    models.restore_action_weapons(owner, action);
    assert_eq!(sampled(&models)?, [30., 40., 0., 20., 0.]);
    assert_eq!(models.models[0].as_ref().unwrap().weapon_frames(), ordinary);

    models.override_weapons(owner, &[temporary])?;
    battle.replace_equipment_batch(vec![EquipmentReplacement {
        actor: owner,
        attributes: battle.actors[0].equipment.clone(),
        conditions: battle.actors[0].conditions.clone(),
        equipment: Some([None, Some(2)]),
    }])?;
    let mut frame = battle.publish(Vec::new());
    models.advance(&mut frame, BattleClock::Held, false)?;
    assert_eq!(
        frame
            .weapons
            .iter()
            .map(|weapon| weapon.resource)
            .collect::<Vec<_>>(),
        [ResourceId(12), ResourceId(11)]
    );
    models.end_unison_weapons();
    assert_eq!(sampled(&models)?, [0., 0., 20., 0.]);
    assert_eq!(
        models.models[0].as_ref().unwrap().weapon_frames(),
        vec![ordinary[1].clone()]
    );
    models.end_unison_weapons();
    Ok(())
}

fn assert_weapon_placement_during_movement(
    models: &mut Models,
    frame: &mut crate::BattleFrame,
) -> Result<()> {
    let owner = frame.models[0].actor;
    let previous_placement = frame.models[0].world;
    let start = [20., 0., 0.];
    frame.actors[0].position = start;
    frame.weapon_flights.push(crate::WeaponFlightFrame {
        owner,
        slot: WeaponSlot(0),
        position: [100., 40., 0.],
        direction: [1., 0., 0.],
    });
    models.advance(frame, BattleClock::Held, false)?;
    assert_eq!(frame.models[0].world[3][0], 20.);
    assert_eq!(frame.weapons[0].world[3], [100., 40., 0., 1.]);

    // A movement visit publishes its new actor position while drawing its pose at the old one.
    frame.combat_active = true;
    let end = [34., 21., -2.];
    models.begin_draw_movement(std::slice::from_ref(&frame.actors[0].state), frame.update);
    frame.actors[0].position = end;
    models.finish_draw_movement(std::slice::from_ref(&frame.actors[0].state));
    for _ in 0..2 {
        models.advance(frame, BattleClock::Held, false)?;
        assert_eq!(frame.actors[0].position, end);
        assert_eq!(&models.body_placements()[0].unwrap()[3][..3], &end);
        assert_eq!(&frame.models[0].world[3][..3], &start);
        assert_eq!(frame.weapons[0].world[3], [100., 40., 0., 1.]);
    }
    let [x, y, z, _] = frame.weapons[0].world[0];
    assert!(glam::Vec3::new(x, y, z).distance(glam::Vec3::NEG_Z) < 0.0001);
    let hand = models
        .weapon_hand(owner, WeaponSlot(0), Some(previous_placement))
        .unwrap();
    let [x, y, z, _] = WeaponAttachment::Bone(0).world(&frame.models[0])[3];
    assert_eq!(hand, [x - 20., y, z]);
    assert_ne!(hand, [100., 40., 0.]);
    frame.weapon_flights.clear();
    models.advance(frame, BattleClock::Held, false)?;
    let carried = &frame.weapons[0];
    assert_eq!(
        carried.world,
        carried.attachment.unwrap().world(&frame.models[0])
    );
    frame.actors[0].position = [120., 0., 0.];
    models.advance(frame, BattleClock::Held, false)?;
    assert_eq!(frame.models[0].world[3][0], 120.);
    Ok(())
}

#[test]
fn completed_frames_own_pose_requests_holds_flights_and_result_visibility() -> Result<()> {
    let owner = ActorId(0);
    let mut stone = actor(Side::Enemy);
    stone.availability = ActorAvailability::Petrified;
    let mut battle = prepare_actors(vec![actor(Side::Party), stone], 1).finish()?;
    let mut definition = crate::tests::model_definition(7, [(0, 100.), (1, 100.)]);
    definition.initial.rate = 0.5;
    definition.idle_motions[0] = Some(0);
    definition.weapons.push(Arc::new(WeaponDefinition {
        slot: Some(WeaponSlot(0)),
        attachment: Some(0),
        effect_interval: None,
        initially_visible: true,
        layers: vec![WeaponLayerDefinition {
            texture_animation: None,
            resource: ResourceId(8),
            skeleton: definition.skeleton.clone(),
            motions: BTreeMap::new(),
            playback: WeaponPlayback::Rigid,
            secondary_motion: vec![],
        }],
        links: vec![],
    }));
    let definition = Arc::new(definition);
    let mut models = models(battle.actors(), vec![Some(definition); 2])?;
    battle.request_pose(
        owner,
        Some(MotionBinding {
            model: ResourceId(7),
            clip: 1,
        }),
        Pose {
            frame: 2.,
            blend: 0,
            ..Default::default()
        },
    );
    assert!(battle.snapshot().model_requests.is_empty());
    let mut frame = battle.publish(Vec::new());
    assert_eq!(frame.model_requests.len(), 1);
    assert!(battle.publish(Vec::new()).model_requests.is_empty());
    models.advance(&mut frame, BattleClock::Held, false)?;
    assert!(frame.model_requests.is_empty());
    assert_eq!(frame.models[0].frame, 2.);
    let held = frame.models.clone();
    for _ in 0..3 {
        models.advance(&mut frame, BattleClock::Held, false)?;
        assert_eq!(frame.models, held);
    }
    frame.update += 1;
    models.advance(&mut frame, BattleClock::Rescue(owner), false)?;
    assert_eq!(frame.models[0].frame, 2.5);
    assert_eq!(frame.models[1], held[1]);
    frame.actors[1].availability = ActorAvailability::Active;
    frame.update += 1;
    models.advance(&mut frame, BattleClock::Running, false)?;
    assert!(frame.models[1].frame > held[1].frame);

    assert_weapon_placement_during_movement(&mut models, &mut frame)?;

    models.models[0].as_mut().unwrap().play(
        MotionBinding {
            model: ResourceId(7),
            clip: 1,
        },
        100.,
        0.5,
        false,
        0,
    )?;
    frame.actors[0].activity = crate::Activity::Recovering;
    for _ in 0..3 {
        frame.update += 1;
        models.advance(&mut frame, BattleClock::Running, true)?;
        assert_eq!(frame.models[0].clip, 1, "common recovery retains its pose");
    }
    frame.actions.push((crate::ActionId(1), owner, 0));
    frame.update += 1;
    models.advance(&mut frame, BattleClock::Running, true)?;
    assert_eq!(
        frame.models[0].clip, 0,
        "authored action recovery can settle"
    );

    assert_eq!(battle.recognize_result(), Some(BattleResult::Victory));
    battle.retire_combat()?;
    battle.reset_result_actor(owner)?;
    battle.hide_result_enemies()?;
    battle.hide_result_weapons(owner)?;
    battle.play_victory_pose(
        owner,
        MotionBinding {
            model: ResourceId(7),
            clip: 1,
        },
    )?;
    let mut frame = battle.step(BattleInput::default())?;
    models.advance(&mut frame, BattleClock::Running, false)?;
    assert!(frame.models[0].visible);
    assert_eq!(frame.models[0].tint, [64, 64, 64, 255]);
    assert_eq!(frame.models[0].light, Some([150., 300., 200.]));
    assert!(!frame.models[1].visible);
    assert!(frame.weapons.iter().all(|weapon| !weapon.visible));
    assert!(frame.actions.is_empty());
    Ok(())
}

#[test]
fn visual_faults_cannot_reject_committed_equipment() -> Result<()> {
    for strict in [false, true] {
        let mut battle = prepare_actors(vec![actor(Side::Party)], 1).finish()?;
        let definition = Arc::new(crate::tests::model_definition(7, [(0, 10.)]));
        let broken = Arc::new(WeaponDefinition {
            slot: Some(WeaponSlot(0)),
            attachment: Some(99),
            effect_interval: None,
            initially_visible: true,
            layers: vec![],
            links: vec![],
        });
        let diagnostics = resonance_content::diagnostics::Diagnostics::new(strict);
        battle.set_diagnostics(diagnostics.clone());
        let mut models = Models::new(
            battle.actors(),
            vec![Some(definition)],
            BTreeMap::from([((ActorId(0), 1), vec![broken])]),
            diagnostics.clone(),
        )?;
        let mut attributes = battle.actors[0].equipment.clone();
        attributes.stats.defense += 10;
        battle.replace_equipment_batch(vec![EquipmentReplacement {
            actor: ActorId(0),
            attributes: attributes.clone(),
            conditions: Default::default(),
            equipment: Some([Some(1), None]),
        }])?;
        let mut frame = battle.publish(Vec::new());
        assert_eq!(
            models
                .advance(&mut frame, BattleClock::Held, false)
                .is_err(),
            strict
        );
        assert_eq!(battle.actors[0].equipment, attributes);
        assert!(frame.weapons.is_empty());
        assert!(!battle.is_diagnostic());
        if !strict {
            assert!(diagnostics.has_errors());
        }
    }
    Ok(())
}

#[test]
fn retained_enemy_finishes_its_defeat_motion_before_darkening() -> Result<()> {
    let mut definition = crate::tests::model_definition(7, [(0, 30.), (1, 2.), (2, 1.), (3, 1.)]);
    let resource = definition.resource;
    definition.tint = [64, 32, 16, 200];
    definition.defeat_appearance = crate::DefeatAppearance::Darken;
    definition.reactions.defeated = Some(1);
    definition.reactions.hurt[0] = Some(2);
    let mut enemy = actor(Side::Enemy);
    enemy.position[1] = 12.;
    enemy.movement.vertical = -1.;
    enemy.movement.gravity = 0.;
    let mut battle =
        prepare_actors(vec![enemy, actor(Side::Party), actor(Side::Enemy)], 1).finish()?;
    let victim = ActorId(0);
    battle.set_models(models(
        battle.actors(),
        [Some(Arc::new(definition)), None, None],
    )?);
    battle.enter_contact_death(victim, &mut Vec::new());
    // An independent action can request a later pose on the fatal update.
    battle.model_requests.push(ModelRequest::Play {
        actor: victim,
        motion: MotionBinding {
            model: resource,
            clip: 3,
        },
        pose: Default::default(),
    });
    let mut frame = battle.publish(Vec::new());
    battle.advance_models(&mut frame, BattleClock::Running, true)?;
    assert_eq!(frame.models[0].clip, 3);
    for visit in 1..=48 {
        let mut frame = battle.step(BattleInput::default())?;
        battle.advance_models(&mut frame, BattleClock::Running, true)?;
        let expected = match visit {
            1 => (11., 3, [64, 32, 16, 200]),
            11 => (1., 3, [64, 32, 16, 200]),
            12 => (0., 3, [63, 31, 15, 200]), // Touchdown with finished airborne motion.
            13 => (0., 1, [62, 30, 14, 200]), // Collapse replaces the finished motion.
            14 | 29 => (0., 1, [64, 32, 16, 200]),
            30 => (0., 1, [63, 31, 15, 200]),
            45.. => (0., 1, [48, 24, 12, 200]),
            _ => continue,
        };
        let body = &frame.models[0];
        assert_eq!(
            (frame.actors[0].position[1], body.clip, body.tint),
            expected
        );
    }
    Ok(())
}

#[test]
fn appearance_follows_casting_defeat_holds_revival_and_results() -> Result<()> {
    let mut definition = crate::tests::model_definition(7, [(0, 30.), (1, 30.), (2, 30.)]);
    definition.tint = [40, 50, 60, 173];
    definition.defeat_appearance = crate::DefeatAppearance::Fade;
    definition.reactions.defeated = Some(1);
    definition.reactions.stagger_get_up = Some(2);
    let battle = prepare_actors(vec![actor(Side::Party)], 1).finish()?;
    let mut models = models(battle.actors(), [Some(Arc::new(definition))])?;
    let mut frame = battle.snapshot();
    frame.actors[0].position = [10., 0., 20.];
    frame.actors[0].activity = crate::Activity::Casting { held: true };
    models.advance(&mut frame, BattleClock::Held, true)?;
    assert_eq!(frame.models[0].tint, [40, 50, 60, 173]);
    assert!(
        frame.models[0].depth_write,
        "authored translucency must still occlude the back-facing outline"
    );
    assert_eq!(frame.models[0].light, Some([10., 0., 20.]));
    frame.actors[0].activity = crate::Activity::Idle;
    frame.update += 1;
    models.advance(&mut frame, BattleClock::Running, true)?;
    assert_eq!(frame.models[0].light, None);
    frame.actors[0].availability = ActorAvailability::Dead;
    frame.actors[0].activity = crate::Activity::Defeated;
    frame.update += 1;
    models.advance(&mut frame, BattleClock::Running, false)?;
    assert_eq!(
        frame.models[0].clip, 1,
        "death settles during the ending too"
    );
    assert_eq!(frame.models[0].tint, [0, 0, 0, 236]);
    assert!(!frame.models[0].depth_write, "defeat fading releases depth");
    let held = frame.models[0].clone();
    for _ in 0..30 {
        models.advance(&mut frame, BattleClock::Held, false)?;
        assert_eq!(frame.models[0], held);
    }
    frame.paused_actors.push(ActorId(0));
    frame.update += 1;
    models.advance(&mut frame, BattleClock::Running, false)?;
    assert_eq!(frame.models[0].tint, [0, 0, 0, 224]);
    assert_eq!(frame.models[0].frame, held.frame);
    frame.paused_actors.clear();
    for _ in 0..30 {
        frame.update += 1;
        models.advance(&mut frame, BattleClock::Running, false)?;
    }
    assert_eq!(frame.models[0].tint[3], 0);
    assert!(!frame.models[0].visible);
    frame.actors[0].availability = ActorAvailability::Active;
    frame.actors[0].activity = crate::Activity::GettingUp;
    frame.update += 1;
    models.advance(&mut frame, BattleClock::Running, true)?;
    assert_eq!(frame.models[0].clip, 2);
    assert_eq!(frame.models[0].tint, [40, 50, 60, 173]);
    assert!(frame.models[0].visible);
    assert!(frame.models[0].depth_write, "revival restores body depth");
    frame.model_requests.push(crate::ModelRequest::Result {
        actor: ActorId(0),
        visible: true,
    });
    frame.actors[0].availability = ActorAvailability::Dead;
    frame.actors[0].activity = crate::Activity::Defeated;
    models.advance(&mut frame, BattleClock::Running, false)?;
    assert_eq!(frame.models[0].clip, 2, "result poses keep ownership");
    assert_eq!(frame.models[0].tint, [64, 64, 64, 255]);
    assert!(frame.models[0].depth_write);
    assert_eq!(frame.models[0].light, Some([160., 300., 220.]));
    Ok(())
}
