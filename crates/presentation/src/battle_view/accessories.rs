//! Persistent attachments sample declared placement, motion and rendering layers.
use anyhow::{Context as ContextExt, Result};
use bevy::prelude::{Mat4, Vec3};
use resonance_battle::{BattleFrame, ModelFrame};
use resonance_content::animation::{Matrix, multiply, pose};
use resonance_content::random::Random;
use resonance_events::Animation;
use resonance_game::battle::encounter::{AccessoryStyle, ModelAccessory};

const COLOR_SCROLL_PER_TICK: f32 = 0.01;
const LAYER_COLOR_OFFSET: f32 = 0.15;

const SPARKLE_INTERVAL: u32 = 5;
const SPARKLE_LIFETIME: u32 = 32;
const SPARKLE_PALETTE_TICKS: u32 = 4;
const SPARKLE_PALETTE_CYCLE: [u8; 8] = [27, 28, 29, 30, 31, 30, 29, 28];
const MAX_SPARKLES: usize = 256;
// Keep in step with emit: speed, roll and three jitter coordinates.
const DRAWS_PER_SPARKLE: u64 = 5;
// An emission checks capacity before aging its particles. At most this many
// earlier bursts can still occupy slots at the next emission.
const LIVE_BURSTS: usize = ((SPARKLE_LIFETIME - 1) / SPARKLE_INTERVAL) as usize;

#[derive(Clone)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(super) struct Sparkle {
    pub id: u64,
    pub opacity: f32,
    pub position: Vec3,
    pub roll: f32,
    fall_speed: f32,
    remaining: u32,
}

impl Sparkle {
    pub fn palette(&self) -> u8 {
        SPARKLE_PALETTE_CYCLE[(7 - self.remaining / SPARKLE_PALETTE_TICKS) as usize]
    }

    pub fn alpha(&self) -> f32 {
        (self.remaining * 4) as f32 / 255. * self.opacity
    }
}

#[derive(Default, Clone)]
struct Sparkles {
    next_id: u64,
    particles: Vec<Sparkle>,
    random: Random,
    parity: usize,
}

impl Sparkles {
    /// Seek past idle emissions without sampling old bones or drawing their
    /// particles. Return the slots they still occupy at the next burst.
    fn seek_idle(&mut self, tick: u32, joints: usize) -> [usize; LIVE_BURSTS] {
        let bursts = tick / SPARKLE_INTERVAL;
        let mut occupied = [0; LIVE_BURSTS];
        let mut seen = std::collections::BTreeMap::new();
        let mut total = 0u64;
        let mut index = 0;
        while index < bursts {
            // Alternating bone sets and the live particle cap determine the
            // entire next burst. Skip complete cycles of that finite state.
            let parity = (index % 2) as usize;
            if let Some((prior, count)) = seen.insert((parity, occupied), (index, total)) {
                let period = index - prior;
                let repeats = (bursts - index) / period;
                if repeats != 0 {
                    index += period * repeats;
                    total += (total - count) * u64::from(repeats);
                    continue;
                }
            }
            let available = MAX_SPARKLES - occupied.iter().sum::<usize>();
            let emitted = ((joints + parity) / 2).min(available);
            occupied.rotate_left(1);
            occupied[LIVE_BURSTS - 1] = emitted;
            total += emitted as u64;
            index += 1;
        }
        self.particles.clear();
        self.parity = (bursts % 2) as usize;
        self.next_id = total;
        self.random = Random::default();
        self.random.advance(DRAWS_PER_SPARKLE * total);
        occupied
    }

    fn emit(&mut self, world: Mat4, bones: &pose::Palette, reserved: usize) {
        let available = MAX_SPARKLES - reserved - self.particles.len();
        for bone in bones
            .iter()
            .skip(1 - self.parity)
            .step_by(2)
            .take(available)
        {
            let position = (world * Mat4::from_cols_array_2d(bone)).transform_point3(Vec3::ZERO);
            let fall_speed = 0.2 + 0.1 * (self.random.next_u32() % 3) as f32;
            let roll = (self.random.next_u32() % 360) as f32;
            let jitter = Vec3::from_array(
                [30, 15, 30].map(|range| (self.random.next_u32() as i32 % range) as f32),
            );
            self.next_id = self
                .next_id
                .checked_add(1)
                .expect("battle sparkle ID exhausted");
            self.particles.push(Sparkle {
                id: self.next_id,
                opacity: 1.,
                position: position + jitter,
                roll,
                fall_speed,
                remaining: SPARKLE_LIFETIME,
            });
        }
        self.parity ^= 1;
    }

    fn step(&mut self) {
        for particle in &mut self.particles {
            particle.position.y -= particle.fall_speed;
            particle.remaining -= 1;
        }
        self.particles.retain(|particle| particle.remaining != 0);
    }
}

#[derive(Clone)]
pub(super) struct State {
    pub source: std::sync::Arc<ModelAccessory>,
    animation: Option<Animation>,
    update: u64,
    age: u32,
    sparkles: Sparkles,
}

#[derive(Clone)]
pub(super) struct Frame {
    pub pass: u8,
    pub world: Matrix,
    pub bones: pose::Palette,
    pub tint: [u8; 4],
    pub depth_write: bool,
    pub material: resonance_battle::ModelMaterial,
    pub uv: Option<(usize, [f32; 2])>,
}

/// Resolve placement from the pose being drawn, including interpolated owners.
pub(super) fn placement(source: &ModelAccessory, body: Option<&ModelFrame>) -> Result<Mat4> {
    let local = Mat4::from_cols_array_2d(&source.transform.matrix());
    let Some(attachment) = source.attachment else {
        return Ok(local);
    };
    let body = body.context("attached model owner is missing")?;
    let parent = Mat4::from_cols_array_2d(&multiply(
        body.world,
        *body
            .bones
            .get(attachment)
            .context("attached model pose is missing")?,
    ));
    // Record scale is already applied; inherit only translation and rotation.
    let rotation =
        crate::sparse_animation::affine::unscaled_rotation(bevy::math::Mat3A::from_mat4(parent));
    Ok(Mat4::from_rotation_translation(rotation, parent.w_axis.truncate()) * local)
}

impl State {
    /// Predict from the committed animation age, holding attachments through
    /// the same owner cuts as body rendering.
    pub fn predict(&self, source: &BattleFrame, next: &BattleFrame) -> Result<(Self, Vec<Frame>)> {
        let continuous = self.source.attachment.is_none()
            || source
                .models
                .iter()
                .find(|model| model.actor == self.source.owner)
                .is_some_and(|from| {
                    next.models
                        .iter()
                        .any(|to| super::interpolation::continuous_model(from, to))
                });
        let mut future = self.clone();
        let endpoint = if continuous { next } else { source };
        future.advance(endpoint)?;
        let frames = future.sample(endpoint)?;
        Ok((future, frames))
    }

    pub fn new(source: ModelAccessory) -> Self {
        let animation = source.motion.as_ref().map(|motion| {
            let mut animation = Animation::new(
                resonance_content::field::COLETTE_WINGS_RESOURCE,
                resonance_events::animation::slot::IDLE,
                (motion.duration_frames * resonance_content::ANIMATION_HZ
                    / resonance_content::animation::FRAME_HZ) as u32,
                0,
            );
            animation.blend_ticks = 0;
            animation.repeat = true;
            animation
        });
        Self {
            source: std::sync::Arc::new(source),
            animation,
            update: 0,
            age: 0,
            sparkles: Sparkles::default(),
        }
    }

    fn owner<'a>(&self, frame: &'a BattleFrame) -> Option<&'a ModelFrame> {
        let owner = self.source.owner;
        if !self.source.visible || !super::actor_visible(frame, owner) {
            return None;
        }
        frame.models.iter().find(|m| m.actor == owner && m.visible)
    }

    pub fn attached_key(&self, pass: u8) -> super::Key {
        super::Key::Accessory(self.source.owner, pass, !self.source.style.is_wing())
    }

    /// The battle host and arte preview both deliver each committed game tick.
    /// Drawing a pose never advances its clock or consumes sparkle randomness.
    pub fn advance(&mut self, frame: &BattleFrame) -> Result<()> {
        if frame.update < self.update {
            self.update = 0;
            self.age = 0;
            self.sparkles = Sparkles::default();
        }
        let elapsed = frame.update - self.update;
        self.update = frame.update;
        if elapsed == 0
            || frame.clock.feedback_paused()
            || frame.paused_actors.contains(self.source.owner)
        {
            return Ok(());
        }
        self.advance_to(
            self.owner(frame),
            self.age.saturating_add(elapsed as u32),
            0,
        )
    }

    fn advance_to(&mut self, body: Option<&ModelFrame>, tick: u32, reserved: usize) -> Result<()> {
        let previous = self.age;
        self.age = tick;
        if self.source.sparkle_texture().is_none() {
            return Ok(());
        }
        // A hidden owner stops emitting. Existing particles still age with
        // the attachment and must not reappear after their lifetime.
        for age in previous..tick {
            let age = age + 1;
            if age.is_multiple_of(SPARKLE_INTERVAL)
                && let Some(body) = body
            {
                // Sparkles originate on the trailing echo at the birth pose.
                let delay = self.source.style.layers().last().unwrap().0;
                let pose = self.pose(age, delay)?;
                self.sparkles
                    .emit(placement(&self.source, Some(body))?, &pose, reserved);
            }
            self.sparkles.step();
        }
        Ok(())
    }

    /// Idle portraits have no battle clock. A reserve member can be off
    /// screen for most of a menu session. Only seek live sparkle births.
    pub fn sample_idle(
        &mut self,
        body: &ModelFrame,
        tick: u32,
        mut seek: impl FnMut(u32) -> Result<ModelFrame>,
    ) -> Result<Vec<Frame>> {
        let owner = (body.visible && self.source.visible).then_some(body);
        let mut occupied = [0; LIVE_BURSTS];
        if tick < self.age || tick - self.age > SPARKLE_LIFETIME {
            self.age = tick.saturating_sub(SPARKLE_LIFETIME);
            occupied = self
                .sparkles
                .seek_idle(self.age, self.source.skeleton.bones.len());
        }
        if owner.is_some() && self.source.sparkle_texture().is_some() {
            for age in self.age.saturating_add(1)..tick {
                if age.is_multiple_of(SPARKLE_INTERVAL) {
                    self.advance_to(Some(&seek(age)?), age, occupied.iter().sum())?;
                    occupied.rotate_left(1);
                    occupied[LIVE_BURSTS - 1] = 0;
                }
            }
        }
        // Skipped particles have all expired by the requested idle pose.
        self.advance_to(owner, tick, 0)?;
        self.layers(owner)
    }

    pub fn sample(&self, frame: &BattleFrame) -> Result<Vec<Frame>> {
        self.layers(self.owner(frame))
    }

    fn pose(&self, age: u32, delay: f32) -> Result<pose::Palette> {
        let duration = self
            .source
            .motion
            .as_ref()
            .map_or(0., |motion| motion.duration_frames);
        let time = self.animation.as_ref().map_or(0., |animation| {
            animation.sample(
                age,
                0,
                duration * resonance_content::ANIMATION_HZ / resonance_content::animation::FRAME_HZ,
            ) * resonance_content::animation::FRAME_HZ
                / resonance_content::ANIMATION_HZ
        });
        let mut sample = time - delay;
        if duration > 0. && (sample < 0. || sample > duration) {
            let phase = sample.rem_euclid(duration);
            sample = if phase == 0. && sample > 0. {
                duration
            } else {
                phase
            };
        }
        let skeleton = &self.source.skeleton;
        if let Some(motion) = &self.source.motion {
            pose::Palette::sample(skeleton, motion, sample)
        } else {
            pose::Palette::bind(skeleton)
        }
    }

    fn layers(&self, body: Option<&ModelFrame>) -> Result<Vec<Frame>> {
        let Some(body) = body else {
            return Ok(Vec::new());
        };
        let world = placement(&self.source, Some(body))?;
        self.source
            .style
            .layers()
            .iter()
            .copied()
            .enumerate()
            .map(|(pass, (delay, alpha))| {
                let bones = self.pose(self.age, delay)?;
                let mut tint = if self.source.inherit_tint {
                    body.tint
                } else {
                    [64, 64, 64, 255]
                };
                if self.source.style.is_wing() {
                    tint[3] = if pass == 0 && self.age == 0 {
                        255
                    } else {
                        alpha
                    };
                }
                Ok(Frame {
                    pass: pass as u8,
                    world: world.to_cols_array_2d(),
                    bones,
                    tint,
                    depth_write: self.source.depth_write && body.depth_write,
                    // The outline has its own material mode. This flag controls inherited color and alpha.
                    material: body.material,
                    uv: match self.source.style {
                        AccessoryStyle::Ordinary => None,
                        AccessoryStyle::EnemyWings => Some((1, [self.age as f32 * 0.02, 0.])),
                        AccessoryStyle::Colette { .. } => Some((
                            0,
                            [
                                self.age as f32 * COLOR_SCROLL_PER_TICK
                                    - pass as f32 * LAYER_COLOR_OFFSET,
                                0.,
                            ],
                        )),
                    },
                })
            })
            .collect()
    }

    pub fn sparkles(&self, layers: &[Frame]) -> &[Sparkle] {
        if layers.is_empty() {
            &[]
        } else {
            &self.sparkles.particles
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::fixtures::actor_id;
    use resonance_battle::{BattleClock, Control, ModelFrame, ResourceId, Side};
    use resonance_content::animation::{
        Interpolation::Linear,
        Motion, NodeTrack, Skeleton, Transform,
        fixture::{clip, keys},
    };
    use resonance_content::observe;

    fn fixture() -> Result<(BattleFrame, ModelAccessory)> {
        let owner = actor_id(0);
        let mut actor = crate::test_support::actor(Side::Party, 100, 50);
        actor.control = Control::Manual;
        let mut frame = crate::test_support::prepare_battle([actor])?
            .finish()?
            .snapshot();
        frame.models.push(ModelFrame {
            tint: [32, 48, 64, 100],
            world: Mat4::from_scale_rotation_translation(
                Vec3::splat(3.),
                Default::default(),
                Vec3::X * 100.,
            )
            .to_cols_array_2d(),
            bones: crate::battle_view::fixtures::bones([Mat4::from_translation(Vec3::X * 2.)]),
            ..crate::battle::fixtures::model(owner)
        });
        let source = ModelAccessory {
            owner,
            resource: ResourceId(2),
            attachment: Some(0),
            transform: Transform {
                translation: [1., 0., 0.],
                scale: [2.; 3],
                ..Default::default()
            },
            skeleton: Skeleton::single("root"),
            motion: None,
            style: AccessoryStyle::Ordinary,
            visible: true,
            inherit_tint: true,
            depth_write: true,
        };
        Ok((frame, source))
    }

    fn step(state: &mut State, frame: &BattleFrame) -> Result<Vec<Frame>> {
        state.advance(frame)?;
        state.sample(frame)
    }

    fn motion() -> Motion {
        let translation = keys(Linear, [0., 1.], [[0.; 3], [30., 0., 0.]]);
        clip(
            30.,
            [NodeTrack {
                translation: Some(translation),
                ..Default::default()
            }],
        )
    }

    #[test]
    fn predicted_attachments_hold_owner_teleports_and_replacements() -> Result<()> {
        let (from, source) = fixture()?;
        let mut state = State::new(source);
        let current = step(&mut state, &from)?;
        for replace in [false, true] {
            let mut next = from.clone();
            next.update += 1;
            next.models[0].world[3][0] += if replace { 10. } else { 1000. };
            if replace {
                next.models[0].resource = ResourceId(99);
            }
            let (_, predicted) = state.predict(&from, &next)?;
            observe!(format_args!("owner cut replacement={replace}");
                predicted[0].world => current[0].world;
                predicted[0].bones => current[0].bones;
            );
        }
        let mut next = from.clone();
        next.update += 1;
        next.models[0].world[3][0] += 10.;
        let (_, predicted) = state.predict(&from, &next)?;
        assert_eq!(predicted[0].world[3][0], current[0].world[3][0] + 10.);
        assert_eq!(step(&mut state, &from)?[0].world, current[0].world);
        Ok(())
    }

    #[test]
    fn ordinary_attachment_keeps_bind_pose_tint_and_record_scale() -> Result<()> {
        let (mut frame, source) = fixture()?;
        let mut state = State::new(source);
        let poses = step(&mut state, &frame)?;
        assert_eq!(poses.len(), 1);
        assert_eq!(poses[0].tint, frame.models[0].tint);
        assert!(poses[0].depth_write && poses[0].uv.is_none());
        assert_eq!(poses[0].world[3][0], 107.);
        assert_eq!(poses[0].world[0][0], 2.);
        assert_eq!(poses[0].bones.global, [Mat4::IDENTITY.to_cols_array_2d()]);
        // A reflected X scale crosses zero at the render midpoint. The two
        // surviving axes still determine the entire rotation of the accessory.
        let rotation = bevy::math::Quat::from_rotation_z(0.7);
        let local = Mat4::from_cols_array_2d(&state.source.transform.matrix());
        let scaled = |x| {
            Mat4::from_scale_rotation_translation(Vec3::new(x, 2., 3.), rotation, Vec3::X * 100.)
        };
        let pair = crate::sparse_animation::affine::MatrixEndpoint::new(
            &scaled(1.).to_cols_array_2d(),
            &scaled(-1.).to_cols_array_2d(),
        );
        for t in [0., 0.25, 0.5, 0.75, 1.] {
            let owner = scaled(1. - 2. * t);
            frame.models[0].world = pair.sample(t);
            let anchor = owner.transform_point3(Vec3::X * 2.);
            let expected = Mat4::from_rotation_translation(rotation, anchor) * local;
            assert!(placement(&state.source, Some(&frame.models[0]))?.abs_diff_eq(expected, 1e-5));
        }
        frame.models[0].visible = false;
        assert!(step(&mut state, &frame)?.is_empty());
        frame.models[0].visible = true;
        std::sync::Arc::get_mut(&mut state.source).unwrap().visible = false;
        assert!(step(&mut state, &frame)?.is_empty());
        Ok(())
    }

    #[test]
    fn independent_attachment_ignores_owner_placement_and_holds_its_motion() -> Result<()> {
        let (mut frame, mut source) = fixture()?;
        source.attachment = None;
        source.motion = Some(motion());
        let mut state = State::new(source);
        let initial = step(&mut state, &frame)?.remove(0);
        frame.update += 2;
        let moved = step(&mut state, &frame)?.remove(0);
        assert_ne!(moved.bones, initial.bones);
        observe!(moved.world => initial.world, moved.world[3][0] => 1.);
        frame.update += 10;
        frame.clock = BattleClock::Held;
        frame.models[0].world = Mat4::from_translation(Vec3::Y * 700.).to_cols_array_2d();
        assert_eq!(step(&mut state, &frame)?[0].bones, moved.bones);
        frame.update += 1;
        frame.clock = BattleClock::Running;
        frame.paused_actors.insert(state.source.owner);
        assert_eq!(step(&mut state, &frame)?[0].bones, moved.bones);
        frame.update += 1;
        frame.paused_actors.clear();
        assert_ne!(step(&mut state, &frame)?[0].bones, moved.bones);
        Ok(())
    }

    #[test]
    fn attachments_follow_owner_fade_and_visibility_without_resetting_animation() -> Result<()> {
        for independent in [false, true] {
            let (mut frame, mut source) = fixture()?;
            source.motion = Some(motion());
            if independent {
                source.attachment = None;
            }
            let mut state = State::new(source);
            step(&mut state, &frame)?;
            frame.update += 2;
            let before = step(&mut state, &frame)?.remove(0);
            frame.models[0].tint[3] = 17;
            assert_eq!(step(&mut state, &frame)?[0].tint[3], 17);
            frame.models[0].visible = false;
            frame.update += 2;
            assert!(step(&mut state, &frame)?.is_empty());
            frame.models[0].visible = true;
            frame.update += 2;
            let resumed = step(&mut state, &frame)?.remove(0);
            assert_ne!(resumed.bones, before.bones);
            frame.models.clear();
            assert!(
                step(&mut state, &frame)?.is_empty(),
                "retired owners leave no attachment"
            );
        }
        Ok(())
    }

    #[test]
    fn wing_layers_keep_separate_poses_alpha_and_color_scroll() -> Result<()> {
        let (mut frame, mut source) = fixture()?;
        source.motion = Some(motion());
        source.style = AccessoryStyle::EnemyWings;
        source.inherit_tint = false;
        source.depth_write = false;
        let mut state = State::new(source);
        assert_eq!(step(&mut state, &frame)?[0].tint[3], 255);
        frame.models[0].material = resonance_battle::ModelMaterial::RedChannel;
        frame.update += 24;
        let poses = step(&mut state, &frame)?;
        observe!(
            poses.len() => 3,
            poses.iter().map(|pose| pose.tint[3]).collect::<Vec<_>>() => [111, 191, 111],
            poses.windows(2).all(|pair| pair[0].bones != pair[1].bones),
        );
        assert!(poses.iter().all(|pose| {
            pose.material == resonance_battle::ModelMaterial::RedChannel
                && pose.tint[..3] == [64, 64, 64]
        }));
        assert!(
            poses
                .iter()
                .all(|pose| !pose.depth_write && pose.uv == Some((1, [24. * 0.02, 0.])))
        );
        Ok(())
    }

    #[test]
    fn menu_wings_follow_idle_and_arte_clocks() -> Result<()> {
        let (mut frame, mut state) = colette()?;
        let mut idle = state.clone();
        let start = frame.models[0].clone();
        let body_at = |tick: u32| {
            let mut body = start.clone();
            body.world[3][0] += tick as f32 * 10.;
            Ok(body)
        };
        // Seek the moving portrait directly, then compare the same
        // update reached through the arte player's per-frame visitor.
        for tick in 1..=12 {
            frame.update = tick.into();
            frame.models[0] = body_at(tick)?;
            state.advance(&frame)?;
        }
        let poses = state.sample(&frame)?;
        assert_eq!(poses.len(), 3);
        let position = state.sparkles(&poses)[0].position;
        let body = &frame.models[0];
        let idle_poses = idle.sample_idle(body, 12, body_at)?;
        assert_eq!(idle_poses[0].bones, poses[0].bones);
        assert_eq!(idle.sparkles(&idle_poses)[0].position, position);
        assert_ne!(
            idle.sample_idle(&body_at(24)?, 24, body_at)?[0].bones,
            poses[0].bones
        );
        let repeated = step(&mut state, &frame)?;
        assert_eq!(repeated[0].bones, poses[0].bones);
        assert_eq!(state.sparkles(&repeated)[0].position, position);
        for tick in 1..=12 {
            frame.update = tick.into();
            frame.models[0] = body_at(tick)?;
            let replay = step(&mut state, &frame)?;
            if tick == 1 {
                assert_ne!(replay[0].bones, poses[0].bones);
                assert!(state.sparkles(&replay).is_empty());
            } else if tick == 12 {
                assert_eq!(replay[0].uv, poses[0].uv);
                assert_eq!(state.sparkles(&replay)[0].position, position);
            }
        }
        Ok(())
    }

    #[test]
    fn long_idle_seeks_reproduce_visible_bursts_without_sampling_the_whole_menu() -> Result<()> {
        // A custom rig with 75 joints fills the live particle pool.
        for joints in [1, 75] {
            let (mut frame, mut live) = colette()?;
            let bones = std::sync::Arc::get_mut(&mut live.source)
                .unwrap()
                .skeleton
                .bones_mut();
            bones.resize(joints, bones[0].clone());
            let mut sought = live.clone();
            let tick = 415u32;
            for update in 1..=tick {
                frame.update = update.into();
                live.advance(&frame)?;
            }
            let body = &frame.models[0];
            let mut samples = 0;
            sought.sample_idle(body, tick, |_| {
                samples += 1;
                Ok(body.clone())
            })?;
            assert!(samples <= LIVE_BURSTS + 1);
            assert_eq!(sought.sparkles.particles, live.sparkles.particles);
            sought.sample_idle(body, tick, |_| unreachable!("repeated tick"))?;
            assert_eq!(sought.sparkles.random, live.sparkles.random);
        }
        Ok(())
    }

    #[test]
    fn skipped_draws_respect_holds_and_expire_hidden_sparkles() -> Result<()> {
        let (mut frame, mut state) = colette()?;
        for tick in 1..=12 {
            frame.update = tick;
            frame.clock = if tick == 11 {
                BattleClock::Held
            } else {
                BattleClock::Running
            };
            state.advance(&frame)?;
        }
        let visible = state.sample(&frame)?;
        observe!(
            visible[0].uv => Some((0, [11. * COLOR_SCROLL_PER_TICK, 0.])),
            state.sparkles(&visible)[0].remaining => SPARKLE_LIFETIME - 2,
        );
        frame.models[0].visible = false;
        for _ in 0..SPARKLE_LIFETIME {
            frame.update += 1;
            state.advance(&frame)?;
        }
        frame.models[0].visible = true;
        frame.update += 1;
        let resumed = step(&mut state, &frame)?;
        assert_eq!(resumed.len(), 3);
        assert!(state.sparkles(&resumed).is_empty());
        Ok(())
    }

    fn colette() -> Result<(BattleFrame, State)> {
        let (frame, mut source) = fixture()?;
        source.motion = Some(motion());
        source.style = AccessoryStyle::Colette {
            sparkle_texture: resonance_content::battle_effect::EffectTexture {
                sampler: Default::default(),
                images: vec![],
                palette_sets: vec![],
            },
        };
        Ok((frame, State::new(source)))
    }

    #[test]
    fn wing_sparkles_alternate_bones_and_expire_without_new_births() {
        let bones = pose::Palette::independent(
            (0..4)
                .map(|i| Mat4::from_translation(Vec3::X * i as f32 * 100.).to_cols_array_2d())
                .collect(),
        );
        let mut particles = Sparkles::default();
        particles.emit(Mat4::IDENTITY, &bones, 0);
        particles.step();
        assert_eq!(particles.particles.len(), 2);
        assert!((71. ..130.).contains(&particles.particles[0].position.x));
        assert!((271. ..330.).contains(&particles.particles[1].position.x));
        assert_eq!(particles.particles[0].palette(), 27);
        assert_eq!(particles.particles[0].alpha(), 124. / 255.);
        for tick in 6..=10_u32 {
            if tick.is_multiple_of(SPARKLE_INTERVAL) {
                particles.emit(Mat4::IDENTITY, &bones, 0);
            }
            particles.step();
        }
        assert_eq!(particles.particles.len(), 4);
        assert!((-30. ..30.).contains(&particles.particles[2].position.x));
        assert!((170. ..230.).contains(&particles.particles[3].position.x));
        for _ in 11..=42 {
            particles.step();
        }
        assert!(particles.particles.is_empty());
    }
}
