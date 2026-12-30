use super::*;
use crate::ResourceId;
use resonance_content::battle_effect::*;

fn frame() -> BattleFrame {
    BattleFrame {
        actors: [crate::Side::Party, crate::Side::Enemy]
            .map(|side| {
                let state = crate::tests::actor(side);
                crate::ActorFrame {
                    effect_center: state.effect_origin(),
                    state,
                    activity: crate::Activity::Idle,
                    paralysis_recoil: false,
                    normal_landing_attack: false,
                    cast_releasing: false,
                    cast_target: None,
                    stun_remaining: 0,
                    stun_struggling: false,
                }
            })
            .to_vec(),
        ..Default::default()
    }
}
fn request() -> EffectRequest {
    EffectRequest {
        owner: ActorId(0),
        target: ActorId(0),
        appearance: EffectAppearance {
            resource: ResourceId(77),
            member: 1,
        },
        origin: [1., 2., 3.],
        heading: 0.,
        follow: None,
        scale: 1.,
        tint: Default::default(),
    }
}
fn effects(events: Vec<ScheduledEvent>, followed: bool) -> Effects {
    let mut particle = crate::tests::particle_definition(0);
    particle.data.follow_origin = followed;
    particle.data.lifetime = Some(6);
    let definition = definition(events, Arc::new(particle));
    Effects::new(
        vec![bank([(1, definition)]).unwrap()],
        Some(request().appearance),
        7,
        Default::default(),
    )
    .unwrap()
}
fn definition(
    events: Vec<ScheduledEvent>,
    particle: Arc<crate::ParticleDefinition>,
) -> Arc<EffectDefinition> {
    Arc::new(EffectDefinition {
        events: events.into(),
        particles: [(0, particle)].into(),
    })
}
fn bank(members: impl IntoIterator<Item = (u16, Arc<EffectDefinition>)>) -> Result<EffectBank> {
    EffectBank::new(
        ResourceId(77),
        BTreeMap::new(),
        members.into_iter().collect(),
        &mut |id| Ok(Some(crate::Sound::Cue(id))),
        &Diagnostics::new(true),
    )
}
fn births(times: impl IntoIterator<Item = u32>) -> Vec<ScheduledEvent> {
    times
        .into_iter()
        .map(|at| emit(at, Default::default()))
        .collect()
}
fn passive(actor: u8, interval: u16) -> PassiveEffect {
    PassiveEffect {
        actor: ActorId(actor),
        appearance: request().appearance,
        interval,
        idle_only: false,
        weapon: None,
    }
}
fn actor_model(actor: &crate::Actor) -> Result<crate::ModelFrame> {
    Ok(crate::model::Model::new(
        Arc::new(crate::tests::model_definition(7, [(0, 10.)])),
        ActorId(0),
        actor,
    )?
    .render_frame(actor))
}
fn emit(at: u32, birth: ParticleBirth) -> ScheduledEvent {
    ScheduledEvent {
        at,
        operation: EffectOperation::Spawn {
            particle: 0,
            blend: None,
            palette: None,
            birth: Box::new(birth),
        },
    }
}

#[test]
fn authored_fourth_corner_edits_reach_the_particle_frame() -> Result<()> {
    let original = [[-1., 1., 2.], [3., 4., 5.], [6., 7., 8.], [9., 10., 11.]];
    let mut particle = crate::tests::particle_definition(77);
    particle.data.state.geometry = ParticleGeometry::Quad {
        vertices: original,
        velocity: [[0.; 3]; 4],
    };
    let mut birth = ParticleBirth::default();
    birth.vertices[3] = [30., 40., 50.].map(|value| Some(ValueRange::fixed(value)));
    let bank = bank([(1, definition(vec![emit(0, birth)], Arc::new(particle)))])?;
    let mut effects = Effects::new(vec![bank], None, 7, Diagnostics::new(true))?;
    let mut frame = frame();
    frame.cues.push(Cue::Effect(request()));
    effects.advance(&frame, false)?;
    let ParticleGeometry::Quad { vertices, .. } = effects.frames()[0].state.geometry else {
        panic!("quad changed geometry")
    };
    assert_eq!(&vertices[..3], &original[..3]);
    assert_eq!(vertices[3], [30., 40., 50.]);
    Ok(())
}

#[test]
fn quad_corner_velocity_and_independent_sums_share_the_authored_draws() -> Result<()> {
    use resonance_content::battle_effect::{BirthField, BirthSum};
    let first = ValueRange {
        min: 10.,
        max: 20.,
        step: 1.,
        draw: Some(0),
        reverse: false,
    };
    let second = ValueRange {
        min: 30.,
        max: 40.,
        step: 1.,
        draw: Some(1),
        reverse: false,
    };
    let mut particle = crate::tests::particle_definition(77);
    particle.data.geometry_acceleration_until = None;
    particle.data.state.geometry = ParticleGeometry::Quad {
        vertices: [[0.; 3]; 4],
        velocity: [[0.; 3]; 4],
    };
    let particle = Arc::new(particle);
    let mut birth = ParticleBirth {
        random_draws: 2,
        ..Default::default()
    };
    birth.color[0] = Some(first);
    birth.color[1] = Some(second);
    birth.vertex_velocity[3][1] = Some(ValueRange::fixed(2.));
    birth.sums.push(BirthSum {
        field: BirthField::QuadVertex { corner: 3, axis: 0 },
        terms: vec![first, second],
    });
    let bank = bank([(1, definition(vec![emit(0, birth)], particle))])?;
    let mut effects = Effects::new(vec![bank], None, 7, Diagnostics::new(true))?;
    let mut frame = frame();
    frame.cues.push(Cue::Effect(request()));
    effects.advance(&frame, false)?;
    let state = &effects.frames()[0].state;
    let ParticleGeometry::Quad { vertices, velocity } = state.geometry else {
        panic!("quad changed geometry")
    };
    assert_eq!(
        vertices[3][0],
        f32::from(state.colors[0][0] + state.colors[0][1])
    );
    assert_eq!(vertices[3][1], 2.);
    assert_eq!(velocity[3], [0., 2., 0.]);
    assert_eq!(&vertices[..3], &[[0.; 3]; 3]);
    Ok(())
}

#[test]
fn cinematic_cleanup_destroys_particles_and_delayed_births_while_held() -> Result<()> {
    let mut effects = effects(births([0, 4]), true);
    let mut frame = frame();
    frame.cues.push(Cue::Effect(request()));
    effects.advance(&frame, false)?;
    assert!(!effects.particles.is_empty());
    assert!(!effects.emitters.is_empty());
    frame.clock = crate::BattleClock::Held;
    frame.cues = vec![Cue::ClearEffects];
    effects.advance(&frame, true)?;
    assert!(effects.particles.is_empty());
    assert!(effects.emitters.is_empty());
    frame.cues.clear();
    for paused in [true, false] {
        frame.clock = if paused {
            crate::BattleClock::Held
        } else {
            crate::BattleClock::Running
        };
        for _ in 0..10 {
            assert!(effects.advance(&frame, paused)?.is_empty());
            assert!(effects.particles.is_empty());
            assert!(effects.emitters.is_empty());
        }
    }
    Ok(())
}

#[test]
fn trail_birth_sizes_and_acceleration_preserve_distinct_motion_fields() -> Result<()> {
    let mut particle = crate::tests::particle_definition(0);
    particle.data.state.offset = [0.; 3];
    particle.data.state.velocity = [0.; 3];
    particle.data.state.acceleration = [0.; 3];
    particle.data.state.geometry = ParticleGeometry::BillboardTrail {
        size: [112.; 2],
        radius: 144.,
        radius_velocity: 0.,
        segment_size_step: [-5., -5., 0.],
        segment_offset: [0., 6., 0.],
        segment_angle_step: 10.,
        steps_per_segment: 1,
    };
    let particle = Arc::new(particle);
    let bank = |birth| bank([(1, definition(vec![emit(0, birth)], particle.clone()))]);
    let birth = ParticleBirth {
        acceleration: [None, Some(ValueRange::fixed(2.)), None],
        segment_offset: [None, None, Some(ValueRange::fixed(14.))],
        size: [80., 96., 176.].map(|v| Some(ValueRange::fixed(v))),
        size_velocity: [None, None, Some(ValueRange::fixed(3.))],
        ..Default::default()
    };
    let mut invalid = birth.clone();
    invalid.size_velocity[0] = Some(ValueRange::fixed(1.));
    assert!(bank(invalid).is_err());
    let mut invalid = birth.clone();
    invalid.size_acceleration[2] = Some(ValueRange::fixed(1.));
    assert!(bank(invalid).is_err());
    let mut effects = Effects::new(vec![bank(birth)?], None, 7, Diagnostics::new(true))?;
    let mut frame = frame();
    frame.cues.push(Cue::Effect(request()));
    effects.advance(&frame, false)?;
    let state = &effects.frames()[0].state;
    let ParticleGeometry::BillboardTrail { size, radius, .. } = state.geometry else {
        panic!("trail geometry");
    };
    assert_eq!((size, radius), ([80., 96.], 179.));
    assert_eq!(state.segment_offset, [None, None, Some(14.)]);
    assert_eq!(state.acceleration, [0., 2., 0.]);
    assert_eq!(state.velocity, [0., 2., 0.]);
    frame.cues.clear();
    effects.advance(&frame, false)?;
    let state = &effects.frames()[0].state;
    assert_eq!(state.offset, [0., 2., 0.]);
    assert_eq!(state.velocity, [0., 4., 0.]);
    let ParticleGeometry::BillboardTrail { size, radius, .. } = state.geometry else {
        panic!("trail geometry");
    };
    assert_eq!((size, radius), ([80., 96.], 182.));
    Ok(())
}

#[test]
fn delayed_size_motion_targets_its_birth_before_integration_and_waits_when_paused() -> Result<()> {
    let mut particle = crate::tests::particle_definition(0);
    particle.data.lifetime = Some(100);
    particle.data.state.geometry = ParticleGeometry::Size {
        value: [0., 0., 150.],
        velocity: [0.; 3],
        acceleration: [0.; 3],
    };
    let particle = Arc::new(particle);
    let mut events: Vec<_> = [(12, 32.), (20, 32.), (20, 150.), (25, 64.)]
        .into_iter()
        .map(|(at, size)| {
            emit(
                at,
                ParticleBirth {
                    size: [None, None, Some(ValueRange::fixed(size))],
                    ..Default::default()
                },
            )
        })
        .collect();
    events.push(ScheduledEvent {
        at: 58,
        operation: EffectOperation::SetMotion {
            spawn: 2,
            motion: Box::new(MotionChange {
                size: [Some(32.), Some(32.), None],
                velocity: [None, Some(-0.5), None],
                size_velocity: [None, None, Some(5.)],
                size_acceleration: [None, None, Some(1.)],
                ..Default::default()
            }),
        },
    });
    let bank = bank([
        (1, definition(events, particle.clone())),
        (2, definition(births([0]), particle)),
    ])?;
    let mut effects = Effects::new(vec![bank], None, 7, Diagnostics::new(true))?;
    let mut frame = frame();
    let mut other = request();
    other.appearance.member = 2;
    frame.cues = vec![Cue::Effect(request()), Cue::Effect(other)];
    for age in 0..58 {
        effects.advance(&frame, false)?;
        frame.cues.clear();
        assert_eq!(effects.emitters[0].age, age + 1);
    }
    let sizes = |effects: &Effects| {
        effects
            .particles
            .values()
            .map(|p| {
                let ParticleGeometry::Size { value, .. } = p.frame.state.geometry else {
                    panic!("size particle");
                };
                value[2]
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(sizes(&effects), [150., 32., 32., 150., 64.]);
    for _ in 0..3 {
        effects.advance(&frame, true)?;
        assert_eq!(sizes(&effects), [150., 32., 32., 150., 64.]);
    }
    let offsets = |effects: &Effects| {
        effects
            .particles
            .values()
            .map(|p| p.frame.state.offset[1])
            .collect::<Vec<_>>()
    };
    let before = offsets(&effects);
    effects.advance(&frame, false)?;
    let mut expected = before.clone();
    expected[3] -= 0.5;
    assert_eq!(offsets(&effects), expected);
    assert_eq!(sizes(&effects), [150., 32., 32., 155., 64.]);
    for (index, particle) in effects.particles.values().enumerate() {
        let ParticleGeometry::Size { value, .. } = particle.frame.state.geometry else {
            panic!("size particle");
        };
        assert_eq!(value[..2], if index == 3 { [32., 32.] } else { [0., 0.] });
    }
    effects.advance(&frame, false)?;
    expected[3] -= 0.5;
    assert_eq!(offsets(&effects), expected);
    assert_eq!(sizes(&effects), [150., 32., 32., 161., 64.]);
    Ok(())
}

#[test]
fn delayed_motion_preserves_rotation_and_stops_selected_spin() -> Result<()> {
    for (heading, expected) in [(0., [-1.5, -2.4, 1.5]), (90., [1.5, -2.4, 1.5])] {
        let mut effects = effects(
            vec![
                emit(
                    0,
                    ParticleBirth {
                        velocity: [30., 30., -30.].map(|value| Some(ValueRange::fixed(value))),
                        angles: [None, Some(ValueRange::fixed(10.)), None],
                        yaw_heading: -1.,
                        angular_velocity: [
                            Some(ValueRange::fixed(7.)),
                            Some(ValueRange::fixed(3.)),
                            None,
                        ],
                        ..Default::default()
                    },
                ),
                ScheduledEvent {
                    at: 2,
                    operation: EffectOperation::SetMotion {
                        spawn: 0,
                        motion: Box::new(MotionChange {
                            angular_velocity: [Some(0.), None, None],
                            velocity_scale: Some([-0.05, -0.08, -0.05]),
                            ..Default::default()
                        }),
                    },
                },
            ],
            false,
        );
        let mut frame = frame();
        frame.cues.push(Cue::Effect(EffectRequest {
            heading,
            ..request()
        }));
        for _ in 0..3 {
            effects.advance(&frame, false)?;
            frame.cues.clear();
        }
        let particle = effects.particles.values().next().unwrap();
        assert_eq!(particle.frame.state.angular_velocity[..2], [0., 3.]);
        assert_eq!(particle.frame.state.angles[1], 19. - heading);
        for (actual, expected) in particle.frame.state.velocity.into_iter().zip(expected) {
            assert!((actual - expected).abs() < 0.0001);
        }
    }
    Ok(())
}

#[test]
fn delayed_forward_motion_uses_retained_heading_and_stops_acceleration() -> Result<()> {
    let change = |at, velocity_add, acceleration, forward_motion, velocity| ScheduledEvent {
        at,
        operation: EffectOperation::SetMotion {
            spawn: 0,
            motion: Box::new(MotionChange {
                velocity,
                velocity_add,
                acceleration,
                forward_motion,
                ..Default::default()
            }),
        },
    };
    let mut effects = effects(
        vec![
            emit(
                0,
                ParticleBirth {
                    offset: [Some(ValueRange::fixed(0.)); 3],
                    velocity: [Some(ValueRange::fixed(0.)); 3],
                    acceleration: [Some(ValueRange::fixed(0.)); 3],
                    ..Default::default()
                },
            ),
            change(1, Some([0., 15., 0.]), [None; 3], None, [None; 3]),
            change(
                2,
                None,
                [None; 3],
                Some(ForwardMotion {
                    velocity: Some(11.),
                    acceleration: Some(-0.25),
                }),
                [None; 3],
            ),
            change(3, None, [Some(0.); 3], None, [Some(0.); 3]),
        ],
        false,
    );
    let mut frame = frame();
    frame.cues.push(Cue::Effect(EffectRequest {
        heading: 90.,
        ..request()
    }));
    effects.advance(&frame, false)?;
    frame.cues.clear();
    effects.advance(&frame, false)?;
    assert_eq!(effects.frames()[0].state.offset[1], 15.);
    effects.advance(&frame, false)?;
    let before = effects.frames()[0].state.clone();
    assert!((before.offset[0] - 11.).abs() < 0.0001);
    assert!((before.velocity[0] - 10.75).abs() < 0.0001);
    assert!((before.acceleration[0] + 0.25).abs() < 0.0001);
    effects.advance(&frame, false)?;
    let after = &effects.frames()[0].state;
    assert_eq!(after.offset, before.offset);
    assert_eq!(after.velocity, [0.; 3]);
    assert_eq!(after.acceleration, [0.; 3]);
    Ok(())
}

#[test]
fn delayed_local_jerk_changes_only_its_particle_after_velocity_updates() -> Result<()> {
    let mut particle = crate::tests::particle_definition(0);
    particle.data.lifetime = Some(8);
    particle.data.follow_origin = false;
    particle.data.jerk = [0., 0., 1.];
    let mut events = births([0, 0]);
    for (at, jerk) in [(1, [0., -1., 2.]), (4, [0.; 3])] {
        events.push(ScheduledEvent {
            at,
            operation: EffectOperation::SetMotion {
                spawn: 0,
                motion: Box::new(MotionChange {
                    local_jerk: Some(jerk),
                    ..Default::default()
                }),
            },
        });
    }
    let bank = bank([(1, definition(events, Arc::new(particle)))])?;
    let mut effects = Effects::new(vec![bank], None, 7, Diagnostics::new(true))?;
    let mut frame = frame();
    frame.cues.push(Cue::Effect(EffectRequest {
        heading: 90.,
        ..request()
    }));
    for (offset, velocity, acceleration) in [
        (0., 0., 0.),
        (0., 0., 1.),
        (0., 1., 2.),
        (1., 3., 3.),
        (4., 6., 3.),
    ] {
        effects.advance(&frame, false)?;
        frame.cues.clear();
        let state = &effects.frames()[0].state;
        assert_eq!(state.offset[..2], [2. * offset, -offset]);
        assert_eq!(state.velocity[..2], [2. * velocity, -velocity]);
        assert_eq!(state.acceleration[..2], [2. * acceleration, -acceleration]);
        assert!((state.acceleration[2] - 1.).abs() < 0.0001);
    }
    // The second birth still integrates the shared template's world-space jerk.
    let sibling = &effects.frames()[1].state;
    assert_eq!(sibling.acceleration, [0., 0., 5.]);
    assert_eq!(sibling.offset, [0., 0., 10.]);
    Ok(())
}

#[test]
fn retained_angle_steps_do_not_change_angular_velocity_or_intermediate_frames() -> Result<()> {
    let mut events = births([0]);
    let EffectOperation::Spawn { birth, .. } = &mut events[0].operation else {
        unreachable!()
    };
    birth.angles = [Some(ValueRange::fixed(0.)); 3];
    birth.angular_velocity = [0., 2., 0.].map(|value| Some(ValueRange::fixed(value)));
    for (at, angles, angles_add) in [
        (2, [None; 3], [0., 0., -30.]),
        (4, [None, None, Some(90.)], [0., 0., -5.]),
    ] {
        events.push(ScheduledEvent {
            at,
            operation: EffectOperation::SetMotion {
                spawn: 0,
                motion: Box::new(MotionChange {
                    angles,
                    angles_add: Some(angles_add),
                    ..Default::default()
                }),
            },
        });
    }
    let mut effects = effects(events, false);
    let mut frame = frame();
    frame.cues.push(Cue::Effect(request()));
    for (age, roll) in [0., 0., -30., -30., 85., 85.].into_iter().enumerate() {
        effects.advance(&frame, false)?;
        frame.cues.clear();
        let state = &effects.frames()[0].state;
        assert_eq!(state.angles, [0., (age + 1) as f32 * 2., roll]);
        assert_eq!(state.angular_velocity, [0., 2., 0.]);
    }
    Ok(())
}

#[test]
fn retained_particle_angular_velocity_addition_changes_only_future_rotation() -> Result<()> {
    let mut events = births([0]);
    let EffectOperation::Spawn { birth, .. } = &mut events[0].operation else {
        unreachable!()
    };
    birth.angles = [Some(ValueRange::fixed(0.)); 3];
    birth.angular_velocity = [None, Some(ValueRange::fixed(2.5)), None];
    events.push(ScheduledEvent {
        at: 2,
        operation: EffectOperation::SetMotion {
            spawn: 0,
            motion: Box::new(MotionChange {
                angular_velocity_add: Some([0., -2.5, 0.]),
                ..Default::default()
            }),
        },
    });
    let mut effects = effects(events, false);
    let mut frame = frame();
    frame.cues.push(Cue::Effect(request()));
    effects.advance(&frame, false)?;
    frame.cues.clear();
    effects.advance(&frame, false)?;
    let angle = effects.frames()[0].state.angles[1];
    assert_eq!(angle, 5.);
    effects.advance(&frame, false)?;
    assert_eq!(effects.frames()[0].state.angular_velocity[1], 0.);
    assert_eq!(effects.frames()[0].state.angles[1], angle);
    Ok(())
}

#[test]
fn ambient_births_match_recorded_arena_clock_and_world_origin() -> Result<()> {
    let ambient = || {
        effects(births([0, 5]), false).with_ambient(Some(AmbientEffect {
            appearance: request().appearance,
            interval: 30,
            translation: [0.; 3],
            yaw_degrees: 0.,
        }))
    };
    // Triet Ruins 2 rotates the arena translation and the particle's local
    // offset in the same direction. Only the latter waits for the first visit.
    let birth = ParticleBirth {
        offset: [2800., 200., 0.].map(|v| Some(ValueRange::fixed(v))),
        ..Default::default()
    };
    let mut ruins = effects(vec![emit(0, birth)], false).with_ambient(Some(AmbientEffect {
        appearance: request().appearance,
        interval: 120,
        translation: [-400., 0., 0.],
        yaw_degrees: 90.,
    }))?;
    let frame = frame();
    ruins.advance(&frame, false)?;
    let particle = &ruins.particles.values().next().unwrap().frame;
    assert!(particle.origin[0].abs() < 0.001);
    assert_eq!(particle.origin[2], 400.);
    assert_eq!(particle.state.offset, [2800., 200., 0.]);
    ruins.advance(&frame, false)?;
    let particle = &ruins.frames()[0];
    assert!(particle.state.offset[0].abs() < 0.001);
    assert_eq!(particle.state.offset[2], -2800.);

    let mut effects = ambient()?;
    let mut births = Vec::new();
    for tick in 1..=150 {
        let before = effects.next_particle;
        effects.advance(&frame, (60..=105).contains(&tick))?;
        if effects.next_particle != before {
            let particle = &effects.particles[&ParticleId(before)];
            assert_eq!(particle.frame.origin, [0.; 3]);
            births.push((tick, particle.age));
        }
    }
    // Arena 15 supplies the thirty-update repetition and entry hold;
    // arena 14 supplies the ordinary age-one delayed emission.
    assert_eq!(
        births,
        [
            (1, 0),
            (6, 1),
            (31, 0),
            (36, 1),
            (107, 0),
            (112, 1),
            (137, 0),
            (142, 1)
        ]
    );
    let mut paused = ambient()?;
    let mut uninterrupted = ambient()?;
    paused.advance(&frame, false)?;
    uninterrupted.advance(&frame, false)?;
    let mut held = frame.clone();
    held.cues.push(Cue::Casting {
        source: None,
        actor: ActorId(0),
        action: crate::ActionKey(0),
        phase: crate::CastPhase::SceneOpening,
    });
    paused.advance(&held, false)?;
    held.cues.clear();
    held.clock = crate::BattleClock::SpellTransition;
    for _ in 0..60 {
        paused.advance(&held, false)?;
        assert_eq!(paused.frames(), uninterrupted.frames());
    }
    for _ in 0..60 {
        paused.advance(&frame, false)?;
        uninterrupted.advance(&frame, false)?;
        assert_eq!(paused.frames(), uninterrupted.frames());
    }
    Ok(())
}

#[test]
fn action_effects_pause_births_with_the_actor_but_keep_particles_running() -> Result<()> {
    for (initialized, interrupted) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut emitter = effects(births([0, 1, 2]), false);
        let mut snapshot = frame();
        let action = crate::ActionId(7);
        snapshot.actions.push((action, ActorId(0), 0));
        snapshot.cues = vec![if initialized {
            Cue::InitializedActionEffect {
                action,
                request: request(),
            }
        } else {
            Cue::ActionEffect {
                action,
                request: request(),
            }
        }];
        emitter.advance(&snapshot, false)?;
        assert_eq!(emitter.frames().len(), 2 * usize::from(initialized));
        snapshot.cues.clear();
        emitter.advance(&snapshot, false)?;
        assert_eq!(emitter.frames().len(), 1 + 2 * usize::from(initialized));
        snapshot.cues = vec![Cue::RetireActionEffects(action)];
        if interrupted {
            snapshot.actions.clear();
            snapshot.cues = vec![Cue::Interrupted { action }];
        }
        emitter.advance(&snapshot, false)?;
        let surviving = if initialized {
            3
        } else if interrupted {
            1
        } else {
            2
        };
        assert_eq!(emitter.frames().len(), surviving);
        assert!(emitter.emitters.is_empty());
        snapshot.cues.clear();
        emitter.advance(&snapshot, false)?;
        assert_eq!(emitter.frames().len(), surviving);
    }
    let mut effects = effects(births([0, 1, 4]), false);
    let mut frame = frame();
    let action = crate::ActionId(7);
    frame.actions.push((action, ActorId(0), 0));
    frame.actors[0].position = [10., 20., 30.];
    let mut spawn = request();
    spawn.follow = Some(EffectFollow::Actor(ActorId(0)));
    frame.cues.push(Cue::ActionEffect {
        action,
        request: spawn,
    });
    effects.advance(&frame, false)?;
    assert!(effects.frames().is_empty());

    frame.cues.clear();
    frame.actors[0].position[0] = 100.;
    // A contact starts hit-stop after this update's actor clock already ran.
    frame.actors[0].hit_stop = 2;
    effects.advance(&frame, false)?;
    assert_eq!(effects.frames()[0].origin, [10., 20., 30.]);
    let frozen = effects.frames();
    effects.advance(&frame, true)?;
    assert_eq!(effects.frames(), frozen);
    frame.clock = crate::BattleClock::SpellTransition;
    for _ in 0..60 {
        effects.advance(&frame, false)?;
        assert_eq!(effects.frames(), frozen);
        assert_eq!(effects.particles.len(), 1);
    }
    frame.clock = crate::BattleClock::Running;
    frame.paused_actors.push(ActorId(0));
    for remaining in [1, 0] {
        frame.actors[0].hit_stop = remaining;
        effects.advance(&frame, false)?;
        assert_eq!(effects.frames().len(), 1);
    }
    assert_eq!(effects.particles.values().next().unwrap().age, 3);
    frame.paused_actors.clear();
    frame.actors[0].position[0] = 200.;
    effects.advance(&frame, false)?;
    assert_eq!(effects.frames().len(), 2);
    assert_eq!(effects.frames()[1].origin, [100., 20., 30.]);
    let later_particle = effects.frames()[1].id;

    frame.cues = vec![Cue::PauseActionEffects(action)];
    let age = effects.particles.values().next().unwrap().age;
    for _ in 0..2 {
        effects.advance(&frame, false)?;
        assert_eq!(effects.frames().len(), 2);
    }
    assert_eq!(effects.particles.values().next().unwrap().age, age + 2);

    frame.cues = vec![Cue::RetireActionEffects(action)];
    effects.advance(&frame, false)?;
    assert!(effects.emitters.is_empty());
    // The older particle expires naturally; retirement preserves the later birth.
    assert_eq!(effects.frames().len(), 1);
    assert_eq!(effects.frames()[0].id, later_particle);
    let immediate = crate::ActionId(8);
    frame.actions.push((immediate, ActorId(0), 0));
    frame.cues = vec![
        Cue::ActionEffect {
            action: immediate,
            request: request(),
        },
        Cue::RetireActionEffects(immediate),
    ];
    effects.advance(&frame, false)?;
    assert!(effects.emitters.is_empty());
    assert_eq!(effects.frames().len(), 1);
    assert_eq!(effects.frames()[0].id, later_particle);
    frame.cues.clear();
    frame.actions.clear();
    for _ in 0..10 {
        effects.advance(&frame, false)?;
    }
    assert!(effects.frames().is_empty());
    Ok(())
}

#[test]
fn action_emission_matches_recorded_hit_stop_delays() -> Result<()> {
    let mut effects = effects(births([28, 33, 38, 43]), false);
    let mut frame = frame();
    let action = crate::ActionId(7);
    frame.actions.push((action, ActorId(0), 0));
    let mut births = Vec::new();
    // Two two-update contact holds in the recorded dive attack.
    for tick in 0..55 {
        frame.paused_actors = if matches!(tick, 23 | 24 | 32 | 33) {
            vec![ActorId(0)]
        } else {
            vec![]
        };
        frame.cues = if tick == 0 {
            vec![Cue::ActionEffect {
                action,
                request: request(),
            }]
        } else {
            vec![]
        };
        effects.advance(&frame, false)?;
        if effects.particles.values().any(|particle| particle.age == 1) {
            births.push(tick);
        }
    }
    assert_eq!(births, [31, 38, 43, 48]);
    Ok(())
}

#[test]
fn scene_effects_hold_expire_and_clear_at_combat_retirement() -> Result<()> {
    let mut effects = effects(
        vec![
            emit(0, Default::default()),
            ScheduledEvent {
                at: 2,
                operation: EffectOperation::Sound { id: 1, priority: 0 },
            },
            ScheduledEvent {
                at: 2,
                operation: EffectOperation::Shake {
                    duration: 12,
                    amplitude: 8,
                },
            },
            ScheduledEvent {
                at: 2,
                operation: EffectOperation::StageTint {
                    color: [24; 3],
                    duration: 150,
                },
            },
            ScheduledEvent {
                at: 2,
                operation: EffectOperation::Notice {
                    text: "Poisonous Pollen".into(),
                },
            },
        ],
        false,
    );
    let mut frame = frame();
    frame.cues = vec![Cue::Effect(request())];
    assert!(effects.advance(&frame, false)?.is_empty());
    let first = effects.frames();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].origin, request().origin);
    frame.cues.clear();
    for _ in 0..5 {
        assert!(effects.advance(&frame, true)?.is_empty());
        assert_eq!(effects.frames(), first);
    }
    effects.advance(&frame, false)?;
    let due = effects.advance(&frame, false)?;
    assert!(
        due.iter()
            .any(|c| matches!(c, Cue::Sound { sound, .. } if *sound == crate::Sound::Cue(1)))
    );
    assert!(due.contains(&Cue::Shake {
        duration: 12,
        amplitude: 8
    }));
    assert!(due.contains(&Cue::StageTint(crate::StageTint {
        color: [24; 3],
        duration: 150,
    })));
    assert!(due.contains(&Cue::EffectNotice {
        actor: ActorId(0),
        text: "Poisonous Pollen".into(),
        duration: 90,
    }));
    for _ in 0..3 {
        assert!(effects.advance(&frame, false)?.is_empty());
    }
    assert_eq!(effects.frames().len(), 1);
    effects.advance(&frame, false)?;
    assert!(effects.frames().is_empty());
    let mut other_bank = EffectBank::clone(&effects.banks[&ResourceId(77)]);
    other_bank.resource = ResourceId(78);
    assert!(Arc::ptr_eq(
        &other_bank.members[&1],
        &effects.banks[&ResourceId(77)].members[&1]
    ));
    effects.banks.insert(ResourceId(78), Arc::new(other_bank));
    let mut other_owner = request();
    other_owner.owner = ActorId(1);
    let mut other_resource = request();
    other_resource.appearance.resource = ResourceId(78);
    frame.cues = vec![
        Cue::Effect(request()),
        Cue::Effect(other_owner),
        Cue::Effect(other_resource),
    ];
    effects.advance(&frame, false)?;
    frame.cues = vec![Cue::ClearEffectBank {
        actor: ActorId(0),
        resource: ResourceId(77),
    }];
    effects.advance(&frame, true)?;
    assert_eq!(
        effects
            .frames()
            .iter()
            .map(|p| (p.owner, p.resource))
            .collect::<Vec<_>>(),
        [(ActorId(1), ResourceId(77)), (ActorId(0), ResourceId(78))],
    );
    assert_eq!(
        effects
            .emitters
            .iter()
            .map(|e| (e.actor, e.appearance.resource))
            .collect::<Vec<_>>(),
        [(ActorId(1), ResourceId(77)), (ActorId(0), ResourceId(78))],
    );
    frame.cues = vec![Cue::CombatRetired];
    effects.advance(&frame, true)?;
    assert!(effects.frames().is_empty() && effects.emitters.is_empty());
    // New result feedback can still use the same prepared assets.
    frame.cues = vec![Cue::Effect(request())];
    effects.advance(&frame, false)?;
    assert_eq!(effects.frames().len(), 1);
    Ok(())
}

#[test]
fn bone_particles_sample_current_pose_with_explicit_following() -> Result<()> {
    use resonance_content::animation::Transform;
    for (following, static_model) in [(false, false), (true, false), (false, true), (true, true)] {
        let birth = ParticleBirth {
            origin_bone: (!following || static_model).then_some(0),
            ..Default::default()
        };
        let mut effects = effects(vec![emit(1, birth)], false);
        effects.diagnostics = Diagnostics::new(true);
        let bank = Arc::make_mut(effects.banks.get_mut(&ResourceId(77)).unwrap());
        if static_model {
            bank.models.insert(
                0,
                crate::PreparedEffectModel::new(Arc::new(crate::EffectModelDefinition {
                    resource: ResourceId(77),
                    skeleton: crate::tests::model_definition(77, [(0, 1.)]).skeleton,
                    motions: Default::default(),
                    secondary_motion: vec![],
                }))?,
            );
        }
        let effect = Arc::make_mut(bank.members.get_mut(&1).unwrap());
        let particle = Arc::make_mut(effect.particles.get_mut(&0).unwrap());
        particle.model = static_model.then_some(ModelBinding {
            slot: 0,
            animation: None,
            repeat: false,
            reverse_at: None,
            program_animation: false,
            attachment: None,
        });
        particle.data.follow_bone = following.then_some(0);
        particle.data.state.offset = [0., 0., 20.];
        particle.data.state.velocity = [0.; 3];
        particle.data.state.acceleration = [0.; 3];
        particle.data.jerk = [0.; 3];
        particle.data.state.angular_velocity = [0.; 3];
        particle.data.state.orbit = [0.; 3];
        particle.data.orbit_velocity = [0.; 3];
        effect.validate(&mut |slot| bank.models.get(&slot), &|_| true)?;
        if following && static_model {
            let mut mismatch = effect.clone();
            let EffectOperation::Spawn { birth, .. } =
                &mut Arc::make_mut(&mut mismatch.events)[0].operation
            else {
                unreachable!();
            };
            birth.origin_bone = Some(1);
            assert!(
                mismatch
                    .validate(&mut |slot| bank.models.get(&slot), &|_| true)
                    .is_err()
            );
        }
        let mut frame = frame();
        let mut model = actor_model(&frame.actors[0])?;
        model.world = Transform {
            translation: [100., 10., 20.],
            ..Default::default()
        }
        .matrix();
        model.particle_world = model.world;
        frame.models.push(model);
        frame.cues.push(Cue::Effect(request()));
        effects.advance(&frame, false)?;
        assert!(effects.frames().is_empty());
        frame.cues.clear();
        Arc::make_mut(&mut frame.models[0].bones).global[0] = Transform {
            translation: [2., 3., 4.],
            ..Default::default()
        }
        .matrix();
        effects.advance(&frame, false)?;
        let first = effects.frames()[0].clone();
        assert_eq!(first.origin, [102., 13., 24.]);
        assert_eq!(first.model.is_some(), static_model);
        Arc::make_mut(&mut frame.models[0].bones).global[0] = Transform {
            translation: [30., 40., 50.],
            rotation: [0., 1., 0., 0.],
            scale: [2., 3., 4.],
        }
        .matrix();
        // The movement takes effect next tick, but the current drawing is already raised.
        frame.models[0].world[3][0] += 7.;
        frame.models[0].world[3][1] += 5.;
        frame.models[0].sole_lift = 5.;
        effects.advance(&frame, false)?;
        let next = &effects.frames()[0];
        assert_eq!(next.id, first.id);
        assert_eq!(
            next.origin,
            if following {
                [130., 55., 70.]
            } else {
                first.origin
            }
        );
        assert_eq!(next.state.offset, first.state.offset);
        assert_eq!(next.state.angles, first.state.angles);
        if following {
            frame.models[0].sole_lift = 0.;
            frame.models[0].world[3][1] -= 5.;
            frame.models[0].particle_world = frame.models[0].world;
            effects.advance(&frame, false)?;
            assert_eq!(effects.frames()[0].origin, [137., 50., 70.]);
        }
        assert!(effects.diagnostics.entries().is_empty());
    }
    for following in [false, true] {
        let mut effects = effects(births([0, 0]), false);
        let bank = Arc::make_mut(effects.banks.get_mut(&ResourceId(77)).unwrap());
        let effect = Arc::make_mut(bank.members.get_mut(&1).unwrap());
        let EffectOperation::Spawn { birth, .. } =
            &mut Arc::make_mut(&mut effect.events)[1].operation
        else {
            unreachable!();
        };
        birth.attachment_bone = Some(1);
        assert!(
            effect
                .validate(&mut |slot| bank.models.get(&slot), &|_| true)
                .is_err()
        );
        let particle = Arc::make_mut(effect.particles.get_mut(&0).unwrap());
        particle.data.follow_bone = following.then_some(0);
        particle.data.owner_bone = (!following).then_some(0);
        effect.validate(&mut |slot| bank.models.get(&slot), &|_| true)?;
        let mut frame = frame();
        let mut model = actor_model(&frame.actors[0])?;
        let bone = |x| {
            Transform {
                translation: [x, 0., 0.],
                ..Default::default()
            }
            .matrix()
        };
        model.world = Transform::default().matrix();
        model.particle_world = model.world;
        model.bones = Arc::new(resonance_content::animation::pose::Palette::independent(
            vec![bone(10.), bone(20.)],
        ));
        frame.models.push(model);
        frame.cues.push(Cue::Effect(request()));
        effects.advance(&frame, false)?;
        let first = effects.frames();
        assert_eq!(first.len(), 2);
        for (index, particle) in first.iter().enumerate() {
            assert_eq!(particle.owner_bone, (!following).then_some(index as u8));
            assert_eq!(
                particle.origin,
                if following {
                    [10. + index as f32 * 10., 0., 0.]
                } else {
                    request().origin
                }
            );
        }
        frame.cues.clear();
        frame.models[0].bones = Arc::new(resonance_content::animation::pose::Palette::independent(
            vec![bone(30.), bone(40.)],
        ));
        effects.advance(&frame, false)?;
        for (index, particle) in effects.frames().iter().enumerate() {
            assert_eq!(particle.owner_bone, first[index].owner_bone);
            assert_eq!(
                particle.origin,
                if following {
                    [30. + index as f32 * 10., 0., 0.]
                } else {
                    first[index].origin
                }
            );
        }
    }
    Ok(())
}

#[test]
fn following_particles_can_use_a_fixed_world_origin() -> Result<()> {
    let mut effects = effects(births([0, 2]), true);
    effects.diagnostics = Diagnostics::new(true);
    let mut frame = frame();
    let spawn = request();
    frame.cues = vec![Cue::Effect(spawn.clone())];
    effects.advance(&frame, false)?;
    frame.cues.clear();
    frame.actors[0].position = [100., 200., 300.];
    for _ in 0..2 {
        effects.advance(&frame, false)?;
    }
    assert_eq!(effects.frames().len(), 2);
    assert!(
        effects
            .frames()
            .iter()
            .all(|particle| particle.origin == spawn.origin)
    );
    assert!(effects.diagnostics.entries().is_empty());
    Ok(())
}

#[test]
fn projectile_retirement_removes_attachments_but_finishes_independent_bursts() -> Result<()> {
    for (followed, attached) in [(false, true), (true, true), (false, false)] {
        let mut effects = effects(births([0, 2, 7]), followed);
        if followed {
            let bank = Arc::make_mut(effects.banks.get_mut(&ResourceId(77)).unwrap());
            let effect = Arc::make_mut(bank.members.get_mut(&1).unwrap());
            let particle = Arc::make_mut(effect.particles.get_mut(&0).unwrap());
            particle.data.follow_orientation = true;
            particle.data.state.geometry = ParticleGeometry::Quad {
                vertices: [[0.; 3]; 4],
                velocity: [[0.; 3]; 4],
            };
        }
        let mut frame = frame();
        let parent = crate::ProjectileId(1);
        frame.projectiles.push(crate::ProjectileFrame {
            id: parent,
            owner: ActorId(0),
            target: ActorId(1),
            position: [5., 6., 7.],
            velocity: [1., 1., 0.],
            heading: 0.,
            age: 0,
            contact_active: false,
            disarmed: false,
            shadow: None,
        });
        let mut spawn = request();
        spawn.follow = attached.then_some(EffectFollow::Projectile(parent));
        let origin = if followed {
            frame.projectiles[0].position
        } else {
            spawn.origin
        };
        frame.cues = vec![Cue::InitializedEffect(spawn)];
        effects.advance(&frame, false)?;
        assert_eq!(effects.frames().len(), 1);
        assert_eq!(effects.particles.values().next().unwrap().age, 1);
        let first = effects.frames()[0].clone();
        assert_eq!(first.origin, origin);
        if followed {
            assert!((first.state.angles[0] + 45.).abs() < 0.001);
            assert_eq!(first.state.angles[1], 90.);
        }
        frame.cues.clear();
        frame.projectiles[0].position[0] += 10.;
        effects.advance(&frame, false)?;
        assert_eq!(
            effects.frames()[0].origin[0],
            if followed { 15. } else { origin[0] }
        );
        if followed {
            assert_eq!(effects.frames()[0].state.angles[..2], [270., 90.]);
        }
        assert_eq!(effects.frames().len(), 2);
        effects.advance(&frame, false)?;
        assert_eq!(effects.frames().len(), 2);
        frame.projectiles.clear();
        effects.advance(&frame, true)?;
        assert_eq!(effects.emitters.is_empty(), attached && followed);
        assert_eq!(effects.frames().len(), 2 * usize::from(!followed));
        let last_anchor = if attached { [15., 6., 7.] } else { origin };
        for _ in 0..5 {
            effects.advance(&frame, false)?;
        }
        assert!(effects.emitters.is_empty());
        assert_eq!(effects.frames().len(), usize::from(!followed));
        if !followed {
            assert_eq!(effects.frames()[0].origin, last_anchor);
        }
        for _ in 0..10 {
            effects.advance(&frame, false)?;
        }
        assert!(effects.frames().is_empty());
        assert!(effects.emitters.is_empty());
    }
    Ok(())
}

#[test]
fn effects_keep_birth_order_and_retire_before_the_next_cast() -> Result<()> {
    let birth = ParticleBirth {
        random_draws: 2,
        ..Default::default()
    };
    let mut effects = effects(vec![emit(0, birth.clone()), emit(2, birth)], false);
    let mut frame = frame();
    let requests: Vec<_> = [ActorId(0), ActorId(1)]
        .into_iter()
        .map(|owner| Cue::Effect(EffectRequest { owner, ..request() }))
        .collect();
    frame.cues.clone_from(&requests);
    effects.advance(&frame, false)?;
    frame.cues.clear();
    for _ in 0..2 {
        effects.advance(&frame, false)?;
    }
    let mut published = Vec::new();
    effects.write_frames(&mut published);
    assert_eq!(
        published.iter().map(|p| p.owner).collect::<Vec<_>>(),
        [ActorId(0), ActorId(1), ActorId(0), ActorId(1)]
    );
    let last_id = published.last().unwrap().id;
    for _ in 0..6 {
        effects.advance(&frame, false)?;
        effects.write_frames(&mut published);
    }
    assert!(effects.emitters.is_empty() && effects.spare_emitters.is_empty());
    assert!(effects.particles.is_empty() && published.is_empty());
    frame.cues = requests;
    effects.advance(&frame, false)?;
    effects.write_frames(&mut published);
    assert_eq!(
        published.iter().map(|p| p.owner).collect::<Vec<_>>(),
        [ActorId(0), ActorId(1)]
    );
    assert!(published.iter().all(|p| p.id > last_id));
    Ok(())
}

#[test]
fn birth_variation_faults_and_pool_pressure_do_not_damage_other_feedback() -> Result<()> {
    for (min, max, step, choices) in [
        (0.3, 0.7, 0.1, 5.),
        (14.1, 21.9, 0.1, 79.),
        (1.2, 1.8, 0.1, 7.),
        (0., 1., 0.3, 4.),
    ] {
        let range = ValueRange {
            min,
            max,
            step,
            draw: None,
            reverse: false,
        };
        assert_eq!(range.choice_count(), choices);
        assert_eq!(
            range.sample(1. - 0.5 / choices),
            min + (choices - 1.) * step
        );
    }
    let range = ValueRange {
        min: -10.,
        max: 10.,
        step: 0.,
        draw: Some(0),
        reverse: false,
    };
    let birth = ParticleBirth {
        random_draws: 3,
        offset: [
            Some(range),
            Some(ValueRange {
                draw: Some(1),
                ..range
            }),
            Some(range),
        ],
        angular_velocity: [
            Some(ValueRange {
                reverse: true,
                ..range
            }),
            None,
            None,
        ],
        size: [
            Some(ValueRange {
                min: 10.,
                max: 20.,
                step: 0.,
                draw: Some(2),
                reverse: false,
            }),
            Some(ValueRange {
                min: 20.,
                max: 40.,
                step: 0.,
                draw: Some(2),
                reverse: false,
            }),
            None,
        ],
        palette: Some(ValueRange::fixed(19.)),
        ..Default::default()
    };
    #[cfg(feature = "test-support")]
    {
        let carried = ParticleBirth {
            offset: [Some(range), None, None],
            ..Default::default()
        };
        let mut replay = effects(
            vec![emit(0, birth.clone()), emit(1, carried.clone())],
            false,
        );
        replay.diagnostics = Diagnostics::new(true);
        let request = request();
        replay.observe_fixture_births(&[(request.owner, request.appearance, 0)])?;
        replay.fixture_birth_inputs(vec![FixtureEffectBirth {
            owner: request.owner,
            appearance: request.appearance,
            spawn: 0,
            particle: 0,
            first_draw: 0,
            birth: birth.clone(),
            samples: vec![0.25, 0.75, 0.5],
            model_ordinal: Some(1),
            heading: None,
        }])?;
        assert!(replay.finish_fixture_birth_inputs().is_err());
        let mut frame = frame();
        frame.cues.push(Cue::Effect(request.clone()));
        replay.advance(&frame, false)?;
        replay.finish_fixture_birth_inputs()?;
        let shown = replay.frames();
        assert_eq!(shown[0].state.offset, [-5., 5., -5.]);
        assert_eq!(shown[0].state.angular_velocity[0], 5.);
        replay.fixture_birth_inputs(vec![FixtureEffectBirth {
            owner: request.owner,
            appearance: request.appearance,
            spawn: 1,
            particle: 0,
            first_draw: 3,
            birth: carried,
            samples: Vec::new(),
            model_ordinal: None,
            heading: None,
        }])?;
        frame.cues.clear();
        replay.advance(&frame, false)?;
        replay.finish_fixture_birth_inputs()?;
        assert_eq!(replay.frames().last().unwrap().state.offset[0], -5.);
        frame.cues.push(Cue::Effect(request));
        assert!(
            replay.advance(&frame, false).is_err(),
            "extra recorded birth"
        );
    }
    let mut effects = effects(vec![emit(0, birth)], false);
    let mut frame = frame();
    let overlapping_births = 400;
    frame.cues = vec![Cue::Effect(request()); overlapping_births];
    effects.advance(&frame, false)?;
    assert_eq!(effects.frames().len(), overlapping_births);
    assert!(effects.diagnostics.entries().is_empty());
    let held = effects.frames();
    frame.cues.clear();
    effects.advance(&frame, true)?;
    assert_eq!(effects.frames(), held);
    for _ in 0..6 {
        effects.advance(&frame, false)?;
    }
    assert!(effects.frames().is_empty());
    frame.cues = vec![Cue::Effect(request())];
    effects.advance(&frame, false)?;
    let first = effects.frames()[0].clone();
    assert_eq!(first.state.palettes[0], 19);
    assert!(first.state.finite());
    assert_eq!(first.state.offset[0], first.state.offset[2]);
    assert_ne!(first.state.offset[0], first.state.offset[1]);
    assert_eq!(first.state.offset[0], -first.state.angular_velocity[0]);
    let ParticleGeometry::Size { value, .. } = first.state.geometry else {
        panic!("size geometry")
    };
    assert_eq!(value[1], value[0] * 2.);
    let mut invalid = request();
    invalid.scale = f32::MAX;
    frame.cues = vec![Cue::Effect(invalid)];
    effects.advance(&frame, false)?;
    assert_eq!(effects.frames().len(), 1);
    assert_eq!(effects.frames()[0].id, first.id);
    assert_eq!(effects.diagnostics.entries().len(), 1);
    frame.cues = vec![Cue::Effect(EffectRequest {
        appearance: EffectAppearance {
            resource: ResourceId(999),
            member: 1,
        },
        ..request()
    })];
    effects.advance(&frame, false)?;
    assert_eq!(effects.frames().len(), 1);
    assert_eq!(effects.diagnostics.entries().len(), 2);
    Ok(())
}

#[test]
fn passive_groups_repeat_per_owner_pause_and_retire() -> Result<()> {
    // Authored schedules: Fire Bird, Ktugach, and the immediate-only
    // Fire Element/Shadow programs. Startup advances the emitter, not particles.
    for (schedule, interval, expected) in [
        (
            vec![(0, 0), (5, 3), (10, 6), (15, 9), (20, 12)],
            13,
            vec![
                (1, 0),
                (5, 3),
                (10, 6),
                (14, 0),
                (15, 9),
                (18, 3),
                (20, 12),
                (23, 6),
                (27, 0),
            ],
        ),
        (
            vec![(0, 0), (3, 1), (6, 2), (9, 3)],
            12,
            vec![
                (1, 0),
                (3, 1),
                (6, 2),
                (9, 3),
                (13, 0),
                (15, 1),
                (18, 2),
                (21, 3),
                (25, 0),
            ],
        ),
        (vec![(0, 0)], 61, vec![(1, 0), (62, 0), (123, 0)]),
        (vec![(0, 0)], 60, vec![(1, 0), (61, 0), (121, 0)]),
        (vec![(0, 0)], 1, vec![(1, 0), (2, 0), (3, 0)]),
    ] {
        let mut particle = crate::tests::particle_definition(0);
        particle.data.state.effect_group = Some(0);
        particle.data.state.offset = [0., 30., 0.];
        particle.data.lifetime = Some(32);
        let events = schedule
            .into_iter()
            .map(|(at, group)| {
                emit(
                    at,
                    ParticleBirth {
                        effect_group: Some(group),
                        ..Default::default()
                    },
                )
            })
            .collect();
        let bank = bank([(1, definition(events, Arc::new(particle)))])?;
        let mut effects = Effects::new(vec![bank], None, 1, Diagnostics::new(true))?
            .with_passive(vec![passive(0, interval), passive(1, interval)])?;
        let mut frame = frame();
        frame.actors[0].state.body.scale = 0.9;
        frame.actors[0].state.effect_scale = 1.;
        let mut births = [Vec::new(), Vec::new()];
        for tick in 1..=2 * u32::from(interval) + 1 {
            let before = effects.next_particle;
            effects.advance(&frame, false)?;
            for id in before..effects.next_particle {
                let particle = &effects.particles[&ParticleId(id)];
                births[particle.frame.owner.index()]
                    .push((tick, particle.frame.state.effect_group.unwrap()));
                assert_eq!(particle.age, 1);
                let expected_y = if particle.frame.owner == ActorId(0) {
                    27.
                } else {
                    30.
                };
                assert!((particle.frame.state.offset[1] - expected_y).abs() < 0.00001);
            }
            let saved = effects.frames();
            effects.advance(&frame, true)?;
            assert_eq!(saved, effects.frames());
        }
        assert_eq!(births[0], births[1]);
        assert_eq!(births[0], expected);
        // A defeated body's glow continues until the body disappears.
        // Already emitted particles finish normally.
        frame.actors[0].state.hp = 0;
        frame.actors[0].state.availability = crate::ActorAvailability::Dead;
        frame.models.push(actor_model(&frame.actors[0])?);
        if interval == 1 {
            for _ in 0..3 {
                let before = effects.next_particle;
                effects.advance(&frame, false)?;
                assert_eq!(effects.next_particle - before, 2);
            }
        }
        frame.models[0].visible = false;
        if interval == 1 {
            let before = effects.next_particle;
            effects.advance(&frame, false)?;
            assert_eq!(effects.next_particle - before, 2);
            let before = effects.next_particle;
            effects.advance(&frame, false)?;
            assert_eq!(effects.next_particle - before, 1);
        }
        for _ in 0..52_u16.div_ceil(interval) * interval {
            effects.advance(&frame, false)?;
        }
        assert!(!effects.frames().is_empty());
        assert!(
            effects
                .frames()
                .iter()
                .all(|particle| particle.owner == ActorId(1))
        );
        frame.cues.push(Cue::CombatRetired);
        effects.advance(&frame, false)?;
        frame.cues.clear();
        for _ in 0..26 {
            effects.advance(&frame, false)?;
        }
        assert!(effects.frames().is_empty() && effects.emitters.is_empty());
    }
    {
        let mut idle = effects(births([0]), false).with_passive(vec![PassiveEffect {
            idle_only: true,
            ..passive(0, 2)
        }])?;
        let initial = idle.next_particle;
        let mut frame = frame();
        idle.advance(&frame, false)?;
        assert_eq!(idle.next_particle, initial);
        frame.combat_active = true;
        idle.advance(&frame, false)?;
        assert_eq!(idle.next_particle, initial + 1);
        frame.actors[0].activity = crate::Activity::Action;
        for _ in 0..4 {
            idle.advance(&frame, false)?;
        }
        assert_eq!(idle.next_particle, initial + 1);
        frame.actors[0].activity = crate::Activity::Idle;
        let mut body = actor_model(&frame.actors[0])?;
        body.blend_weight = 0.5;
        frame.models.push(body);
        idle.advance(&frame, false)?;
        assert_eq!(idle.next_particle, initial + 1);
        frame.models[0].blend_weight = 1.;
        idle.advance(&frame, false)?;
        assert_eq!(idle.next_particle, initial + 2);
        idle.advance(&frame, false)?;
        assert_eq!(idle.next_particle, initial + 2);
        idle.advance(&frame, false)?;
        assert_eq!(idle.next_particle, initial + 3);
    }
    let mut effects = effects(
        vec![emit(
            0,
            ParticleBirth {
                origin_bone: Some(0),
                ..Default::default()
            },
        )],
        false,
    )
    .with_passive(vec![PassiveEffect {
        weapon: Some(ResourceId(100)),
        ..passive(0, 2)
    }])?;
    let mut frame = frame();
    frame.weapons.push(crate::WeaponFrame {
        normal_draw_override: None,
        attachment: None,
        owner: ActorId(0),
        slot: Some(crate::WeaponSlot(0)),
        visible: true,
        resource: ResourceId(100),
        tint: [255; 4],
        material: Default::default(),
        clip: None,
        frame: 0.,
        world: glam::Mat4::from_translation(glam::Vec3::new(20., 0., 0.)).to_cols_array_2d(),
        bones: Arc::new(resonance_content::animation::pose::Palette::independent(
            vec![glam::Mat4::from_translation(glam::Vec3::new(0., 3., 0.)).to_cols_array_2d()],
        )),
        links: vec![],
        texture: None,
    });
    for _ in 0..2 {
        effects.advance(&frame, false)?;
        assert!(effects.frames().is_empty());
    }
    effects.advance(&frame, false)?;
    assert_eq!(effects.frames().len(), 1);
    assert_eq!(effects.frames()[0].origin, [20., 3., 0.]);
    frame.weapons[0].world[3][0] = 40.;
    frame.weapons[0].visible = false;
    effects.advance(&frame, false)?;
    assert_eq!(effects.frames()[0].origin, [20., 3., 0.]);
    for _ in 0..8 {
        effects.advance(&frame, false)?;
    }
    assert!(effects.frames().is_empty());
    frame.weapons[0].visible = true;
    for _ in 0..2 {
        effects.advance(&frame, false)?;
    }
    assert_eq!(effects.frames().len(), 1);
    assert_eq!(effects.frames()[0].origin, [40., 3., 0.]);
    frame.cues.push(Cue::CombatRetired);
    effects.advance(&frame, false)?;
    frame.cues.clear();
    for _ in 0..8 {
        effects.advance(&frame, false)?;
    }
    assert!(effects.frames().is_empty());
    Ok(())
}

#[test]
fn floor_bounces_emit_prepared_children_once_per_crossing() -> Result<()> {
    let mut parent = crate::tests::particle_definition(0);
    parent.data.ground_restitution = Some(0.65);
    parent.data.bounce_effect = Some(2);
    parent.data.state.offset = [0., -3., 0.];
    parent.data.state.velocity = [0., -2., 0.];
    parent.data.state.acceleration = [0.; 3];
    parent.data.jerk = [0.; 3];
    let mut child = crate::tests::particle_definition(1);
    child.data.state.offset = [0., 1., 0.];
    child.data.state.velocity = [0.; 3];
    child.data.state.acceleration = [0.; 3];
    let parent = definition(births([0]), Arc::new(parent));
    assert!(bank([(1, parent.clone())]).is_err());
    let child = Arc::new(EffectDefinition {
        events: Arc::new(vec![ScheduledEvent {
            at: 0,
            operation: EffectOperation::Spawn {
                particle: 1,
                blend: None,
                palette: None,
                birth: Default::default(),
            },
        }]),
        particles: [(1, Arc::new(child))].into(),
    });
    let bank = bank([(1, parent), (2, child)])?;
    let mut effects = Effects::new(vec![bank], None, 7, Diagnostics::new(true))?;
    let frame = frame();
    effects.start(&request(), &frame, None)?;
    effects.advance(&frame, false)?;
    assert_eq!(effects.particles.len(), 2);
    let parent_id = crate::ParticleId(1);
    let parent = &effects.particles[&parent_id];
    assert_eq!(parent.frame.origin[1] + parent.frame.state.offset[1], 0.);
    assert_eq!(parent.frame.state.velocity[1], 1.3);
    let child = &effects.particles[&crate::ParticleId(2)];
    assert_eq!(child.frame.origin, [1., 0., 3.]);
    assert_eq!(child.age, 1);
    effects.advance(&frame, true)?;
    effects.advance(&frame, false)?;
    assert_eq!(effects.particles.len(), 2);
    let parent = &mut effects.particles.get_mut(&parent_id).unwrap().frame.state;
    parent.offset[1] = -3.;
    parent.velocity[1] = -1.;
    effects.advance(&frame, false)?;
    assert_eq!(effects.particles.len(), 3);
    Ok(())
}

#[test]
fn spell_openings_preserve_existing_effect_schedules() -> Result<()> {
    let mut effects = effects(births([0, 4, 8]), false);
    let mut frame = frame();
    frame.cues = vec![Cue::Effect(request())];
    effects.advance(&frame, false)?;
    frame.cues = vec![
        Cue::Casting {
            source: None,
            actor: ActorId(1),
            action: crate::ActionKey(0),
            phase: crate::CastPhase::SceneOpening,
        },
        Cue::InitializedEffect(EffectRequest {
            owner: ActorId(1),
            ..request()
        }),
    ];
    effects.advance(&frame, false)?;
    frame.cues.clear();
    frame.clock = crate::BattleClock::Held;
    effects.advance(&frame, true)?;
    frame.clock = crate::BattleClock::SpellTransition;
    for _ in 0..60 {
        effects.advance(&frame, false)?;
    }
    let births = |effects: &Effects, owner| {
        effects
            .particles
            .values()
            .filter(|p| p.frame.owner == owner)
            .count()
    };
    assert_eq!(births(&effects, ActorId(0)), 1);
    assert_eq!(births(&effects, ActorId(1)), 3);
    frame.clock = crate::BattleClock::Running;
    for _ in 0..3 {
        effects.advance(&frame, false)?;
    }
    assert_eq!(births(&effects, ActorId(0)), 2);
    Ok(())
}

#[test]
fn holds_visit_only_pause_enabled_effects_and_menus_freeze_everything() -> Result<()> {
    let particles: BTreeMap<_, _> = [false, true]
        .into_iter()
        .enumerate()
        .map(|(member, during_pause)| {
            let mut particle = crate::tests::particle_definition(member as u16);
            particle.data.lifetime = Some(100);
            particle.data.during_pause = during_pause;
            (member as u8, Arc::new(particle))
        })
        .collect();
    let definition = Arc::new(EffectDefinition {
        events: [0, 4]
            .into_iter()
            .flat_map(|at| {
                [0, 1].into_iter().map(move |particle| ScheduledEvent {
                    at,
                    operation: EffectOperation::Spawn {
                        particle,
                        blend: None,
                        palette: None,
                        birth: Default::default(),
                    },
                })
            })
            .collect::<Vec<_>>()
            .into(),
        particles,
    });
    let bank = bank([(1, definition)])?;
    let mut effects = Effects::new(vec![bank], None, 1, Diagnostics::new(true))?
        .with_passive(vec![passive(1, 20)])?;
    let mut frame = frame();
    frame.cues.push(Cue::Effect(request()));
    effects.advance(&frame, false)?;
    let ordinary_age = effects.emitters[0].age;
    let passive_remaining = effects.passive[0].remaining;
    frame.unison = Some(crate::UnisonFrame {
        generation: 1,
        phase: crate::UnisonPhase::Windup,
        initiator: ActorId(0),
        target: Some(ActorId(1)),
        elapsed: 1,
        blocked_slots: 0,
        selected: vec![],
        selected_actions: vec![],
        hidden: vec![],
        stage_color: None,
        completion: None,
        combination: None,
        feedback: None,
    });
    frame.cues = vec![Cue::EffectDuringPause(request())];
    effects.advance(&frame, false)?;
    frame.cues.clear();
    assert_eq!(effects.emitters[0].age, ordinary_age);
    assert_eq!(effects.passive[0].remaining, passive_remaining);
    let ages = |effects: &Effects| {
        effects
            .particles
            .values()
            .map(|p| p.age)
            .collect::<Vec<_>>()
    };
    // The ordinary particle is held; its already-born exempt sibling still runs.
    // The cinematic emitter's ordinary birth remains invisible until gameplay resumes.
    assert_eq!(ages(&effects), [1, 2, 1, 2, 0, 1]);
    frame.unison.as_mut().unwrap().phase = crate::UnisonPhase::Selecting;
    let frozen = ages(&effects);
    effects.advance(&frame, false)?;
    assert_eq!(ages(&effects), frozen);
    frame.unison.as_mut().unwrap().phase = crate::UnisonPhase::CombinationPose;
    effects.advance(&frame, false)?;
    assert_eq!(ages(&effects), [1, 3, 1, 3, 0, 2]);
    effects.advance(&frame, true)?;
    assert_eq!(ages(&effects), [1, 3, 1, 3, 0, 2]);
    frame.unison = None;
    effects.advance(&frame, false)?;
    assert_eq!(ages(&effects), [2, 4, 2, 4, 1, 3]);
    assert_eq!(effects.emitters[0].age, ordinary_age + 1);
    assert_eq!(effects.passive[0].remaining, passive_remaining - 1);
    frame.clock = crate::BattleClock::Held;
    let frozen = ages(&effects);
    effects.advance(&frame, true)?;
    assert_eq!(ages(&effects), frozen);
    let ordinary_age = effects.emitters[0].age;
    let passive_remaining = effects.passive[0].remaining;
    let births = effects.particles.len();
    for clock in [
        crate::BattleClock::TimedHold,
        crate::BattleClock::Rescue(ActorId(0)),
    ] {
        frame.clock = clock;
        let before: Vec<_> = effects
            .particles
            .iter()
            .map(|(&id, particle)| (id, particle.age, particle.definition.data.during_pause))
            .collect();
        effects.advance(&frame, true)?;
        for (id, age, advances) in before {
            assert_eq!(effects.particles[&id].age, age + u32::from(advances));
        }
        assert_eq!(effects.emitters[0].age, ordinary_age);
        assert_eq!(effects.passive[0].remaining, passive_remaining);
    }
    assert!(effects.particles.len() > births);
    frame.clock = crate::BattleClock::Running;
    frame.cues = vec![
        Cue::ClearEffects,
        Cue::Casting {
            source: None,
            actor: ActorId(0),
            action: crate::ActionKey(0),
            phase: crate::CastPhase::SceneOpening,
        },
        Cue::InitializedEffect(request()),
    ];
    effects.advance(&frame, false)?;
    assert_eq!(effects.emitters[0].age, 2);
    assert_eq!(ages(&effects), [0, 1]);
    assert_eq!(effects.passive[0].remaining, passive_remaining);
    frame.cues.clear();
    frame.clock = crate::BattleClock::SpellTransition;
    for _ in 0..4 {
        effects.advance(&frame, false)?;
        assert!(
            effects
                .particles
                .values()
                .all(|particle| { particle.definition.data.during_pause || particle.age == 0 })
        );
    }
    assert_eq!(effects.particles.len(), 4);
    assert_eq!(effects.passive[0].remaining, passive_remaining);
    frame.clock = crate::BattleClock::Running;
    effects.advance(&frame, false)?;
    assert!(effects.particles.values().all(|particle| particle.age > 0));

    let ordinary: Vec<_> = effects
        .particles
        .iter()
        .filter(|(_, particle)| !particle.definition.data.during_pause)
        .map(|(&id, _)| id)
        .collect();
    let ordinary_ages = |effects: &Effects| {
        ordinary
            .iter()
            .map(|id| effects.particles[id].age)
            .collect::<Vec<_>>()
    };
    let frozen = ordinary_ages(&effects);
    frame.cues = vec![Cue::HoldEffects(3)];
    effects.advance(&frame, false)?;
    frame.cues.clear();
    effects.advance(&frame, true)?;
    for _ in 0..2 {
        effects.advance(&frame, false)?;
        assert_eq!(ordinary_ages(&effects), frozen);
    }
    effects.advance(&frame, false)?;
    assert_eq!(
        ordinary_ages(&effects),
        frozen.iter().map(|age| age + 1).collect::<Vec<_>>()
    );

    let mut delayed = self::effects(self::births([0, 2, 4]), false)
        .with_passive(vec![passive(0, 100), passive(1, 100)])?;
    for passive in &mut delayed.passive {
        passive.remaining = 0;
    }
    delayed.advance(&frame, false)?;
    frame.cues = vec![Cue::Casting {
        source: None,
        actor: ActorId(0),
        action: crate::ActionKey(0),
        phase: crate::CastPhase::SceneOpening,
    }];
    delayed.advance(&frame, false)?;
    assert_eq!(
        delayed
            .passive
            .iter()
            .map(|p| p.remaining)
            .collect::<Vec<_>>(),
        [98, 99]
    );
    frame.cues.clear();
    frame.clock = crate::BattleClock::SpellTransition;
    for _ in 0..20 {
        delayed.advance(&frame, false)?;
    }
    assert_eq!(
        delayed.emitters.iter().map(|p| p.age).collect::<Vec<_>>(),
        [2, 2]
    );
    assert_eq!(
        delayed
            .particles
            .values()
            .map(|p| p.age)
            .collect::<Vec<_>>(),
        [1, 1]
    );
    frame.clock = crate::BattleClock::Running;
    for count in [4, 4, 6] {
        delayed.advance(&frame, false)?;
        assert_eq!(delayed.particles.len(), count);
    }
    Ok(())
}

#[test]
fn shared_timelines_keep_bank_audio_isolated_and_muted_cues_do_not_hold_emitters() -> Result<()> {
    let mut library = EffectLibrary::default();
    library.insert(
        1,
        EffectDefinition {
            events: vec![ScheduledEvent {
                at: 20,
                operation: EffectOperation::Sound { id: 5, priority: 0 },
            }]
            .into(),
            particles: BTreeMap::new(),
        },
    )?;
    let diagnostics = Diagnostics::new(true);
    let muted = library.bind(
        ResourceId(77),
        &[1],
        BTreeMap::new(),
        &mut |_| Ok(None),
        &diagnostics,
    )?;
    let audible = library.bind(
        ResourceId(78),
        &[1],
        BTreeMap::new(),
        &mut |_| Ok(Some(crate::Sound::Stream(105))),
        &diagnostics,
    )?;
    assert!(Arc::ptr_eq(
        muted.member(1).unwrap(),
        audible.member(1).unwrap()
    ));
    let frame = frame();
    let mut effects = Effects::new(vec![muted, audible], None, 7, diagnostics)?;
    effects.start(&request(), &frame, None)?;
    assert!(effects.advance(&frame, false)?.is_empty());
    assert!(
        effects.emitters.is_empty(),
        "an unavailable late sound kept an emitter alive"
    );
    let mut playing = request();
    playing.appearance.resource = ResourceId(78);
    effects.start(&playing, &frame, None)?;
    for _ in 0..20 {
        assert!(effects.advance(&frame, false)?.is_empty());
    }
    let cues = effects.advance(&frame, false)?;
    assert!(cues.iter().any(|cue| matches!(
        cue,
        Cue::Sound {
            sound: crate::Sound::Stream(105),
            ..
        }
    )));
    assert!(effects.emitters.is_empty());
    Ok(())
}

#[test]
fn shared_effect_slots_use_the_emitting_actors_weapon() -> Result<()> {
    let mut bank = bank([])?;
    let first = ActorId(0);
    let second = ActorId(1);
    for (actor, slot, resource) in [(first, 0, 7), (second, 0, 8), (first, 2, 9)] {
        let model = crate::PreparedEffectModel::new(Arc::new(crate::EffectModelDefinition {
            resource: ResourceId(resource),
            skeleton: crate::tests::model_definition(77, [(0, 1.)]).skeleton,
            motions: Default::default(),
            secondary_motion: vec![],
        }))?;
        bank.bind_weapon_models(
            slot,
            actor,
            crate::WeaponSlot(0),
            [(ResourceId(10), model)].into(),
        );
        bank.weapon_models
            .get_mut(&(actor, slot))
            .unwrap()
            .installed = Some(ResourceId(10));
    }
    assert_eq!(bank.model(first, 0).unwrap().resource(), ResourceId(7));
    assert_eq!(bank.model(second, 0).unwrap().resource(), ResourceId(8));
    assert_eq!(bank.model(first, 2).unwrap().resource(), ResourceId(9));
    assert!(bank.model(second, 2).is_none());
    Ok(())
}
