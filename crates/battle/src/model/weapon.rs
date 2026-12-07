use super::{AnimatedPose, ModelFrame, ModelMaterial, MotionClock, Playback, Pose, secondary};
use crate::ActorId;
use crate::ResourceId;
use anyhow::{Context, Result, ensure};
use resonance_content::requirements;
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

pub use resonance_content::battle_model::AttachmentTextureAnimation as WeaponTextureAnimation;

pub use resonance_content::battle_model::WeaponTextureFrame;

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
        requirements!("body component requires mapped playback" =>
            layers
                .iter()
                .all(|layer| matches!(layer.playback, WeaponPlayback::Body { .. }))
        );
        Self::build(None, attachment, layers, Vec::new())
    }

    pub(super) fn validate_slots(definitions: &[Arc<Self>]) -> Result<()> {
        let mut slots = std::collections::BTreeSet::new();
        requirements!("duplicate weapon instance slot" =>
            definitions.iter().all(|weapon| slots.insert(weapon.slot))
        );
        Ok(())
    }

    fn validate(&self) -> Result<()> {
        let primary = self.layers.first().context("weapon has no visual layers")?;
        let bones = primary.skeleton.bones.len();
        requirements!("invalid weapon rope binding" =>
            self.links.iter().flatten().all(|&bone| usize::from(bone) < bones)
        );
        let mut resources = std::collections::BTreeSet::new();
        for layer in &self.layers {
            requirements!("duplicate weapon layer resource" => resources.insert(layer.resource));
            for chain in &layer.secondary_motion {
                chain.validate(layer.skeleton.bones.len())?;
            }
            if let Some(texture) = &layer.texture_animation {
                texture.validate()?;
            }
            if let WeaponPlayback::Owner { fallback, .. } = layer.playback {
                requirements!("missing fallback weapon motion" =>
                    layer.motions.contains_key(&fallback)
                );
            }
            if let Some(initial) = layer.playback.initial() {
                let motion = layer
                    .motions
                    .get(&initial.clip)
                    .context("missing initial weapon motion")?;
                MotionClock::new(initial, motion.duration_frames, 0)?;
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

state_record! {
    #[derive(Debug, Clone, PartialEq)]
    pub struct WeaponFrame {
        // Placement, palette and visibility come from the first ordinary step.
        pub(super) fn pending(
            owner: ActorId, slot: Option<WeaponSlot>, resource: ResourceId,
        ) -> Self {}

        /// A normal attack can change mesh visibility on a different update from its effects.
        pub normal_draw_override: Option<bool>,
        pub owner: ActorId = owner,
        pub slot: Option<WeaponSlot> = slot,
        pub attachment: Option<WeaponAttachment>,
        pub visible: bool,
        pub tint: [u8; 4],
        pub material: ModelMaterial,
        pub resource: ResourceId = resource,
        pub clip: Option<u16>,
        pub frame: f32,
        pub world: Matrix,
        pub bones: Arc<resonance_content::animation::pose::Palette>,
        pub links: Vec<[u16; 2]>,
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
    animation: Option<AnimatedPose>,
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
            for layer in &definition.layers {
                let animation = if let Some(initial) = layer.playback.initial() {
                    let mut pose = layer.pose(initial)?;
                    pose.linked_body = matches!(layer.playback, WeaponPlayback::Body { .. });
                    Some(pose)
                } else {
                    None
                };
                layers.push(Layer {
                    action_pose: false,
                    secondary: vec![Simulation::default(); layer.secondary_motion.len()],
                    shown: WeaponFrame::pending(owner.actor, definition.slot, layer.resource),
                    animation,
                });
            }
            if let Some(primary) = layers.first_mut() {
                primary.shown.links.clone_from(&definition.links);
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

/// Only mapped layers receive new clocks. Stage all writes together so
/// independent weapons and decorations allocate no pending operations.
pub(super) type LayerClock = (usize, usize, MotionClock);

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

    fn mapped_clock(&self, slot: u16, duration: f32, pose: Pose) -> Result<Option<MotionClock>> {
        let clock = match self.playback {
            WeaponPlayback::Body { offset, .. } => {
                let clip = slot
                    .checked_add(offset)
                    .context("body component clip overflow")?;
                let motion = self
                    .motions
                    .get(&clip)
                    .context("missing body component action motion")?;
                MotionClock::selected(clip, motion.duration_frames, pose)?
            }
            WeaponPlayback::Owner {
                offset, fallback, ..
            } => {
                // Optional string clips with no playable interval use the authored fallback.
                let mapped = slot.checked_add(offset).filter(|clip| {
                    self.motions
                        .get(clip)
                        .is_some_and(|motion| Playback::valid_duration(motion.duration_frames))
                });
                let clip = mapped.unwrap_or(fallback);
                let end = self.motions[&clip].duration_frames;
                let mut play = Playback::from_pose(clip, pose);
                play.frame = if mapped.is_some() {
                    pose.frame / duration * end
                } else {
                    0.
                };
                let mut clock = MotionClock::new(play, end, pose.blend)?;
                clock.loop_start = 0.;
                clock
            }
            _ => return Ok(None),
        };
        Ok(Some(clock))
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
        let playback = Playback::new(clip, 0., rate, repeat);
        if let Some(animation) = &mut self.layers[0].animation {
            animation.start(MotionClock::new(playback, motion.duration_frames, 0)?);
        } else {
            let mut animation = definition.pose(playback)?;
            animation.pending_sample = true;
            self.layers[0].animation = Some(animation);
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
            let mut clock =
                MotionClock::new(Playback::from_pose(clip, pose), motion.duration_frames, 0)?;
            requirements!("invalid secondary ready loop origin" =>
                pose.loop_start.is_finite(), (0.0..=clock.end).contains(&pose.loop_start)
            );
            clock.loop_start = pose.loop_start;
            for _ in 0..elapsed_updates {
                clock.step();
            }
            let animation = layer
                .animation
                .as_mut()
                .context("missing secondary track")?;
            animation.start(clock);
            animation.sample(&definition.skeleton, motion, 1., false, None)?;
            animation.pending_sample = true;
        }
        Ok(())
    }

    pub(super) fn set_animation_rate(&mut self, rate: f32) -> Result<()> {
        requirements! {
            "invalid carried animation rate" => rate.is_finite(), rate > 0.;
            "carried animation requires an independent track" =>
                matches!(self.definition.layers[0].playback, WeaponPlayback::Local(_));
        }
        let animation = self.layers[0]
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
    pub(super) fn publish_visibility(&mut self, visible: bool) {
        for layer in &mut self.layers {
            layer.shown.visible = visible;
        }
    }

    pub(super) fn frames_mut(&mut self) -> impl Iterator<Item = &mut WeaponFrame> {
        self.layers.iter_mut().map(|layer| &mut layer.shown)
    }

    pub(super) fn body_poses(&mut self) -> impl Iterator<Item = &mut AnimatedPose> {
        self.layers
            .iter_mut()
            .filter_map(|layer| layer.animation.as_mut())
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
            let Some(animation) = &mut layer.animation else {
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
                &definition.motions[&animation.clock.clip],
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
        next.play(body, duration)?;
        for (layer, definition) in next.layers.iter_mut().zip(&next.definition.layers) {
            if let Some(animation) = &mut layer.animation {
                animation.sample(
                    &definition.skeleton,
                    &definition.motions[&animation.clock.clip],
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

    fn play(&mut self, body: Playback, duration: f32) -> Result<()> {
        let weapons = std::slice::from_mut(self);
        let pose = Pose::new(body.frame, body.rate, body.repeat, 0);
        let clocks = Self::stage(weapons, body.clip, duration, pose)?;
        Self::apply(weapons, clocks, false);
        Ok(())
    }

    pub(super) fn stage(
        weapons: &[Self],
        slot: u16,
        duration: f32,
        pose: Pose,
    ) -> Result<Vec<LayerClock>> {
        let mut clocks = Vec::new();
        for (weapon, rig) in weapons.iter().enumerate() {
            for (layer, definition) in rig.definition.layers.iter().enumerate() {
                if let Some(clock) = definition.mapped_clock(slot, duration, pose)? {
                    clocks.push((weapon, layer, clock));
                }
            }
        }
        Ok(clocks)
    }

    pub(super) fn apply(weapons: &mut [Self], clocks: Vec<LayerClock>, from_current: bool) {
        for (weapon, layer, clock) in clocks {
            if let Some(animation) = &mut weapons[weapon].layers[layer].animation {
                animation.start_blend(clock, from_current);
            }
        }
    }

    pub fn step(&mut self, owner: &ModelFrame, advance: bool) -> Result<()> {
        self.present(owner, super::DrawClocks::together(advance), [0.; 3])
    }

    pub(super) fn present(
        &mut self,
        owner: &ModelFrame,
        clocks: super::DrawClocks,
        draw_offset: [f32; 3],
    ) -> Result<()> {
        let advance = clocks.effects;
        if !self.enabled {
            self.publish_visibility(false);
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
                .map(|animation| animation.sample(self.texture_age, 0.));
            let animation = if let Some(animation) = &mut layer.animation {
                let motion = &definition.motions[&animation.clock.clip];
                let skeleton = &definition.skeleton;
                // Scene time drives body layers directly and mapped weapons proportionally.
                match (definition.playback, clocks.scene) {
                    (WeaponPlayback::Body { .. }, Some((sample, _))) => {
                        sample.apply(animation, skeleton, motion, None)?;
                    }
                    (WeaponPlayback::Owner { offset, .. }, Some((mut sample, duration))) => {
                        if sample.clip.checked_add(offset) == Some(animation.clock.clip) {
                            sample.frame = sample.frame / duration * motion.duration_frames;
                            sample.apply(animation, skeleton, motion, None)?;
                        } else {
                            // A fallback keeps its own phase but follows scene controls.
                            animation.clock.stopped = false;
                            animation.clock.rate = sample.rate;
                            animation.clock.repeat = sample.repeat;
                            animation.visit(skeleton, motion, None, advance)?;
                        }
                    }
                    _ => {
                        let tick = if animation.linked_body {
                            clocks.pose
                        } else if layer.action_pose {
                            clocks.carried
                        } else {
                            advance
                        };
                        animation.visit(skeleton, motion, None, tick)?;
                    }
                }
                layer.shown.clip = Some(animation.clock.clip);
                layer.shown.frame = animation.clock.frame;
                Some(&*animation)
            } else {
                None
            };
            // Equipped joint directions are measured in world coordinates.
            layer.shown.bones = Arc::new(AnimatedPose::palette(
                &definition.skeleton,
                animation,
                &definition.secondary_motion,
                &mut layer.secondary,
                secondary::Placement::attachment(secondary_world, secondary::Rotation::Equipment),
                advance,
            )?);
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
    use crate::model::tests::{linear_track, translated, weapon_layer};
    use resonance_content::animation::Transform;
    use resonance_content::{observe, scenarios};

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

    /// Observe every layer in draw order, including whether the renderer
    /// should interpolate its UVs as a signed scroll.
    fn offsets(weapon: &Weapon, scrolling: bool) -> Vec<(usize, [f32; 2])> {
        weapon
            .frames()
            .map(|frame| {
                let channel = frame.texture.expect("textured weapon layer");
                assert_eq!(channel.scroll_position.is_some(), scrolling);
                (channel.texture, channel.offset)
            })
            .collect()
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
        let mut definition = definition();
        Arc::make_mut(definition.layers[0].motions.get_mut(&90).unwrap()).duration_frames = 0.;
        definition.validate()?;
        let mut weapon = Weapon::new(Arc::new(definition), &owner())?;
        weapon.play(Playback::new(30, 2., 1., true), 10.)?;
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
        let motion = body.binding(111);
        let mut model = body.bind_actor(&actor)?;
        model.play(motion, crate::Pose::new(2., 0.5, false, 0))?;
        assert_eq!(model.animation.clock.clip, 111);
        let verify = |weapon: &Weapon| {
            let clock = &weapon.layers[0].animation.as_ref().unwrap().clock;
            assert_eq!((clock.clip, clock.frame), (90, 4.));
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

    scenarios! {
        initially_hidden_attachment_stays_hidden_until_explicitly_shown(actor = owner()) {
            { let visible = Weapon::new(Arc::new(definition()), actor)?; }
                => [visible.frames().all(|frame| frame.visible)];
            {
                let mut definition = definition();
                definition.initially_visible = false;
                let mut hidden = Weapon::new(Arc::new(definition), actor)?;
            } => [hidden.frames().all(|frame| !frame.visible)];
            { hidden.step(actor, true)?; } => [hidden.frames().all(|frame| !frame.visible)];
            {
                hidden.visible = true;
                hidden.step(actor, false)?;
            } => [hidden.frames().all(|frame| frame.visible)];
        }
    }

    #[test]
    fn texture_scroll_keeps_signed_remainders_and_holds_without_restarting_on_body_motion()
    -> Result<()> {
        let scroll = WeaponTextureAnimation::scroll;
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
        let held = offsets(&weapon, true);
        assert_eq!(
            held,
            [(1, [0., -0.072]), (0, [0., 0.116]), (0, [0.695, 0.])]
        );
        weapon.step(&owner, false)?;
        weapon.play(Playback::new(30, 0., 1., false), 20.)?;
        weapon.step(&owner, false)?;
        assert_eq!(offsets(&weapon, true), held);
        let rebound = Weapon::rebind(
            definition,
            &owner,
            Some(&weapon),
            Playback::new(0, 0., 1., true),
            6.,
        )?;
        assert_eq!(offsets(&rebound, true), held);
        Ok(())
    }

    #[test]
    fn texture_atlases_keep_row_durations_sequences_and_phase_across_holds() -> Result<()> {
        let definition = textured([
            WeaponTextureAnimation::atlas(0, 4, 9, [0, 1, 2, 3, 2, 1]),
            WeaponTextureAnimation::atlas(
                1,
                8,
                5,
                vec![0, 0, 0, 0, 4, 5, 6, 7, 7, 7, 6, 5, 0, 0, 0, 0],
            ),
            WeaponTextureAnimation::atlas(2, 32, 3, 0..32),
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
            let [a, b, c] = rows.map(|row| row as f32);
            let expected = [(0, [0., a / 4.]), (1, [0., b / 8.]), (2, [0., c / 32.])];
            assert_eq!(offsets(&weapon, false), expected, "age {age}");
        }
        Ok(())
    }

    #[test]
    fn local_weapon_layers_loop_independently_and_hold_with_the_owner() -> Result<()> {
        let mut definition = definition();
        let primary = &mut definition.layers[0];
        primary.playback = WeaponPlayback::Local(Playback::new(0, 0., 1., true));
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
        decoration.playback = WeaponPlayback::Local(Playback::new(0, 0., 0.5, true));
        definition.layers.push(decoration);
        let owner = owner();
        let mut weapon = Weapon::new(Arc::new(definition), &owner)?;
        let initial: Vec<_> = weapon.frames().cloned().collect();
        weapon.step(&owner, true)?;
        let moving: Vec<_> = weapon.frames().cloned().collect();
        assert!(moving.iter().zip(&initial).all(|(a, b)| a.bones != b.bones));
        assert_ne!(moving[0].bones, moving[1].bones);
        weapon.play(Playback::new(30, 7., 0., false), 10.)?;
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
        observe!("rigid attachment";
            weapon.layers[0].shown.clip => None;
            weapon.layers[0].shown.world => weapon.world_at(&owner, owner.world);
        );
        let mut layers = definition().layers;
        layers[0].playback = WeaponPlayback::Body {
            offset: 60,
            initial: Playback::new(60, 1.5, 0.5, true),
        };
        let mut component = Weapon::new(Arc::new(WeaponDefinition::body(None, layers)?), &owner)?;
        let action = Playback::new(30, 3.25, 0.5, false);
        component.play(action, 10.)?;
        component.step(&owner, false)?;
        assert_eq!(component.layers[0].shown.clip, Some(90));
        assert_eq!(component.layers[0].shown.frame, 3.25);
        assert_eq!(component.layers[0].shown.world, owner.world);
        let held = component.layers[0].shown.clone();
        assert!(
            component
                .play(Playback { clip: 31, ..action }, 10.)
                .is_err()
        );
        component.step(&owner, false)?;
        assert_eq!(component.layers[0].shown, held);
        component.step(&owner, true)?;
        assert_eq!(component.layers[0].shown.frame, 3.75);
        Ok(())
    }

    scenarios! {
        detached_weapon_uses_flight_placement_and_returns_to_its_owner(actor = owner()) {
            {
                let mut weapon = Weapon::new(Arc::new(definition()), actor)?;
                let carried = weapon.layers[0].shown.clone();
            } => [carried.attachment => Some(WeaponAttachment::Bone(0))];
            {
                let flight = translated([-40., 5.1, 80.]);
                weapon.detach(Some(flight));
            } => [weapon.layers[0].shown => carried];
            {
                // A held animation still draws the preceding flight callback's world.
                weapon.step(actor, false)?;
                let flying = &weapon.layers[0].shown;
            } => [
                flying.attachment => None, flying.world => flight,
                flying.frame => carried.frame, flying.bones => carried.bones,
            ];
            {
                let placement = actor.world;
                actor.world[3][0] += 20.;
            } => [weapon.world_at(actor, placement) => flight];
            { weapon.detach(None); } => [
                weapon.layers[0].shown.world => flight,
                weapon.world_at(actor, placement) => carried.world,
            ];
            { weapon.step(actor, false)?; }
                => [weapon.layers[0].shown.world => weapon.world_at(actor, actor.world)];
        }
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
        let body = Playback::new(30, 2., 0.25, true);
        previous.play(body, 10.)?;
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
        layer.playback = WeaponPlayback::Local(Playback::new(90, 1., 0.5, true));
        let track = &mut Arc::make_mut(layer.motions.get_mut(&90).unwrap()).tracks[0];
        *track = linear_track(0, 20., [[31., 2., 3.], [71., 2., 3.]]);
        changed.validate()?;
        let mut rebound = Weapon::rebind(Arc::new(changed), &owner, Some(&previous), body, 10.)?;
        for (frame, x) in [(1., 33.), (1.5, 34.)] {
            let shown = &rebound.layers[0].shown;
            observe!(format_args!("rebound frame {frame}");
                (shown.clip, shown.frame) => (Some(90), frame);
                shown.world => previous.layers[0].shown.world;
                !shown.visible;
                shown.bones[0] => translated([x, 2., 3.]);
            );
            rebound.step(&owner, true)?;
        }
        Ok(())
    }
}
