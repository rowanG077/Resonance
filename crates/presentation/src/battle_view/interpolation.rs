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
    pose_tick: u64,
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
    pub fn sample(
        &mut self,
        view: &mut View,
        input: &Input<'_>,
        rendered: &BattleFrame,
    ) -> Result<()> {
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
    fn prepare(&mut self, view: &mut View, input: &Input<'_>) -> Result<()> {
        let source = input.source;
        let elapsed = view.scenery_clock.pose - self.pose_tick;
        self.pose_tick = view.scenery_clock.pose;
        let mut next_clock = view.scenery_clock.clone();
        if let Some(next) = input.next {
            next_clock.advance(next);
        }
        let next = input.next.unwrap_or(source);
        self.next_uv_tick = next_clock.uv;
        self.scenery.clear();
        self.attachments.clear();
        self.sparkles.clear();
        // Attached layers follow the first layer, which is always prepared first.
        for (slot, _) in &view.scenery {
            let model = &view.scenery_models[slot];
            let from = model.pose(self.pose_tick)?;
            let to = (next_clock.pose != self.pose_tick)
                .then(|| model.pose(next_clock.pose))
                .transpose()?;
            let matrices = Matrices::new(&from, to.as_ref().unwrap_or(&from));
            let layer = &view.stage.layers[usize::from(*slot)];
            let phase = if layer.foreground {
                Layer::Foreground
            } else {
                Layer::Scene(0)
            };
            let mut scenery = Scenery {
                bones: matrices,
                pose: from.global,
                phase,
                from: view.stage_color(),
                to: next_clock.tint.color(),
            };
            if let Some(minimum) = layer.minimum_alpha {
                let alpha = view.scenery_alpha.entry(*slot).or_insert(u8::MAX);
                let point = |future: bool| {
                    let world = stage_world(&view.stage, if future { next } else { source });
                    let world = layer_world(world, layer, |bone| {
                        self.scenery[&0].bones.endpoint(bone, future)
                    });
                    let root = if scenery.pose.is_empty() {
                        Vec3::ZERO
                    } else {
                        Vec3::from_slice(&scenery.bones.endpoint(0, future)[3])
                    };
                    world.transform_point3(root)
                };
                // Interpolate the fade while keeping the committed camera's draw pass.
                let near = camera_side(source, point(false))?;
                *alpha = fade_alpha(*alpha, minimum, view.stage.fade_step, elapsed, near);
                let future = fade_alpha(
                    *alpha,
                    minimum,
                    view.stage.fade_step,
                    next_clock.pose - self.pose_tick,
                    camera_side(next, point(true))?,
                );
                if near {
                    scenery.phase = Layer::CameraSideScenery;
                }
                for (color, opacity) in [(&mut scenery.from, *alpha), (&mut scenery.to, future)] {
                    color[3] = (u16::from(color[3]) * u16::from(opacity) / 255) as u8;
                }
            }
            self.scenery.insert(*slot, scenery);
        }
        let mut independent = 0;
        for state in &mut view.accessories {
            let from = state.sample(source)?;
            let prediction = input
                .next
                .map(|next| state.predict(source, next))
                .transpose()?;
            if state.source.sparkle_texture().is_some() {
                let current = state.sparkles();
                let future = prediction
                    .as_ref()
                    .map_or(current, |(state, _)| state.sparkles());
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
                    Key::Accessory(
                        state.source.owner,
                        frame.pass,
                        matches!(
                            state.source.style,
                            resonance_game::battle::encounter::AccessoryStyle::Ordinary
                        ),
                    )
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
fn camera_side(frame: &BattleFrame, point: Vec3) -> Result<bool> {
    let camera = frame.camera.context("battle scenery has no camera")?;
    Ok(scenery_in_foreground(
        Vec2::new(camera.eye[0], camera.eye[2]),
        Vec2::new(camera.focus[0], camera.focus[2]),
        Vec2::new(point.x, point.z),
    ))
}
fn fade_alpha(alpha: u8, minimum: u8, step: u8, elapsed: u64, near: bool) -> u8 {
    let target = if near { minimum } else { u8::MAX };
    let step = (u64::from(step) * elapsed).min(255) as u8;
    if alpha > target {
        alpha.saturating_sub(step).max(target)
    } else {
        alpha.saturating_add(step).min(target)
    }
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
