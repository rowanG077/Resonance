use super::SorcerersRing as Ability;
use super::*;
use crate::{Actor, Animation, AnimationClip, EventRuntime, ModelResource, ResourceLibrary};
use resonance_content::field::ServiceMotion;
use resonance_content::test_support::solid_box;
use std::sync::Arc;
use symphonia_script::{NativeCall, Program, scenario};

use crate::menu_fixture as source;

fn data() -> Arc<resonance_content::session::SessionData> {
    static SOURCE: std::sync::OnceLock<Arc<resonance_content::session::SessionData>> =
        std::sync::OnceLock::new();
    SOURCE
        .get_or_init(|| {
            let (_, library) = source::library_with(|root| {
                source::write(root, "models/field/bomb/model.jsonc", &serde_json::json!({"parts":[]}))?;
                source::write(root, "models/field/leader/model.jsonc", &serde_json::json!({
                    "character":source::character(1),"parts":[{"mesh":"models/field/leader/model.glb"}]
                }))?;
                source::write(root, "costumes/test-1/costume.jsonc", &serde_json::json!({
                    "character":source::character(1),"field":"models/field/leader"
                }))?;
                let ring = resonance_content::items::Key::new("items/sorcerers-ring")?;
                source::write(
                    root,
                    &ring.entry_path(),
                    &serde_json::json!({"category":"key_item"}),
                )?;
                let mut bindings: std::collections::BTreeMap<_, _> = (1..=7)
                    .map(|id| (id.to_string(), source::item(id)))
                    .collect();
                bindings.insert(ITEM.to_string(), ring);
                source::write(root, "bindings/items.jsonc", &bindings)
            })
            .unwrap();
            let data =
                resonance_content::session::SessionData::load(&source::files(&library).unwrap())
                    .unwrap();
            Arc::new(data)
        })
        .clone()
}

fn field(ability: Ability, callback: Option<(u32, &str)>) -> EventRuntime {
    field_registry(
        ability,
        &callback
            .into_iter()
            .map(|(key, body)| (0, key, body))
            .collect::<Vec<_>>(),
    )
}
fn field_registry(ability: Ability, registry: &[(u32, u32, &str)]) -> EventRuntime {
    let base = 4 + registry.len() * 6;
    let mut header = format!(
        ".code_base {base}\n.word {base}\n.word 0\n.word 0\n.word {}\n",
        registry.len()
    );
    let mut body = "end\n".to_string();
    let mut pc = 1;
    for &(kind, key, code) in registry {
        header += &format!(
            ".word 0\n.word {kind}\n.word {}\n.word {}\n.word 0\n.word {pc}\n",
            key >> 16,
            key & 65535
        );
        let encoded = scenario::assemble(&format!(
            ".scenario\n.code_base 4\n.word 4\n.word 0\n.word 0\n.word 0\n{code}"
        ))
        .unwrap();
        pc += encoded.len() / 2 - 4;
        body += code;
    }
    let source = scenario::assemble(&format!(".scenario\n{header}{body}")).unwrap();
    let clip = || AnimationClip {
        duration_ticks: 30,
        attachments: None,
    };
    let data = data();
    let namespace = data.namespace.as_ref().unwrap().clone();
    let owner = namespace
        .native_key::<resonance_content::characters::Entry>(1)
        .unwrap();
    let ring = namespace
        .native_key::<resonance_content::items::Entry>(u32::from(ITEM))
        .unwrap();
    let mut resources = ResourceLibrary {
        library: Some(namespace),
        session_data: Some(data.clone()),
        ..Default::default()
    };
    let models = resources
        .namespace()
        .unwrap()
        .catalogue::<resonance_content::field::document::Model>()
        .unwrap();
    let leader_key =
        resonance_content::field::document::ModelKey::new("models/field/leader").unwrap();
    let leader = u32::try_from(models.resolve(&leader_key).unwrap()).unwrap();
    let bomb = u32::try_from(
        models
            .resolve(
                &resonance_content::field::document::ModelKey::new("models/field/bomb").unwrap(),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(leader, 1, "fixture actor helpers use the leader model");
    resources.models.insert(
        leader,
        ModelResource {
            key: Some(leader_key),
            character: Some(owner.clone()),
            service_motions: [(
                ServiceMotion::CastRing,
                Animation {
                    source: crate::animation::AnimationSource::Resource,
                    ..Animation::new(77, 9, 30, 0)
                },
            )]
            .into(),
            clips: [
                (crate::animation::slot::IDLE, clip()),
                (crate::animation::slot::WALK, clip()),
                (crate::animation::slot::STAGGER, clip()),
            ]
            .into(),
            ..Default::default()
        },
    );
    resources.models.insert(bomb, ModelResource::default());
    resources.bindings.insert(
        resonance_content::field::RING_BOMB_RESOURCE as i32,
        (crate::ResourceKind::Model, bomb),
    );
    resources.bindings.insert(
        resonance_content::field::RING_BEAM_RESOURCE as i32,
        (crate::ResourceKind::Model, leader),
    );
    resources.animations.insert(77, [(9, clip())].into());
    let mut events = EventRuntime::new(
        Arc::new(Program::decode(&source).unwrap()),
        Arc::new(resources),
    )
    .unwrap();
    events.world.ring_scenery = if ability == Ability::Bomb {
        resonance_content::field::RingScenery::Bomb
    } else {
        resonance_content::field::RingScenery::Sunlight
    };
    events.world.controlled_actor = 1;
    events.world.input_enabled = true;
    let mut actor = Actor::new(1, [0.; 3]);
    actor.character = Some(owner);
    actor.party_member = true;
    actor.animation = Some(Animation::new(1, crate::animation::slot::IDLE, 30, 0));
    events.world.insert_actor(1, actor);
    let mut party = crate::party::Party::new(&data, Default::default()).unwrap();
    party.items.insert(ring, 1);
    party.members[0].tp = 100;
    party.travel.sorcerers_ring = ability;
    party.travel.ring_timer = 2000;
    events.world.party = Some(party);
    events
}
fn cast(ability: Ability) -> EventRuntime {
    let mut events = field(ability, None);
    events.activate_ring(true).unwrap();
    events
}

#[test]
fn sliding_surface_prevents_ring_activation_even_at_rest() {
    let mut events = field(Ability::Fire, None);
    events.world.actors.get_mut(&1).unwrap().ground_attributes =
        resonance_content::field::SLIDING_SURFACE;
    events.activate_ring(true).unwrap();
    assert!(events.player_has_control());
    events.world.actors.get_mut(&1).unwrap().ground_attributes = 0;
    events.activate_ring(true).unwrap();
    assert!(!events.player_has_control());
}
fn steps(events: &mut EventRuntime, count: u32) {
    for _ in 0..count {
        events.step().unwrap();
    }
}
fn enemy(position: [f32; 3]) -> Actor {
    let mut actor = Actor::new(1, position);
    actor.autonomy = Some(crate::Autonomy::new(
        crate::Behavior::Stationary,
        0.,
        position,
    ));
    actor.enemy = Some(crate::Enemy {
        event: 0,
        behavior: 0,
        normal_speed: 0.,
        alert_speed: 0.,
        random_turns: 0,
        alert_response: 0,
        sight_angle: 0.,
        sight_distance: 0.,
        alerted: false,
        event_parameters: Default::default(),
        pause_ticks: 0,
        pause_outside_view: false,
        script_flag: false,
        reaction: crate::effect::StunEffect::None,
    });
    actor
}
fn wall(events: &mut EventRuntime, front: f32) {
    let mut actor = Actor::empty([0.; 3]);
    actor.native_resource = Some(resonance_content::field::SCENERY_RESOURCE_BASE);
    actor.model_collision = Some(solid_box([-100., front - 1., 0.], [100., front, 300.]));
    events.world.insert_actor(3, actor);
}

#[test]
fn delayed_casts_keep_the_shared_particle_pulse_phase() {
    let births = |delay| {
        let mut events = field(Ability::Darkness, None);
        steps(&mut events, delay);
        events.activate_ring(true).unwrap();
        let mut ticks = Vec::new();
        while events.tick() < 40 {
            events.step().unwrap();
            if events
                .world
                .billboards
                .values()
                .any(|p| p.born == events.tick())
            {
                ticks.push(events.world.effect_tick);
            }
        }
        ticks
    };
    let first = births(0);
    for delay in 1..4 {
        let later = births(delay);
        let start = *later.first().expect("cast should emit particles");
        assert_eq!(
            first
                .iter()
                .copied()
                .filter(|tick| *tick >= start)
                .collect::<Vec<_>>(),
            later
        );
    }
}

#[test]
fn darkness_keeps_a_visible_cloud_when_it_hits_something_immediately() {
    let callback = format!(
        "push.s16 321\ncalc 0\narg\nproc {}\nend\n",
        NativeCall::SetEventBit as u8
    );
    for barrier in [false, true] {
        let mut events = field(Ability::Darkness, Some((CALLBACK, &callback)));
        if barrier {
            wall(&mut events, -21.);
        } else {
            events.world.insert_actor(2, Actor::new(1, [0., -63., 0.]));
        }
        for _ in 0..2 {
            events.world.event_flags.remove(&321);
            events.activate_ring(true).unwrap();
            steps(&mut events, 30);
            assert!(
                events
                    .world
                    .billboards
                    .values()
                    .any(|p| { p.rgba[..3] == [0, 0, 0] && p.size[0] >= 40. && p.size[1] >= 40. }),
                "an immediate hit must still leave a visible darkness cloud"
            );
            assert_eq!(events.world.event_flags.contains(&321), !barrier);
            steps(&mut events, 300);
            assert!(events.world.billboards.is_empty());
            assert!(events.player_has_control());
        }
    }
}

#[test]
fn every_projectile_emits_expires_and_restores_control() {
    for ability in [
        Ability::Fire,
        Ability::Water,
        Ability::Wind,
        Ability::LongRangeFire,
        Ability::Mana,
        Ability::Lightning(LightningColor::Blue),
        Ability::Ice,
        Ability::Darkness,
    ] {
        let mut events = cast(ability);
        assert!(!events.player_has_control());
        let mut emitted = false;
        for _ in 0..400 {
            events.step().unwrap();
            emitted |= !events.world.billboards.is_empty();
        }
        assert!(emitted, "{ability:?}");
        assert!(events.world.billboards.is_empty());
        assert!(events.player_has_control());
        assert!(!events.world.actors[&1].scripted_animation);
        assert_eq!(
            events.world.actors[&1].animation.as_ref().unwrap().slot,
            crate::animation::slot::IDLE
        );
        assert_eq!(
            events.world.party.as_ref().unwrap().members[0].tp,
            if ability == Ability::Mana { 90 } else { 100 }
        );
    }
}
#[test]
fn orb_pause_freezes_movement_interactions_and_expiry_together() {
    for kind in [ElectricOrbKind::Sylvarant, ElectricOrbKind::Tethealla] {
        let mut events = cast(Ability::ElectricOrb(kind));
        steps(&mut events, 12);
        let position = events.world.billboards.values().last().unwrap().position;
        events.world.mapped_input_disabled = true;
        events.world.insert_actor(2, enemy(position));
        steps(&mut events, 400);
        assert_eq!(
            events.world.actors[&2].enemy.as_ref().unwrap().pause_ticks,
            0
        );
        events.world.mapped_input_disabled = false;
        steps(&mut events, 2);
        assert!(events.world.actors[&2].enemy.as_ref().unwrap().pause_ticks > 0);
        steps(&mut events, 400);
        assert!(events.player_has_control());
    }
}

#[test]
fn activated_orbs_keep_animating_while_the_power_source_pauses_input() {
    for kind in [ElectricOrbKind::Sylvarant, ElectricOrbKind::Tethealla] {
        for delay in [0, 1] {
            let wait = if delay == 0 {
                String::new()
            } else {
                format!(
                    "push.s8 0\ncalc 0\narg\npush.s8 {delay}\ncalc 0\narg\nproc {}\n",
                    NativeCall::YieldCommand as u8,
                )
            };
            let callback = format!("{wait}proc {}\nend\n", NativeCall::DisableMappedInput as u8);
            let mut events = field(Ability::ElectricOrb(kind), Some((CALLBACK, &callback)));
            events.world.insert_actor(2, Actor::new(1, [0., -180., 0.]));
            events.activate_ring(true).unwrap();
            for _ in 0..40 {
                events.step().unwrap();
                if events.world.mapped_input_disabled {
                    break;
                }
            }
            assert!(events.world.mapped_input_disabled);
            for _ in 0..60 {
                events.step().unwrap();
                assert!(
                    events
                        .world
                        .billboards
                        .values()
                        .any(|p| { p.recipe == crate::effect::ELECTRIC_ARC_SPRITE }),
                    "{kind:?} orb disappeared during activation (pause delay {delay})"
                );
            }
            events.world.mapped_input_disabled = false;
            events.world.input_enabled = true;
            steps(&mut events, 400);
            assert!(events.world.billboards.is_empty());
            assert!(events.player_has_control());
        }
    }
}
#[test]
fn scene_cancellation_or_caster_removal_retires_particles() {
    for remove_caster in [false, true] {
        let mut events = cast(Ability::Fire);
        steps(&mut events, 12);
        assert!(!events.world.billboards.is_empty());
        if remove_caster {
            events.world.remove_actor(1);
            events.step().unwrap();
        } else {
            events.cancel();
            assert!(!events.world.actors[&1].scripted_animation);
            assert_eq!(
                events.world.actors[&1].animation.as_ref().unwrap().slot,
                crate::animation::slot::IDLE
            );
        }
        assert!(events.world.billboards.is_empty());
    }
}

#[test]
fn model_barriers_follow_live_transforms_and_the_ring_contact_mask() {
    for (scale, offset, masked, blocks) in [
        (100, 0., false, false),
        (200, 0., false, true),
        (200, 200., false, false),
        (200, 0., true, false),
    ] {
        let callback = format!(
            "push.s16 321\ncalc 0\narg\nproc {}\nend\n",
            NativeCall::SetEventBit as u8
        );
        let mut events = field(Ability::Fire, Some((CALLBACK, &callback)));
        events
            .world
            .insert_actor(4, Actor::new(1, [-55., -150., 0.]));
        events.activate_ring(true).unwrap();
        let mut prop = Actor::empty([offset, -100., 0.]);
        prop.native_resource = Some(resonance_content::field::SCENERY_RESOURCE_BASE);
        prop.face(90.);
        prop.scale_percent[1] = scale;
        prop.ring_contact_disabled = masked;
        prop.model_collision = Some(solid_box([-20., 20., 0.], [20., 30., 300.]));
        events.world.actors.get_mut(&1).unwrap().position[0] = -55.;
        events.world.insert_actor(2, prop);
        steps(&mut events, 40);
        assert_eq!(events.world.event_flags.contains(&321), !blocks);
    }
}
#[test]
fn walls_prevent_stuns_and_unobstructed_enemies_recover() {
    for (blocked, ability, stuns) in [
        (true, Ability::Fire, false),
        (true, Ability::LongRangeFire, false),
        (false, Ability::Water, false),
        (false, Ability::Fire, true),
        (false, Ability::LongRangeFire, true),
    ] {
        let mut events = cast(ability);
        if blocked {
            wall(&mut events, -100.);
        }
        events.world.insert_actor(2, enemy([0., -200., 0.]));
        steps(&mut events, 40);
        assert_eq!(
            events.world.actors[&2].enemy.as_ref().unwrap().pause_ticks > 0,
            stuns
        );
        if stuns {
            let actor = &events.world.actors[&2];
            let position = actor.position;
            let animation = actor.animation.as_ref().unwrap();
            let start = animation.start_tick;
            let sample = animation.sample(events.tick(), 0, 30.);
            steps(&mut events, 10);
            let actor = &events.world.actors[&2];
            let animation = actor.animation.as_ref().unwrap();
            assert_eq!(actor.position, position);
            assert_eq!(animation.slot, crate::animation::slot::IDLE);
            assert_eq!(animation.start_tick, start);
            assert_eq!(animation.paused_at, None);
            assert_ne!(animation.sample(events.tick(), 0, 30.), sample);
        }
        steps(&mut events, 300);
        assert_eq!(
            events.world.actors[&2].enemy.as_ref().unwrap().pause_ticks,
            0
        );
    }
}

#[test]
fn enemy_pause_retains_the_current_clip_and_resumes_its_decision() {
    for pause in [20, -1] {
        let mut events = field(Ability::Fire, None);
        let mut actor = enemy([0., -200., 0.]);
        actor.autonomy.as_mut().unwrap().behavior = crate::Behavior::enemy(2);
        actor.enemy.as_mut().unwrap().normal_speed = 3.;
        events.world.insert_actor(2, actor);
        events.step().unwrap();
        let actor = events.world.actors.get_mut(&2).unwrap();
        actor.enemy.as_mut().unwrap().pause_ticks = pause;
        let position = actor.position;
        let remaining = actor.autonomy.unwrap().remaining;
        let animation = actor.animation.as_ref().unwrap();
        assert_eq!(animation.slot, crate::animation::slot::WALK);
        let start = animation.start_tick;
        steps(&mut events, 10);
        let actor = &events.world.actors[&2];
        let animation = actor.animation.as_ref().unwrap();
        assert_eq!(actor.position, position);
        assert_eq!(actor.autonomy.unwrap().remaining, remaining);
        assert_eq!(animation.slot, crate::animation::slot::WALK);
        assert_eq!(animation.start_tick, start);
        assert_eq!(animation.paused_at, None);
        let elapsed = animation.elapsed(events.tick(), 0);
        assert!(elapsed > 0.);
        events.world.input_enabled = false;
        steps(&mut events, 5);
        let actor = &events.world.actors[&2];
        assert_eq!(actor.position, position);
        assert_eq!(
            actor.animation.as_ref().unwrap().elapsed(events.tick(), 0),
            elapsed
        );
        events.world.input_enabled = true;
        steps(&mut events, 5);
        let actor = &events.world.actors[&2];
        assert!(actor.animation.as_ref().unwrap().elapsed(events.tick(), 0) > elapsed);
        assert_eq!(
            actor.enemy.as_ref().unwrap().pause_ticks,
            if pause < 0 { -1 } else { 0 }
        );
        let actor = events.world.actors.get_mut(&2).unwrap();
        actor.enemy.as_mut().unwrap().pause_ticks = 0;
        events.step().unwrap();
        assert_ne!(events.world.actors[&2].position, position);
    }
}
#[test]
fn sunlight_callbacks_fire_once_per_cast() {
    let callback = format!(
        "push.s16 321\ncalc 0\narg\nproc {}\nproc {}\nend\n",
        NativeCall::SetEventBit as u8,
        NativeCall::GetEventActor as u8
    );
    for (key, exposure) in [(CALLBACK, 1), (SECONDARY_CALLBACK, 240)] {
        let mut events = field(Ability::Sunlight, Some((key, &callback)));
        events.world.input.held = [crate::input::Button::Ring].into_iter().collect();
        events.activate_ring(true).unwrap();
        assert!(!events.player_has_control());
        assert!(events.world.menu_blocked());
        steps(&mut events, 30);
        assert!(!events.player_has_control());
        assert_eq!(events.world.model_particles.len(), 2);
        assert!(
            events
                .world
                .model_particles
                .values()
                .all(|p| p.resource == 1)
        );
        let mut target = Actor::new(1, [0., -200., 100.]);
        target.role = crate::ActorRole::Interaction;
        events.world.insert_actor(16, target);
        steps(&mut events, exposure + 1);
        assert!(events.world.event_flags.contains(&321));
        assert_eq!(
            events
                .memory()
                .read(0x20, symphonia_script::Width::S32)
                .unwrap(),
            16
        );
        events.world.event_flags.remove(&321);
        let target = events.world.actors.remove(&16).unwrap();
        steps(&mut events, 2);
        events.world.insert_actor(24, target);
        steps(&mut events, exposure + 30);
        assert!(!events.world.event_flags.contains(&321));
        events.world.input.held = Default::default();
        steps(&mut events, 60);
        assert!(events.player_has_control());
        assert!(events.world.model_particles.is_empty());
        assert!(!events.world.menu_blocked());
    }
}

#[test]
fn sunlight_shares_exposure_between_an_obstacles_contact_markers() {
    let callback = format!(
        "push.s16 321\ncalc 0\narg\nproc {}\nend\n",
        NativeCall::SetEventBit as u8,
    );
    let mut events = field(Ability::Sunlight, Some((SECONDARY_CALLBACK, &callback)));
    events.world.input.held = [crate::input::Button::Ring].into_iter().collect();
    events.activate_ring(true).unwrap();
    steps(&mut events, 30);
    for (id, position) in [
        (16, [0., -200., 100.]),
        (17, [0., -220., 100.]),
        (18, [0., -180., 100.]),
        (24, [100., -200., 100.]),
    ] {
        let mut target = Actor::new(1, position);
        target.role = crate::ActorRole::Interaction;
        events.world.insert_actor(id, target);
    }
    // Three markers charge one obstacle; the nearby second obstacle adds nothing.
    steps(&mut events, 70);
    assert!(!events.world.event_flags.contains(&321));
    events.world.actors.remove(&16);
    events.world.actors.remove(&24);
    for id in [17, 18] {
        events.world.actors.get_mut(&id).unwrap().position[0] = 1000.;
    }
    steps(&mut events, 3);
    for id in [17, 18] {
        events.world.actors.get_mut(&id).unwrap().position[0] = 0.;
    }
    // Changing the nearest marker and briefly losing contact preserve the charge.
    steps(&mut events, 14);
    assert!(!events.world.event_flags.contains(&321));
    steps(&mut events, 2);
    assert!(events.world.event_flags.contains(&321));
}
#[test]
fn ring_hit_uses_nearest_target_and_keeps_control_until_callback_finishes() {
    let callback = format!(
        "proc {}\npush.s8 0\ncalc 0\narg\npush.s8 60\ncalc 0\narg\nproc {}\nend\n",
        NativeCall::GetEventActor as u8,
        NativeCall::YieldCommand as u8
    );
    for order in [[2, 3], [3, 2]] {
        let mut events = field(Ability::Fire, Some((CALLBACK, &callback)));
        for id in order {
            let mut target = Actor::new(1, [0., if id == 2 { -80. } else { -50. }, 0.]);
            target.radius = 1.;
            events.world.insert_actor(id, target);
        }
        events.activate_ring(true).unwrap();
        steps(&mut events, 40);
        assert_eq!(
            events
                .memory()
                .read(0x20, symphonia_script::Width::S32)
                .unwrap(),
            3
        );
        assert!(!events.player_has_control());
        steps(&mut events, 60);
        assert!(events.player_has_control());
    }
}

#[test]
fn foreground_interactions_end_radar_from_its_current_strength_without_deferred_callbacks() {
    let callback = format!(
        "push.s8 42\ncalc 0\narg\nproc {}\nend\n",
        NativeCall::SetEventBit as u8
    );
    let interaction = format!(
        "proc {}\npush.s8 0\ncalc 0\narg\npush.s8 90\ncalc 0\narg\nproc {}\nproc {}\nend\n",
        NativeCall::DisableMappedInput as u8,
        NativeCall::YieldCommand as u8,
        NativeCall::EnableMappedInput as u8
    );
    for interrupted_at in [25, 80, 595, 618] {
        let mut events = field_registry(
            Ability::Radar,
            &[(0, 42, &interaction), (0, SECONDARY_CALLBACK, &callback)],
        );
        events.world.insert_actor(42, Actor::new(1, [0.; 3]));
        events.activate_ring(true).unwrap();
        steps(&mut events, interrupted_at);
        assert!(events.interact(42).unwrap());
        steps(&mut events, 1);
        assert!(events.world.mapped_input_disabled);
        let before = events.world.fog().cloned().unwrap();
        let callback_ran = events.world.event_flags.contains(&42);
        let remaining = 15.min(620 - interrupted_at - 1);
        for elapsed in 1..=remaining {
            steps(&mut events, 1);
            if elapsed < remaining {
                let fog = events.world.fog().unwrap();
                let expected = before.start + 326.66667 * elapsed as f32;
                assert!((fog.start - expected).abs() < 0.01);
                assert_eq!(fog.end, 10000.);
                // The ramp interruption reverses the fog range for eight updates.
                assert_eq!(fog.start > fog.end, interrupted_at == 25 && elapsed >= 7);
            } else {
                assert!(events.world.fog().is_none());
            }
        }
        assert_eq!(events.world.actors.len(), 2); // Player and conversation target.
        assert!(!events.player_has_control());
        steps(&mut events, 100);
        assert!(events.player_has_control());
        assert_eq!(events.world.event_flags.contains(&42), callback_ran);
    }
}

#[test]
fn radar_expiry_waits_for_a_pending_field_control_handoff() {
    let spawn_handoff = format!(
        "push.s8 77\ncalc 0\narg\nproc {}\n",
        NativeCall::SpawnEvent as u8
    );
    let spawn_pause = format!(
        "push.s8 78\ncalc 0\narg\nproc {}\n",
        NativeCall::SpawnEvent as u8
    );
    let pause = format!("proc {}\nend\n", NativeCall::DisableMappedInput as u8);
    let handoff = format!(
        "push.s8 0\ncalc 0\narg\nproc {}\nend\n",
        NativeCall::ReturnFieldControl as u8
    );
    let callback = format!(
        "push.s8 42\ncalc 0\narg\nproc {}\nend\n",
        NativeCall::SetEventBit as u8
    );
    for (fading, background_pause) in [(false, false), (true, false), (true, true)] {
        let interaction = format!(
            "{spawn_handoff}{}end\n",
            if background_pause { &spawn_pause } else { "" }
        );
        let mut events = field_registry(
            Ability::Radar,
            &[
                (0, 42, &interaction),
                (2, 77, &handoff),
                (2, 78, &pause),
                (0, SECONDARY_CALLBACK, &callback),
            ],
        );
        events.world.insert_actor(42, Actor::new(1, [0.; 3]));
        events.activate_ring(true).unwrap();
        steps(&mut events, 600);
        if fading {
            assert!(events.interact(42).unwrap());
        }
        steps(&mut events, 5);
        assert!(!events.world.event_flags.contains(&42));
        steps(&mut events, 1);
        if fading {
            for _ in 606..611 {
                assert!(!events.player_has_control());
                assert!(!events.world.event_flags.contains(&42));
                steps(&mut events, 1);
            }
            steps(&mut events, 1);
        }
        assert!(events.world.event_flags.contains(&42));
        assert_eq!(events.player_has_control(), !background_pause);
    }
}

#[test]
fn background_control_ends_radar_and_admits_its_callback_while_input_stays_disabled() {
    let start = format!(
        "push.s8 77\ncalc 0\narg\nproc {}\nend\n",
        NativeCall::SpawnEvent as u8
    );
    let background = format!(
        "push.s8 0\ncalc 0\narg\npush.s8 60\ncalc 0\narg\nproc {}\nproc {}\npush.s8 0\ncalc 0\narg\npush.s8 90\ncalc 0\narg\nproc {}\nproc {}\nend\n",
        NativeCall::YieldCommand as u8,
        NativeCall::DisableMappedInput as u8,
        NativeCall::YieldCommand as u8,
        NativeCall::EnableMappedInput as u8
    );
    let callback = format!(
        "push.s8 42\ncalc 0\narg\nproc {}\nend\n",
        NativeCall::SetEventBit as u8
    );
    let mut events = field_registry(
        Ability::Radar,
        &[
            (0, CALLBACK, &start),
            (2, 77, &background),
            (0, SECONDARY_CALLBACK, &callback),
        ],
    );
    events.activate_ring(true).unwrap();
    steps(&mut events, 60);
    let scanning = events.world.fog().cloned().unwrap();
    events
        .world
        .input
        .sample([crate::input::Button::Accept].into(), [].into());
    steps(&mut events, 1);
    assert_eq!(events.world.fog(), Some(&scanning));
    for _ in 0..100 {
        if events.world.mapped_input_disabled {
            break;
        }
        steps(&mut events, 1);
    }
    assert!(events.world.mapped_input_disabled);
    steps(&mut events, 1);
    assert!(events.world.event_flags.contains(&42));
    assert!(events.world.mapped_input_disabled);
    assert!(!events.world.input_enabled);
    assert!(!events.player_has_control());
    steps(&mut events, 14);
    assert!(events.world.fog().is_none());
    steps(&mut events, 100);
    assert!(events.player_has_control());
}

#[test]
fn shrink_cast_stops_the_pending_walking_step_before_its_pose_starts() {
    let mut events = field(Ability::Shrink, None);
    let actor = events.world.actors.get_mut(&1).unwrap();
    let start = actor.position;
    actor.motion = Some(crate::ActorMotion {
        target: [start[0] + 12., start[1], start[2]],
        speed: 12.,
    });

    events.activate_ring(true).unwrap();
    assert!(!events.world.actors[&1].scripted_animation);
    events.step().unwrap();
    assert!(events.world.actors[&1].scripted_animation);
    assert_eq!(events.world.actors[&1].position, start);
}

#[test]
fn area_and_transformation_powers_finish_without_leaving_control_or_visuals() {
    for ability in [
        Ability::Shrink,
        Ability::Radar,
        Ability::Bomb,
        Ability::Earthquake,
        Ability::Sound,
        Ability::AnimalCall(CallColor::Pink),
        Ability::Bubble(BubblePhase::Release),
    ] {
        let mut events = cast(ability);
        let mut visible = false;
        let mut regained_control = false;
        for _ in 0..900 {
            events.step().unwrap();
            if matches!(ability, Ability::Bubble(_)) {
                let control = events.player_has_control();
                assert!(
                    !regained_control || control,
                    "landing took control away again"
                );
                regained_control |= control;
            }
            visible |= !events.world.billboards.is_empty()
                || !events.world.model_particles.is_empty()
                || events.world.fog().is_some()
                || events.world.player_size == crate::PlayerSize::Small;
        }
        assert!(visible, "{ability:?}");
        assert!(events.player_has_control(), "{ability:?}");
        assert!(events.world.billboards.is_empty());
        assert!(events.world.model_particles.is_empty());
        assert!(events.world.fog().is_none());
        assert!(!events.world.menu_blocked());
        assert_eq!(events.world.actors.len(), 1);
        assert!(!events.world.actors[&1].scripted_animation);
    }
}
#[test]
fn bubble_callback_can_keep_the_player_floating_before_release() {
    let callback = format!(
        "push.s8 19\ncalc 0\narg\npush.s8 1\ncalc 0\narg\nproc {}\nend\n",
        NativeCall::ConfigureSorcerersRing as u8
    );
    let mut events = field(
        Ability::Bubble(BubblePhase::Release),
        Some((CALLBACK, &callback)),
    );
    assert!(events.resources.session_data.is_some());
    events.activate_ring(true).unwrap();
    steps(&mut events, 200);
    assert!(!events.world.model_particles.is_empty());
    let height = events.world.actors[&1].visual_lift.as_ref().unwrap().height;
    events.world.mapped_input_disabled = true;
    steps(&mut events, 20);
    assert_ne!(
        events.world.actors[&1].visual_lift.as_ref().unwrap().height,
        height
    );
    events.world.party.as_mut().unwrap().travel.sorcerers_ring =
        Ability::Bubble(BubblePhase::Release);
    steps(&mut events, 100);
    assert!(events.world.model_particles.is_empty());
    assert!(events.world.actors[&1].visual_lift.is_none());
    events.world.mapped_input_disabled = false;
    assert!(events.player_has_control());
}

#[test]
fn insufficient_mana_calls_only_the_secondary_callback_without_spending_tp() {
    let callback = format!(
        "push.s8 42\ncalc 0\narg\nproc {}\nend\n",
        NativeCall::SetEventBit as u8
    );
    let mut events = field(Ability::Mana, Some((SECONDARY_CALLBACK, &callback)));
    events.world.party.as_mut().unwrap().members[0].tp = 9;
    events.activate_ring(true).unwrap();
    steps(&mut events, 60);
    assert!(events.world.event_flags.contains(&42));
    assert_eq!(events.world.party.as_ref().unwrap().members[0].tp, 9);
    assert!(events.world.billboards.is_empty());
    assert!(events.player_has_control());
}
#[test]
fn callback_errors_retire_particles_and_restore_the_pose() {
    let mut events = field(Ability::Fire, Some((CALLBACK, "proc 118\nend\n")));
    events.world.insert_actor(2, Actor::new(1, [0., -60., 0.]));
    events.activate_ring(true).unwrap();
    let error = (0..100)
        .find_map(|_| events.step().err())
        .expect("callback must fail");
    assert!(error.to_string().contains("event"));
    assert_eq!(events.active_instances(), 0);
    assert!(!events.world.actors[&1].scripted_animation);
    assert!(events.world.billboards.is_empty());
    assert!(events.world.refractions.is_empty());
}

#[test]
fn bomb_callback_measures_the_placed_bomb_after_it_becomes_hidden() {
    let callback = format!(
        "push.s8 1\ncalc 0\narg\npush.s32 {SCRIPT_ACTOR}\ncalc 0\narg\npush.s8 2\ncalc 0\narg\nproc {}\nend\n",
        NativeCall::MeasureActorGeometry as u8
    );
    let mut events = field(Ability::Bomb, Some((CALLBACK, &callback)));
    events.world.insert_actor(2, Actor::new(1, [500., 0., 0.]));
    events.activate_ring(true).unwrap();
    steps(&mut events, 10);
    events.world.actors.get_mut(&1).unwrap().position[0] = 1000.;
    steps(&mut events, 190);
    assert_eq!(
        events
            .memory()
            .read(0x20, symphonia_script::Width::S32)
            .unwrap(),
        500
    );
    assert!(events.world.actors.values().any(|a| {
        a.resource
            == Some(
                events
                    .resources
                    .resolve(
                        resonance_content::field::RING_BOMB_RESOURCE as i32,
                        crate::ResourceKind::Model,
                    )
                    .unwrap(),
            )
            && !a.visible
    }));
    steps(&mut events, 100);
    assert_eq!(events.world.actors.len(), 2);
}
