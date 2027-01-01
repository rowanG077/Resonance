use super::tests::{binding, model_scene, play_request, pose, swing};
use super::*;
use crate::BattleClock;
use crate::tests::prelude::*;
use crate::{BattleFrame, BattleResult, EquipmentReplacement, ResourceId, tests::models};

impl Models {
    pub(super) fn hold(&mut self, frame: &mut BattleFrame) -> Result<()> {
        self.advance(frame, BattleClock::Held, false)
    }
}

#[cfg(feature = "test-support")]
#[test]
fn fixture_hidden_defeat_requires_death_and_ends_on_revival() -> Result<()> {
    let body = model_definition(7, [(0, 100.), (1, 100.)]);
    let (mut models, mut frame) = model_scene([Side::Enemy], body)?;
    let restore = ModelRequest::FixtureClock {
        actor: ActorId(0),
        loop_start: 0.,
        elapsed_updates: 0,
        secondary: None,
        defeated_hidden: true,
    };
    frame.model_requests.push(restore.clone());
    assert!(models.hold(&mut frame).is_err());
    frame.actors[0].state.mark_dead();
    frame.model_requests.push(play_request(1, pose(0., 0.5, 0)));
    frame.model_requests.push(restore);
    for _ in 0..10 {
        models.tick(&mut frame, false)?;
        assert!(!frame.models[0].visible);
        let model = models.subject();
        observe!("hidden defeat";
            model.animation.local.iter().all(|joint| joint.clip == 1);
            !model.in_results;
        );
    }
    frame.actors[0].state.hp = 1;
    frame.actors[0].state.availability = ActorAvailability::Active;
    models.tick(&mut frame, false)?;
    assert!(frame.models[0].visible);
    Ok(())
}

resonance_content::scenarios! {
    setup { let mut definition = model_definition(7, [(0, 100.)]); }
    spell_release_animates_caster_attachments_without_advancing_textures_or_peers {
        let initial = definition.initial;
        definition.attach_playbacks(
            [
                WeaponPlayback::Local(initial),
                WeaponPlayback::Owner {
                    offset: 0,
                    fallback: 0,
                    initial,
                },
                WeaponPlayback::Body { offset: 0, initial },
                WeaponPlayback::Rigid,
            ],
            true,
        )?;
        let (mut models, mut frame) = model_scene([Side::Enemy; 2], definition)?;
        models.hold(&mut frame)?;
        let bodies = frame.models.clone();
        let attachments = frame.weapons.clone();
        for tick in 1..=3 {
            frame.update += 1;
            for _ in 0..2 {
                models.advance_phase(
                    &mut frame,
                    BattleClock::SpellTransition,
                    false,
                    UpdatePhase::Complete(Some(ActorId(0))),
                    &[],
                    None,
                )?;
                observe!(format_args!("spell tick {tick}");
                    frame.models[0].frame => bodies[0].frame + tick as f32 * initial.rate;
                    frame.models[1].frame => bodies[1].frame;
                );
                for (weapon, before) in frame.weapons.iter().zip(&attachments) {
                    let advances =
                        weapon.owner == ActorId(0) && weapon.slot.is_some_and(|slot| slot.0 < 3);
                    let delta = if advances {
                        tick as f32 * initial.rate
                    } else {
                        0.
                    };
                    assert_eq!(
                        weapon.frame,
                        before.frame + delta,
                        "{:?} of {:?}",
                        weapon.slot,
                        weapon.owner
                    );
                    assert_eq!(weapon.texture, before.texture);
                }
            }
        }
        models.tick(&mut frame, false)?;
        for (weapon, before) in frame.weapons.iter().zip(&attachments) {
            let from = before.texture.unwrap();
            let to = weapon.texture.unwrap();
            assert_eq!(to.texture, from.texture);
            assert_eq!(to.offset, [from.offset[0] + 0.001, from.offset[1]]);
        }
    }

    action_tint_restores_stage_color_during_hit_stop_but_not_global_pause {
        definition.tint = [61, 60, 58, 255];
        let (mut models, mut frame) = model_scene([Side::Party], definition)?;
        frame.model_requests.push(ModelRequest::Tint {
            actor: ActorId(0),
            color: [64, 0, 0],
        });
        frame.paused_actors.insert(ActorId(0));
        models.hold(&mut frame)?;
        assert_eq!(frame.models[0].tint, [64, 0, 0, 255]);
        for tick in 1_u8..=60 {
            models.tick(&mut frame, false)?;
            let expected = [(64 - tick).max(61), tick.min(60), tick.min(58), 255];
            assert_eq!(frame.models[0].tint, expected);
            models.advance(&mut frame, BattleClock::Running, false)?;
            assert_eq!(frame.models[0].tint, expected);
        }
        assert!(models.subject().tint_flash.is_none());
    }
}

#[test]
fn hit_stop_resumes_actor_before_model_playback() -> Result<()> {
    let mut battle = prepare_actors([Side::Party, Side::Enemy], 1).finish()?;
    battle.show_owner(model_definition(7, [(0, 100.)]))?;
    battle.request_pose(ActorId(0), Some(binding(0)), pose(8.5, 0.5, 0));
    assert_eq!(battle.model_step(Tick, false)?.models[0].frame, 8.5);
    assert_eq!(battle.model_step(Tick, false)?.models[0].frame, 9.);
    battle.actors[0].hit_stop = 2;
    battle.actors[0]
        .reaction
        .contact_feedback(crate::GuardResult::None);
    let origin = battle.actors[0].position;
    // The shake uses the preceding placement, even on a held animation update.
    for (expected, offset) in [(9., 0.), (9., 36.), (9., 0.), (9.5, 28.)] {
        let mut frame = battle.model_step(Tick, false)?;
        observe!(format_args!("hit stop offset {offset}");
            frame.models[0].frame => expected;
            frame.models[0].world[3][0] => origin[0] + offset;
            frame.actors[0].position => origin;
        );
        battle.advance_models(&mut frame, BattleClock::Running, false)?;
        assert_eq!(frame.models[0].frame, expected);
    }
    battle.actors[0].time_stop = 2;
    for expected in [9.5, 10.] {
        assert_eq!(battle.model_step(Tick, false)?.models[0].frame, expected);
    }
    Ok(())
}

fn item(id: u16) -> resonance_content::items::Key {
    resonance_content::items::Key::new(format!("items/test-{id}")).unwrap()
}

fn wardrobe(
    mut body: ModelDefinition,
    strict: bool,
    parts: impl IntoIterator<Item = (u16, Arc<WeaponDefinition>)>,
) -> Result<(Battle, Models)> {
    let mut battle = prepare_actors([Side::Party], 1).finish()?;
    let diagnostics = resonance_content::diagnostics::Diagnostics::new(strict);
    battle.set_diagnostics(diagnostics.clone());
    body.equipment = parts
        .into_iter()
        .map(|(id, part)| (item(id), vec![part]))
        .collect();
    let models = Models::new(battle.actors(), vec![Some(body.into())], diagnostics)?;
    Ok((battle, models))
}

fn equip(battle: &mut Battle, parts: [Option<u16>; 2], raise_defense: bool) -> Result<BattleFrame> {
    let owner = &battle.actors[0];
    let mut attributes = owner.equipment.clone();
    let mut conditions = owner.conditions.clone();
    if raise_defense {
        attributes.stats.defense += 10;
        conditions = Default::default();
    }
    battle.replace_equipment_batch(vec![EquipmentReplacement {
        actor: ActorId(0),
        attributes: attributes.clone(),
        conditions,
        equipment: Some(parts.map(|id| id.map(item))),
    }])?;
    assert_eq!(battle.actors[0].equipment, attributes);
    Ok(battle.publish(Vec::new()))
}

#[test]
fn action_visibility_survives_equipping_a_shield_and_replacing_the_sword() -> Result<()> {
    let owner = ActorId(0);
    let action = ActionId(7);
    let body = model_definition(7, [(0, 100.)]);
    let part = |slot, resource| {
        let layer = body.rigid_layer(resource);
        WeaponDefinition::new(WeaponSlot(slot), 0, vec![layer], vec![]).map(Arc::new)
    };
    let sword = part(0, 1)?;
    let replacement = part(0, 3)?;
    let original = sword.primary_resource();
    let changed = replacement.primary_resource();
    let parts = [(0, sword), (1, part(1, 2)?), (2, replacement)];
    let (mut battle, mut models) = wardrobe(body, true, parts)?;
    let mut frame = equip(&mut battle, [Some(0), None], false)?;
    models.hold(&mut frame)?;
    assert!(frame.weapons[0].visible);
    models.override_action_weapons(owner, action, &[])?;
    models.set_weapon_visibility(owner, Some(WeaponSlot(0)), false)?;
    for (item, expected) in [(0, original), (2, changed)] {
        frame = equip(&mut battle, [Some(item), Some(1)], false)?;
        models.hold(&mut frame)?;
        assert_eq!(frame.weapons[0].resource, expected);
        assert!(!frame.weapons[0].visible);
        assert!(frame.weapons[1].visible);
    }
    models.restore_action_weapons(owner, action);
    models.hold(&mut frame)?;
    assert_eq!(frame.weapons[0].resource, changed);
    assert!(frame.weapons[0].visible);
    Ok(())
}

#[test]
fn equipment_publication_composes_available_art_without_blocking_stats() -> anyhow::Result<()> {
    let owner = ActorId(0);
    let mut model = model_definition(7, [(0, 100.)]);
    model.weapon_fallbacks.insert(0, 0);
    model.skeleton.bones_mut()[0].name = "at01_hand".into();
    use resonance_content::battle_action::ContactAttachments::{BodyBone, Groups};
    let mut anchors = model.contact_anchors(&Groups(vec![0, 1]))?;
    anchors.extend(model.contact_anchors(&BodyBone(0))?);
    let part = |slot, resource, offset| {
        let mut layer = model.rigid_layer(slot);
        let skeleton = &mut layer.skeleton;
        skeleton.bones_mut()[0].name = "at0".into();
        skeleton.bones_mut()[0].bind.translation[0] = offset;
        if slot == 0 {
            let mut tip = skeleton.bones[0].clone();
            tip.bind.translation[0] += 10.;
            skeleton.bones_mut().push(tip);
        }
        layer.resource = ResourceId(resource);
        Arc::new(WeaponDefinition::new(WeaponSlot(slot), 0, vec![layer], vec![]).unwrap())
    };
    let weapon = part(0, 10, 30.);
    let temporary = part(0, 12, 60.);
    let shield = part(1, 11, 20.);
    let (mut battle, mut models) =
        wardrobe(model, true, [(0, weapon.clone()), (1, weapon), (2, shield)])?;
    let contact = swing(anchors, 20, 1., 0., crate::tests::hit());
    let attack = crate::ActionDefinition::timeline(20, 0, [(0, contact)]);
    let mut probe = crate::tests::prepared_action([Side::Party], attack).finish()?;
    probe.start_admitted_action(owner.request(crate::ActionKey(0), owner))?;
    let mut sampled = |models: &Models| -> Result<Vec<f32>> {
        probe.set_models(models.clone());
        probe.idle()?;
        let sequence = probe.actor_sequence(owner).unwrap();
        let mut points = Vec::new();
        for origin in &sequence.melee.as_ref().unwrap().origins {
            let crate::contact::Origin::FrozenBone(point, _) = origin else {
                panic!("equipment contact must retain its sampled point")
            };
            points.push(point[0]);
        }
        Ok(points)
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
        let mut frame = equip(&mut battle, [weapon, arm], false)?;
        models.hold(&mut frame)?;
        if weapon == Some(99) {
            models
                .subject_mut()
                .weapon_visible(Some(WeaponSlot(0)), true)?;
        }
        assert_eq!(sampled(&models)?, positions);
        let slots = frame.weapons.iter().map(|part| part.slot.unwrap().0);
        assert!(slots.eq(expected), "weapon {weapon:?}, arm {arm:?}");
    }
    let mut frame = equip(&mut battle, [Some(1), Some(2)], true)?;
    models.hold(&mut frame)?;
    models
        .subject_mut()
        .weapon_visible(Some(WeaponSlot(0)), false)?;
    let ordinary = models.subject().weapon_frames();
    // A companion can still be holding a normal attack when Unison saves its equipment.
    // Its temporary mask ends at staging, while ordinary visibility survives restoration.
    models.begin_draw_movement(std::slice::from_ref(&frame.actors[0].state), frame.update);
    frame.actors[0]
        .hidden_normal_weapons
        .insert(Some(WeaponSlot(1)));
    models.hold(&mut frame)?;
    assert!(frame.weapons.iter().all(|weapon| !weapon.visible));
    // The ordinary hidden weapon stays hidden while the normal switches the other mesh.
    assert!(!frame.weapons[0].draw_visible());
    assert!(frame.weapons[1].draw_visible());
    models.hold(&mut frame)?;
    assert!(frame.weapons[1].draw_visible());
    frame.update += 1;
    models.begin_draw_movement(std::slice::from_ref(&frame.actors[0].state), frame.update);
    frame.actors[0].hidden_normal_weapons.clear();
    models.hold(&mut frame)?;
    assert!(frame.weapons[1].visible);
    assert!(!frame.weapons[1].draw_visible());
    let action = crate::ActionId(7);
    models.override_action_weapons(owner, crate::ActionId(6), std::slice::from_ref(&temporary))?;
    assert!(models.override_action_weapons(owner, action, &[]).is_err());
    models.begin_unison_weapons();
    assert_eq!(models.subject().weapon_frames(), ordinary);
    frame.actors[0].hidden_normal_weapons.clear();
    // An ingredient may change visibility and equip a weapon before the combined role.
    models.override_action_weapons(owner, action, &[])?;
    models.override_action_weapons(owner, action, std::slice::from_ref(&temporary))?;
    assert_eq!(sampled(&models)?, [60., 70., 0., 20., 0.]);
    let shown = models.subject().weapon_frames();
    assert_eq!(shown[0].resource, ResourceId(12));
    assert!(shown[0].visible);
    assert_eq!(shown[1], ordinary[1]);
    models.restore_action_weapons(owner, action);
    assert_eq!(sampled(&models)?, [30., 40., 0., 20., 0.]);
    assert_eq!(models.subject().weapon_frames(), ordinary);

    models.override_action_weapons(owner, crate::ActionId(8), &[temporary])?;
    // Late retirement of the ingredient cannot strip the combined role's weapon.
    models.restore_action_weapons(owner, action);
    let mut frame = equip(&mut battle, [None, Some(2)], false)?;
    models.hold(&mut frame)?;
    let resources = frame.weapons.iter().map(|weapon| weapon.resource.0);
    assert_eq!(resources.collect::<Vec<_>>(), [12, 11]);
    models.end_unison_weapons();
    assert_eq!(sampled(&models)?, [0., 0., 20., 0.]);
    assert_eq!(models.subject().weapon_frames(), vec![ordinary[1].clone()]);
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
    models.hold(frame)?;
    observe!(frame.models[0].world[3][0] => 20., frame.weapons[0].world[3] => [100., 40., 0., 1.]);

    // A movement visit publishes its new actor position while drawing its pose at the old one.
    frame.combat_active = true;
    let end = [34., 21., -2.];
    models.begin_draw_movement(std::slice::from_ref(&frame.actors[0].state), frame.update);
    frame.actors[0].position = end;
    models.finish_draw_movement(std::slice::from_ref(&frame.actors[0].state));
    for _ in 0..2 {
        models.hold(frame)?;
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
    models.hold(frame)?;
    let carried = &frame.weapons[0];
    assert_eq!(
        carried.world,
        carried.attachment.unwrap().world(&frame.models[0])
    );
    frame.actors[0].position = [120., 0., 0.];
    models.hold(frame)?;
    assert_eq!(frame.models[0].world[3][0], 120.);
    Ok(())
}

#[test]
fn completed_frames_own_pose_requests_holds_flights_and_result_visibility() -> Result<()> {
    let owner = ActorId(0);
    let mut stone = actor(Side::Enemy);
    stone.availability = ActorAvailability::Petrified;
    let mut battle = prepare_actors([actor(Side::Party), stone], 1).finish()?;
    let mut definition = model_definition(7, [(0, 100.), (1, 100.)]);
    definition.initial.rate = 0.5;
    definition.idle_motions[0] = Some(0);
    definition.attach_layer(0, 0, definition.rigid_layer(0))?;
    let definition = Arc::new(definition);
    let mut models = models(battle.actors(), vec![Some(definition); 2])?;
    battle.request_pose(owner, Some(binding(1)), pose(2., 0.5, 0));
    assert!(battle.snapshot().model_requests.is_empty());
    let mut frame = battle.publish(Vec::new());
    observe!(frame.model_requests.len() => 1, battle.publish(Vec::new()).model_requests.is_empty());
    models.hold(&mut frame)?;
    observe!(frame.model_requests.is_empty(), frame.models[0].frame => 2.);
    let held = frame.models.clone();
    for _ in 0..3 {
        models.hold(&mut frame)?;
        assert_eq!(frame.models, held);
    }
    frame.update += 1;
    models.advance(&mut frame, BattleClock::Rescue(owner), false)?;
    observe!(frame.models[0].frame => 2.5, frame.models[1] => held[1]);
    frame.actors[1].availability = ActorAvailability::Active;
    models.tick(&mut frame, false)?;
    assert!(frame.models[1].frame > held[1].frame);

    assert_weapon_placement_during_movement(&mut models, &mut frame)?;

    models.subject_mut().play(binding(1), pose(100., 0.5, 0))?;
    frame.actors[0].activity = crate::Activity::Recovering;
    for _ in 0..3 {
        models.tick(&mut frame, true)?;
        assert_eq!(frame.models[0].clip, 1, "common recovery retains its pose");
    }
    frame.actions.push((crate::ActionId(1), owner, 0));
    models.tick(&mut frame, true)?;
    observe!("pose recovery";
        frame.models[0].clip => 0, "authored action recovery can settle";
        battle.recognize_result() => Some(BattleResult::Victory);
    );
    battle.retire_combat()?;
    battle.reset_result_actor(owner)?;
    battle.hide_result_enemies()?;
    battle.hide_result_weapons(owner)?;
    battle.play_victory_pose(owner, binding(1))?;
    let mut frame = battle.idle()?;
    models.advance(&mut frame, BattleClock::Running, false)?;
    observe!("victory pose";
        frame.models[0].visible;
        frame.models[0].tint => [64, 64, 64, 255];
        frame.models[0].light => Some([150., 300., 200.]);
        !frame.models[1].visible;
        frame.weapons.iter().all(|weapon| !weapon.visible);
        frame.actions.is_empty();
    );
    Ok(())
}

#[test]
fn visual_faults_cannot_reject_committed_equipment() -> Result<()> {
    for strict in [false, true] {
        // A valid model can still fail when attached to a nonexistent joint.
        let body = model_definition(7, [(0, 10.)]);
        let broken = WeaponDefinition::new(WeaponSlot(0), 99, vec![body.rigid_layer(0)], vec![])?;
        let (mut battle, mut models) = wardrobe(body, strict, [(1, broken.into())])?;
        let mut frame = equip(&mut battle, [Some(1), None], true)?;
        let attributes = battle.actors[0].equipment.clone();
        observe!(format_args!("strict visuals {strict}");
            models.hold(&mut frame).is_err() => strict;
            battle.actors[0].equipment => attributes;
            frame.weapons.is_empty();
            !battle.is_diagnostic();
        );
        if !strict {
            assert!(battle.diagnostics().has_errors());
        }
    }
    Ok(())
}

#[test]
fn retained_enemy_finishes_its_defeat_motion_before_darkening() -> Result<()> {
    let mut definition = model_definition(7, [(0, 30.), (1, 2.), (2, 1.), (3, 1.)]);
    definition.tint = [64, 32, 16, 200];
    definition.defeat_appearance = crate::DefeatAppearance::Darken;
    definition.reactions.defeated = Some(1);
    definition.reactions.hurt[0] = Some(2);
    let mut enemy = actor(Side::Enemy);
    enemy.set_vertical_motion(12., -1.);
    enemy.movement.gravity = 0.;
    let mut battle = prepare_actors([enemy, actor(Side::Party), actor(Side::Enemy)], 1).finish()?;
    let victim = ActorId(0);
    battle.show_owner(definition)?;
    battle.enter_contact_death(victim);
    // An independent action can request a later pose on the fatal update.
    battle
        .model_requests
        .push(play_request(3, Default::default()));
    let mut frame = battle.publish(Vec::new());
    battle.advance_models(&mut frame, BattleClock::Running, true)?;
    assert_eq!(frame.models[0].clip, 3);
    for visit in 1..=48 {
        let frame = battle.model_step(Tick, true)?;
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
    let mut definition = model_definition(7, [(0, 30.), (1, 30.), (2, 30.)]);
    definition.tint = [40, 50, 60, 173];
    definition.defeat_appearance = crate::DefeatAppearance::Fade;
    definition.reactions.defeated = Some(1);
    definition.reactions.stagger_get_up = Some(2);
    let (mut models, mut frame) = model_scene([Side::Party], definition)?;
    frame.actors[0].position = [10., 0., 20.];
    frame.actors[0].activity = crate::Activity::Casting { held: true };
    models.advance(&mut frame, BattleClock::Held, true)?;
    observe!("casting";
        frame.models[0].tint => [40, 50, 60, 173];
        frame.models[0].depth_write,
            "authored translucency must still occlude the back-facing outline";
        frame.models[0].light => Some([10., 0., 20.]);
    );
    frame.actors[0].activity = crate::Activity::Idle;
    models.tick(&mut frame, true)?;
    assert_eq!(frame.models[0].light, None);
    frame.actors[0].availability = ActorAvailability::Dead;
    frame.actors[0].activity = crate::Activity::Defeated;
    models.tick(&mut frame, false)?;
    observe!("defeated";
        frame.models[0].clip => 1, "death settles during the ending too";
        frame.models[0].tint => [0, 0, 0, 236];
        !frame.models[0].depth_write, "defeat fading releases depth";
    );
    let held = frame.models[0].clone();
    for _ in 0..30 {
        models.hold(&mut frame)?;
        assert_eq!(frame.models[0], held);
    }
    frame.paused_actors.insert(ActorId(0));
    models.tick(&mut frame, false)?;
    observe!(frame.models[0].tint => [0, 0, 0, 224], frame.models[0].frame => held.frame);
    frame.paused_actors.clear();
    for _ in 0..30 {
        models.tick(&mut frame, false)?;
    }
    observe!(frame.models[0].tint[3] => 0, !frame.models[0].visible);
    frame.actors[0].availability = ActorAvailability::Active;
    frame.actors[0].activity = crate::Activity::GettingUp;
    models.tick(&mut frame, true)?;
    observe!("revived";
        frame.models[0].clip => 2;
        frame.models[0].tint => [40, 50, 60, 173];
        frame.models[0].visible;
        frame.models[0].depth_write, "revival restores body depth";
    );
    frame.model_requests.push(crate::ModelRequest::Result {
        actor: ActorId(0),
        visible: true,
    });
    frame.actors[0].availability = ActorAvailability::Dead;
    frame.actors[0].activity = crate::Activity::Defeated;
    models.advance(&mut frame, BattleClock::Running, false)?;
    observe!("results";
        frame.models[0].clip => 2, "result poses keep ownership";
        frame.models[0].tint => [64, 64, 64, 255];
        frame.models[0].depth_write;
        frame.models[0].light => Some([160., 300., 220.]);
    );
    Ok(())
}
