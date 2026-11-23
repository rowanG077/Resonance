use super::*;
use crate::effect::tests::model_binding;
use resonance_content::battle_effect::{UvAnimation, UvChange, UvFrame};

fn template() -> ParticleTemplate {
    crate::tests::particle_definition(19).data
}

fn particle(data: ParticleTemplate) -> Particle {
    data.validate().unwrap();
    let mut effects = Effects::new(vec![], None, 1, Default::default()).unwrap();
    let definition = ParticleDefinition {
        model: None,
        member: 19,
        data,
    };
    effects
        .prepare_particle(
            Arc::new(definition),
            &EffectRequest::fixture(crate::ResourceId(1), [0.; 3]),
        )
        .unwrap()
}

impl Effects {
    pub(super) fn spawn_at_origin(
        &mut self,
        resource: crate::ResourceId,
        definition: ParticleDefinition,
    ) -> Result<ParticleId> {
        let request = EffectRequest::fixture(resource, [0.; 3]);
        Ok(self
            .prepare_particle(Arc::new(definition), &request)?
            .publish(self))
    }
}

impl Particle {
    #[track_caller]
    fn advance_ticks(&mut self, ticks: u32) -> &ParticleState {
        for _ in 0..ticks {
            assert!(
                self.step(None, None).unwrap().is_none(),
                "unexpected child at age {}",
                self.age
            );
        }
        &self.frame.state
    }
}

#[test]
fn primary_only_brightening_retains_the_gradient_endpoint_but_fades_both_colors() {
    let mut data = template();
    data.gradient = true;
    data.brighten_primary_only = true;
    data.state.colors = [[10, 20, 30, 40], [100, 110, 120, 130]];
    data.state.brighten = [1, 2, 3, 4];
    data.state.brighten_until = Some(2);
    data.fade = [4, 3, 2, 1];
    data.fade_from = 2;
    let mut particle = particle(data);
    assert_eq!(
        particle.advance_ticks(2).colors,
        [[12, 24, 36, 48], [100, 110, 120, 130]]
    );
    assert_eq!(
        particle.advance_ticks(1).colors,
        [[8, 21, 34, 47], [96, 107, 118, 129]]
    );
}

#[test]
fn floor_clamp_keeps_downward_motion_without_bouncing() {
    let mut data = template();
    data.ground_clamp = true;
    data.state.offset = [0., -2., 0.];
    data.state.velocity = [0., -3., 0.];
    data.state.acceleration = [0., -1., 0.];
    let mut particle = particle(data);
    particle.frame.origin[1] = 3.;
    for velocity in [-4., -5., -6.] {
        particle.advance_ticks(1);
        assert_eq!(particle.frame.state.offset[1], -3.);
        assert_eq!(particle.frame.state.velocity[1], velocity);
    }
}

#[test]
fn floor_child_uses_the_final_motion_tick_without_clamping_or_repeating() {
    for origin_motion in [false, true] {
        let mut data = template();
        data.floor_effect = Some(2);
        data.origin_motion = origin_motion;
        data.lifetime = Some(13);
        data.state.offset = [0., 800., 0.];
        data.state.velocity = [0., -65., 0.];
        let mut particle = particle(data);
        particle.advance_ticks(12);
        let request = particle.step(None, None).unwrap().unwrap();
        assert_eq!(request.appearance.member, 2);
        assert_eq!(request.origin, [0., -45., 0.]);
        assert_eq!(particle.frame.state.velocity, [0., -65., 0.]);
        assert_eq!(particle.age, 13);
        // A continuing particle emits no second child while below the floor.
        particle.advance_ticks(1);
        let id = particle.frame.id;
        let mut effects = Effects::new(vec![], None, 1, Default::default()).unwrap();
        effects.particles.insert(id, particle);
        effects.advance_particles(&BattleFrame::default()).unwrap();
        assert!(effects.particles.is_empty());
    }
}

#[test]
fn tolerant_particle_fault_removes_the_bad_particle_and_keeps_the_next_one() {
    let diagnostics = resonance_content::diagnostics::Diagnostics::new(false);
    let mut effects = Effects::new(vec![], None, 1, Default::default()).unwrap();
    effects.diagnostics = diagnostics.clone();
    let mut bad = particle(template());
    bad.frame.state.offset[0] = f32::MAX;
    bad.frame.state.velocity[0] = f32::MAX;
    let mut good = particle(template());
    good.frame.id = ParticleId(2);
    effects.particles.insert(ParticleId(1), bad);
    effects.particles.insert(ParticleId(2), good);
    effects.advance_particles(&BattleFrame::default()).unwrap();
    assert!(!effects.particles.contains_key(&ParticleId(1)));
    assert_eq!(effects.frames().len(), 1);
    assert_eq!(diagnostics.entries().len(), 1);
    effects.advance_particles(&BattleFrame::default()).unwrap();
    assert_eq!(effects.frames().len(), 1);
    assert_eq!(diagnostics.entries()[0].occurrences, 1);
}

fn frame(duration: u32, rect: [i16; 4]) -> UvFrame {
    UvFrame {
        duration,
        change: UvChange::Rectangle { rect },
    }
}

#[test]
fn ribbon_phase_advances_continuously_at_its_period_and_wraps() {
    for period in [0_i8, 1, -1, 2, -2, -128] {
        let mut data = template();
        data.state.geometry = ParticleGeometry::Ribbon {
            length: 900.,
            width: 176.,
            jitter: 104.,
            phase: 254,
            phase_period: period,
        };
        apply_scale(&mut data.state, 0.5).unwrap();
        let mut p = particle(data);
        let interval = u32::from(period.unsigned_abs());
        let mut previous = 254;
        let mut changes = Vec::new();
        let end = if interval == 0 { 8 } else { 2 * interval };
        for age in 0..=end {
            p.advance_ticks(1);
            let ParticleGeometry::Ribbon {
                length,
                width,
                jitter,
                phase,
                ..
            } = p.frame.state.geometry
            else {
                unreachable!()
            };
            assert_eq!((length, width, jitter), (450., 88., 52.));
            if phase != previous {
                changes.push((age, phase));
                previous = phase;
            }
        }
        if interval == 0 {
            assert!(changes.is_empty());
        } else {
            assert_eq!(changes, [(0, 255), (interval, 0), (2 * interval, 1)]);
        }
    }
}

#[test]
fn quad_scale_preserves_all_corners_and_their_motion() {
    let vertices = [[-2., 3., 1.], [4., 5., 2.], [6., -7., 3.], [-8., -9., 4.]];
    let velocity = [[1., 2., 3.], [-1., 3., 2.], [2., -3., 1.], [-2., -1., 4.]];
    for scale in [0., 0.5, 2.] {
        let mut data = template();
        data.state.geometry = ParticleGeometry::Quad { vertices, velocity };
        apply_scale(&mut data.state, scale).unwrap();
        let quad = |tick: f32| ParticleGeometry::Quad {
            vertices: std::array::from_fn(|corner| {
                std::array::from_fn(|axis| {
                    (vertices[corner][axis] + tick * velocity[corner][axis]) * scale
                })
            }),
            velocity: velocity.map(|row| row.map(|value| value * scale)),
        };
        assert_eq!(data.state.geometry, quad(0.));
        assert_eq!(particle(data).advance_ticks(1).geometry, quad(1.));
    }
}

#[test]
fn palette_animation_changes_only_the_color_page() {
    let mut data = template();
    data.uv_animation = Some(UvAnimation::Frames {
        frames: vec![
            UvFrame {
                duration: 2,
                change: UvChange::Palette { index: 255 },
            },
            frame(2, [4, 5, 6, 7]),
        ],
        loop_start: Some(0),
    });
    let mut p = particle(data);
    for (ticks, uv) in [(1, [1, 65, 30, 30]), (4, [4, 5, 6, 7])] {
        let state = p.advance_ticks(ticks);
        assert_eq!(state.uv, uv);
        assert_eq!(state.palettes, [255, 0]);
    }
}

fn scrolling(rect: [i16; 4], origin: [i16; 2], step: [i16; 2], interval: u32) -> Particle {
    let mut data = template();
    data.state.uv = rect;
    data.uv_animation = Some(UvAnimation::Scroll {
        origin,
        step,
        interval,
    });
    particle(data)
}

#[test]
fn scrolling_wraps_both_directions_within_the_rectangle() {
    let mut p = scrolling([100, 200, 8, 10], [10, 20], [17, -1], 2);
    assert_eq!(p.advance_ticks(2).uv, [100, 200, 8, 10]);
    assert_eq!(p.advance_ticks(1).uv, [11, 29, 8, 10]);
    for tick in 1..=4096 {
        let before = (tick <= 2).then(|| p.frame.clone());
        p.advance_ticks(1);
        if let Some(before) = before {
            // A held interval, then +8.5 and -0.5 texels across a wrapping rectangle.
            assert_eq!(
                before.scroll_offset(&p.frame, 0.5),
                if tick == 1 { [0.; 2] } else { [0.5, -0.5] }
            );
        }
        let [x, y, width, height] = p.frame.state.uv;
        assert!((10..18).contains(&x) && (20..30).contains(&y));
        assert_eq!((width, height), (8, 10));
        if tick == 2 {
            assert_eq!((x, y), (12, 28));
        }
    }
}

#[test]
fn model_scroll_keeps_signed_offsets_across_a_texture_repeat() {
    let mut p = scrolling([0, 0, 2500, 2500], [0; 2], [1, -15], 1);
    Arc::make_mut(&mut p.definition).model = Some(model_binding(1, None));
    p.advance_uv(true).unwrap();
    assert_eq!(p.frame.state.uv, [0, 0, 2500, 2500]);
    let start = p.frame.clone();
    for _ in 0..167 {
        p.advance_uv(false).unwrap();
    }
    // The retained material samples cross V=-1 without clamping to the atlas.
    assert_eq!(p.frame.state.uv, [167, -2505, 2500, 2500]);
    assert_eq!(start.scroll_offset(&p.frame, 0.5), [83.5, -1252.5]);
}

#[test]
fn frame_animation_loops_or_keeps_its_last_frame() {
    let frames = [[1, 2, 3, 4], [5, 6, 7, 8]];
    for loop_start in [None, Some(0), Some(1)] {
        let mut data = template();
        data.uv_animation = Some(UvAnimation::Frames {
            frames: frames.into_iter().map(|rect| frame(2, rect)).collect(),
            loop_start,
        });
        let mut p = particle(data);
        for tick in 0..304 {
            p.advance_ticks(1);
            let expected = if loop_start == Some(0) {
                frames[(tick / 2) % 2]
            } else {
                frames[usize::from(tick >= 2)]
            };
            assert_eq!(p.frame.state.uv, expected);
        }
    }
}

#[test]
fn brightening_and_fading_clamp_color_channels_without_overflow() {
    for (brightening, expected) in [
        (true, [[0, 255, 255, 3], [255, 0, 2, 255]]),
        (false, [[0, 255, 252, 0], [255, 0, 0, 253]]),
    ] {
        let mut data = template();
        data.gradient = true;
        data.state.colors = [[i16::MIN, i16::MAX, 254, 1], [i16::MAX, i16::MIN, 0, 255]];
        data.state.brighten = [1, 1, 2, 2];
        data.state.brighten_until = brightening.then_some(2);
        data.fade = [1, 1, 2, 2];
        data.fade_from = 0;
        let mut p = particle(data);
        assert_eq!(p.advance_ticks(1).colors, expected);
        let colors = p.advance_ticks(1).colors;
        for (actual, before) in colors.iter().flatten().zip(expected.iter().flatten()) {
            assert!((0..=255).contains(actual));
            assert!(if brightening {
                actual >= before
            } else {
                actual <= before
            });
        }
    }
}
