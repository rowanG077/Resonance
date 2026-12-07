use super::*;
use crate::{
    Activity::{Action, Idle},
    BattleClock, ParticleDefinition, ResourceId,
    model::tests::translated,
    tests::{
        assert_cue, check_steps, effect_frame as frame, effect_model, model_definition,
        particle_definition, particle_spawn,
    },
};
use resonance_content::battle_effect::*;
use resonance_content::observe;

impl Effects {
    pub(crate) fn advance_ticks(&mut self, frame: &BattleFrame, ticks: u32) -> Result<()> {
        for _ in 0..ticks {
            self.advance(frame, false)?;
        }
        Ok(())
    }
}

impl EffectAppearance {
    pub(crate) const fn fixture(resource: u32, member: u16) -> Self {
        Self {
            resource: ResourceId(resource),
            member,
        }
    }
}

impl EffectRequest {
    pub(crate) fn fixture(resource: ResourceId, origin: [f32; 3]) -> Self {
        let appearance = EffectAppearance::fixture(resource.0, 1);
        appearance.at(ActorId(0), ActorId(0), origin, 0.)
    }
}

fn request() -> EffectRequest {
    EffectRequest::fixture(ResourceId(77), [1., 2., 3.])
}

pub(crate) fn model_binding(slot: u8, animation: Option<u16>) -> ModelBinding {
    ModelBinding {
        slot,
        animation,
        repeat: animation.is_some(),
        reverse_at: None,
        program_animation: false,
        attachment: None,
    }
}

pub(crate) fn model_animation(
    clip: u16,
    frame: f32,
    rate: f32,
    repeat: bool,
    blend_ticks: u8,
) -> ModelAnimation {
    ModelAnimation {
        model: 0,
        clip,
        frame,
        rate,
        repeat,
        blend_ticks,
    }
}

pub(crate) fn drawn(min: f32, max: f32, step: f32, draw: i64) -> ValueRange {
    ValueRange {
        min,
        max,
        step,
        draw: Some(draw),
        reverse: false,
    }
}

pub(crate) fn size(value: [f32; 3]) -> ParticleGeometry {
    ParticleGeometry::Size {
        value,
        velocity: [0.; 3],
        acceleration: [0.; 3],
    }
}

#[track_caller]
pub(crate) fn dimensions(state: &ParticleState) -> [f32; 3] {
    let ParticleGeometry::Size { value, .. } = state.geometry else {
        panic!("expected size geometry")
    };
    value
}

fn effects(events: Vec<ScheduledEvent>, followed: bool) -> Effects {
    let mut particle = timed_particle(0, 6);
    particle.data.follow_origin = followed;
    scene(particle, events, false).unwrap()
}

pub(crate) fn timed_particle(member: u16, lifetime: u32) -> ParticleDefinition {
    // The shared template has zero translational motion and no attachments.
    let mut particle = particle_definition(member);
    particle.data.lifetime = Some(lifetime);
    particle
}

// Bind the complete declaration once, before the first tick. Negative cases
// use the same path as playback, including model and attachment validation.
fn scene(
    particle: ParticleDefinition,
    events: Vec<ScheduledEvent>,
    strict: bool,
) -> Result<Effects> {
    let mut models = BTreeMap::new();
    if particle.model.is_some() {
        models.insert(0, effect_model(77)?);
    }
    let bank = bind(models, [(1, definition(events, Arc::new(particle)))])?;
    Effects::new(
        vec![bank],
        Some(request().appearance),
        7,
        Diagnostics::new(strict),
    )
}

impl EffectDefinition {
    pub(crate) fn fixture(
        events: Vec<ScheduledEvent>,
        particles: impl IntoIterator<Item = (u8, Arc<ParticleDefinition>)>,
    ) -> Arc<Self> {
        let source = Arc::new(SourceBank {
            programs: vec![events],
            ..SourceBank::default()
        });
        let mut program = Self::new(&source, 0);
        program.particles.extend(particles);
        for event in &source.programs[0] {
            program.index(event);
        }
        Arc::new(program)
    }
}

fn definition(
    events: Vec<ScheduledEvent>,
    particle: Arc<ParticleDefinition>,
) -> Arc<EffectDefinition> {
    EffectDefinition::fixture(events, [(0, particle)])
}
fn bank(members: impl IntoIterator<Item = (u16, Arc<EffectDefinition>)>) -> Result<EffectBank> {
    bind(BTreeMap::new(), members)
}
fn bind(
    models: BTreeMap<u8, crate::PreparedEffectModel>,
    members: impl IntoIterator<Item = (u16, Arc<EffectDefinition>)>,
) -> Result<EffectBank> {
    EffectBank::select(
        ResourceId(77),
        models,
        members.into_iter().map(|(id, def)| (id, def, false)),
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
    let model = model_definition(7, [(0, 10.)]).bind_actor(actor)?;
    Ok(model.render_frame(actor))
}
fn emit(at: u32, birth: ParticleBirth) -> ScheduledEvent {
    particle_spawn(at, 0, birth)
}

fn change_motion(at: u32, spawn: usize, motion: MotionChange) -> ScheduledEvent {
    ScheduledEvent {
        at,
        operation: EffectOperation::SetMotion {
            spawn,
            motion: Box::new(motion),
        },
    }
}

fn quad(vertices: [[f32; 3]; 4]) -> ParticleGeometry {
    ParticleGeometry::Quad {
        vertices,
        velocity: [[0.; 3]; 4],
    }
}

fn fixed<T: From<ValueRange>>(value: f32) -> Option<T> {
    Some(ValueRange::fixed(value).into())
}

fn effect_at(heading: f32) -> BattleFrame {
    BattleFrame {
        cues: vec![Cue::Effect(EffectRequest {
            heading,
            ..request()
        })],
        ..frame()
    }
}

fn action_cue(action: crate::ActionId, initialized: bool) -> Cue {
    let request = request();
    if initialized {
        Cue::InitializedActionEffect { action, request }
    } else {
        Cue::ActionEffect { action, request }
    }
}

fn spell_opening(actor: u8) -> Cue {
    Cue::Casting {
        source: None,
        actor: ActorId(actor),
        action: crate::ActionKey(0),
        phase: crate::CastPhase::SceneOpening,
    }
}

fn strict_effects(bank: EffectBank) -> Result<Effects> {
    Effects::new(vec![bank], None, 7, Diagnostics::new(true))
}

fn first_state(particle: ParticleDefinition, birth: ParticleBirth) -> Result<ParticleState> {
    let mut effects = scene(particle, vec![emit(0, birth)], true)?;
    Ok(effects.draw(&mut effect_at(0.), 1)?.remove(0).state)
}

impl Effects {
    /// Run one update with the supplied cues, then consume them exactly once.
    pub(crate) fn tick(&mut self, frame: &mut BattleFrame) -> Result<Vec<crate::ParticleFrame>> {
        self.advance(frame, false)?;
        frame.cues.clear();
        Ok(self.frames())
    }

    #[track_caller]
    pub(crate) fn draw(
        &mut self,
        frame: &mut BattleFrame,
        count: usize,
    ) -> Result<Vec<crate::ParticleFrame>> {
        let particles = self.tick(frame)?;
        assert_eq!(particles.len(), count);
        Ok(particles)
    }

    /// Menu holds publish the last picture without advancing any effect clock.
    #[track_caller]
    pub(crate) fn freeze(&mut self, frame: &BattleFrame, ticks: u32) -> Result<()> {
        let saved = self.frames();
        for tick in 1..=ticks {
            assert!(self.advance(frame, true)?.is_empty());
            assert_eq!(self.frames(), saved, "hold tick {tick}");
        }
        Ok(())
    }

    fn states<T>(&self, observe: impl Fn(&ParticleState) -> T) -> Vec<T> {
        self.particles
            .values()
            .map(|p| observe(&p.frame.state))
            .collect()
    }

    fn ages(&self) -> Vec<u32> {
        self.particles.values().map(|p| p.age).collect()
    }

    fn first_age(&self) -> u32 {
        self.particles.values().next().unwrap().age
    }

    #[track_caller]
    fn assert_count(&self, count: usize) {
        assert_eq!(self.frames().len(), count);
    }
}

fn motion_trace<const N: usize>(
    heading: f32,
    birth: ParticleBirth,
    changes: impl IntoIterator<Item = (u32, MotionChange)>,
) -> Result<[ParticleState; N]> {
    let mut events = vec![emit(0, birth)];
    events.extend(
        changes
            .into_iter()
            .map(|(at, change)| change_motion(at, 0, change)),
    );
    let mut effects = effects(events, false);
    let mut frame = effect_at(heading);
    let mut trace = Vec::with_capacity(N);
    for _ in 0..N {
        trace.push(effects.tick(&mut frame)?.remove(0).state);
    }
    Ok(trace.try_into().unwrap())
}

#[test]
fn authored_fourth_corner_edits_reach_the_particle_frame() -> Result<()> {
    let original = [[-1., 1., 2.], [3., 4., 5.], [6., 7., 8.], [9., 10., 11.]];
    let mut particle = particle_definition(77);
    particle.data.state.geometry = quad(original);
    let mut birth = ParticleBirth::default();
    birth.vertices[3] = [30., 40., 50.].map(fixed);
    let ParticleGeometry::Quad { vertices, .. } = first_state(particle, birth)?.geometry else {
        panic!("quad changed geometry")
    };
    observe!(&vertices[..3] => &original[..3], vertices[3] => [30., 40., 50.]);
    Ok(())
}

#[test]
fn quad_corner_velocity_and_independent_sums_share_the_authored_draws() -> Result<()> {
    let first = drawn(10., 20., 1., 0);
    let second = drawn(30., 40., 1., 1);
    let mut particle = particle_definition(77);
    particle.data.state.geometry = quad([[0.; 3]; 4]);
    let mut birth = ParticleBirth {
        random_draws: 2,
        ..Default::default()
    };
    birth.color[0] = Some(first);
    birth.color[1] = Some(second);
    birth.vertex_velocity[3][1] = fixed(2.);
    birth.vertices[3][0] = Some(Parameter::Sum(vec![first, second]));
    let state = first_state(particle, birth)?;
    let ParticleGeometry::Quad { vertices, velocity } = state.geometry else {
        panic!("quad changed geometry")
    };
    observe!(
        vertices[3][0] => f32::from(state.colors[0][0] + state.colors[0][1]),
        vertices[3][1] => 2.,
        velocity[3] => [0., 2., 0.],
        &vertices[..3] => &[[0.; 3]; 3],
    );
    Ok(())
}

#[test]
fn cinematic_cleanup_destroys_particles_and_delayed_births_while_held() -> Result<()> {
    let mut effects = effects(births([0, 4]), true);
    let mut frame = effect_at(0.);
    effects.advance(&frame, false)?;
    assert!(!effects.particles.is_empty());
    assert!(!effects.emitters.is_empty());
    frame.clock = BattleClock::Held;
    frame.cues = vec![Cue::ClearEffects];
    effects.advance(&frame, true)?;
    assert!(effects.particles.is_empty());
    assert!(effects.emitters.is_empty());
    frame.cues.clear();
    for (paused, clock) in [(true, BattleClock::Held), (false, BattleClock::Running)] {
        frame.clock = clock;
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
    let mut particle = particle_definition(0);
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
        acceleration: [None, fixed(2.), None],
        segment_offset: [None, None, fixed(14.)],
        size: [80., 96., 176.].map(fixed),
        size_velocity: [None, None, fixed(3.)],
        ..Default::default()
    };
    let mut invalid = birth.clone();
    invalid.size_velocity[0] = fixed(1.);
    assert!(bank(invalid).is_err());
    let mut invalid = birth.clone();
    invalid.size_acceleration[2] = fixed(1.);
    assert!(bank(invalid).is_err());
    let mut effects = strict_effects(bank(birth)?)?;
    let mut frame = effect_at(0.);
    for (velocity, radius_expected) in [(2., 179.), (4., 182.)] {
        let state = &effects.draw(&mut frame, 1)?[0].state;
        let ParticleGeometry::BillboardTrail { size, radius, .. } = state.geometry else {
            panic!("trail geometry")
        };
        assert_eq!((size, radius), ([80., 96.], radius_expected));
        assert_eq!(state.segment_offset, [None, None, Some(14.)]);
        assert_eq!(state.acceleration, [0., 2., 0.]);
        assert_eq!(state.velocity, [0., velocity, 0.]);
        if velocity == 4. {
            assert_eq!(state.offset, [0., 2., 0.]);
        }
    }
    Ok(())
}

#[test]
fn delayed_size_motion_targets_its_birth_before_integration_and_waits_when_paused() -> Result<()> {
    let mut particle = timed_particle(0, 100);
    particle.data.state.geometry = size([0., 0., 150.]);
    let particle = Arc::new(particle);
    let mut events: Vec<_> = [(12, 32.), (20, 32.), (20, 150.), (25, 64.)]
        .into_iter()
        .map(|(at, size)| {
            emit(
                at,
                ParticleBirth {
                    size: [None, None, fixed(size)],
                    ..Default::default()
                },
            )
        })
        .collect();
    events.push(change_motion(
        58,
        2,
        MotionChange {
            size: [Some(32.), Some(32.), None],
            velocity: [None, Some(-0.5), None],
            size_velocity: [None, None, Some(5.)],
            size_acceleration: [None, None, Some(1.)],
            ..Default::default()
        },
    ));
    let bank = bank([
        (1, definition(events, particle.clone())),
        (2, definition(births([0]), particle)),
    ])?;
    let mut effects = strict_effects(bank)?;
    let mut frame = frame();
    let mut other = request();
    other.appearance.member = 2;
    frame.cues = vec![Cue::Effect(request()), Cue::Effect(other)];
    for age in 0..58 {
        effects.tick(&mut frame)?;
        assert_eq!(effects.emitters[0].age, age + 1);
    }
    let sizes = |e: &Effects| e.states(|state| dimensions(state)[2]);
    let offsets = |e: &Effects| e.states(|state| state.offset[1]);
    let initial = [150., 32., 32., 150., 64.];
    assert_eq!(sizes(&effects), initial);
    for _ in 0..3 {
        effects.advance(&frame, true)?;
        assert_eq!(sizes(&effects), initial);
    }
    let mut expected = offsets(&effects);
    for z in [155., 161.] {
        effects.advance(&frame, false)?;
        expected[3] -= 0.5;
        observe!(offsets(&effects) => expected, sizes(&effects) => [150., 32., 32., z, 64.]);
        for (index, p) in effects.particles.values().enumerate() {
            observe!(
                dimensions(&p.frame.state)[..2] => if index == 3 { [32.; 2] } else { [0.; 2] },
            );
        }
    }
    Ok(())
}

#[test]
fn delayed_motion_preserves_rotation_and_stops_selected_spin() -> Result<()> {
    let birth = ParticleBirth {
        velocity: [30., 30., -30.].map(fixed),
        angles: [None, fixed(10.), None],
        yaw_heading: -1.,
        angular_velocity: [fixed(7.), fixed(3.), None],
        ..Default::default()
    };
    let change = MotionChange {
        angular_velocity: [Some(0.), None, None],
        velocity_scale: Some([-0.05, -0.08, -0.05]),
        ..Default::default()
    };
    for (heading, expected) in [(0., [-1.5, -2.4, 1.5]), (90., [1.5, -2.4, 1.5])] {
        let [_, _, state] = motion_trace(heading, birth.clone(), [(2, change.clone())])?;
        observe!(state.angular_velocity[..2] => [0., 3.], state.angles[1] => 19. - heading);
        for (actual, expected) in state.velocity.into_iter().zip(expected) {
            assert!((actual - expected).abs() < 0.0001, "heading {heading}");
        }
    }
    Ok(())
}

#[test]
fn delayed_forward_motion_uses_retained_heading_and_stops_acceleration() -> Result<()> {
    let birth = ParticleBirth {
        offset: [0.; 3].map(fixed),
        velocity: [0.; 3].map(fixed),
        acceleration: [fixed(0.); 3],
        ..Default::default()
    };
    let lift = MotionChange {
        velocity_add: Some([0., 15., 0.]),
        ..Default::default()
    };
    let launch = MotionChange {
        forward_motion: Some(ForwardMotion {
            velocity: Some(11.),
            acceleration: Some(-0.25),
        }),
        ..Default::default()
    };
    let stop = MotionChange {
        acceleration: [Some(0.); 3],
        velocity: [Some(0.); 3],
        ..Default::default()
    };
    let [_, lifted, before, after] = motion_trace(90., birth, [(1, lift), (2, launch), (3, stop)])?;
    assert_eq!(lifted.offset[1], 15.);
    assert!((before.offset[0] - 11.).abs() < 0.0001);
    assert!((before.velocity[0] - 10.75).abs() < 0.0001);
    assert!((before.acceleration[0] + 0.25).abs() < 0.0001);
    assert_eq!(after.offset, before.offset);
    assert_eq!(after.velocity, [0.; 3]);
    assert_eq!(after.acceleration, [0.; 3]);
    Ok(())
}

#[test]
fn delayed_local_jerk_changes_only_its_particle_after_velocity_updates() -> Result<()> {
    let mut particle = timed_particle(0, 8);
    particle.data.jerk = [0., 0., 1.];
    let mut events = births([0, 0]);
    for (at, jerk) in [(1, [0., -1., 2.]), (4, [0.; 3])] {
        events.push(change_motion(
            at,
            0,
            MotionChange {
                local_jerk: Some(jerk),
                ..Default::default()
            },
        ));
    }
    let mut effects = scene(particle, events, true)?;
    let mut frame = effect_at(90.);
    for (offset, velocity, acceleration) in [
        (0., 0., 0.),
        (0., 0., 1.),
        (0., 1., 2.),
        (1., 3., 3.),
        (4., 6., 3.),
    ] {
        let state = &effects.tick(&mut frame)?[0].state;
        assert_eq!(state.offset[..2], [2. * offset, -offset]);
        assert_eq!(state.velocity[..2], [2. * velocity, -velocity]);
        assert_eq!(state.acceleration[..2], [2. * acceleration, -acceleration]);
        assert!((state.acceleration[2] - 1.).abs() < 0.0001);
    }
    // The second birth still integrates the shared template's world-space jerk.
    let sibling = &effects.frames()[1].state;
    observe!(sibling.acceleration => [0., 0., 5.], sibling.offset => [0., 0., 10.]);
    Ok(())
}

#[test]
fn retained_angle_steps_do_not_change_angular_velocity_or_intermediate_frames() -> Result<()> {
    let birth = ParticleBirth {
        angles: [fixed(0.); 3],
        angular_velocity: [0., 2., 0.].map(fixed),
        ..Default::default()
    };
    let roll = |z, delta| MotionChange {
        angles: [None, None, z],
        angles_add: Some([0., 0., delta]),
        ..Default::default()
    };
    let trace = motion_trace::<6>(
        0.,
        birth,
        [(2, roll(None, -30.)), (4, roll(Some(90.), -5.))],
    )?;
    for (age, (state, roll)) in trace
        .into_iter()
        .zip([0., 0., -30., -30., 85., 85.])
        .enumerate()
    {
        assert_eq!(
            state.angles,
            [0., (age + 1) as f32 * 2., roll],
            "tick {age}"
        );
        assert_eq!(state.angular_velocity, [0., 2., 0.], "tick {age}");
    }
    Ok(())
}

#[test]
fn retained_particle_angular_velocity_addition_changes_only_future_rotation() -> Result<()> {
    let birth = ParticleBirth {
        angles: [fixed(0.); 3],
        angular_velocity: [None, fixed(2.5), None],
        ..Default::default()
    };
    let change = MotionChange {
        angular_velocity_add: Some([0., -2.5, 0.]),
        ..Default::default()
    };
    let [_, before, after] = motion_trace(0., birth, [(2, change)])?;
    assert_eq!(before.angles[1], 5.);
    assert_eq!(after.angular_velocity[1], 0.);
    assert_eq!(after.angles[1], before.angles[1]);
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
        offset: [2800., 200., 0.].map(fixed),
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
    observe!(particle.state.offset[0].abs() < 0.001, particle.state.offset[2] => -2800.);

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
    observe!(
        births => [ (1, 0), (6, 1), (31, 0), (36, 1), (107, 0), (112, 1), (137, 0), (142, 1) ],
    );
    let mut paused = ambient()?;
    let mut uninterrupted = ambient()?;
    paused.advance(&frame, false)?;
    uninterrupted.advance(&frame, false)?;
    let mut held = frame.clone();
    held.cues.push(spell_opening(0));
    paused.tick(&mut held)?;
    held.clock = BattleClock::SpellTransition;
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
    let action = crate::ActionId(7);
    for (initialized, interrupted, expected) in [
        (false, false, [0, 1, 2, 2]),
        (false, true, [0, 1, 1, 1]),
        (true, false, [2, 3, 3, 3]),
        (true, true, [2, 3, 3, 3]),
    ] {
        let mut emitter = effects(births([0, 1, 2]), false);
        let mut snapshot = frame();
        snapshot.actions.push((action, ActorId(0), 0));
        snapshot.cues.push(action_cue(action, initialized));
        for (tick, count) in expected.into_iter().enumerate() {
            if tick == 2 {
                snapshot.cues.push(if interrupted {
                    snapshot.actions.clear();
                    Cue::Interrupted { action }
                } else {
                    Cue::RetireActionEffects(action)
                });
            }
            assert_eq!(
                emitter.tick(&mut snapshot)?.len(),
                count,
                "initialized={initialized}, interrupted={interrupted}, tick={tick}"
            );
            if tick == 2 {
                assert!(emitter.emitters.is_empty());
            }
        }
    }
    let mut effects = effects(births([0, 1, 4]), false);
    let mut frame = frame();
    frame.actions.push((action, ActorId(0), 0));
    frame.actors[0].position = [10., 20., 30.];
    let mut spawn = request();
    spawn.follow = Some(EffectFollow::Actor(ActorId(0)));
    frame.cues.push(Cue::ActionEffect {
        action,
        request: spawn,
    });
    effects.draw(&mut frame, 0)?;
    frame.actors[0].position[0] = 100.;
    // A contact starts hit-stop after this update's actor clock already ran.
    frame.actors[0].hit_stop = 2;
    let frozen = effects.draw(&mut frame, 1)?;
    assert_eq!(frozen[0].origin, [10., 20., 30.]);
    effects.freeze(&frame, 1)?;
    frame.clock = BattleClock::SpellTransition;
    for _ in 0..60 {
        effects.advance(&frame, false)?;
        observe!(effects.frames() => frozen, effects.particles.len() => 1);
    }
    frame.clock = BattleClock::Running;
    frame.paused_actors.insert(ActorId(0));
    for remaining in [1, 0] {
        frame.actors[0].hit_stop = remaining;
        effects.advance(&frame, false)?;
        effects.assert_count(1);
    }
    assert_eq!(effects.first_age(), 3);
    frame.paused_actors.clear();
    frame.actors[0].position[0] = 200.;
    let after = effects.draw(&mut frame, 2)?;
    assert_eq!(after[1].origin, [100., 20., 30.]);
    let later_particle = after[1].id;

    frame.cues = vec![Cue::PauseActionEffects(action)];
    let age = effects.first_age();
    for _ in 0..2 {
        effects.advance(&frame, false)?;
        effects.assert_count(2);
    }
    assert_eq!(effects.first_age(), age + 2);

    // Natural expiry leaves the later birth alone, even if a new emitter
    // starts and retires on a single update.
    let immediate = crate::ActionId(8);
    for id in [action, immediate] {
        if id == immediate {
            frame.actions.push((id, ActorId(0), 0));
            frame.cues = vec![action_cue(id, false)];
        } else {
            frame.cues.clear();
        }
        frame.cues.push(Cue::RetireActionEffects(id));
        let shown = effects.draw(&mut frame, 1)?;
        observe!(effects.emitters.is_empty(), shown[0].id => later_particle);
    }
    frame.actions.clear();
    effects.advance_ticks(&frame, 10)?;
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
    frame.cues.push(action_cue(action, false));
    // Two two-update contact holds in the recorded dive attack.
    for tick in 0..55 {
        frame.paused_actors.clear();
        if matches!(tick, 23 | 24 | 32 | 33) {
            frame.paused_actors.insert(ActorId(0));
        }
        effects.tick(&mut frame)?;
        if effects.particles.values().any(|particle| particle.age == 1) {
            births.push(tick);
        }
    }
    assert_eq!(births, [31, 38, 43, 48]);
    Ok(())
}

#[test]
fn scene_effects_hold_expire_and_clear_at_combat_retirement() -> Result<()> {
    use EffectOperation::*;
    let mut events = births([0]);
    events.extend(
        [
            Sound { id: 1, priority: 0 },
            Shake {
                duration: 12,
                amplitude: 8,
            },
            StageTint {
                color: [24; 3],
                duration: 150,
            },
            Notice {
                text: "Poisonous Pollen".into(),
            },
        ]
        .map(|operation| ScheduledEvent { at: 2, operation }),
    );
    let mut effects = effects(events, false);
    let mut frame = effect_at(0.);
    assert!(effects.advance(&frame, false)?.is_empty());
    let first = effects.frames();
    observe!(first.len() => 1, first[0].origin => request().origin);
    frame.cues.clear();
    effects.freeze(&frame, 5)?;
    effects.advance(&frame, false)?;
    let due = effects.advance(&frame, false)?;
    assert_cue!(
        due,
        Cue::Sound {
            sound: crate::Sound::Cue(1),
            ..
        }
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
    effects.assert_count(1);
    effects.advance(&frame, false)?;
    assert!(effects.frames().is_empty());
    let mut other_bank = EffectBank::clone(&effects.banks[&ResourceId(77)]);
    other_bank.resource = ResourceId(78);
    assert!(Arc::ptr_eq(
        other_bank.member(1).unwrap(),
        effects.banks[&ResourceId(77)].member(1).unwrap()
    ));
    Arc::make_mut(&mut effects.banks).insert(ResourceId(78), other_bank);
    let cast = |id, bank| {
        let mut effect = EffectRequest::fixture(ResourceId(bank), request().origin);
        effect.owner = ActorId(id);
        Cue::Effect(effect)
    };
    let expected = [(ActorId(1), ResourceId(77)), (ActorId(0), ResourceId(78))];
    frame.cues = vec![cast(0, 77), cast(1, 77), cast(0, 78)];
    effects.tick(&mut frame)?;
    frame.cues.push(Cue::ClearEffectBank {
        actor: ActorId(0),
        resource: ResourceId(77),
    });
    effects.advance(&frame, true)?;
    let particles: Vec<_> = effects
        .frames()
        .into_iter()
        .map(|p| (p.owner, p.resource))
        .collect();
    let emitters: Vec<_> = effects
        .emitters
        .iter()
        .map(|e| (e.request.owner, e.request.appearance.resource))
        .collect();
    observe!(particles => expected, emitters => expected);
    frame.cues = vec![Cue::CombatRetired];
    effects.advance(&frame, true)?;
    assert!(effects.frames().is_empty() && effects.emitters.is_empty());
    // New result feedback can still use the same prepared assets.
    frame.cues = vec![Cue::Effect(request())];
    effects.draw(&mut frame, 1)?;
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
        let mut particle = timed_particle(0, 6);
        particle.model = static_model.then_some(model_binding(0, None));
        particle.data.follow_bone = following.then_some(0);
        particle.data.state.offset = [0., 0., 20.];
        particle.data.state.angular_velocity = [0.; 3];
        let bind = |birth| scene(particle.clone(), vec![emit(1, birth)], true);
        let mut effects = bind(birth.clone())?;
        if following && static_model {
            assert!(
                bind(ParticleBirth {
                    origin_bone: Some(1),
                    ..birth
                })
                .is_err()
            );
        }
        let mut frame = effect_at(0.);
        let model =
            crate::ModelFrame::fixture(ActorId(0), ResourceId(7), [100., 10., 20.], [0.; 3]);
        frame.models.push(model);
        effects.draw(&mut frame, 0)?;
        Arc::make_mut(&mut frame.models[0].bones).global[0] = translated([2., 3., 4.]);
        effects.advance(&frame, false)?;
        let first = effects.frames()[0].clone();
        observe!(first.origin => [102., 13., 24.], first.model.is_some() => static_model);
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
        observe!(next.state.offset => first.state.offset, next.state.angles => first.state.angles);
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
        let bind = |particle| {
            let second = ParticleBirth {
                attachment_bone: Some(1),
                ..Default::default()
            };
            scene(
                particle,
                vec![emit(0, Default::default()), emit(0, second)],
                false,
            )
        };
        let mut particle = timed_particle(0, 6);
        assert!(bind(particle.clone()).is_err());
        particle.data.follow_bone = following.then_some(0);
        particle.data.owner_bone = (!following).then_some(0);
        let mut effects = bind(particle)?;
        let mut frame = effect_at(0.);
        frame.models.push(crate::ModelFrame::fixture(
            ActorId(0),
            ResourceId(7),
            [0.; 3],
            [0.; 3],
        ));
        for positions in [[10., 20.], [30., 40.]] {
            let bones = positions.map(|x| translated([x, 0., 0.]));
            frame.models[0].bones = Arc::new(
                resonance_content::animation::pose::Palette::independent(bones.to_vec()),
            );
            let particles = effects.draw(&mut frame, 2)?;
            for (index, particle) in particles.iter().enumerate() {
                assert_eq!(particle.owner_bone, (!following).then_some(index as u8));
                assert_eq!(
                    particle.origin,
                    if following {
                        [positions[index], 0., 0.]
                    } else {
                        request().origin
                    }
                );
            }
        }
    }
    Ok(())
}

#[test]
fn following_particles_can_use_a_fixed_world_origin() -> Result<()> {
    let mut effects = effects(births([0, 2]), true);
    effects.diagnostics = Diagnostics::new(true);
    let mut frame = effect_at(0.);
    effects.tick(&mut frame)?;
    frame.actors[0].position = [100., 200., 300.];
    effects.advance_ticks(&frame, 2)?;
    effects.assert_count(2);
    assert!(
        effects
            .frames()
            .iter()
            .all(|particle| particle.origin == request().origin)
    );
    assert!(effects.diagnostics.entries().is_empty());
    Ok(())
}

#[test]
fn projectile_retirement_removes_attachments_but_finishes_independent_bursts() -> Result<()> {
    for (followed, attached) in [(false, true), (true, true), (false, false)] {
        let mut particle = timed_particle(0, 6);
        particle.data.follow_origin = followed;
        if followed {
            particle.data.follow_orientation = true;
            particle.data.state.geometry = quad([[0.; 3]; 4]);
        }
        let mut effects = scene(particle, births([0, 2, 7]), false)?;
        let mut frame = frame();
        let parent = crate::ProjectileId(1);
        frame.projectiles.push(crate::ProjectileFrame {
            velocity: [1., 1., 0.],
            ..crate::ProjectileFrame::fixture([5., 6., 7.], 0.)
        });
        let mut spawn = request();
        spawn.follow = attached.then_some(EffectFollow::Projectile(parent));
        let origin = if followed {
            frame.projectiles[0].position
        } else {
            spawn.origin
        };
        frame.cues = vec![Cue::InitializedEffect(spawn)];
        let first = &effects.draw(&mut frame, 1)?[0];
        observe!(effects.first_age() => 1, first.origin => origin);
        if followed {
            observe!((first.state.angles[0] + 45.).abs() < 0.001, first.state.angles[1] => 90.);
        }
        frame.projectiles[0].position[0] += 10.;
        let moved = &effects.draw(&mut frame, 2)?[0];
        assert_eq!(moved.origin[0], if followed { 15. } else { origin[0] });
        if followed {
            assert_eq!(moved.state.angles[..2], [270., 90.]);
        }
        effects.draw(&mut frame, 2)?;
        frame.projectiles.clear();
        effects.advance(&frame, true)?;
        assert_eq!(effects.emitters.is_empty(), attached && followed);
        effects.assert_count(2 * usize::from(!followed));
        let last_anchor = if attached { [15., 6., 7.] } else { origin };
        effects.advance_ticks(&frame, 5)?;
        assert!(effects.emitters.is_empty());
        effects.assert_count(usize::from(!followed));
        if !followed {
            assert_eq!(effects.frames()[0].origin, last_anchor);
        }
        effects.advance_ticks(&frame, 10)?;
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
    effects.tick(&mut frame)?;
    effects.advance_ticks(&frame, 2)?;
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
    assert!(effects.emitters.is_empty());
    assert!(effects.particles.is_empty() && published.is_empty());
    frame.cues = requests;
    effects.advance(&frame, false)?;
    effects.write_frames(&mut published);
    observe!(
        published.iter().map(|p| p.owner).collect::<Vec<_>>() => [ActorId(0), ActorId(1)],
        published.iter().all(|p| p.id > last_id),
    );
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
        observe!(
            range.choice_count() => choices,
            range.sample(1. - 0.5 / choices) => min + (choices - 1.) * step,
        );
    }
    let range = drawn(-10., 10., 0., 0);
    let birth = ParticleBirth {
        random_draws: 3,
        offset: [range, drawn(-10., 10., 0., 1), range].map(|v| Some(v.into())),
        angular_velocity: [
            Some(ValueRange {
                reverse: true,
                ..range
            }),
            None,
            None,
        ],
        size: [
            Some(drawn(10., 20., 0., 2).into()),
            Some(drawn(20., 40., 0., 2).into()),
            None,
        ],
        palette: fixed(19.),
        ..Default::default()
    };
    #[cfg(feature = "test-support")]
    {
        let carried = ParticleBirth {
            offset: [Some(range.into()), None, None],
            ..Default::default()
        };
        let mut replay = effects(
            vec![emit(0, birth.clone()), emit(1, carried.clone())],
            false,
        );
        replay.diagnostics = Diagnostics::new(true);
        let request = request();
        replay.observe_fixture_births(&[(request.owner, request.appearance, 0)])?;
        let recorded = |spawn, first_draw, birth, samples, model_ordinal| FixtureEffectBirth {
            owner: request.owner,
            appearance: request.appearance,
            spawn,
            particle: 0,
            first_draw,
            birth,
            samples,
            model_ordinal,
            heading: None,
        };
        replay.fixture_birth_inputs(vec![recorded(
            0,
            0,
            birth.clone(),
            vec![0.25, 0.75, 0.5],
            Some(1),
        )])?;
        assert!(replay.finish_fixture_birth_inputs().is_err());
        let mut frame = effect_at(0.);
        let shown = replay.tick(&mut frame)?;
        replay.finish_fixture_birth_inputs()?;
        observe!(shown[0].state.offset => [-5., 5., -5.], shown[0].state.angular_velocity[0] => 5.);
        replay.fixture_birth_inputs(vec![recorded(1, 3, carried, vec![], None)])?;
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
    effects.assert_count(overlapping_births);
    assert!(effects.diagnostics.entries().is_empty());
    frame.cues.clear();
    effects.freeze(&frame, 1)?;
    effects.advance_ticks(&frame, 6)?;
    assert!(effects.frames().is_empty());
    frame.cues = vec![Cue::Effect(request())];
    effects.advance(&frame, false)?;
    let first = effects.frames()[0].clone();
    assert_eq!(first.state.palettes[0], 19);
    assert!(first.state.finite());
    assert_eq!(first.state.offset[0], first.state.offset[2]);
    assert_ne!(first.state.offset[0], first.state.offset[1]);
    assert_eq!(first.state.offset[0], -first.state.angular_velocity[0]);
    let value = dimensions(&first.state);
    assert_eq!(value[1], value[0] * 2.);
    let mut invalid_scale = request();
    invalid_scale.scale = f32::MAX;
    let mut missing_bank = request();
    missing_bank.appearance.resource = ResourceId(999);
    for (index, invalid) in [invalid_scale, missing_bank].into_iter().enumerate() {
        frame.cues = vec![Cue::Effect(invalid)];
        assert_eq!(effects.draw(&mut frame, 1)?[0].id, first.id);
        assert_eq!(effects.diagnostics.entries().len(), index + 1);
    }
    Ok(())
}

#[test]
fn passive_groups_repeat_per_owner_pause_and_retire() -> Result<()> {
    // Authored schedules: Fire Bird, Ktugach, and the immediate-only
    // Fire Element/Shadow programs. Startup advances the emitter, not particles.
    for (interval, schedule, ticks, groups) in [
        (
            13,
            vec![(0, 0), (5, 3), (10, 6), (15, 9), (20, 12)],
            vec![1, 5, 10, 14, 15, 18, 20, 23, 27],
            vec![0, 3, 6, 0, 9, 3, 12, 6, 0],
        ),
        (
            12,
            vec![(0, 0), (3, 1), (6, 2), (9, 3)],
            vec![1, 3, 6, 9, 13, 15, 18, 21, 25],
            vec![0, 1, 2, 3, 0, 1, 2, 3, 0],
        ),
        (61, vec![(0, 0)], vec![1, 62, 123], vec![0; 3]),
        (60, vec![(0, 0)], vec![1, 61, 121], vec![0; 3]),
        (1, vec![(0, 0)], vec![1, 2, 3], vec![0; 3]),
    ] {
        let mut particle = timed_particle(0, 32);
        particle.data.state.effect_group = Some(0);
        particle.data.state.offset = [0., 30., 0.];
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
        let owners = vec![passive(0, interval), passive(1, interval)];
        let mut effects =
            Effects::new(vec![bank], None, 1, Diagnostics::new(true))?.with_passive(owners)?;
        let mut frame = frame();
        frame.actors[0].state.body.scale = 0.9;
        frame.actors[0].state.effect_scale = 1.;
        let mut births = [Vec::new(), Vec::new()];
        for tick in 1..=2 * u32::from(interval) + 1 {
            let before = effects.next_particle;
            effects.advance(&frame, false)?;
            for id in before..effects.next_particle {
                let particle = &effects.particles[&ParticleId(id)];
                let owner = particle.frame.owner.index();
                let state = &particle.frame.state;
                births[owner].push((tick, state.effect_group.unwrap()));
                observe!(particle.age => 1, (state.offset[1] - [27., 30.][owner]).abs() < 0.00001);
            }
            effects.freeze(&frame, 1)?;
        }
        assert_eq!(births[0], births[1]);
        let (actual_ticks, actual_groups): (Vec<_>, Vec<_>) = births[0].iter().copied().unzip();
        assert_eq!(
            (actual_ticks, actual_groups),
            (ticks, groups),
            "interval {interval}"
        );
        // A defeated body's glow continues until the body disappears.
        // Already emitted particles finish normally.
        frame.actors[0].state.hp = 0;
        frame.actors[0].state.availability = crate::ActorAvailability::Dead;
        frame.models.push(actor_model(&frame.actors[0])?);
        if interval == 1 {
            let changes = [(true, 2), (true, 2), (true, 2), (false, 2), (false, 1)];
            check_steps(&mut effects, changes, |e, &visible| {
                frame.models[0].visible = visible;
                let before = e.next_particle;
                e.advance(&frame, false)?;
                Ok(e.next_particle - before)
            })?;
        }
        frame.models[0].visible = false;
        effects.advance_ticks(&frame, u32::from(52_u16.div_ceil(interval) * interval))?;
        let surviving = effects.frames();
        assert!(!surviving.is_empty());
        assert!(surviving.iter().all(|p| p.owner == ActorId(1)));
        frame.cues.push(Cue::CombatRetired);
        effects.tick(&mut frame)?;
        effects.advance_ticks(&frame, 26)?;
        assert!(effects.frames().is_empty() && effects.emitters.is_empty());
    }
    check_idle_passive()?;
    check_weapon_passive()
}

fn check_idle_passive() -> Result<()> {
    let mut idle_only = passive(0, 2);
    idle_only.idle_only = true;
    let mut idle = effects(births([0]), false).with_passive(vec![idle_only])?;
    let initial = idle.next_particle;
    let mut scene = frame();
    // Combat, activity, body blend (if drawn), visits, cumulative births.
    let schedule = [
        ((false, Idle, None, 1), 0),
        ((true, Idle, None, 1), 1),
        ((true, Action, None, 4), 1),
        ((true, Idle, Some(0.5), 1), 1),
        ((true, Idle, Some(1.), 1), 2),
        ((true, Idle, Some(1.), 1), 2),
        ((true, Idle, Some(1.), 1), 3),
    ];
    check_steps(
        &mut idle,
        schedule,
        |idle, &(active, activity, blend, ticks)| {
            scene.combat_active = active;
            scene.actors[0].activity = activity;
            if let Some(weight) = blend {
                if scene.models.is_empty() {
                    scene.models.push(actor_model(&scene.actors[0])?);
                }
                scene.models[0].blend_weight = weight;
            }
            idle.advance_ticks(&scene, ticks)?;
            Ok(idle.next_particle - initial)
        },
    )
}

fn check_weapon_passive() -> Result<()> {
    let birth = ParticleBirth {
        origin_bone: Some(0),
        ..Default::default()
    };
    let mut attached = passive(0, 2);
    attached.weapon = Some(ResourceId(100));
    let mut effects = effects(vec![emit(0, birth)], false).with_passive(vec![attached])?;
    let mut frame = frame();
    frame.weapons.push(crate::WeaponFrame {
        world: translated([20., 0., 0.]),
        bones: Arc::new(resonance_content::animation::pose::Palette::independent(
            vec![translated([0., 3., 0.])],
        )),
        ..crate::WeaponFrame::fixture(ResourceId(100), true)
    });
    // A hidden weapon stops emitting. Its previous glow remains at the old anchor.
    let schedule = [
        ((20., true, 1), vec![]),
        ((20., true, 1), vec![]),
        ((20., true, 1), vec![[20., 3., 0.]]),
        ((40., false, 1), vec![[20., 3., 0.]]),
        ((40., false, 8), vec![]),
        ((40., true, 2), vec![[40., 3., 0.]]),
    ];
    check_steps(&mut effects, schedule, |effects, &(x, visible, ticks)| {
        frame.weapons[0].world[3][0] = x;
        frame.weapons[0].visible = visible;
        effects.advance_ticks(&frame, ticks)?;
        Ok(effects.frames().into_iter().map(|p| p.origin).collect())
    })?;
    frame.cues.push(Cue::CombatRetired);
    effects.tick(&mut frame)?;
    effects.advance_ticks(&frame, 8)?;
    assert!(effects.frames().is_empty());
    Ok(())
}

#[test]
fn floor_bounces_emit_prepared_children_once_per_crossing() -> Result<()> {
    let mut parent = particle_definition(0);
    parent.data.ground_restitution = Some(0.65);
    parent.data.bounce_effect = Some(2);
    parent.data.state.offset = [0., -3., 0.];
    parent.data.state.velocity = [0., -2., 0.];
    let mut child = particle_definition(1);
    child.data.state.offset = [0., 1., 0.];
    let parent = definition(births([0]), Arc::new(parent));
    assert!(bank([(1, parent.clone())]).is_err());
    let child = EffectDefinition::fixture(
        vec![particle_spawn(0, 1, Default::default())],
        [(1, Arc::new(child))],
    );
    let bank = bank([(1, parent), (2, child)])?;
    let mut effects = strict_effects(bank)?;
    let frame = frame();
    effects.start(&request(), &frame, None)?;
    effects.advance(&frame, false)?;
    assert_eq!(effects.particles.len(), 2);
    let parent_id = crate::ParticleId(1);
    let parent = &effects.particles[&parent_id];
    assert_eq!(parent.frame.origin[1] + parent.frame.state.offset[1], 0.);
    assert_eq!(parent.frame.state.velocity[1], 1.3);
    let child = &effects.particles[&crate::ParticleId(2)];
    observe!(child.frame.origin => [1., 0., 3.], child.age => 1);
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
    let mut frame = effect_at(0.);
    effects.advance(&frame, false)?;
    frame.cues = vec![
        spell_opening(1),
        Cue::InitializedEffect(EffectRequest {
            owner: ActorId(1),
            ..request()
        }),
    ];
    effects.tick(&mut frame)?;
    frame.clock = BattleClock::Held;
    effects.advance(&frame, true)?;
    frame.clock = BattleClock::SpellTransition;
    effects.advance_ticks(&frame, 60)?;
    let births = |effects: &Effects, owner| {
        effects
            .particles
            .values()
            .filter(|p| p.frame.owner == owner)
            .count()
    };
    observe!(births(&effects, ActorId(0)) => 1, births(&effects, ActorId(1)) => 3);
    frame.clock = BattleClock::Running;
    effects.advance_ticks(&frame, 3)?;
    assert_eq!(births(&effects, ActorId(0)), 2);
    Ok(())
}

#[test]
fn holds_visit_only_pause_enabled_effects_and_menus_freeze_everything() -> Result<()> {
    let particles = [0, 1].map(|slot| {
        let mut particle = timed_particle(u16::from(slot), 100);
        particle.data.during_pause = slot == 1;
        (slot, Arc::new(particle))
    });
    let events = [(0, 0), (0, 1), (4, 0), (4, 1)]
        .map(|(at, slot)| particle_spawn(at, slot, Default::default()));
    let pair = EffectDefinition::fixture(events.into(), particles);
    let bank = bank([(1, pair)])?;
    let mut effects = Effects::new(vec![bank], None, 1, Diagnostics::new(true))?
        .with_passive(vec![passive(1, 20)])?;
    let mut frame = effect_at(0.);
    effects.advance(&frame, false)?;
    let timers = |e: &Effects| (e.emitters[0].age, e.passive[0].remaining);
    let initial = timers(&effects);
    use crate::UnisonPhase::{CombinationPose, Selecting, Windup};
    frame.unison = Some(crate::UnisonFrame {
        generation: 1,
        phase: Windup,
        initiator: ActorId(0),
        target: Some(ActorId(1)),
        elapsed: 1,
        blocked_slots: 0,
        selected_actions: vec![],
        hidden: Default::default(),
        stage_color: None,
        completion: None,
        combination: None,
        feedback: None,
    });
    frame.cues = vec![Cue::EffectDuringPause(request())];
    // Ordinary particles freeze. Pause-enabled siblings keep aging. Only a
    // menu or the selection screen freezes all six.
    for (phase, paused, ages) in [
        (Some(Windup), false, [1, 2, 1, 2, 0, 1]),
        (Some(Selecting), false, [1, 2, 1, 2, 0, 1]),
        (Some(CombinationPose), false, [1, 3, 1, 3, 0, 2]),
        (Some(CombinationPose), true, [1, 3, 1, 3, 0, 2]),
        (None, false, [2, 4, 2, 4, 1, 3]),
    ] {
        if let Some(phase) = phase {
            frame.unison.as_mut().unwrap().phase = phase;
        } else {
            frame.unison = None;
        }
        effects.advance(&frame, paused)?;
        frame.cues.clear();
        assert_eq!(effects.ages(), ages, "{phase:?} paused={paused}");
        if phase == Some(Windup) {
            assert_eq!(timers(&effects), initial);
        }
    }
    assert_eq!(timers(&effects), (initial.0 + 1, initial.1 - 1));
    frame.clock = BattleClock::Held;
    effects.advance(&frame, true)?;
    assert_eq!(effects.ages(), [2, 4, 2, 4, 1, 3]);
    let frozen = timers(&effects);
    let passive_remaining = frozen.1;
    let births = effects.particles.len();
    for clock in [BattleClock::TimedHold, BattleClock::Rescue(ActorId(0))] {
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
        assert_eq!(timers(&effects), frozen);
    }
    assert!(effects.particles.len() > births);
    frame.clock = BattleClock::Running;
    frame.cues = vec![
        Cue::ClearEffects,
        spell_opening(0),
        Cue::InitializedEffect(request()),
    ];
    effects.advance(&frame, false)?;
    assert_eq!(effects.emitters[0].age, 2);
    assert_eq!(effects.ages(), [0, 1]);
    assert_eq!(effects.passive[0].remaining, passive_remaining);
    frame.cues.clear();
    frame.clock = BattleClock::SpellTransition;
    for _ in 0..4 {
        effects.advance(&frame, false)?;
        assert!(
            effects
                .particles
                .values()
                .all(|particle| { particle.definition.data.during_pause || particle.age == 0 })
        );
    }
    observe!(effects.particles.len() => 4, effects.passive[0].remaining => passive_remaining);
    frame.clock = BattleClock::Running;
    effects.advance(&frame, false)?;
    assert!(effects.particles.values().all(|particle| particle.age > 0));

    let ordinary: Vec<_> = effects
        .particles
        .iter()
        .filter(|(_, p)| !p.definition.data.during_pause)
        .map(|(&id, p)| (id, p.age))
        .collect();
    frame.cues.push(Cue::HoldEffects(3));
    effects.tick(&mut frame)?;
    effects.advance(&frame, true)?;
    for elapsed in [0, 0, 1] {
        effects.advance(&frame, false)?;
        for &(id, age) in &ordinary {
            assert_eq!(effects.particles[&id].age, age + elapsed, "{id:?}");
        }
    }

    check_delayed_passive()
}

fn check_delayed_passive() -> Result<()> {
    let mut frame = frame();
    let mut delayed =
        effects(births([0, 2, 4]), false).with_passive(vec![passive(0, 100), passive(1, 100)])?;
    for passive in &mut delayed.passive {
        passive.remaining = 0;
    }
    delayed.advance(&frame, false)?;
    frame.cues = vec![spell_opening(0)];
    delayed.advance(&frame, false)?;
    let remaining: Vec<_> = delayed.passive.iter().map(|p| p.remaining).collect();
    assert_eq!(remaining, [98, 99]);
    frame.cues.clear();
    frame.clock = BattleClock::SpellTransition;
    delayed.advance_ticks(&frame, 20)?;
    observe!(
        delayed.emitters.iter().map(|p| p.age).collect::<Vec<_>>() => [2, 2],
        delayed.ages() => [1, 1],
    );
    frame.clock = BattleClock::Running;
    check_steps(&mut delayed, [(1, 4), (2, 4), (3, 6)], |e, _| {
        e.advance(&frame, false)?;
        Ok(e.particles.len())
    })?;
    Ok(())
}

#[test]
fn shared_timelines_keep_bank_audio_isolated_and_muted_cues_do_not_hold_emitters() -> Result<()> {
    let mut library = EffectLibrary::default();
    let source = Arc::new(SourceBank {
        programs: vec![
            vec![],
            vec![ScheduledEvent {
                at: 20,
                operation: EffectOperation::Sound { id: 5, priority: 0 },
            }],
        ],
        ..SourceBank::default()
    });
    library.warm(&source, &BTreeMap::new(), &|| false);
    let diagnostics = Diagnostics::new(true);
    let bind = |id, sound| {
        library.prepare(
            &source,
            ResourceId(id),
            &[1],
            BTreeMap::new(),
            &mut |_| Ok(sound),
            &diagnostics,
        )
    };
    let muted = bind(77, None)?;
    let audible = bind(78, Some(crate::Sound::Stream(105)))?;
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
    assert_cue!(
        cues,
        Cue::Sound {
            sound: crate::Sound::Stream(105),
            ..
        }
    );
    assert!(effects.emitters.is_empty());
    Ok(())
}

#[test]
fn shared_effect_slots_use_the_emitting_actors_weapon() -> Result<()> {
    let mut bank = bank([])?;
    let [first, second] = [ActorId(0), ActorId(1)];
    let cases = [(first, 0, 7), (second, 0, 8), (first, 2, 9)];
    let weapon = ResourceId(10);
    for (actor, slot, resource) in cases {
        let variants = [(weapon, effect_model(resource)?)].into();
        bank.bind_weapon_models(slot, actor, crate::WeaponSlot(0), Arc::new(variants));
    }
    let id = bank.resource();
    let mut effects = strict_effects(bank)?;
    let mut frame = frame();
    frame.weapons = [first, second]
        .map(|owner| crate::WeaponFrame {
            owner,
            ..crate::WeaponFrame::fixture(weapon, true)
        })
        .into();
    effects.advance(&frame, true)?;
    for (actor, slot, expected) in cases {
        assert_eq!(
            effects.model(id, actor, slot).unwrap().resource(),
            ResourceId(expected)
        );
    }
    assert!(effects.model(id, second, 2).is_none());
    Ok(())
}
