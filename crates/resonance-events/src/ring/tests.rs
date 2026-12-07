use super::SorcerersRing::{self as Ability, *};
use super::*;
use crate::scene::{
    Timeline, checkpoints, commands, fixture, menu_fixture as source, scene, scenes,
};
use crate::{
    Actor, Animation, EventRuntime, ModelResource,
    animation::slot,
    model_fixture::{model, service},
};
use resonance_content::field::{RING_BEAM_RESOURCE, RING_BOMB_RESOURCE, ServiceMotion};
use resonance_content::observe;
use resonance_content::test_support::solid_box;
use std::sync::Arc;

fn data() -> Arc<resonance_content::session::SessionData> {
    use resonance_content::session::SessionData;
    static SOURCE: std::sync::OnceLock<Arc<SessionData>> = std::sync::OnceLock::new();
    SOURCE
        .get_or_init(|| {
            let ring = resonance_content::items::Key::new("items/sorcerers-ring").unwrap();
            let mut bindings = source::bindings(1..=7, source::item);
            bindings.insert(ITEM.to_string(), ring.clone());
            let (_, library) = fixture::package(serde_json::json!({
                "models/field/bomb/model.jsonc": {"parts":[]},
                "models/field/leader/model.jsonc": {
                    "character":source::character(1),
                    "parts":[{"mesh":"models/field/leader/model.glb"}]
                },
                "costumes/test-1/costume.jsonc": {
                    "character":source::character(1), "field":"models/field/leader"
                },
                (ring.entry_path()): {"category":"key_item"},
                "bindings/items.jsonc": bindings
            }))
            .unwrap();
            Arc::new(fixture::session(&library).unwrap())
        })
        .clone()
}

// Keep each callback beside the power and event slot that schedules it.
macro_rules! field {
    ($ability:expr $(; ($kind:expr, $key:expr): $($op:ident $args:tt),+)* $(;)?) => {
        field_registry($ability, &[$(($kind, $key, &commands![$($op $args),+])),*])
    };
}

fn field_registry(ability: Ability, registry: &[(u16, u32, &[u16])]) -> EventRuntime {
    let data = data();
    let namespace = data.namespace.clone();
    let owner = namespace
        .native_key::<resonance_content::characters::Entry>(1)
        .unwrap();
    let ring = namespace
        .native_key::<resonance_content::items::Entry>(u32::from(ITEM))
        .unwrap();
    let mut resources = fixture::resources(data);
    use resonance_content::field::document::{Model, ModelKey};
    let models = resources.namespace().unwrap().catalogue::<Model>().unwrap();
    let handle = |key| u32::try_from(models.resolve(key).unwrap()).unwrap();
    let leader_key = ModelKey::new("models/field/leader").unwrap();
    let leader = handle(&leader_key);
    let bomb = handle(&ModelKey::new("models/field/bomb").unwrap());
    assert_eq!(leader, 1, "fixture actor helpers use the leader model");
    resources.models.insert(
        leader,
        ModelResource {
            key: Some(leader_key),
            character: Some(owner.clone()),
            ..model([slot::IDLE, slot::WALK, slot::STAGGER], 30)
        },
    );
    service(&mut resources, leader, ServiceMotion::CastRing, 77, 9, 30);
    resources.models.insert(bomb, ModelResource::default());
    for (resource, handle) in [(RING_BOMB_RESOURCE, bomb), (RING_BEAM_RESOURCE, leader)] {
        resources
            .bindings
            .insert(resource as i32, (crate::ResourceKind::Model, handle));
    }
    let mut events = scene! { using resources; registry: registry; };
    events.world.ring_scenery = if ability == Bomb {
        resonance_content::field::RingScenery::Bomb
    } else {
        resonance_content::field::RingScenery::Sunlight
    };
    events.world.controlled_actor = 1;
    events.world.input_enabled = true;
    let mut actor = Actor::new(1, [0.; 3]);
    actor.character = Some(owner);
    actor.party_member = true;
    actor.animation = Some(Animation::new(1, slot::IDLE, 30, 0));
    events.world.insert_actor(1, actor);
    let mut party = fixture::party(events.resources());
    party.items.insert(ring, 1);
    party.members[0].tp = 100;
    party.travel.sorcerers_ring = ability;
    party.travel.ring_timer = 2000;
    events.world.party = Some(party);
    events
}
fn cast(ability: Ability) -> EventRuntime {
    let mut events = field!(ability);
    events.activate_ring(true).unwrap();
    events
}

fn enemy(position: [f32; 3]) -> Actor {
    let mut actor = Actor::new(1, position);
    actor.autonomy = Some(crate::Autonomy::new(
        crate::Behavior::Stationary,
        0.,
        position,
    ));
    actor.enemy = Some(crate::Enemy::default());
    actor
}
fn wall(events: &mut EventRuntime, front: f32) {
    let mut actor = Actor::empty([0.; 3]);
    actor.native_resource = Some(resonance_content::field::SCENERY_RESOURCE_BASE);
    actor.model_collision = Some(solid_box([-100., front - 1., 0.], [100., front, 300.]));
    events.world.insert_actor(3, actor);
}

fn sunlight(key: u32, report: bool) -> EventRuntime {
    let mut e = if report {
        field!(Sunlight; (0, key): SetEventBit(321), GetEventActor())
    } else {
        field!(Sunlight; (0, key): SetEventBit(321))
    };
    e.world.input.held = [crate::input::Button::Ring].into_iter().collect();
    e.activate_ring(true).unwrap();
    e
}

fn marker(position: [f32; 3]) -> Actor {
    let mut actor = Actor::new(1, position);
    actor.role = crate::ActorRole::Interaction;
    actor
}

scenes! {
    sliding_surface_prevents_ring_activation_even_at_rest(e) {
        start field!(Fire);
        run: e.actor_mut(1).ground_attributes = resonance_content::field::SLIDING_SURFACE,
            e.activate_ring(true).unwrap();
        now: e.player_has_control();
        run: e.actor_mut(1).ground_attributes = 0, e.activate_ring(true).unwrap();
        now: !e.player_has_control();
    }

    darkness_keeps_a_visible_cloud_when_it_hits_something_immediately(e;
        barrier in [false, true]) {
        start field!(Darkness; (0, CALLBACK): SetEventBit(321));
        run: if barrier { wall(e, -21.) } else {
            e.world.insert_actor(2, Actor::new(1, [0., -63., 0.]));
        };
        run: for _ in 0..2 {
            e.world.event_flags.remove(&321);
            e.activate_ring(true).unwrap();
            checkpoints! { e;
                after(30): e.particles().any(|p| p.rgba[..3] == [0, 0, 0]
                    && p.size[0] >= 40. && p.size[1] >= 40.), e.flag(321) => !barrier;
                after(300): !e.has_particles(), e.player_has_control();
            }
        };
    }

    every_projectile_emits_expires_and_restores_control(e;
        ability in [Fire, Water, Wind, LongRangeFire, Mana, Lightning(LightningColor::Blue),
            Ice, Darkness]) {
        start cast(ability);
        now: !e.player_has_control();
        let mut emitted = false;
        run: for _ in 0..400 { emitted |= e.after(1).has_particles(); };
        now: emitted, !e.has_particles(), e.player_has_control(), !e.actor(1).scripted_animation,
            e.animation(1).slot => slot::IDLE, e.party().members[0].tp => if ability == Mana {
                90
            } else {
                100
            };
    }

    orb_pause_freezes_movement_interactions_and_expiry_together(e;
        kind in [ElectricOrbKind::Sylvarant, ElectricOrbKind::Tethealla]) {
        start cast(ElectricOrb(kind));
        after(12);
        let position = e.particles().last().unwrap().position;
        run: e.world.mapped_input_disabled = true, e.world.insert_actor(2, enemy(position));
        after(400): e.enemy(2).pause_ticks => 0;
        run: e.world.mapped_input_disabled = false;
        after(2): e.enemy(2).pause_ticks > 0;
        after(400): e.player_has_control();
    }

    activated_orbs_keep_animating_while_the_power_source_pauses_input(e;
        (kind, delay) in [ElectricOrbKind::Sylvarant, ElectricOrbKind::Tethealla]
            .into_iter().flat_map(|kind| [(kind, 0), (kind, 1)])) {
        start field! { ElectricOrb(kind);
            (0, CALLBACK): when(delay != 0; YieldCommand(0, delay)), DisableMappedInput();
        };
        run: e.world.insert_actor(2, Actor::new(1, [0., -180., 0.])),
            e.activate_ring(true).unwrap();
        until(40, |e| e.world.mapped_input_disabled): e.world.mapped_input_disabled;
        each(60): e.particles().any(|p| p.recipe == crate::effect::ELECTRIC_ARC_SPRITE);
        run: e.world.mapped_input_disabled = false, e.world.input_enabled = true;
        after(400): !e.has_particles(), e.player_has_control();
    }

    scene_cancellation_or_caster_removal_retires_particles(e; remove_caster in [false, true]) {
        start cast(Fire);
        after(12): e.has_particles();
        run: if remove_caster {
            e.world.remove_actor(1);
            e.after(1);
        } else {
            e.cancel();
            checkpoints! { e; now: !e.actor(1).scripted_animation, e.animation(1).slot => slot::IDLE; }
        };
        now: !e.has_particles();
    }

    model_barriers_follow_live_transforms_and_the_ring_contact_mask(e;
        (scale, offset, masked, blocks) in [
            (100, 0., false, false), (200, 0., false, true),
            (200, 200., false, false), (200, 0., true, false),
        ]) {
        start field!(Fire; (0, CALLBACK): SetEventBit(321));
        run: e.world.insert_actor(4, Actor::new(1, [-55., -150., 0.])),
            e.activate_ring(true).unwrap();
        let mut prop = Actor::empty([offset, -100., 0.]);
        run: prop.native_resource = Some(resonance_content::field::SCENERY_RESOURCE_BASE),
            prop.face(90.), prop.scale_percent[1] = scale, prop.ring_contact_disabled = masked,
            prop.model_collision = Some(solid_box([-20., 20., 0.], [20., 30., 300.])),
            e.actor_mut(1).position[0] = -55., e.world.insert_actor(2, prop);
        after(40): e.flag(321) => !blocks;
    }

    walls_prevent_stuns_and_unobstructed_enemies_recover(e;
        (blocked, ability, stuns) in [
            (true, Fire, false), (true, LongRangeFire, false), (false, Water, false),
            (false, Fire, true), (false, LongRangeFire, true),
        ]) {
        start cast(ability);
        run: if blocked { wall(e, -100.); }, e.world.insert_actor(2, enemy([0., -200., 0.]));
        after(40): e.enemy(2).pause_ticks > 0 => stuns;
        run: if stuns {
            let position = e.actor(2).position;
            let start = e.animation(2).start_tick;
            let sample = e.animation(2).sample(e.tick(), 0, 30.);
            checkpoints! { e;
                after(10): e.actor(2).position => position, e.animation(2).slot => slot::IDLE,
                    e.animation(2).start_tick => start, e.animation(2).paused_at => None,
                    e.animation(2).sample(e.tick(), 0, 30.) != sample;
            }
        };
        after(300): e.enemy(2).pause_ticks => 0;
    }

    enemy_pause_retains_the_current_clip_and_resumes_its_decision(e; pause in [20, -1]) {
        start field!(Fire);
        let mut actor = enemy([0., -200., 0.]);
        run: actor.autonomy.as_mut().unwrap().behavior = crate::Behavior::enemy(2),
            actor.enemy.as_mut().unwrap().normal_speed = 3., e.world.insert_actor(2, actor);
        after(1);
        run: e.actor_mut(2).enemy.as_mut().unwrap().pause_ticks = pause;
        let position = e.actor(2).position;
        let remaining = e.actor(2).autonomy.unwrap().remaining;
        now: e.animation(2).slot => slot::WALK;
        let start = e.animation(2).start_tick;
        after(10): e.actor(2).position => position, e.actor(2).autonomy.unwrap().remaining => remaining,
            e.animation(2).slot => slot::WALK, e.animation(2).start_tick => start,
            e.animation(2).paused_at => None;
        let elapsed = e.animation(2).elapsed(e.tick(), 0);
        now: elapsed > 0.;
        run: e.world.input_enabled = false;
        after(5): e.actor(2).position => position, e.animation(2).elapsed(e.tick(), 0) => elapsed;
        run: e.world.input_enabled = true;
        after(5): e.animation(2).elapsed(e.tick(), 0) > elapsed,
            e.enemy(2).pause_ticks => if pause < 0 { -1 } else { 0 };
        run: e.actor_mut(2).enemy.as_mut().unwrap().pause_ticks = 0;
        after(1): e.actor(2).position != position;
    }

    sunlight_callbacks_fire_once_per_cast(e;
        (key, exposure) in [(CALLBACK, 1), (SECONDARY_CALLBACK, 240)]) {
        start sunlight(key, true);
        now: !e.player_has_control(), e.world.menu_blocked();
        after(30): !e.player_has_control(), e.world.effects.model_particles.len() => 2,
            e.world.effects.model_particles.values().all(|p| p.resource == 1);
        run: e.world.insert_actor(16, marker([0., -200., 100.]));
        after(exposure + 1): e.flag(321), e.result() => 16;
        run: e.world.event_flags.remove(&321);
        let target = e.world.actors.remove(&16).unwrap();
        after(2);
        run: e.world.insert_actor(24, target);
        after(exposure + 30): !e.flag(321);
        run: e.world.input.held = Default::default();
        after(60): e.player_has_control(), e.world.effects.model_particles.is_empty(),
            !e.world.menu_blocked();
    }

    sunlight_shares_exposure_between_an_obstacles_contact_markers(e) {
        start sunlight(SECONDARY_CALLBACK, false);
        after(30);
        run: for (id, x, y) in [(16, 0., -200.), (17, 0., -220.), (18, 0., -180.), (24, 100., -200.)] {
            e.world.insert_actor(id, marker([x, y, 100.]));
        };
        // Three markers charge one obstacle. The nearby second obstacle adds nothing.
        after(70): !e.flag(321);
        run: e.world.actors.remove(&16), e.world.actors.remove(&24);
        run: for id in [17, 18] { e.actor_mut(id).position[0] = 1000.; };
        after(3);
        run: for id in [17, 18] { e.actor_mut(id).position[0] = 0.; };
        // Changing the nearest marker and briefly losing contact preserve the charge.
        after(14): !e.flag(321);
        after(2): e.flag(321);
    }

    ring_hit_uses_nearest_target_and_keeps_control_until_callback_finishes(e;
        order in [[2, 3], [3, 2]]) {
        start field! { Fire; (0, CALLBACK): GetEventActor(), YieldCommand(0, 60); };
        run: for id in order {
            let mut target = Actor::new(1, [0., if id == 2 { -80. } else { -50. }, 0.]);
            target.radius = 1.;
            e.world.insert_actor(id, target);
        };
        run: e.activate_ring(true).unwrap();
        after(40): e.result() => 3, !e.player_has_control();
        after(60): e.player_has_control();
    }

    background_control_ends_radar_and_admits_its_callback_while_input_stays_disabled(e) {
        start field! { Radar;
            (0, CALLBACK): SpawnEvent(77);
            (2, 77): YieldCommand(0, 60), DisableMappedInput(), YieldCommand(0, 90), EnableMappedInput();
            (0, SECONDARY_CALLBACK): SetEventBit(42);
        };
        run: e.activate_ring(true).unwrap();
        after(60);
        let scanning = e.world.fog().cloned().unwrap();
        run: e.world.input.sample([crate::input::Button::Accept].into(), [].into());
        after(1): e.world.fog() => Some(&scanning);
        run: if !e.world.mapped_input_disabled { e.until(100, |e| e.world.mapped_input_disabled); };
        now: e.world.mapped_input_disabled;
        after(1): e.flag(42), e.world.mapped_input_disabled, !e.world.input_enabled,
            !e.player_has_control();
        after(14): e.world.fog().is_none();
        after(100): e.player_has_control();
    }

    shrink_cast_stops_the_pending_walking_step_before_its_pose_starts(e) {
        start field!(Shrink);
        let start = e.actor(1).position;
        run: e.actor_mut(1).motion = Some(crate::ActorMotion {
            target: [start[0] + 12., start[1], start[2]], speed: 12.,
        }), e.activate_ring(true).unwrap();
        now: !e.actor(1).scripted_animation;
        after(1): e.actor(1).scripted_animation, e.actor(1).position => start;
    }

    bubble_callback_can_keep_the_player_floating_before_release(e) {
        start field! { Bubble(BubblePhase::Release); (0, CALLBACK): ConfigureSorcerersRing(19, 1); };
        now: e.resources.session_data.is_some();
        run: e.activate_ring(true).unwrap();
        after(200): !e.world.effects.model_particles.is_empty();
        let height = e.actor(1).visual_lift.as_ref().unwrap().height;
        run: e.world.mapped_input_disabled = true;
        after(20): e.actor(1).visual_lift.as_ref().unwrap().height != height;
        run: e.world.party.as_mut().unwrap().travel.sorcerers_ring = Bubble(BubblePhase::Release);
        after(100): e.world.effects.model_particles.is_empty(), e.actor(1).visual_lift.is_none();
        run: e.world.mapped_input_disabled = false;
        now: e.player_has_control();
    }

    insufficient_mana_calls_only_the_secondary_callback_without_spending_tp(e) {
        start field!(Mana; (0, SECONDARY_CALLBACK): SetEventBit(42));
        run: e.world.party.as_mut().unwrap().members[0].tp = 9, e.activate_ring(true).unwrap();
        after(60): e.flag(42), e.party().members[0].tp => 9,
            !e.has_particles(), e.player_has_control();
    }

    callback_errors_retire_particles_and_restore_the_pose(e) {
        start field! { Fire; (0, CALLBACK): AdjustOverlimit(); }; // Missing both arguments.
        run: e.world.insert_actor(2, Actor::new(1, [0., -60., 0.])), e.activate_ring(true).unwrap();
        let error = (0..100).find_map(|_| e.step().err()).expect("callback must fail");
        now: error.to_string().contains("event"), e.active_instances() => 0,
            !e.actor(1).scripted_animation, !e.has_particles(), e.world.effects.refractions.is_empty();
    }

    bomb_callback_measures_the_placed_bomb_after_it_becomes_hidden(e) {
        start field! { Bomb; (0, CALLBACK): MeasureActorGeometry(1, SCRIPT_ACTOR, 2); };
        run: e.world.insert_actor(2, Actor::new(1, [500., 0., 0.])), e.activate_ring(true).unwrap();
        after(10);
        run: e.actor_mut(1).position[0] = 1000.;
        after(190): e.result() => 500;
        let bomb = e.resources.resolve(RING_BOMB_RESOURCE as i32, crate::ResourceKind::Model).unwrap();
        now: e.world.actors.values().any(|a| a.resource == Some(bomb) && !a.visible);
        after(100): e.world.actors.len() => 2;
    }
}

#[test]
fn delayed_casts_keep_the_shared_particle_pulse_phase() {
    let births = |delay| {
        let mut events = field!(Darkness);
        events.after(delay);
        events.activate_ring(true).unwrap();
        let mut ticks = Vec::new();
        while events.tick() < 40 {
            events.after(1);
            if events.particles().any(|p| p.born == events.tick()) {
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
fn foreground_interactions_end_radar_from_its_current_strength_without_deferred_callbacks() {
    for interrupted_at in [25, 80, 595, 618] {
        let mut events = field! { Radar;
            (0, 42): DisableMappedInput(), YieldCommand(0, 90), EnableMappedInput();
            (0, SECONDARY_CALLBACK): SetEventBit(42);
        };
        events.world.insert_actor(42, Actor::new(1, [0.; 3]));
        events.activate_ring(true).unwrap();
        events.after(interrupted_at);
        assert!(events.interact(42).unwrap());
        events.after(1);
        assert!(events.world.mapped_input_disabled);
        let before = events.world.fog().cloned().unwrap();
        let callback_ran = events.flag(42);
        let remaining = 15.min(620 - interrupted_at - 1);
        for elapsed in 1..=remaining {
            events.after(1);
            if elapsed < remaining {
                let fog = events.world.fog().unwrap();
                let expected = before.start + 326.66667 * elapsed as f32;
                observe!((fog.start - expected).abs() < 0.01, fog.end => 10000.);
                // The ramp interruption reverses the fog range for eight updates.
                assert_eq!(fog.start > fog.end, interrupted_at == 25 && elapsed >= 7);
            } else {
                assert!(events.world.fog().is_none());
            }
        }
        assert_eq!(events.world.actors.len(), 2); // Player and conversation target.
        assert!(!events.player_has_control());
        events.after(100);
        observe!(events.player_has_control(), events.flag(42) => callback_ran);
    }
}

#[test]
fn radar_expiry_waits_for_a_pending_field_control_handoff() {
    for (fading, background_pause) in [(false, false), (true, false), (true, true)] {
        let mut events = field! { Radar;
            (0, 42): SpawnEvent(77), when(background_pause; SpawnEvent(78));
            (2, 77): ReturnFieldControl(0);
            (2, 78): DisableMappedInput();
            (0, SECONDARY_CALLBACK): SetEventBit(42);
        };
        events.world.insert_actor(42, Actor::new(1, [0.; 3]));
        events.activate_ring(true).unwrap();
        events.after(600);
        if fading {
            assert!(events.interact(42).unwrap());
        }
        events.after(5);
        assert!(!events.flag(42));
        events.after(1);
        if fading {
            for _ in 606..611 {
                assert!(!events.player_has_control());
                assert!(!events.flag(42));
                events.after(1);
            }
            events.after(1);
        }
        observe!(events.flag(42), events.player_has_control() => !background_pause);
    }
}

#[test]
fn area_and_transformation_powers_finish_without_leaving_control_or_visuals() {
    for ability in [
        Shrink,
        Radar,
        Bomb,
        Earthquake,
        Sound,
        AnimalCall(CallColor::Pink),
        Bubble(BubblePhase::Release),
    ] {
        let mut events = cast(ability);
        let mut visible = false;
        let mut regained_control = false;
        for _ in 0..900 {
            events.after(1);
            if matches!(ability, Bubble(_)) {
                let control = events.player_has_control();
                assert!(
                    !regained_control || control,
                    "landing took control away again"
                );
                regained_control |= control;
            }
            visible |= events.has_particles()
                || !events.world.effects.model_particles.is_empty()
                || events.world.fog().is_some()
                || events.world.player_size == crate::PlayerSize::Small;
        }
        assert!(visible, "{ability:?}");
        assert!(events.player_has_control(), "{ability:?}");
        checkpoints! { events;
            now: !events.has_particles(), events.world.effects.model_particles.is_empty(),
                events.world.fog().is_none(), !events.world.menu_blocked(),
                events.world.actors.len() => 1, !events.actor(1).scripted_animation;
        }
    }
}
