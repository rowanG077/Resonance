use super::{AnimatedPose, Clock, ModelFrame, ModelMaterial, Playback, secondary};
use crate::ActorId;
use crate::ResourceId;
use anyhow::{Context, Result, ensure};
use resonance_content::{
    animation::{Matrix, Motion, Skeleton, multiply},
    secondary_motion::{Chain, Simulation},
};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Debug, Clone, Copy)]
pub enum WeaponPlayback {
    Rigid,
    /// An independent authored loop, unaffected by the owner's action changes.
    Local(Playback),
    Owner {
        offset: u16,
        fallback: u16,
        initial: Playback,
    },
    /// A body component follows action changes with an exact clip offset.
    Body {
        offset: u16,
        initial: Playback,
    },
}

impl WeaponPlayback {
    fn mapped(self) -> bool {
        matches!(self, Self::Owner { .. } | Self::Body { .. })
    }

    fn initial(self) -> Option<Playback> {
        match self {
            Self::Rigid => None,
            Self::Local(play)
            | Self::Owner { initial: play, .. }
            | Self::Body { initial: play, .. } => Some(play),
        }
    }
}

#[derive(Debug, Clone)]
pub struct WeaponLayerDefinition {
    pub resource: ResourceId,
    pub skeleton: Skeleton,
    pub motions: BTreeMap<u16, Arc<Motion>>,
    pub playback: WeaponPlayback,
    pub secondary_motion: Vec<Chain>,
    pub texture_animation: Option<WeaponTextureAnimation>,
}

#[derive(Debug, Clone)]
pub enum WeaponTextureAnimation {
    /// An independent offset, measured in thousandths of one UV repeat.
    Scroll {
        texture: usize,
        initial: [i16; 2],
        step: [i16; 2],
    },
    Atlas {
        texture: usize,
        rows: u8,
        ticks_per_frame: u16,
        order: Vec<u8>,
    },
}

const UV_REPEAT: i16 = 1000;

pub use resonance_content::battle_action::WeaponSlot;

#[derive(Debug, Clone)]
pub struct WeaponDefinition {
    /// Extra body artwork has no weapon slot.
    pub slot: Option<WeaponSlot>,
    pub initially_visible: bool,
    pub attachment: Option<u16>,
    pub effect_interval: Option<u16>,
    pub(crate) layers: Vec<WeaponLayerDefinition>,
    /// Rope segments use the primary layer's bones.
    pub(crate) links: Vec<[u16; 2]>,
}

impl WeaponDefinition {
    /// Admit layer relationships once, after the loader validates skeletons and motions.
    /// Attachment bones and slots are checked when binding to a body.
    pub fn new(
        slot: WeaponSlot,
        attachment: u16,
        layers: Vec<WeaponLayerDefinition>,
        links: Vec<[u16; 2]>,
    ) -> Result<Self> {
        Self::build(Some(slot), Some(attachment), layers, links)
    }

    fn build(
        slot: Option<WeaponSlot>,
        attachment: Option<u16>,
        layers: Vec<WeaponLayerDefinition>,
        links: Vec<[u16; 2]>,
    ) -> Result<Self> {
        let definition = Self {
            slot,
            initially_visible: true,
            attachment,
            effect_interval: None,
            layers,
            links,
        };
        definition.validate()?;
        Ok(definition)
    }

    pub fn primary_resource(&self) -> ResourceId {
        self.layers[0].resource
    }

    pub fn bone_count(&self) -> usize {
        self.layers[0].skeleton.bones.len()
    }

    pub fn has_carried_motion(&self, clip: u16) -> bool {
        let layer = &self.layers[0];
        !layer.playback.mapped() && layer.motions.contains_key(&clip)
    }

    pub(crate) fn is_body(&self) -> bool {
        self.layers
            .first()
            .is_some_and(|layer| matches!(layer.playback, WeaponPlayback::Body { .. }))
    }

    #[cfg(feature = "test-support")]
    pub fn body_layers(&self) -> Option<&[WeaponLayerDefinition]> {
        self.is_body().then_some(&self.layers)
    }

    /// Extra body artwork has no equipment slot and may share the actor root.
    pub fn body(attachment: Option<u16>, layers: Vec<WeaponLayerDefinition>) -> Result<Self> {
        ensure!(
            layers
                .iter()
                .all(|layer| matches!(layer.playback, WeaponPlayback::Body { .. })),
            "body component requires mapped playback"
        );
        Self::build(None, attachment, layers, Vec::new())
    }

    fn validate(&self) -> Result<()> {
        let primary = self.layers.first().context("weapon has no visual layers")?;
        ensure!(
            self.links
                .iter()
                .flatten()
                .all(|&bone| usize::from(bone) < primary.skeleton.bones.len()),
            "invalid weapon rope binding"
        );
        let mut resources = std::collections::BTreeSet::new();
        for layer in &self.layers {
            ensure!(
                resources.insert(layer.resource),
                "duplicate weapon layer resource"
            );
            for chain in &layer.secondary_motion {
                chain.validate(layer.skeleton.bones.len())?;
            }
            match &layer.texture_animation {
                Some(WeaponTextureAnimation::Scroll { initial, step, .. }) => ensure!(
                    initial
                        .iter()
                        .all(|&value| value > -UV_REPEAT && value < UV_REPEAT)
                        && step
                            .iter()
                            .all(|&value| (-UV_REPEAT..=UV_REPEAT).contains(&value)),
                    "invalid weapon texture scroll"
                ),
                Some(WeaponTextureAnimation::Atlas {
                    rows,
                    ticks_per_frame,
                    order,
                    ..
                }) => ensure!(
                    *rows > 0
                        && *ticks_per_frame > 0
                        && !order.is_empty()
                        && order.iter().all(|row| row < rows),
                    "invalid weapon texture atlas"
                ),
                None => {}
            }
            if let WeaponPlayback::Owner { fallback, .. } = layer.playback {
                ensure!(
                    layer.motions.contains_key(&fallback),
                    "missing fallback weapon motion"
                );
            }
            if let Some(initial) = layer.playback.initial() {
                let motion = layer
                    .motions
                    .get(&initial.clip)
                    .context("missing initial weapon motion")?;
                Clock::new(initial, motion.duration_frames, 0)?;
            }
        }
        Ok(())
    }
}

/// A carried model follows the rendered owner; a detached model has no attachment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeaponAttachment {
    Root,
    Bone(u16),
}
impl WeaponAttachment {
    pub fn world(self, owner: &ModelFrame) -> Matrix {
        match self {
            Self::Root => owner.world,
            Self::Bone(bone) => multiply(owner.world, owner.bones[usize::from(bone)]),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponTextureFrame {
    pub texture: usize,
    pub offset: [f32; 2],
    /// Unwrapped milli-UV position for scrolling layers. Atlas frames have no travel.
    pub scroll_position: Option<[i64; 2]>,
}

impl WeaponTextureAnimation {
    fn sample(&self, age: u64) -> WeaponTextureFrame {
        let (texture, offset, scroll_position) = match *self {
            Self::Scroll {
                texture,
                initial,
                step,
            } => {
                // Keep texture scrolling while the weapon pose is held.
                let position = std::array::from_fn(|i| {
                    i64::from(initial[i]) + age as i64 * i64::from(step[i])
                });
                let offset = position
                    .map(|value| (value % i64::from(UV_REPEAT)) as f32 / f32::from(UV_REPEAT));
                (texture, offset, Some(position))
            }
            Self::Atlas {
                texture,
                rows,
                ticks_per_frame,
                ref order,
            } => {
                let frame = age / u64::from(ticks_per_frame);
                let row = order[(frame % order.len() as u64) as usize];
                (texture, [0., f32::from(row) / f32::from(rows)], None)
            }
        };
        WeaponTextureFrame {
            texture,
            offset,
            scroll_position,
        }
    }
}

state_record! {
    #[derive(Debug, Clone, PartialEq)]
    pub struct WeaponFrame {
        // Placement, palette and visibility come from the first ordinary step.
        fn pending(owner: ActorId, definition: &WeaponDefinition, index: usize) -> Self {}

        /// A normal-attack visibility change can reach the mesh on a different update than its effects.
        pub normal_draw_override: Option<bool>,
        pub owner: ActorId = owner,
        pub slot: Option<WeaponSlot> = definition.slot,
        pub attachment: Option<WeaponAttachment>,
        pub visible: bool,
        pub tint: [u8; 4],
        pub material: ModelMaterial,
        pub resource: ResourceId = definition.layers[index].resource,
        pub clip: Option<u16>,
        pub frame: f32,
        pub world: Matrix,
        pub bones: Arc<resonance_content::animation::pose::Palette>,
        pub links: Vec<[u16; 2]> = if index == 0 { definition.links.clone() } else { Vec::new() },
        pub texture: Option<WeaponTextureFrame>,
    }
}

impl WeaponFrame {
    /// Whether to submit the equipped mesh for this update.
    pub fn draw_visible(&self) -> bool {
        self.normal_draw_override.unwrap_or(self.visible)
    }
}

#[derive(Debug, Clone)]
struct Layer {
    animation: Option<(u16, AnimatedPose)>,
    action_pose: bool,
    secondary: Vec<Simulation>,
    shown: WeaponFrame,
}

state_record! {
    #[derive(Debug, Clone)]
    pub(crate) struct Weapon {
        fn bound(definition: Arc<WeaponDefinition>, owner: &ModelFrame) -> Result<Self> {
            ensure!(
                definition
                    .attachment
                    .is_none_or(|bone| usize::from(bone) < owner.bones.len()),
                "invalid weapon attachment bone"
            );
            let mut layers = Vec::new();
            for (index, layer) in definition.layers.iter().enumerate() {
                let animation = if let Some(initial) = layer.playback.initial() {
                    let mut pose = layer.pose(initial)?;
                    pose.linked_body = matches!(layer.playback, WeaponPlayback::Body { .. });
                    Some((initial.clip, pose))
                } else {
                    None
                };
                layers.push(Layer {
                    action_pose: false,
                    secondary: vec![Simulation::default(); layer.secondary_motion.len()],
                    shown: WeaponFrame::pending(owner.actor, &definition, index),
                    animation,
                });
            }
            let visible = definition.initially_visible;
        }

        pub(super) definition: Arc<WeaponDefinition> = definition,
        layers: Vec<Layer> = layers,
        detached: Option<Matrix>,
        pub(super) dropped: bool,
        /// Whether this slot was hidden by the normal attack at the start of the draw update.
        pub(super) normal_draw_hidden: bool,
        texture_age: u64,
        pub visible: bool = visible,
        /// Unequipped action weapons retain their last geometry until enabled again.
        pub enabled: bool = true,
    }
}

pub(super) struct PreparedPlay(Vec<Option<(u16, Clock)>>);

#[derive(Clone, Copy)]
pub(super) enum Tracks {
    /// Publish the full body. Equipment runs on its separate presentation clocks.
    Present(bool),
    /// Contacts use the current body and enabled linked layers.
    Geometry(bool),
    /// Capture the previous body and all owner-linked weapons for a replacement.
    Outgoing,
    /// The caster and all its layers advance during a spell transition.
    Release,
    /// The first cinematic sample holds the body but advances its linked layers.
    Cinematic,
}

/// Scene time drives body layers directly and mapped weapons proportionally.
#[derive(Clone, Copy)]
pub(super) enum PoseStep {
    Clock(bool),
    Scene {
        sample: super::ModelSample,
        duration: f32,
    },
}

impl PoseStep {
    fn apply(
        self,
        animation: &mut AnimatedPose,
        skeleton: &Skeleton,
        motion: &Motion,
    ) -> Result<()> {
        match self {
            Self::Clock(advance) => animation.visit(skeleton, motion, None, advance).map(|_| ()),
            Self::Scene { sample, .. } => sample.apply(animation, skeleton, motion, None),
        }
    }
}

#[cfg(test)]
#[path = "item_preflight_tests.rs"]
mod item_preflight_tests;

impl WeaponLayerDefinition {
    fn pose(&self, play: Playback) -> Result<AnimatedPose> {
        AnimatedPose::new(
            &self.skeleton,
            &self.motions[&play.clip],
            play,
            &self.secondary_motion,
        )
    }

    fn mapped_clock(
        &self,
        body: Playback,
        duration: f32,
        blend: u8,
    ) -> Result<Option<(u16, Clock)>> {
        let (clip, frame, end) = match self.playback {
            WeaponPlayback::Body { offset, .. } => {
                let clip = body
                    .clip
                    .checked_add(offset)
                    .context("body component clip overflow")?;
                let motion = self
                    .motions
                    .get(&clip)
                    .context("missing body component action motion")?;
                (clip, body.frame, motion.duration_frames)
            }
            WeaponPlayback::Owner {
                offset, fallback, ..
            } => {
                // Optional string clips with no playable interval use the authored fallback.
                let mapped = body.clip.checked_add(offset).filter(|clip| {
                    self.motions
                        .get(clip)
                        .is_some_and(|motion| Playback::valid_duration(motion.duration_frames))
                });
                let clip = mapped.unwrap_or(fallback);
                let end = self.motions[&clip].duration_frames;
                // The owner validated this playback before staging its attachments.
                let frame = if mapped.is_some() {
                    body.frame / duration * end
                } else {
                    0.
                };
                (clip, frame, end)
            }
            _ => return Ok(None),
        };
        let mut clock = Clock::new(
            Playback {
                clip,
                frame,
                ..body
            },
            end,
            blend,
        )?;
        if matches!(self.playback, WeaponPlayback::Owner { .. }) {
            clock.loop_start = 0.;
        }
        Ok(Some((clip, clock)))
    }
}

impl Weapon {
    pub(super) fn play_carried_pose(&mut self, clip: u16, rate: f32, repeat: bool) -> Result<()> {
        let definition = &self.definition.layers[0];
        ensure!(
            !definition.playback.mapped(),
            "carried pose requires an independent track"
        );
        let motion = definition
            .motions
            .get(&clip)
            .context("unprepared carried motion")?;
        let playback = Playback {
            clip,
            frame: 0.,
            rate,
            repeat,
        };
        if let Some((current, animation)) = &mut self.layers[0].animation {
            animation.start(Clock::new(playback, motion.duration_frames, 0)?);
            *current = clip;
        } else {
            let mut animation = definition.pose(playback)?;
            animation.pending_sample = true;
            self.layers[0].animation = Some((clip, animation));
        }
        self.layers[0].action_pose = true;
        Ok(())
    }

    #[cfg(feature = "test-support")]
    pub(super) fn restore_fixture_clock(
        &mut self,
        clip: u16,
        pose: super::Pose,
        elapsed_updates: u32,
    ) -> Result<()> {
        ensure!(
            self.definition.is_body(),
            "fixture clock requires a body component"
        );
        for (layer, definition) in self.layers.iter_mut().zip(&self.definition.layers) {
            let motion = definition
                .motions
                .get(&clip)
                .context("unprepared secondary ready clip")?;
            let mut clock = Clock::new(Playback::from_pose(clip, pose), motion.duration_frames, 0)?;
            ensure!(
                pose.loop_start.is_finite() && (0.0..=clock.end).contains(&pose.loop_start),
                "invalid secondary ready loop origin"
            );
            clock.loop_start = pose.loop_start;
            for _ in 0..elapsed_updates {
                clock.step();
            }
            let (current, animation) = layer
                .animation
                .as_mut()
                .context("missing secondary track")?;
            *current = clip;
            animation.start(clock);
            animation.sample(&definition.skeleton, motion, 1., false, None)?;
            animation.pending_sample = true;
        }
        Ok(())
    }

    pub(super) fn set_animation_rate(&mut self, rate: f32) -> Result<()> {
        ensure!(
            rate.is_finite() && rate > 0.,
            "invalid carried animation rate"
        );
        ensure!(
            matches!(self.definition.layers[0].playback, WeaponPlayback::Local(_)),
            "carried animation requires an independent track"
        );
        let (_, animation) = self.layers[0]
            .animation
            .as_mut()
            .context("unprepared carried animation")?;
        animation.clock.rate = rate;
        Ok(())
    }

    pub(super) fn slot(&self) -> Option<WeaponSlot> {
        self.definition.slot
    }
    pub(super) fn frames(&self) -> impl Iterator<Item = &WeaponFrame> {
        self.layers.iter().map(|layer| &layer.shown)
    }
    pub(super) fn frames_mut(&mut self) -> impl Iterator<Item = &mut WeaponFrame> {
        self.layers.iter_mut().map(|layer| &mut layer.shown)
    }

    pub(super) fn body_poses(&mut self) -> impl Iterator<Item = &mut AnimatedPose> {
        self.layers
            .iter_mut()
            .filter_map(|layer| layer.animation.as_mut().map(|(_, pose)| pose))
            .filter(|pose| pose.linked_body)
    }

    /// Restore saved visibility and texture time without rewinding mapped animation.
    pub(super) fn retain_mapped_poses(&mut self, live: &mut Self) {
        for ((saved, current), definition) in self
            .layers
            .iter_mut()
            .zip(&mut live.layers)
            .zip(&self.definition.layers)
        {
            if definition.playback.mapped() {
                std::mem::swap(&mut saved.animation, &mut current.animation);
                std::mem::swap(&mut saved.secondary, &mut current.secondary);
                saved.shown.clip = current.shown.clip;
                saved.shown.frame = current.shown.frame;
                saved.shown.bones = Arc::clone(&current.shown.bones);
            }
        }
    }

    /// Sample skeletal animation without updating texture or secondary-motion clocks.
    pub(super) fn visit_tracks(&mut self, tracks: Tracks) -> Result<()> {
        for (layer, definition) in self.layers.iter_mut().zip(&self.definition.layers) {
            let Some((clip, animation)) = &mut layer.animation else {
                continue;
            };
            let advance = match tracks {
                Tracks::Geometry(advance) if self.enabled && animation.linked_body => advance,
                Tracks::Outgoing if self.enabled && definition.playback.mapped() => true,
                Tracks::Cinematic if animation.linked_body => true,
                Tracks::Release => true,
                _ => continue,
            };
            animation.visit(
                &definition.skeleton,
                &definition.motions[clip],
                None,
                advance,
            )?;
        }
        Ok(())
    }

    pub fn new(definition: Arc<WeaponDefinition>, owner: &ModelFrame) -> Result<Self> {
        let mut weapon = Self::bound(definition, owner)?;
        weapon.step(owner, false)?;
        Ok(weapon)
    }

    pub(super) fn rebind(
        definition: Arc<WeaponDefinition>,
        owner: &ModelFrame,
        previous: Option<&Self>,
        body: Playback,
        duration: f32,
    ) -> Result<Self> {
        if let Some(previous) = previous
            && Arc::ptr_eq(&definition, &previous.definition)
        {
            let mut next = previous.clone();
            next.step(owner, false)?;
            return Ok(next);
        }
        let mut next = Self::new(definition, owner)?;
        next.apply_play(next.prepare_play(body, duration, 0)?, false);
        for (layer, definition) in next.layers.iter_mut().zip(&next.definition.layers) {
            if let Some((clip, animation)) = &mut layer.animation {
                animation.sample(
                    &definition.skeleton,
                    &definition.motions[clip],
                    1.,
                    false,
                    None,
                )?;
            }
        }
        if let Some(previous) = previous {
            next.detached = previous.detached;
            next.dropped = previous.dropped;
        }
        next.step(owner, false)?;
        if let Some(previous) = previous {
            next.visible = previous.visible;
            next.normal_draw_hidden = previous.normal_draw_hidden;
            next.enabled = previous.enabled;
            for frame in next.frames_mut() {
                frame.visible &= previous.visible && previous.enabled;
            }
        }
        Ok(next)
    }

    #[cfg(test)]
    pub fn play(&mut self, body: Playback, duration: f32, blend: u8) -> Result<()> {
        let prepared = self.prepare_play(body, duration, blend)?;
        self.apply_play(prepared, false);
        Ok(())
    }

    pub(super) fn prepare_play(
        &self,
        body: Playback,
        duration: f32,
        blend: u8,
    ) -> Result<PreparedPlay> {
        self.definition
            .layers
            .iter()
            .map(|layer| layer.mapped_clock(body, duration, blend))
            .collect::<Result<Vec<_>>>()
            .map(PreparedPlay)
    }

    pub(super) fn apply_play(&mut self, prepared: PreparedPlay, from_current: bool) {
        for (layer, prepared) in self.layers.iter_mut().zip(prepared.0) {
            if let (Some((current, animation)), Some((clip, clock))) =
                (&mut layer.animation, prepared)
            {
                animation.start_blend(clock, from_current);
                *current = clip;
            }
        }
    }

    pub fn step(&mut self, owner: &ModelFrame, advance: bool) -> Result<()> {
        self.step_with_clocks(owner, advance, advance, PoseStep::Clock(advance), [0.; 3])
    }

    pub(super) fn step_with_clocks(
        &mut self,
        owner: &ModelFrame,
        advance: bool,
        carried_advance: bool,
        body_step: PoseStep,
        draw_offset: [f32; 3],
    ) -> Result<()> {
        if !self.enabled {
            for layer in &mut self.layers {
                layer.shown.visible = false;
            }
            return Ok(());
        }
        self.texture_age += u64::from(advance);
        let world = self.world_at(owner, owner.world);
        let mut secondary_world = world;
        let attachment = self.detached.is_none().then(|| {
            for (coordinate, delta) in secondary_world[3].iter_mut().zip(draw_offset) {
                *coordinate += delta;
            }
            self.definition
                .attachment
                .map_or(WeaponAttachment::Root, WeaponAttachment::Bone)
        });
        for (layer, definition) in self.layers.iter_mut().zip(&self.definition.layers) {
            layer.shown.texture = definition
                .texture_animation
                .as_ref()
                .map(|animation| animation.sample(self.texture_age));
            let animation = if let Some((clip, animation)) = &mut layer.animation {
                let motion = &definition.motions[clip];
                let step = match (definition.playback, body_step) {
                    (WeaponPlayback::Body { .. }, _) => body_step,
                    (
                        WeaponPlayback::Owner { offset, .. },
                        PoseStep::Scene {
                            mut sample,
                            duration,
                        },
                    ) => {
                        if sample.clip.checked_add(offset) == Some(*clip) {
                            sample.frame = sample.frame / duration * motion.duration_frames;
                            PoseStep::Scene { sample, duration }
                        } else {
                            // A fallback keeps its own phase but follows scene controls.
                            animation.clock.stopped = false;
                            animation.clock.rate = sample.rate;
                            animation.clock.repeat = sample.repeat;
                            PoseStep::Clock(advance)
                        }
                    }
                    _ if layer.action_pose => PoseStep::Clock(carried_advance),
                    _ => PoseStep::Clock(advance),
                };
                step.apply(animation, &definition.skeleton, motion)?;
                layer.shown.clip = Some(*clip);
                layer.shown.frame = animation.clock.frame;
                Some(&*animation)
            } else {
                None
            };
            let mut bones = AnimatedPose::palette(&definition.skeleton, animation)?;
            if !layer.secondary.is_empty() {
                secondary::apply(
                    &definition.secondary_motion,
                    &mut layer.secondary,
                    &mut bones,
                    secondary::Placement {
                        world: secondary_world,
                        // Equipped joint directions are measured in world coordinates.
                        rotation: secondary::Rotation::Equipment,
                        acceleration: glam::Vec3::ZERO,
                    },
                    advance,
                    None,
                )?;
            }
            layer.shown.bones = Arc::new(bones);
            layer.shown.world = world;
            layer.shown.attachment = attachment;
            layer.shown.visible = owner.visible && self.visible;
            layer.shown.tint = owner.tint;
            layer.shown.material = owner.material;
        }
        Ok(())
    }

    pub(super) fn world_at(&self, owner: &ModelFrame, placement: Matrix) -> Matrix {
        self.detached.unwrap_or_else(|| {
            self.definition.attachment.map_or(placement, |bone| {
                multiply(placement, owner.bones[usize::from(bone)])
            })
        })
    }
    pub fn detach(&mut self, world: Option<Matrix>) {
        self.detached = world;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::{linear_track, playback, translated, weapon_layer};
    use resonance_content::animation::Transform;

    fn owner() -> ModelFrame {
        ModelFrame {
            tint: [128; 4],
            frame: 9.,
            ..ModelFrame::fixture(
                ActorId(2),
                ResourceId(7),
                [100., 200., 300.],
                [10., 20., 30.],
            )
        }
    }

    fn definition() -> WeaponDefinition {
        let mut model = crate::tests::model_definition(70, [(60, 6.), (90, 20.)]);
        model.skeleton.bones[0].name = "weapon".into();
        model.skeleton.bones[0].bind.translation = [1., 2., 3.];
        let playback = WeaponPlayback::Owner {
            offset: 60,
            fallback: 60,
            initial: Playback {
                rate: 1.,
                ..model.initial
            },
        };
        let mut layer = weapon_layer(&model, 0, playback);
        layer.resource = model.resource;
        WeaponDefinition::new(WeaponSlot(0), 0, vec![layer], vec![]).unwrap()
    }

    fn textured(animations: [WeaponTextureAnimation; 3]) -> Result<Arc<WeaponDefinition>> {
        let mut weapon = definition();
        let base = weapon.layers.remove(0);
        for (index, animation) in animations.into_iter().enumerate() {
            weapon.layers.push(WeaponLayerDefinition {
                resource: ResourceId(base.resource.0 + index as u32),
                texture_animation: Some(animation),
                ..base.clone()
            });
        }
        weapon.validate()?;
        Ok(Arc::new(weapon))
    }

    #[test]
    fn static_owner_mapping_uses_the_linked_weapons_fallback() -> Result<()> {
        let mut layer = definition().layers.remove(0);
        Arc::make_mut(layer.motions.get_mut(&90).unwrap()).duration_frames = 0.;
        let definition = WeaponDefinition::new(WeaponSlot(0), 0, vec![layer], vec![])?;
        let mut weapon = Weapon::new(Arc::new(definition), &owner())?;
        weapon.play(playback(30, 2., 1., true), 10., 0)?;
        weapon.step(&owner(), true)?;
        assert_eq!(weapon.frames().next().unwrap().clip, Some(60));
        Ok(())
    }

    #[test]
    fn private_body_clip_maps_weapon_time_on_play_reequip_and_scene_seek() -> Result<()> {
        let mut body =
            crate::tests::model_definition(10, [(0, 6.), (1, 10.), (30, 20.), (111, 10.)]);
        body.weapon_motion_slots.insert(111, 30);
        body.weapons.push(Arc::new(definition()));
        let actor = crate::tests::actor(crate::Side::Party);
        let mut model = crate::model::Model::new(Arc::new(body), ActorId(0), &actor)?;
        model.play(
            crate::MotionBinding {
                model: ResourceId(10),
                clip: 111,
            },
            2.,
            0.5,
            false,
            0,
        )?;
        assert_eq!(model.bound_clip, 111);
        let verify = |weapon: &Weapon| {
            let (clip, animation) = weapon.layers[0].animation.as_ref().unwrap();
            assert_eq!((*clip, animation.clock.frame), (90, 4.));
        };
        verify(&model.weapons[0]);
        verify(&model.prepare_weapons(&[Arc::new(definition())])?[0]);

        // The script seeks to frame 7 of 10. Its linked clip spans 20 frames.
        let mut scene = crate::model::ModelSampler(model);
        let sample = crate::ModelSample {
            clip: 111,
            frame: 7.,
            blend_weight: 1.,
            restart: false,
            rate: 0.,
            repeat: false,
            blend_ticks: 0,
        };
        let (_, shown) = scene.sample(&actor, sample, false, &|_, _, local| local)?;
        assert_eq!((shown[0].clip, shown[0].frame), (Some(90), 14.));

        // Slot 61 is absent. The six-frame fallback should pause and wrap
        // on its own timeline when the script changes the playback flags.
        for (restart, rate, repeat, expected) in [
            (true, 0., false, 0.),
            (false, 4., false, 4.),
            (false, 0., false, 4.),
            (false, 4., false, 6.),
            (false, 4., true, 4.),
        ] {
            let next = crate::ModelSample {
                clip: 1,
                restart,
                rate,
                repeat,
                ..sample
            };
            let (_, shown) = scene.sample(&actor, next, true, &|_, _, local| local)?;
            assert_eq!((shown[0].clip, shown[0].frame), (Some(60), expected));
        }
        Ok(())
    }

    #[test]
    fn initially_hidden_attachment_stays_hidden_until_explicitly_shown() -> Result<()> {
        let owner = owner();
        let visible = Weapon::new(Arc::new(definition()), &owner)?;
        assert!(visible.frames().all(|frame| frame.visible));
        let mut definition = definition();
        definition.initially_visible = false;
        let mut hidden = Weapon::new(Arc::new(definition), &owner)?;
        assert!(hidden.frames().all(|frame| !frame.visible));
        hidden.step(&owner, true)?;
        assert!(hidden.frames().all(|frame| !frame.visible));
        hidden.visible = true;
        hidden.step(&owner, false)?;
        assert!(hidden.frames().all(|frame| frame.visible));
        Ok(())
    }

    #[test]
    fn texture_scroll_keeps_signed_remainders_and_holds_without_restarting_on_body_motion()
    -> Result<()> {
        let scroll = |texture, initial, step| WeaponTextureAnimation::Scroll {
            texture,
            initial,
            step,
        };
        let definition = textured([
            scroll(1, [0, 5], [0, -7]),
            scroll(0, [0, 995], [0, 11]),
            scroll(0, [995, 0], [700, 0]),
        ])?;
        let owner = owner();
        let mut weapon = Weapon::new(definition.clone(), &owner)?;
        for _ in 0..11 {
            weapon.step(&owner, true)?;
        }
        let offsets = |weapon: &Weapon| {
            weapon
                .frames()
                .map(|frame| {
                    let texture = frame.texture.unwrap();
                    assert!(texture.scroll_position.is_some());
                    (texture.texture, texture.offset)
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            offsets(&weapon),
            vec![(1, [0., -0.072]), (0, [0., 0.116]), (0, [0.695, 0.])]
        );
        let held = offsets(&weapon);
        weapon.step(&owner, false)?;
        weapon.play(playback(30, 0., 1., false), 20., 0)?;
        weapon.step(&owner, false)?;
        assert_eq!(offsets(&weapon), held);
        let rebound = Weapon::rebind(
            definition,
            &owner,
            Some(&weapon),
            playback(0, 0., 1., true),
            6.,
        )?;
        assert_eq!(offsets(&rebound), held);
        Ok(())
    }

    #[test]
    fn texture_atlases_keep_row_durations_sequences_and_phase_across_holds() -> Result<()> {
        let atlas = |texture, rows, ticks_per_frame, order| WeaponTextureAnimation::Atlas {
            texture,
            rows,
            ticks_per_frame,
            order,
        };
        let definition = textured([
            atlas(0, 4, 9, vec![0, 1, 2, 3, 2, 1]),
            atlas(
                1,
                8,
                5,
                vec![0, 0, 0, 0, 4, 5, 6, 7, 7, 7, 6, 5, 0, 0, 0, 0],
            ),
            atlas(2, 32, 3, (0..32).collect()),
        ])?;
        let owner = owner();
        let mut weapon = Weapon::new(definition, &owner)?;
        // Boundary rows from the retained material traces, aligned to local age.
        let samples = [
            (0, [0, 0, 0]),
            (2, [0, 0, 0]),
            (3, [0, 0, 1]),
            (8, [0, 0, 2]),
            (9, [1, 0, 3]),
            (18, [2, 0, 6]),
            (20, [2, 4, 6]),
            (27, [3, 5, 9]),
            (35, [3, 7, 11]),
            (36, [2, 7, 12]),
            (49, [1, 7, 16]),
            (50, [1, 6, 16]),
            (54, [0, 6, 18]),
            (55, [0, 5, 18]),
            (60, [0, 0, 20]),
            (93, [2, 0, 31]),
            (96, [2, 0, 0]),
            (100, [1, 4, 1]),
        ];
        let mut age = 0;
        for (tick, rows) in samples {
            while age < tick {
                weapon.step(&owner, true)?;
                age += 1;
            }
            weapon.step(&owner, false)?;
            for (texture, ((frame, row), total)) in
                weapon.frames().zip(rows).zip([4., 8., 32.]).enumerate()
            {
                assert_eq!(
                    frame.texture.as_ref().map(|t| (t.texture, t.offset)),
                    Some((texture, [0., row as f32 / total])),
                    "age {age}"
                );
                assert!(frame.texture.unwrap().scroll_position.is_none());
            }
        }
        Ok(())
    }

    #[test]
    fn local_weapon_layers_loop_independently_and_hold_with_the_owner() -> Result<()> {
        let mut definition = definition();
        let primary = &mut definition.layers[0];
        primary.playback = WeaponPlayback::Local(playback(0, 0., 1., true));
        primary.motions = [(
            0,
            Arc::new(Motion {
                duration_frames: 4.,
                tracks: vec![linear_track(0, 4., [[1., 2., 3.], [9., 2., 3.]])],
            }),
        )]
        .into();
        let mut decoration = primary.clone();
        decoration.resource.0 += 1;
        decoration.playback = WeaponPlayback::Local(playback(0, 0., 0.5, true));
        definition.layers.push(decoration);
        let owner = owner();
        let mut weapon = Weapon::new(Arc::new(definition), &owner)?;
        let initial: Vec<_> = weapon.frames().cloned().collect();
        weapon.step(&owner, true)?;
        let moving: Vec<_> = weapon.frames().cloned().collect();
        assert!(moving.iter().zip(&initial).all(|(a, b)| a.bones != b.bones));
        assert_ne!(moving[0].bones, moving[1].bones);
        weapon.play(playback(30, 7., 0., false), 10., 0)?;
        weapon.step(&owner, false)?;
        assert_eq!(weapon.frames().cloned().collect::<Vec<_>>(), moving);
        let mut looped = [false; 2];
        let mut previous = [moving[0].frame, moving[1].frame];
        for _ in 0..16 {
            weapon.step(&owner, true)?;
            for (index, frame) in weapon.frames().enumerate() {
                looped[index] |= frame.frame < previous[index];
                previous[index] = frame.frame;
                assert!((0. ..=4.).contains(&frame.frame));
            }
        }
        assert_eq!(looped, [true; 2]);
        let detached = translated([-20., 5., 40.]);
        weapon.detach(Some(detached));
        weapon.step(&owner, false)?;
        assert!(weapon.frames().all(|frame| frame.world == detached));
        weapon.enabled = false;
        let hidden: Vec<_> = weapon.frames().cloned().collect();
        let mut moved_owner = owner.clone();
        moved_owner.world[3][0] += 100.;
        weapon.detach(None);
        weapon.step(&moved_owner, true)?;
        assert!(weapon.frames().all(|frame| !frame.visible));
        for (frame, previous) in weapon.frames().zip(&hidden) {
            assert_eq!(frame.world, previous.world);
            assert_eq!(frame.bones, previous.bones);
            assert_eq!(frame.frame, previous.frame);
        }
        weapon.enabled = true;
        weapon.step(&moved_owner, true)?;
        assert!(weapon.frames().all(|frame| frame.visible));
        assert_ne!(weapon.frames().next().unwrap().world, hidden[0].world);
        Ok(())
    }

    #[test]
    fn model_components_validate_clips_and_keep_their_anchor() -> Result<()> {
        let mut missing = definition();
        missing.layers[0].motions.remove(&60);
        assert!(missing.validate().is_err());
        let mut rigid = definition();
        rigid.layers[0].playback = WeaponPlayback::Rigid;
        let mut owner = owner();
        let mut weapon = Weapon::new(Arc::new(rigid), &owner)?;
        owner.bones = Arc::new(resonance_content::animation::pose::Palette::independent(
            vec![translated([-10., 0., 0.])],
        ));
        weapon.step(&owner, false)?;
        assert_eq!(weapon.layers[0].shown.clip, None);
        assert_eq!(
            weapon.layers[0].shown.world,
            weapon.world_at(&owner, owner.world)
        );
        let mut layers = definition().layers;
        layers[0].playback = WeaponPlayback::Body {
            offset: 60,
            initial: playback(60, 1.5, 0.5, true),
        };
        let mut component = Weapon::new(Arc::new(WeaponDefinition::body(None, layers)?), &owner)?;
        let action = playback(30, 3.25, 0.5, false);
        component.play(action, 10., 0)?;
        component.step(&owner, false)?;
        assert_eq!(component.layers[0].shown.clip, Some(90));
        assert_eq!(component.layers[0].shown.frame, 3.25);
        assert_eq!(component.layers[0].shown.world, owner.world);
        let held = component.layers[0].shown.clone();
        assert!(
            component
                .play(Playback { clip: 31, ..action }, 10., 0)
                .is_err()
        );
        component.step(&owner, false)?;
        assert_eq!(component.layers[0].shown, held);
        component.step(&owner, true)?;
        assert_eq!(component.layers[0].shown.frame, 3.75);
        Ok(())
    }

    #[test]
    fn detached_weapon_uses_flight_placement_and_returns_to_its_owner() -> Result<()> {
        let mut owner = owner();
        let mut weapon = Weapon::new(Arc::new(definition()), &owner)?;
        let carried = weapon.layers[0].shown.clone();
        assert_eq!(carried.attachment, Some(WeaponAttachment::Bone(0)));
        let flight = translated([-40., 5.1, 80.]);
        weapon.detach(Some(flight));
        assert_eq!(weapon.layers[0].shown, carried);

        // A held animation still draws the preceding flight callback's world.
        weapon.step(&owner, false)?;
        assert_eq!(weapon.layers[0].shown.attachment, None);
        assert_eq!(weapon.layers[0].shown.world, flight);
        assert_eq!(weapon.layers[0].shown.frame, carried.frame);
        assert_eq!(weapon.layers[0].shown.bones, carried.bones);

        let placement = owner.world;
        owner.world[3][0] += 20.;
        assert_eq!(weapon.world_at(&owner, placement), flight);
        weapon.detach(None);
        assert_eq!(weapon.layers[0].shown.world, flight);
        assert_eq!(weapon.world_at(&owner, placement), carried.world);
        weapon.step(&owner, false)?;
        assert_eq!(
            weapon.layers[0].shown.world,
            weapon.world_at(&owner, owner.world)
        );
        Ok(())
    }

    #[test]
    fn rebinding_keeps_unchanged_animation_and_initializes_changed_definitions() -> Result<()> {
        let owner = owner();
        let mut definition = definition();
        let mut track = linear_track(0, 20., [[1., 2., 3.], [21., 2., 3.]]);
        let node = Arc::make_mut(&mut track.nodes[0]);
        node.scale = node.translation.clone();
        node.scale.as_mut().unwrap().values = vec![[2., 3., 4.]; 2];
        Arc::make_mut(definition.layers[0].motions.get_mut(&90).unwrap()).tracks = vec![track];
        let definition = Arc::new(definition);
        let mut previous = Weapon::new(Arc::clone(&definition), &owner)?;
        let body = playback(30, 2., 0.25, true);
        previous.play(body, 10., 0)?;
        previous.detach(Some(Transform::default().matrix()));
        previous.visible = false;
        previous.step(&owner, true)?;
        assert_eq!(previous.layers[0].shown.frame, 4.);
        let mut rebound =
            Weapon::rebind(Arc::clone(&definition), &owner, Some(&previous), body, 10.)?;
        assert_eq!(rebound.layers[0].shown, previous.layers[0].shown);
        previous.step(&owner, true)?;
        rebound.step(&owner, true)?;
        assert_eq!(rebound.layers[0].shown, previous.layers[0].shown);
        assert_eq!(rebound.layers[0].shown.frame, 4.25);

        // A changed owner-linked weapon follows the body's current action,
        // even though its entry recipe starts on idle clip 60.
        let mut rebound = Weapon::rebind(
            Arc::new((*definition).clone()),
            &owner,
            Some(&previous),
            Playback { frame: 4., ..body },
            10.,
        )?;
        assert_eq!(
            (rebound.layers[0].shown.clip, rebound.layers[0].shown.frame),
            (Some(90), 8.)
        );
        rebound.step(&owner, true)?;
        assert_eq!(rebound.layers[0].shown.frame, 8.25);

        let mut changed = (*definition).clone();
        let layer = &mut changed.layers[0];
        layer.playback = WeaponPlayback::Local(playback(90, 1., 0.5, true));
        let track = &mut Arc::make_mut(layer.motions.get_mut(&90).unwrap()).tracks[0];
        *track = linear_track(0, 20., [[31., 2., 3.], [71., 2., 3.]]);
        changed.validate()?;
        let mut rebound = Weapon::rebind(Arc::new(changed), &owner, Some(&previous), body, 10.)?;
        for (frame, x) in [(1., 33.), (1.5, 34.)] {
            let shown = &rebound.layers[0].shown;
            assert_eq!((shown.clip, shown.frame), (Some(90), frame));
            assert_eq!(shown.world, previous.layers[0].shown.world);
            assert!(!shown.visible);
            assert_eq!(shown.bones[0], translated([x, 2., 3.]));
            rebound.step(&owner, true)?;
        }
        Ok(())
    }
}
