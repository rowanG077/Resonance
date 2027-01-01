//! Sample scenery and attachments only when the committed or predicted visit changes.
use super::*;
use crate::sparse_animation::affine::Matrices;

pub(crate) struct Input<'a> {
    pub source: &'a BattleFrame,
    pub next: Option<&'a BattleFrame>,
    pub revision: (u32, u64),
    pub alpha: f32,
}
struct Accessory {
    key: Key,
    frame: accessories::Frame,
    tint: ([u8; 4], [u8; 4]),
    uv: Option<(usize, [f32; 2], [f32; 2])>,
    bones: Matrices,
    source: Arc<resonance_game::battle::encounter::ModelAccessory>,
}

struct SparklePair {
    sample: accessories::Sparkle,
    from: Vec3,
    to: Vec3,
    alpha: [f32; 2],
}

pub(super) struct Scenery {
    bones: Matrices,
    pub pose: Vec<Matrix>,
    pub phase: Layer,
    from: [u8; 4],
    to: [u8; 4],
}

impl Scenery {
    pub fn color(&self, alpha: f32) -> [u8; 4] {
        color(self.from, self.to, alpha)
    }
}

#[derive(Default)]
pub(super) struct Cache {
    key: Option<((u32, u64), bool)>,
    pub scenery: BTreeMap<u8, Scenery>,
    attachments: Vec<Accessory>,
    pub order: ActorOrder,
    pub next_uv_tick: u64,
    sparkles: Vec<SparklePair>,
}
impl Cache {
    pub fn accessories(
        &self,
    ) -> impl Iterator<Item = (ResourceId, Key, &accessories::Frame)> + Clone {
        self.attachments
            .iter()
            .map(|a| (a.source.resource, a.key, &a.frame))
    }
    pub fn sparkles(&self) -> impl Iterator<Item = &accessories::Sparkle> + Clone {
        self.sparkles.iter().map(|p| &p.sample)
    }
    pub fn sample(&mut self, view: &View, input: &Input<'_>, rendered: &BattleFrame) -> Result<()> {
        if self.key != Some((input.revision, input.next.is_some())) {
            self.prepare(view, input)?;
        }
        let alpha = input.alpha;
        for scenery in self.scenery.values_mut() {
            scenery.bones.sample(alpha, &mut scenery.pose);
        }
        for pair in &mut self.attachments {
            let out = &mut pair.frame;
            pair.bones.sample(alpha, &mut out.bones.global);
            out.world = accessories::placement(
                &pair.source,
                rendered
                    .models
                    .iter()
                    .find(|model| model.actor == pair.source.owner),
            )?
            .to_cols_array_2d();
            out.tint = color(pair.tint.0, pair.tint.1, alpha);
            if let Some((texture, a, b)) = pair.uv {
                let uv = crate::field_view::prediction::uv_offsets(
                    Vec4::new(a[0], a[1], 0., 0.),
                    Vec4::new(b[0], b[1], 0., 0.),
                    alpha,
                );
                out.uv = Some((texture, [uv.x, uv.y]));
            }
        }
        let independent = self
            .attachments
            .iter()
            .filter(|a| matches!(a.key, Key::Independent(_)))
            .map(|a| a.frame.world[3][..3].try_into().unwrap());
        self.order.sort(rendered, independent)?;
        for pair in &mut self.sparkles {
            let out = &mut pair.sample;
            out.position = pair.from.lerp(pair.to, alpha);
            // The output keeps the committed atlas palette and lifetime.
            out.opacity = 1.;
            let base = out.alpha();
            out.opacity = (pair.alpha[0] + (pair.alpha[1] - pair.alpha[0]) * alpha) / base;
        }
        Ok(())
    }
    fn prepare_scenery(
        &mut self,
        stage: &Stage,
        models: &Models,
        current: &SceneryFrame,
        source: &BattleFrame,
        forecast: Option<&BattleFrame>,
    ) -> Result<()> {
        let forecast = forecast
            .map(|next| current.next(stage, models, next))
            .transpose()?;
        let next = forecast.as_ref().unwrap_or(current);
        self.next_uv_tick = next.uv;
        self.scenery.clear();
        for (&slot, from) in &current.layers {
            let to = &next.layers[&slot];
            let layer = &stage.layers[usize::from(slot)];
            let phase = if layer.minimum_alpha.is_some() && current.near(stage, source, slot)? {
                Layer::CameraSideScenery
            } else if layer.foreground {
                Layer::Foreground
            } else {
                Layer::Scene(0)
            };
            let tint = |time: &SceneryFrame, opacity| {
                let mut color = time.tint.color();
                color[3] = (u16::from(color[3]) * u16::from(opacity) / 255) as u8;
                color
            };
            self.scenery.insert(
                slot,
                Scenery {
                    bones: Matrices::new(&from.bones, &to.bones),
                    pose: from.bones.global.clone(),
                    phase,
                    from: tint(current, from.alpha),
                    to: tint(next, to.alpha),
                },
            );
        }
        Ok(())
    }

    fn prepare(&mut self, view: &View, input: &Input<'_>) -> Result<()> {
        let source = input.source;
        self.prepare_scenery(&view.stage, &view.models, &view.scenery, source, input.next)?;
        self.attachments.clear();
        self.sparkles.clear();
        let mut independent = 0;
        for state in &view.accessories {
            let from = state.sample(source)?;
            let prediction = input
                .next
                .map(|next| state.predict(source, next))
                .transpose()?;
            if state.source.sparkle_texture().is_some() {
                let current = state.sparkles(&from);
                let future = prediction
                    .as_ref()
                    .map_or(current, |(state, poses)| state.sparkles(poses));
                for [i, j] in pairs(current, future, |s| s.id) {
                    let a = i.map(|i| &current[i]);
                    let b = j.map(|j| &future[j]);
                    let source = a.or(b).unwrap();
                    let target = b.unwrap_or(source);
                    self.sparkles.push(SparklePair {
                        sample: source.clone(),
                        from: source.position,
                        to: target.position,
                        alpha: [
                            a.map_or(0., accessories::Sparkle::alpha),
                            b.map_or(0., accessories::Sparkle::alpha),
                        ],
                    });
                }
            }
            for frame in from {
                let future = prediction
                    .as_ref()
                    .and_then(|(_, frames)| frames.get(usize::from(frame.pass)))
                    .filter(|next| next.pass == frame.pass && next.bones.len() == frame.bones.len())
                    .unwrap_or(&frame);
                let key = if state.source.attachment.is_none() {
                    let key = Key::Independent(independent);
                    independent += 1;
                    key
                } else {
                    state.attached_key(frame.pass)
                };
                let uv = frame
                    .uv
                    .zip(future.uv)
                    .filter(|(a, b)| a.0 == b.0)
                    .map(|(a, b)| (a.0, a.1, b.1));
                self.attachments.push(Accessory {
                    tint: (frame.tint, future.tint),
                    uv,
                    source: state.source.clone(),
                    bones: Matrices::new(&frame.bones, &future.bones),
                    key,
                    frame,
                });
            }
        }
        self.key = Some((input.revision, input.next.is_some()));
        Ok(())
    }
}
/// Publish in birth order even when a predicted frame reorders its particles.
pub(crate) fn pairs<T, K: Ord>(
    from: &[T],
    to: &[T],
    id: impl Fn(&T) -> K,
) -> impl Iterator<Item = [Option<usize>; 2]> {
    let mut pairs = BTreeMap::<_, [Option<usize>; 2]>::new();
    for (side, particles) in [from, to].into_iter().enumerate() {
        for (index, particle) in particles.iter().enumerate() {
            pairs.entry(id(particle)).or_default()[side] = Some(index);
        }
    }
    pairs.into_values()
}

pub(crate) fn color(a: [u8; 4], b: [u8; 4], t: f32) -> [u8; 4] {
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8)
}

/// Attached swords can travel farther than the actor's root during a swing.
pub(crate) fn continuous_weapon(
    a: &resonance_battle::WeaponFrame,
    b: &resonance_battle::WeaponFrame,
    continuous_owner: impl FnOnce() -> bool,
) -> bool {
    a.owner == b.owner
        && a.slot == b.slot
        && a.attachment == b.attachment
        && a.resource == b.resource
        && a.draw_visible() == b.draw_visible()
        && a.bones.len() == b.bones.len()
        && if a.attachment.is_some() {
            continuous_owner()
        } else {
            crate::battle::nearby(Vec3::from_slice(&a.world[3]), Vec3::from_slice(&b.world[3]))
        }
}

/// Attachments must make the same cut decision as their rendered owner.
pub(crate) fn continuous_model(
    a: &resonance_battle::ModelFrame,
    b: &resonance_battle::ModelFrame,
) -> bool {
    a.actor == b.actor
        && a.resource == b.resource
        && a.visible == b.visible
        && a.grounded_host == b.grounded_host
        && a.bones.len() == b.bones.len()
        && crate::battle::nearby(Vec3::from_slice(&a.world[3]), Vec3::from_slice(&b.world[3]))
}

#[test]
#[ignore = "requires Martel Temple 1 scenery at RESONANCE_TEST_ASSETS; CPU only"]
fn scenery_fades_follow_committed_cameras_even_when_draws_are_skipped() -> Result<()> {
    use resonance_battle::{BattleClock, CameraPose};
    use resonance_game::battle::stage;

    let library = crate::test_support::required_library()?;
    let key = battle_stage::document::Key::new("battle/arenas/martel-temple-1")?;
    let (files, stage) = stage::prepare_named(&library, &key, Diagnostics::new(true), || false)?;
    let mut models = Models::default();
    for (slot, animation) in stage::Model::load(&files, &stage)? {
        models.scenery.insert(
            slot,
            super::Scenery {
                animation,
                part: None,
            },
        );
    }
    // A one-degree turn puts the first attached pillar in front of the camera.
    let frame = |yaw| {
        let mut camera = CameraPose {
            eye: [0.; 3],
            focus: [0., 40., 0.],
            pitch: 12.,
            yaw,
            radius: 1000.,
        };
        camera.place_eye();
        BattleFrame {
            camera: Some(camera),
            ..default()
        }
    };
    let (far, near) = (frame(27.), frame(28.));
    let held = BattleFrame {
        clock: BattleClock::Held,
        ..near.clone()
    };
    let mut cache = Cache::default();
    for draw_every_visit in [false, true] {
        let mut current = SceneryFrame::opening(&stage, &models)?;
        cache.prepare_scenery(&stage, &models, &current, &far, Some(&near))?;
        assert_eq!(cache.scenery[&1].color(0.5)[3], 191);
        for (frame, expected) in [
            (&far, 255),
            (&near, 127),
            (&held, 127),
            (&near, 0),
            (&near, 0),
            (&far, 128),
        ] {
            current = current.next(&stage, &models, frame)?;
            if draw_every_visit || matches!(expected, 127 | 128) {
                cache.prepare_scenery(&stage, &models, &current, frame, None)?;
                assert_eq!(cache.scenery[&1].color(0.)[3], expected);
            }
        }
    }
    Ok(())
}
