use super::*;
use crate::effect::Emission;
use crate::tests::prelude::*;
use crate::{
    EffectBank, EffectDefinition, EffectFollow, EffectModelAttachment, EffectModelFrame,
    EffectModelParent, EffectRequest, ModelFrame, PreparedEffectModel, ProjectileId, ResourceId,
    effect::tests::{drawn, model_animation, model_binding, size, timed_particle},
    tests::{effect_model, particle_definition, particle_spawn},
};
use resonance_content::{
    animation::{Skeleton, pose::Palette},
    battle_effect::{ParticleBirth, PeriodicEffect, ValueRange},
    diagnostics::Diagnostics,
};

use glam::{Mat4, Quat, Vec3};

const SHOT: ProjectileId = ProjectileId(1);
const FOLLOW: EffectFollow = EffectFollow::Projectile(SHOT);
const START: [f32; 3] = [10., 20., 30.];
const BANK: ResourceId = ResourceId(17);

pub(super) fn declarations() -> &'static Arc<SourceBank> {
    use std::sync::LazyLock;
    static BANK: LazyLock<Arc<SourceBank>> = LazyLock::new(|| {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../content/tests/fixtures/projectile-model-follow.json"
        ))
        .unwrap();
        Arc::new(SourceBank {
            actors: serde_json::from_value(fixture["files"]["effects/throw/actors.json"].clone())
                .unwrap(),
            ..Default::default()
        })
    });
    &BANK
}

fn definition() -> ParticleDefinition {
    let particle = ParticleDefinition::bind(declarations(), 1);
    assert!(particle.model.is_some(), "fixture needs model particle");
    particle
}

fn program(
    particle: ParticleDefinition,
    births: impl IntoIterator<Item = (u32, ParticleBirth)>,
) -> Arc<EffectDefinition> {
    let member = u8::try_from(particle.member).unwrap();
    let events = births
        .into_iter()
        .map(|(at, birth)| particle_spawn(at, member, birth))
        .collect();
    EffectDefinition::fixture(events, [(member, particle)])
}

fn bank(
    models: impl IntoIterator<Item = (u8, PreparedEffectModel)>,
    members: impl IntoIterator<Item = (u16, Arc<EffectDefinition>)>,
    strict: bool,
) -> Result<EffectBank> {
    EffectBank::select(
        BANK,
        models.into_iter().collect(),
        members.into_iter().map(|(id, def)| (id, def, false)),
        &mut |_| Ok(None),
        &Diagnostics::new(strict),
    )
}

fn effects() -> Result<Effects> {
    with_model(effect_model(41)?)
}

fn with_model(model: PreparedEffectModel) -> Result<Effects> {
    let bank = bank([(0, model.clone()), (1, model)], [], false)?;
    Effects::new(vec![bank], None, 7, Default::default())
}

fn request(target: u8, follow: Option<EffectFollow>) -> EffectRequest {
    EffectRequest {
        target: ActorId(target),
        follow,
        ..EffectRequest::fixture(BANK, [0.; 3])
    }
}

impl Effects {
    fn model_frame(&self, id: ParticleId) -> &EffectModelFrame {
        self.particles[&id].frame.model.as_ref().unwrap()
    }

    fn pending(&mut self, particle: ParticleDefinition, origin: [f32; 3]) -> Result<Particle> {
        let spawn = EffectRequest {
            origin,
            heading: 90.,
            ..request(1, None)
        };
        self.prepare_particle(particle, &spawn, true)?
            .context("missing model particle")
    }

    fn launch(&mut self, particle: ParticleDefinition, origin: [f32; 3]) -> Result<ParticleId> {
        Ok(self.pending(particle, origin)?.publish(self))
    }

    fn follow_shot(
        &mut self,
        particle: ParticleDefinition,
        origin: [f32; 3],
    ) -> Result<ParticleId> {
        let id = self.launch(particle, origin)?;
        self.particles.get_mut(&id).unwrap().follow = Some(FOLLOW);
        Ok(id)
    }

    fn first_model(&self) -> &Particle {
        self.particles.values().find(|p| p.model.is_some()).unwrap()
    }

    fn model_poses(&self) -> Vec<(Option<u16>, f32)> {
        self.frames()
            .into_iter()
            .filter_map(|p| p.model.map(|m| (m.clip, m.frame)))
            .collect()
    }
}

resonance_content::scenarios! {
    setup { let mut effects = effects()?; }

    thrown_weapon_uses_current_equipment_and_retains_existing_projectiles {
        let program = program(definition(), [(0, ParticleBirth::default())]);
        let mut bank = bank([], [(1, program)], true)?;
        bank.bind_weapon_models(
            0,
            ActorId(0),
            crate::WeaponSlot(0),
            Arc::new(
                [
                    (ResourceId(100), effect_model(41)?),
                    (ResourceId(200), effect_model(42)?),
                ]
                .into(),
            ),
        );
        Arc::make_mut(&mut effects.banks).insert(bank.resource(), bank);
        let mut frame = frame();
        let request = request(1, Some(FOLLOW));
        effects.advance(&frame, true)?;
        effects.emit_now(&request, &frame, Emission::Normal)?;
        assert!(effects.particles.is_empty());
        frame
            .weapons
            .push(crate::WeaponFrame::fixture(ResourceId(100), false));
        effects.advance(&frame, true)?;
        let first = effects.follow_shot(definition(), START)?;
        let weapon = frame.weapons.pop().unwrap();
        effects.advance(&frame, true)?;
        effects.emit_now(&request, &frame, Emission::Normal)?;
        assert_eq!(effects.particles.len(), 1);
        frame.weapons.push(weapon);
        frame.weapons[0].resource = ResourceId(200);
        effects.advance(&frame, true)?;
        let second = effects.follow_shot(definition(), START)?;
        for (id, resource) in [(first, 41), (second, 42)] {
            observe!(effects.particles[&id].model.as_ref().unwrap().resource() => ResourceId(resource));
        }
    }

    motion_trail_samples_launch_and_followed_positions_only_on_live_ticks {
        let mut frame = effect_frame();
        let mut trail = particle_definition(1);
        trail.template_mut().follow_origin = true;
        trail.template_mut().state.geometry = serde_json::from_str(r#"{"MotionTrail":{"width":3}}"#)?;
        trail.template_mut().state.geometry_count = 0;
        assert!(trail.validate().is_err());
        trail.template_mut().state.geometry_count = 2;
        trail.template_mut().state.offset = [0., 1., 2.];
        trail.validate()?;
        let launch = [2., 4., 7.];
        let id = effects.follow_shot(trail, launch)?;
        let samples = |effects: &Effects| {
            let ParticleGeometry::MotionTrail { points, .. } =
                &effects.particles[&id].frame.state.geometry
            else {
                panic!("expected motion trail")
            };
            points.clone()
        };
        // At 90 degrees the local forward offset points along world X, even at launch.
        let shifted = |[x, y, z]: [f32; 3]| [x + 2., y + 1., z];
        let launch = shifted(launch);
        let first = shifted(frame.projectiles[0].position);
        effects.advance(&frame, false)?;
        assert_eq!(samples(&effects), [first, launch, launch]);
        frame.projectiles[0].position = [4., 0., 12.];
        let landed = shifted(frame.projectiles[0].position);
        effects.advance(&frame, true)?;
        assert_eq!(samples(&effects), [first, launch, launch]);
        for expected in [
            [landed, first, launch],
            [landed, landed, first],
            [landed; 3],
        ] {
            effects.advance(&frame, false)?;
            assert_eq!(samples(&effects), expected);
        }
        frame.projectiles.clear();
        effects.advance(&frame, false)?;
    } => [effects.particles.is_empty()];

    followed_model_uses_origin_delta_and_keeps_rotation_and_orbit_while_stationary {
        let mut frame = frame();
        let id = effects.follow_shot(definition(), START)?;
        let particle = effects.particles.get_mut(&id).unwrap();
        particle.frame.state.orbit = [2., 3., 4.];
        particle.orbit_velocity = [10.; 3];
        assert_eq!(particle.frame.state.angles, [-90., 100., 10.]);
        frame.projectiles[0].position = [13., 24., 30.];
        effects.advance_particles(&frame)?;
        let particle = &effects.particles[&id];
        assert!((particle.frame.state.angles[0] - 216.8699).abs() < 0.0001);
        assert!((particle.frame.state.angles[1] - 90.).abs() < 0.0001);
        assert_eq!(particle.frame.state.angles[2], 10.);
        assert_eq!(particle.frame.state.orbit, [2., 3., 4.]);
        assert_eq!(particle.frame.state.offset[1], 25.);
        let angles = particle.frame.state.angles;
        effects.advance_particles(&frame)?;
        assert_eq!(effects.particles[&id].frame.state.angles, angles);
        let particle = effects.particles.get_mut(&id).unwrap();
        particle.frame.state.angular_velocity = [0.; 3];
        particle.follow_orientation = false;
        for position in [[23., 24., 30.], [23., 34., 30.]] {
            frame.projectiles[0].position = position;
            effects.advance_particles(&frame)?;
            assert_eq!(effects.particles[&id].frame.state.angles, angles);
        }
        effects.particles.get_mut(&id).unwrap().follow_orientation = true;
        effects.advance_particles(&frame)?;
    } => [effects.particles[&id].frame.state.angles[..2] => [225., 90.]];
}
fn frame() -> BattleFrame {
    BattleFrame {
        projectiles: vec![crate::ProjectileFrame::fixture(START, 90.)],
        ..Default::default()
    }
}

fn effect_frame() -> BattleFrame {
    BattleFrame {
        projectiles: frame().projectiles,
        ..crate::tests::effect_frame()
    }
}

#[track_caller]
fn assert_attachment(
    model: &EffectModelFrame,
    parent: EffectModelParent,
    local: Mat4,
    world: Mat4,
) {
    assert_eq!(
        model.attachment,
        Some(EffectModelAttachment {
            parent,
            local: local.to_cols_array_2d()
        })
    );
    assert_eq!(model.world, world.to_cols_array_2d());
}

#[test]
fn attached_model_keeps_the_complete_joint_matrix_and_expires_with_its_parent() -> Result<()> {
    let mut skeleton = Skeleton::single("kk00_attachment");
    skeleton.bones_mut()[0].bind.rotation = Quat::from_rotation_z(0.7).to_array();
    let model = PreparedEffectModel::new(Arc::new(crate::EffectModelDefinition {
        resource: ResourceId(41),
        skeleton,
        motions: Default::default(),
        secondary_motion: vec![],
    }))?;
    let mut effects = with_model(model)?;
    let parent = effects.launch(definition(), START)?;
    let mut child = effects.pending(definition(), START)?;
    for particle in [effects.particles.get_mut(&parent).unwrap(), &mut child] {
        let data = particle.definition.template_mut();
        particle.lifetime = Some(2);
        data.follow_origin = false;
        particle.follow_orientation = false;
        particle.frame.state.geometry = size([2., 3., 4.]);
    }
    child.frame.state.offset = [400.; 3];
    assert!(child.attach(&effects, parent, 1).is_err());
    child.attach(&effects, parent, 0)?;
    let child = child.publish(&mut effects);
    effects.advance_particles(&frame())?;
    let root = effects.model_frame(parent);
    let matrix = Mat4::from_cols_array_2d;
    let expected = matrix(&root.world) * matrix(&root.bones[0]);
    // Nonuniform parent scale and joint rotation produce shear.
    let shear = expected.x_axis.truncate().dot(expected.y_axis.truncate());
    assert!(shear.abs() > 0.1);
    let parent = EffectModelParent::Particle {
        particle: parent,
        bone: 0,
    };
    assert_attachment(effects.model_frame(child), parent, Mat4::IDENTITY, expected);
    for _ in 0..2 {
        effects.advance_particles(&frame())?;
    }
    assert!(effects.frames().is_empty());

    let mut definition = definition();
    definition.model.as_mut().unwrap().program_animation = true;
    let data = definition.template_mut();
    data.owner_bone = Some(0);
    data.follow_origin = false;
    data.follow_orientation = false;
    data.model_elevation = None;
    data.state.offset = [2., 3., 4.];
    data.state.angles = [0., 0., 90.];
    data.state.angular_velocity = [0., 10., 0.];
    let id = effects.launch(definition, [400.; 3])?;
    assert_eq!(effects.particles[&id].frame.state.angles, [0., 0., 90.]);
    let mut frame = frame();
    let palette = |joint: Mat4| Arc::new(Palette::independent(vec![joint.to_cols_array_2d()]));
    let mut owner = ModelFrame::fixture(ActorId(0), ResourceId(7), [0.; 3], [0.; 3]);
    owner.bones = palette(expected);
    frame.models.push(owner);
    let parent = EffectModelParent::Actor {
        actor: ActorId(0),
        bone: 0,
    };
    for tick in 1..=2 {
        let world = Mat4::from_translation(Vec3::new(tick as f32 * 20., 0., 0.));
        frame.models[0].world = world.to_cols_array_2d();
        effects.advance_particles(&frame)?;
        let local = Mat4::from_scale_rotation_translation(
            Vec3::ONE,
            Quat::from_euler(
                glam::EulerRot::ZYX,
                90_f32.to_radians(),
                (tick as f32 * 10.).to_radians(),
                0.,
            ),
            Vec3::new(2., 3., 4.),
        );
        assert_attachment(
            effects.model_frame(id),
            parent,
            local,
            world * expected * local,
        );
    }
    let before = effects.particles[&id].clone();
    let movement = Mat4::from_translation(Vec3::new(0., 7., 0.));
    frame.models[0].bones = palette(movement * expected);
    effects.advance_particles_filtered(&frame, true)?;
    let after = &effects.particles[&id];
    observe!(after.age => before.age, after.frame.state => before.frame.state);
    let previous = before.frame.model.unwrap();
    let held = effects.model_frame(id);
    assert_eq!(held.frame, previous.frame);
    assert!(matrix(&held.world).abs_diff_eq(movement * matrix(&previous.world), 0.0001));
    Ok(())
}

resonance_content::scenarios! {
    setup { let mut effects = effects()?; }

    followed_model_applies_elevation_or_stays_relative_to_the_ground(
        (ground_relative, elevation, next_height, expected_heights) in
            [(false, 12., 24., [57., 61.]), (true, 0., 84., [25., 25.])]
    ) {
        let mut frame = frame();
        let id = effects.follow_shot(definition(), START)?;
        let data = effects.particles.get_mut(&id).unwrap().definition.template_mut();
        data.model_elevation = Some(elevation);
        data.model_ground_relative = ground_relative;
        assert!(effects.frames().is_empty());
        for (position, height) in [START, [13., next_height, 30.]]
            .into_iter()
            .zip(expected_heights)
        {
            frame.projectiles[0].position = position;
            effects.advance_particles(&frame)?;
            let drawn = effects.frames();
            observe!(
                drawn.len() => 1,
                drawn[0].model.as_ref().unwrap().world[3] => [position[0], height, position[2], 1.],
                effects.particles[&id].frame.origin => position,
            );
        }
    }

    model_choices_require_all_artwork_and_reuse_the_authored_draw {
        let mut models = effects.banks[&BANK].models.clone();
        // Distinct resource identities make the selected model observable.
        models.insert(1, effect_model(42)?);
        let range = drawn(0., 1., 1., 0);
        let mut particle = definition();
        particle.member = 0;
        let birth = ParticleBirth {
            random_draws: 1,
            model: Some(range),
            offset: [Some(range.into()), None, None],
            ..Default::default()
        };
        let definition = program(particle, [(0, birth)]);
        let incomplete = [(0, models[&0].clone())];
        assert!(bank(incomplete, [(1, definition.clone())], true).is_err());
        let bank = bank(models, [(1, definition)], false)?;
        Arc::make_mut(&mut effects.banks).insert(bank.resource(), bank);
        let mut frame = effect_frame();
        frame.cues.push(Cue::Effect(request(1, None)));
        let mut selected = std::collections::BTreeSet::new();
        for _ in 0..16 {
            effects.advance(&frame, false)?;
            let particle = effects.particles.values().last().unwrap();
            let choice = particle.frame.state.offset[0] as u32;
            observe!(particle.model.as_ref().unwrap().resource() => ResourceId(41 + choice));
            selected.insert(choice);
        }
    } => [selected => [0, 1].into()];
}

// Two copies of the looping model are born five ticks apart. Validation
// exercises the same declarations and bank bindings that playback will use.
fn playback_bank() -> Result<(Effects, ParticleDefinition)> {
    let model = PreparedEffectModel::from_test_body(model_definition(41, [(0, 15.), (1, 4.)]))?;
    let running = model_animation(0, 0., 0.5, true, 0);
    // The declaration controls ordinary playback. Held weapon poses may override
    // only the frame while still attached to their owner's bone.
    let mut ordinary = timed_particle(0, 180);
    ordinary.template_mut().follow_origin = true;
    ordinary.template_mut().follow_orientation = true;
    ordinary.template_mut().state.geometry = size([1.; 3]);
    ordinary.model = Some(model_binding(0, Some(0)));
    let animated = |particle, first, second| {
        let birth = |animation| ParticleBirth {
            model: Some(ValueRange::fixed(0.)),
            animation: Some(animation),
            ..Default::default()
        };
        program(particle, [(0, birth(first)), (5, birth(second))])
    };
    let validate = |effect| bank([(0, model.clone())], [(1, effect)], true);
    let second = model_animation(0, 11., 0., true, 0);
    for (owner_bone, rate, repeat, valid) in [
        (Some(0), 0., true, true),
        (None, 0., true, false),
        (Some(0), 0.5, true, false),
        (Some(0), 0., false, false),
    ] {
        let mut held = ordinary.clone();
        held.template_mut().follow_origin = false;
        held.template_mut().follow_orientation = false;
        held.template_mut().owner_bone = owner_bone;
        let first = if rate == 0. {
            model_animation(0, 10., rate, repeat, 0)
        } else {
            running
        };
        let result = validate(animated(held, first, second));
        if valid {
            result?;
        } else {
            assert!(result.is_err(), "owner={owner_bone:?}, pose={first:?}");
        }
    }

    let mut parent = ordinary.clone();
    parent.template_mut().periodic_effect = Some(PeriodicEffect {
        member: 2,
        interval: 8,
    });
    let mut binding = model_binding(0, None);
    binding.program_animation = true;
    parent.model = Some(binding);
    let definition = animated(parent.clone(), running, running);
    assert!(validate(definition.clone()).is_err());
    let child = program(timed_particle(1, 16), [(0, ParticleBirth::default())]);
    parent.template_mut().follow_orientation = false;
    let delayed = animated(parent, running, running);
    let bank = bank(
        [(0, model)],
        [(1, definition), (2, child), (3, delayed)],
        false,
    )?;
    Ok((
        Effects::new(vec![bank], None, 7, Default::default())?,
        ordinary,
    ))
}

#[test]
fn program_model_clip_starts_at_zero_and_loops_without_sharing_playback() -> Result<()> {
    let (mut effects, mut ordinary) = playback_bank()?;
    let mut frame = effect_frame();
    let mut request = request(0, Some(FOLLOW));
    frame.cues.push(Cue::Effect(request.clone()));
    let mut births = Vec::new();
    let mut origins = std::collections::BTreeMap::new();
    for tick in 0..=31 {
        frame.projectiles[0].position = [tick as f32 * 3., 20., 30.];
        // Rebounds replace the pitch and spin on the same visit.
        let (start, spin, pitch) = match tick {
            0..=9 => (0, 0., 0.),
            10..=19 => (10, -6., 264.),
            20..=29 => (20, -6., 114.),
            _ => (30, -3., 57.),
        };
        if tick == start && start > 0 {
            frame.cues.push(Cue::ProjectileRebound {
                projectile: SHOT,
                first: tick != 30,
                pitch: (tick == 20).then_some(120.),
            });
        }
        effects.tick(&mut frame)?;
        for parent in effects.particles.values().filter(|p| p.model.is_some()) {
            assert_eq!(parent.follow_orientation, tick < 10);
            if start > 0 {
                let state = &parent.frame.state;
                let expected = pitch + spin * (tick - start) as f32;
                assert_eq!(state.angular_velocity[0], spin);
                assert!((state.angles[0] - expected).abs() < 0.0001, "tick {tick}");
            }
        }
        for child in effects.particles.values().filter(|p| p.frame.member == 1) {
            assert!(child.follow.is_none());
            if child.age == 1 {
                births.push(tick);
                assert_eq!(child.frame.origin, frame.projectiles[0].position);
                origins.insert(child.frame.id, child.frame.origin);
            }
            assert_eq!(child.frame.origin, origins[&child.frame.id]);
        }
        let poses = effects.model_poses();
        assert_eq!(poses[0].1, if tick <= 30 { tick as f32 * 0.5 } else { 0.5 });
        if tick >= 5 {
            assert_eq!(poses[1].1, (tick - 5) as f32 * 0.5);
        }
        if tick == 10 {
            effects.freeze(&frame, 1)?;
            assert_eq!(effects.model_poses(), poses);
        }
    }
    assert_eq!(births, [0, 5, 8, 13, 16, 21, 24, 29]);
    frame.cues.push(Cue::ProjectileDeparture {
        projectile: SHOT,
        animation: model_animation(1, 0., 0.5, true, 4),
    });
    for expected in [0., 0., 0., 0., 0., 0.5, 1.] {
        effects.tick(&mut frame)?;
        assert_eq!(effects.model_poses(), [(Some(1), expected); 2]);
    }
    let projectile = frame.projectiles.pop().unwrap();
    effects.advance(&frame, false)?;
    assert!(!effects.particles.is_empty());
    assert!(effects.particles.values().all(|p| p.frame.member == 1));
    let next = effects.next_particle;
    effects.advance_ticks(&frame, 16)?;
    observe!(effects.next_particle => next, effects.particles.is_empty());
    for (followed, frames) in [(true, [0., 0.5]), (false, [0.5, 1.])] {
        ordinary.template_mut().follow_origin = followed;
        let ordinary = effects.spawn_at_origin(BANK, ordinary.clone())?;
        for expected in frames {
            effects.advance_particles(&frame)?;
            assert_eq!(effects.model_frame(ordinary).frame, expected);
        }
    }
    frame.projectiles.push(projectile);
    request.appearance.member = 3;
    let creation_origin = request.origin;
    frame.cues = vec![Cue::ClearEffects, Cue::InitializedEffect(request.clone())];
    effects.advance(&frame, false)?;
    let particle = effects.first_model();
    assert_eq!(particle.frame.origin, frame.projectiles[0].position);
    assert_eq!(particle.orientation_origin, creation_origin);

    request.appearance.member = 1;
    frame.projectiles[0].velocity = [0., 1., 0.];
    for (velocity, expected) in [([0., -1., 0.], [360., 0.]), ([1., 0., 0.], [270., 90.])] {
        frame.cues = vec![
            Cue::ClearEffects,
            Cue::ProjectileStarted {
                projectile: SHOT,
                action: crate::ActionId(1),
                velocity,
            },
            Cue::InitializedEffect(request.clone()),
        ];
        effects.tick(&mut frame)?;
        assert_eq!(effects.first_model().frame.state.angles[..2], expected);
    }
    frame.projectiles[0].position[1] += 2.;
    effects.advance(&frame, false)?;
    let particle = effects.first_model();
    assert_eq!(particle.frame.state.angles[..2], [180., 0.]);
    frame.projectiles[0].position[0] += 1.;
    frame.projectiles[0].position[1] = 0.;
    frame.projectiles[0].velocity = [0.; 3];
    frame.cues.push(Cue::ProjectileStopped { projectile: SHOT });
    effects.advance(&frame, false)?;
    let particle = effects.first_model();
    assert_eq!(particle.frame.origin, frame.projectiles[0].position);
    assert_eq!(particle.frame.state.angles[..2], [180., 0.]);
    Ok(())
}
