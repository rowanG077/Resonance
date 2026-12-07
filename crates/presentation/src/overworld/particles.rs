//! Small travel effects share five draw batches; no entity per particle.
use super::*;
use crate::{
    field_effects::{ParticleDraw, ParticleMesh, merge_pairs},
    native::MeshMaterial3d,
};
use resonance_content::overworld::TerrainSurface;

// Terrain-specific sounds shared by walking and running.
fn footstep_sound(surface: TerrainSurface) -> Option<i16> {
    use TerrainSurface::*;
    match surface {
        Grassland => Some(12),
        Road => Some(11),
        Wasteland => Some(18),
        Snowfield => Some(19),
        Desert | Beach => Some(17),
        Forest | DeepForest => Some(27),
        Bridge | Pier => Some(14),
        Barrier | Water => None,
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Grass,
    Footprint(Quat),
    Dust(usize),
    Snow,
    Holy,
    Dark,
}
#[derive(Clone)]
struct Particle {
    id: u64,
    kind: Kind,
    position: Position,
    velocity: Vec3,
    rotation: f32,
    life: u16,
}
#[derive(Clone)]
struct Gait {
    actor: Model,
    slot: u16,
    elapsed: f32,
    phase: Option<bool>,
}
#[derive(Clone, Default)]
pub(super) struct Particles {
    next_id: u64,
    live: Vec<Particle>,
    gait: Option<Gait>,
    random: u32,
}
impl Particles {
    /// Rendering samples the same gait clock as sounds and footprints.
    pub(super) fn gait_elapsed(&self, actor: &Model, slot: u16) -> Option<f32> {
        self.gait
            .as_ref()
            .filter(|gait| &gait.actor == actor && gait.slot == slot)
            .map(|gait| gait.elapsed)
    }

    pub(super) fn reset_gait(&mut self) {
        self.gait = None;
    }
    fn random(&mut self, range: u32) -> u32 {
        self.random = self.random.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.random >> 8) % range
    }
    fn spawn(&mut self, kind: Kind, position: Position, velocity: Vec3) {
        self.next_id = self
            .next_id
            .checked_add(1)
            .expect("world particle id exhausted");
        self.live.push(Particle {
            id: self.next_id,
            kind,
            position,
            velocity,
            rotation: 0.,
            life: if matches!(kind, Kind::Snow) { 100 } else { 60 },
        });
    }
    // Alive particles use the same source of randomness for both spread and motion.
    fn spread(&mut self, center: Position, width: u32, height: f32) -> Result<Position> {
        let mut offset = || self.random(width) as f32 - width as f32 / 2.;
        center.translated([offset(), offset(), height])
    }

    fn contact<'a>(
        &mut self,
        session: &mut game::Session,
        parts: &impl Fn(&Model) -> &'a [ScenePart],
    ) -> Result<()> {
        use TerrainSurface::*;
        let travel = &session.travel;
        let state = travel.state();
        let speed = travel.speed();
        if !(speed.abs() > 0.01 && session.player_has_control()) {
            self.gait = None;
            return Ok(());
        }
        let actor = if state.mount == Mount::Noishe {
            Model::Actor(NOISHE)
        } else {
            let party = session.events.world.party.as_ref().unwrap();
            let leader = party
                .field_leader
                .clone()
                .context("world requires a leader")?;
            Model::Character(leader, false)
        };
        let slot = locomotion_slot(travel.displayed_mount(), speed);
        let clip = parts(&actor)
            .iter()
            .flat_map(|p| &p.clips)
            .find(|c| c.resource_slot == slot)
            .context("world stride animation missing")?;
        let duration = clip.duration_ticks() as f32;
        let gait = match &mut self.gait {
            Some(gait) if gait.actor == actor && gait.slot == slot => {
                gait.elapsed = (gait.elapsed + gait_rate(slot, speed)).rem_euclid(duration.max(1.));
                gait
            }
            gait => gait.insert(Gait {
                actor,
                slot,
                elapsed: 0.,
                phase: None,
            }),
        };
        let phase = gait.elapsed >= duration / 2.;
        if gait.phase.replace(phase) == Some(phase) {
            return Ok(());
        }
        let Some(terrain) = travel.surface() else {
            return Ok(());
        };
        if let Some(id) = footstep_sound(terrain) {
            let command = resonance_events::AudioCommand::Sound {
                id,
                volume: 127,
                pan: 64,
                slot: None,
            };
            session.live.events.world.audio_commands.push(command);
        }
        if matches!(terrain, Snowfield | Desert | Beach) {
            let side = if phase { -20. } else { 20. };
            let position = state.position.translated([
                side * state.heading.cos(),
                side * state.heading.sin(),
                1.,
            ])?;
            if let Some(surface) = session.ground_surface(position)? {
                let [x, y, _] = position.map();
                let ground = Position::from_map([x, y, surface.height + 1.])?;
                let rotation = Quat::from_rotation_arc(Vec3::Z, Vec3::from_array(surface.normal))
                    * Quat::from_rotation_z(state.heading);
                self.spawn(Kind::Footprint(rotation), ground, Vec3::ZERO);
            }
        }
        let grass = matches!(terrain, Forest | DeepForest);
        if grass || matches!(terrain, Desert | Beach) {
            for _ in 0..3 + self.random(4) {
                let angle = self.angle();
                let (kind, speed, rise) = if grass {
                    (Kind::Grass, 2.5, 6. + self.random(12) as f32 / 4.)
                } else {
                    (Kind::Dust(self.random(4) as usize), 1.5, 1.5)
                };
                let velocity = Vec3::new(speed * angle.cos(), speed * angle.sin(), rise);
                self.spawn(kind, state.position, velocity);
            }
        }
        Ok(())
    }

    fn angle(&mut self) -> f32 {
        self.random(360) as f32 * std::f32::consts::TAU / 360.
    }

    pub(super) fn step<'a>(
        &mut self,
        session: &mut game::Session,
        parts: &impl Fn(&Model) -> &'a [ScenePart],
    ) -> Result<()> {
        for p in &mut self.live {
            p.life -= 1;
            p.position = p.position.translated(p.velocity.to_array())?;
            match p.kind {
                Kind::Grass => p.velocity.z -= 0.196,
                Kind::Dust(_) => p.velocity.z -= 0.049,
                Kind::Holy => p.rotation += 0.02,
                _ => {}
            }
        }
        self.live.retain(|p| p.life > 0);
        if session.cinematic.is_some() {
            self.live.clear();
            self.gait = None;
            return Ok(());
        }
        if matches!(
            session.travel.displayed_mount(),
            Mount::Foot | Mount::Noishe
        ) {
            self.contact(session, parts)?;
            let party = session.events.world.party.as_ref().unwrap();
            if let Some(modifier) = &party.encounter_modifier {
                let (kind, width) = if modifier.rate == 1 {
                    (Kind::Holy, 120)
                } else {
                    (Kind::Dark, 100)
                };
                let position = self.spread(session.travel.state().position, width, 10.)?;
                self.spawn(kind, position, Vec3::Z * 4.);
            }
        } else {
            self.gait = None;
        }
        let state = session.travel.state();
        // Snowfall over the northern Tethe'alla mountain range.
        let snow_center = Position::from_map([66333., 14745., 1000.])?;
        if state.world == game::World::TetheAlla && state.position.distance_to(snow_center) < 18000.
        {
            for _ in 0..4 {
                let position = self.spread(snow_center, 10000, 0.)?;
                let angle = self.angle();
                self.spawn(
                    Kind::Snow,
                    position,
                    Vec3::new(1.5 * angle.cos(), 1.5 * angle.sin(), -10.),
                );
            }
        }
        Ok(())
    }
}

pub(super) struct Artwork {
    images: Vec<Handle<Image>>,
    draws: [Option<ParticleDraw>; 5],
}
impl Artwork {
    pub(super) fn load(
        paths: &[String; 4],
        server: &AssetServer,
        loads: &super::super::loading::LoadTasks,
    ) -> Self {
        Self {
            images: paths
                .iter()
                .map(|p| {
                    server
                        .load_builder()
                        .with_guard(loads.ticket())
                        .load(p.clone())
                })
                .collect(),
            draws: std::array::from_fn(|_| None),
        }
    }
    pub(super) fn ready(&self, images: &Assets<Image>) -> bool {
        self.images.iter().all(|h| images.contains(h))
    }
    pub(super) fn hide(&self, world: &mut World) {
        for draw in self.draws.iter().flatten() {
            world.entity_mut(draw.entity).insert(Visibility::Hidden);
        }
    }
    pub(super) fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.draws.iter().flatten().map(|draw| draw.entity)
    }
    pub(super) fn despawn(self, world: &mut World) {
        for draw in self.draws.into_iter().flatten() {
            world.despawn(draw.entity);
        }
    }
}

pub(super) fn render(
    mut commands: Commands,
    owner: State,
    prediction: Res<crate::field_view::Prediction>,
    mut art: Option<ResMut<Art>>,
    camera: Query<&Transform, With<super::super::FieldCamera>>,
    mut meshes: ResMut<Assets<Mesh>>,
    (mut materials, mut records): (ResMut<Assets<WorldSurface>>, ResMut<SurfaceRecords>),
) {
    let Some(scene) = owner.get() else {
        return;
    };
    let Some(mut art) = art.take().filter(|a| a.ready) else {
        return;
    };
    let Ok(camera) = camera.single() else {
        return;
    };
    let mut batches: [ParticleMesh; 5] = Default::default();
    let origin = scene.session.travel.state().position;
    let render_origin = super::render_origin(scene);
    let future = prediction
        .world()
        .filter(|next| interpolation::continuous(scene, next));
    let next_origin = future.map_or(origin, |next| next.session.travel.state().position);
    let alpha = future.map_or(0., |_| prediction.alpha);
    let next = future.map_or(&scene.effects.particles.live, |next| {
        &next.effects.particles.live
    });
    for (from, to) in particle_pairs(&scene.effects.particles.live, next) {
        let p = from.or(to).unwrap();
        if matches!(p.kind, Kind::Snow) && origin.distance_to(p.position) >= 10000. {
            continue;
        }
        let center_at = |origin: Position, p: &Particle| {
            if let Some(anchor) = render_origin {
                return interpolation::render_position(anchor, origin, p.position);
            }
            let delta = origin.displacement_to(p.position);
            Vec3::new(delta[0], delta[1], p.position.map()[2])
        };
        let opacity = match (from, to) {
            (Some(_), Some(_)) => 1.,
            (Some(_), None) => 1. - alpha,
            _ => alpha,
        };
        let (from, to) = (from.unwrap_or(p), to.unwrap_or(p));
        let center = center_at(origin, from).lerp(center_at(next_origin, to), alpha);
        let life = f32::from(from.life) + (f32::from(to.life) - f32::from(from.life)) * alpha;
        let fade = (life / 10.).min(1.) * opacity;
        let color = |rgb: [u8; 3], a| {
            Vec3::from_array(rgb.map(|v| f32::from(v) / 255.))
                .extend(a)
                .to_array()
        };
        let (rotation, size, tint, edge, star) = match p.kind {
            Kind::Footprint(rotation) => (
                rotation,
                [10., 25.],
                color([0; 3], fade / 4.),
                fade / 4.,
                false,
            ),
            Kind::Grass => {
                let rotation = Quat::from_euler(
                    EulerRot::XYZ,
                    life * 3f32.to_radians(),
                    life * 4f32.to_radians(),
                    0.,
                );
                (rotation, [4., 10.], color([16, 80, 16], fade), fade, false)
            }
            Kind::Dust(texture) => {
                let tint = color([189, 182, 113], life / 60. * 128. / 255. * opacity);
                let corners = [[-0.5, 0.5], [0.5, 0.5], [0.5, -0.5], [-0.5, -0.5]];
                let positions = corners.map(|xy| {
                    let point = (Vec2::from_array(xy) * (100. - life)).extend(0.);
                    (center + camera.rotation * point).to_array()
                });
                batches[texture + 1].quad(positions, [0., 0., 1., 1.], tint);
                continue;
            }
            Kind::Snow => (
                camera.rotation,
                [10.; 2],
                color([224; 3], fade),
                fade,
                false,
            ),
            Kind::Holy | Kind::Dark => {
                let holy = matches!(p.kind, Kind::Holy);
                let mut rotation = camera.rotation;
                if holy {
                    let start = Quat::from_rotation_z(from.rotation);
                    rotation *= start.slerp(Quat::from_rotation_z(to.rotation), alpha);
                }
                let rgb = if holy { [240; 3] } else { [0; 3] };
                (
                    rotation,
                    [15.; 2],
                    color(rgb, (life / 30.).min(1.) * opacity),
                    0.,
                    holy,
                )
            }
        };
        let size = Vec2::from_array(size);
        batches[0].fan(center, tint, edge, |i| {
            let angle = i as f32 * std::f32::consts::FRAC_PI_4;
            let radius = if star && i % 2 == 1 { 0.3 } else { 1. };
            let point = Vec2::new(angle.cos(), angle.sin()) * radius;
            center + rotation * (point * size).extend(0.)
        });
    }
    for (i, batch) in batches.into_iter().enumerate() {
        if batch.is_empty() {
            if let Some(draw) = &mut art.particles.draws[i] {
                draw.hide(&mut commands);
            }
            continue;
        }
        if let Some(draw) = &mut art.particles.draws[i] {
            draw.replace(&mut commands, &mut meshes, batch.mesh(), ());
        } else {
            let color = i.checked_sub(1).map(|i| art.particles.images[i].clone());
            let material = records.add_world(
                WorldSurface::new(
                    TitleSurface {
                        color,
                        blend: Some(Blend::Alpha),
                        fog_color: scene.fog_color(),
                        depth_test: true,
                        depth_write: false,
                        cull: resonance_content::CullFace::None,
                        ..default()
                    },
                    false,
                    true,
                ),
                &mut materials,
            );
            art.particles.draws[i] = Some(ParticleDraw::spawn(
                &mut commands,
                &mut meshes,
                batch.mesh(),
                (
                    MeshMaterial3d(material),
                    DrawOrder(Layer::Scene(4 << 20), 0, 0),
                ),
            ));
        }
    }
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; runs world movement without output devices"]
fn world_movement_emits_footsteps_and_stops_when_idle() -> Result<()> {
    use resonance_content::overworld::{TravelState, World as WorldKind};
    let package = crate::test_support::capture_world(&crate::test_support::Install::new()?.base)?;
    let mut persistent = crate::new_game::story_progress(&package.world.menu.session, 14_000_000)?;
    persistent
        .event_flags
        .insert(symphonia_constants::StoryFlag::LongRangeIseliaRegionUnlocked.raw());
    let position = Position::from_map([9770., 24160., 0.])?;
    let state = TravelState::standing(WorldKind::Sylvarant, position);
    let session = package.world.start(state, persistent, Default::default())?;
    let mut scene = Scene::new(session, package.world)?;
    let initial = scene.session.travel.state().clone();
    let forward = |pressure| {
        let mut input = game::Input::default();
        input.travel.stick = [pressure, 0.];
        input
    };
    let footsteps = |scene: &mut Scene| {
        std::mem::take(&mut scene.session.events.world.audio_commands)
            .into_iter()
            .filter(|command| {
                matches!(command,resonance_events::AudioCommand::Sound{id,slot:None,..}
                if resonance_content::field_audio::FOOTSTEP_EFFECTS.contains(&(*id as u32)))
            })
            .count()
    };
    for mount in [Mount::Foot, Mount::Noishe] {
        scene.session.travel = game::travel::Travel::new(
            TravelState {
                mount,
                ..initial.clone()
            },
            scene.package.definition.movement.clone(),
        )?;
        let actor = if mount == Mount::Noishe {
            Model::Actor(super::NOISHE)
        } else {
            Model::Character(scene.leader().clone(), false)
        };
        scene.session.events.world.audio_commands.clear();
        let movement = &scene.package.definition.movement;
        let maximum = movement.stick_maximum
            / if game::travel::uses_long_range(mount) {
                movement.mounted_stick_divisor
            } else {
                movement.foot_stick_divisor
            };
        let limit = resonance_events::stride::MAXIMUM_WALK_SPEED / maximum;
        for (pressure, slot) in [
            (0.1, 1),
            (0.25, 1),
            (0.999 * limit, 1),
            (limit + 0.001, 2),
            (1., 2),
        ] {
            scene.step(game::Input::default())?;
            scene.session.events.world.audio_commands.clear();
            let duration = scene.package.definition.visuals.models[&scene.selected_models[&actor]]
                .iter()
                .flat_map(|part| &part.clips)
                .find(|clip| clip.resource_slot == slot)
                .unwrap()
                .duration_ticks() as f32;
            let rate = gait_rate(slot, pressure * maximum);
            let steps = (2.25 * duration / rate).ceil() as u32;
            let mut contacts = Vec::new();
            for elapsed in 0..steps {
                scene.step(forward(pressure))?;
                let clock = scene.effects.particles.gait_elapsed(&actor, slot).with_context(|| {
                    format!("missing gait {slot} for {mount:?} at pressure {pressure}, tick {elapsed}")
                })?;
                let expected = (elapsed as f32 * rate).rem_euclid(duration);
                let error = (clock - expected).abs();
                assert!(
                    error.min(duration - error) < 0.01,
                    "mount={mount:?}, pressure={pressure}, elapsed={elapsed}"
                );
                contacts.extend(std::iter::repeat_n(elapsed, footsteps(&mut scene)));
            }
            assert_eq!(contacts.len(), 5, "mount={mount:?}, pressure={pressure}");
            for (step, contact) in contacts.into_iter().enumerate() {
                let expected = step as f32 * duration / 2. / rate;
                assert!(
                    (contact as f32 - expected.ceil()).abs() <= 1.,
                    "mount={mount:?}, pressure={pressure}, step={step}, contact={contact}"
                );
            }
        }
        // Changing pressure within either gait must preserve the shared clock.
        for (pressures, slot) in [([0.5 * limit, 0.9 * limit, 0.1], 1), ([0.625, 1., 0.75], 2)] {
            scene.step(game::Input::default())?;
            let mut expected = 0.;
            for (index, pressure) in pressures.into_iter().enumerate() {
                scene.step(forward(pressure))?;
                if index > 0 {
                    expected += gait_rate(slot, pressure * maximum);
                }
                let clock = scene.effects.particles.gait_elapsed(&actor, slot).unwrap();
                assert!((clock - expected).abs() < 0.001, "pressure={pressure}");
            }
        }
        scene.session.events.world.audio_commands.clear();
        for _ in 0..60 {
            scene.step(game::Input::default())?;
            assert_eq!(scene.effects.particles.gait_elapsed(&actor, 2), None);
            assert_eq!(footsteps(&mut scene), 0);
        }
    }
    // On the slope south of Triet the footprint must follow the ground at the foot.
    scene.session.travel = game::travel::Travel::new(
        TravelState {
            position: Position::from_map([7000., 43500., 54.])?,
            altitude: 54.,
            ..initial
        },
        scene.package.definition.movement.clone(),
    )?;
    scene.step(forward(1.))?;
    let footprint = scene
        .effects
        .particles
        .live
        .iter()
        .find(|p| matches!(p.kind, Kind::Footprint(_)))
        .context("missing desert footprint")?;
    let ground = scene.session.ground_surface(footprint.position)?.unwrap();
    assert_eq!(ground.kind, TerrainSurface::Desert);
    assert_eq!(footprint.position.map()[2], ground.height + 1.);
    Ok(())
}

// Births and deaths retain their identity; deleting a particle never shifts another endpoint.
fn particle_pairs<'a>(
    from: &'a [Particle],
    to: &'a [Particle],
) -> impl Iterator<Item = (Option<&'a Particle>, Option<&'a Particle>)> {
    merge_pairs(from, to, |a, b| a.id.cmp(&b.id))
}

#[cfg(test)]
mod interpolation_tests {
    use super::*;
    #[test]
    fn particle_pairs_keep_identity_when_the_middle_particle_survives() -> Result<()> {
        let mut from = Particles::default();
        let origin = Position::from_map([0.; 3])?;
        for _ in 0..3 {
            from.spawn(Kind::Grass, origin, Vec3::ZERO);
        }
        let mut next = from.clone();
        next.live.remove(0);
        next.live.remove(1);
        next.spawn(Kind::Grass, origin, Vec3::ZERO);
        let pairs: Vec<_> = particle_pairs(&from.live, &next.live)
            .map(|(a, b)| (a.map(|p| p.id), b.map(|p| p.id)))
            .collect();
        resonance_content::observe!(
            pairs => [ (Some(1), None), (Some(2), Some(2)), (Some(3), None), (None, Some(4)) ],
            from.live.len() => 3,
        );
        Ok(())
    }
}
