use crate::animation::{Animation, slot};
use crate::prediction::Fork;
use std::collections::BTreeMap;
use symphonia_constants::{MusicControl, MusicId};

/// Field entry resets the player's size. Scripts can use SetPlayerSize
/// to shrink the player again for a narrow passage.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PlayerSize {
    #[default]
    Normal,
    Small,
}
impl PlayerSize {
    pub fn model_scale(self) -> f32 {
        match self {
            Self::Normal => 1.,
            Self::Small => 0.4,
        }
    }
    pub fn movement_scale(self) -> f32 {
        match self {
            Self::Normal => 1.,
            Self::Small => 1. / 3.,
        }
    }
    pub fn floor_clearance(self) -> f32 {
        match self {
            Self::Normal => 40.,
            Self::Small => 14.,
        }
    }
}
/// Interaction actors (native class 3) participate in sustained ring contacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActorRole {
    Ordinary,
    Interaction,
}

/// Model properties sampled together during a field update.
#[derive(Debug, Clone, Copy)]
pub struct FieldModelPose {
    pub draw_layer: i8,
    pub tint: [u8; 3],
    pub blend: Option<crate::effect::Blend>,
    pub depth_write: bool,
    pub toon_lighting: Option<u8>,
    pub secondary_motion_disabled: bool,
    pub position: [f32; 3],
    actor_visible: bool,
    model_hidden: bool,
    pub opacity: u8,
    pub casts_shadow: bool,
    pub shadow_alpha: u8,
    pub shadow_radius: f32,
    pub texture_variant: u8,
    texture_variant_frames: Option<u8>,
    pub costume_frame: u8,
    pub mouth: Option<Face>,
}

impl FieldModelPose {
    pub fn visible(&self) -> bool {
        self.actor_visible && !self.model_hidden
    }

    pub fn texture_variant_offset(&self, model_frames: u8) -> f32 {
        let frames = self.texture_variant_frames.unwrap_or(model_frames);
        f32::from(self.texture_variant % frames) / f32::from(frames)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct FieldModelSample {
    pose: FieldModelPose,
    animation: Option<Animation>,
    controlled: bool,
}

/// Animation controllers configured while the previous field model was still on screen.
#[derive(Clone)]
pub struct FieldModelStart {
    pub instance: u64,
    model_resource: Option<u32>,
    pub tick: u32,
    pub effect_tick: u32,
    pub animation: Option<Animation>,
    pub scenery_animations: Vec<Animation>,
    pub wings: Option<crate::Wings>,
}

/// Retain the selector type when a script chooses a model before spawning it.
#[derive(Clone, Copy)]
pub(crate) struct ActorModel {
    pub resource: u32,
    pub explicit: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CostumeOverride {
    /// SetPlayerModel yields to the next explicit party or wardrobe change.
    Temporary,
    /// A field model supplied at creation is independent of the wardrobe.
    Explicit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MotionControl {
    Input,
    Scenario,
    Speed,
    Timed(u32),
}

// State declarations own both their initial values and their prediction policy.
// Every field must choose whether to copy, clone, or detach live operations.
// Unspecified initial values use Default.
macro_rules! world_state {
    (@initial) => { Default::default() };
    (@initial $value:expr) => { $value };
    (@snapshot $source:expr, $fork:ident, copy) => { $source };
    (@snapshot $source:expr, $fork:ident, clone) => { $source.clone() };
    (@snapshot $source:expr, $fork:ident, fork) => { $source.fork($fork) };
    ($(#[$attr:meta])* pub struct $name:ident {
        $($(#[$doc:meta])* $vis:vis $field:ident: $ty:ty $(= $value:expr)? => $policy:ident,)*
    }) => {
        $(#[$attr])*
        pub struct $name {
            $($(#[$doc])* $vis $field: $ty,)*
        }
        impl Default for $name {
            fn default() -> Self {
                Self { $($field: world_state!(@initial $($value)?),)* }
            }
        }
        impl Fork for $name {
            fn fork(&self, fork: &mut crate::OperationFork) -> Self {
                Self { $($field: world_state!(@snapshot self.$field, fork, $policy),)* }
            }
        }
    };
}

world_state! {
#[derive(Debug, Clone)]
pub struct Actor {
    /// A removed actor completes its current presentation before being reclaimed.
    pub(crate) retiring: bool => copy,
    pub role: ActorRole = ActorRole::Ordinary => copy,
    /// An authored scene object expires with its owning controller.
    pub(crate) operation: Option<crate::Operation> => fork,
    /// Replacing an actor invalidates its retained presentation instance.
    pub instance: u64 => copy,
    pub(crate) update_order: usize => copy,
    pub(crate) authored_handle: Option<i32> => copy,
    pub resource: Option<u32> => copy,
    pub character: Option<resonance_content::characters::Key> => clone,
    pub party_member: bool => copy,
    pub(crate) costume_override: Option<CostumeOverride> => copy,
    pub native_resource: Option<u32> => copy,
    pub position: [f32; 3] => copy,
    pub(crate) sampled_field_model: Option<FieldModelSample> => clone,
    pub(crate) visual_lift: Option<crate::projectile::VisualLift> => fork,
    pub chain_impulses: BTreeMap<u32, crate::projectile::ChainImpulse> => fork,
    pub visible: bool = true => copy,
    /// Earliest tick the model can draw after creation or a scripted field reveal.
    pub visible_from: u32 => copy,
    pub(crate) first_update_tick: u32 => copy,
    /// A non-rendered scene marker can still own a scenery interaction.
    pub interaction_anchor: bool => copy,
    /// Read-only actors use a strict depth test; ordinary actors test and write
    /// depth, including equal-depth fragments. This is presentation state.
    pub depth_write: bool = true => copy,
    pub blend: Option<crate::effect::Blend> => copy,
    /// Particle emitters can blend independently of the actor model.
    pub(crate) emitter_blend: Option<crate::effect::Blend> => copy,
    pub animation: Option<Animation> => clone,
    /// Independent scenery motion layers, sampled over its base animation.
    pub scenery_animations: BTreeMap<i8, Animation> => clone,
    pub scale_percent: [i32; 3] = [100; 3] => copy,
    /// Scale already presented before this update's script edits.
    pub(crate) rendered_scale: Option<[i32; 3]> => copy,
    /// Facing already presented before this update's script edits.
    pub(crate) rendered_heading: Option<f32> => copy,
    /// Model pitch and roll retained across script edits and rotation locks.
    pub(crate) rendered_tilt: Option<[i32; 2]> => copy,
    pub tilt: [i32; 2] => copy,
    /// Actor properties and emitters retain their color when automatic
    /// lighting replaces the model's tint.
    pub(crate) script_tint: [u8; 3] = [crate::effect::NEUTRAL_TINT; 3] => copy,
    pub tint: [u8; 3] = [crate::effect::NEUTRAL_TINT; 3] => copy,
    pub opacity: u8 = 255 => copy,
    /// Retained native ambient-enable bit; custom lighting updates it from opacity.
    pub(crate) ambient_modulation: bool = true => copy,
    pub heading_lock: u8 => copy,
    /// Relative movement chooses this lock. Stopping or retargeting the actor
    /// leaves it set until a destination is reached or a relative move clears it.
    pub(crate) movement_rotation_lock: bool => copy,
    pub interaction_label: i32 = 2 => copy,
    pub pushable: bool => copy,
    pub ring_contact_disabled: bool => copy,
    /// Visible scenery may be offset from its pivot and have separate walking barriers.
    pub ring_bounds: Option<[[f32; 3]; 2]> => copy,
    /// Native property 50 also enables footstep sounds; set on the field player.
    pub interaction_disabled: bool => copy,
    /// Last contact keyed by animation resource, slot and start tick.
    pub(crate) footstep_contact: Option<(u32, u16, u32, u32)> => copy,
    pub(crate) footstep_sound_consumed: bool => copy,
    pub unlit: bool => copy,
    pub toon_lighting: Option<u8> => copy,
    pub draw_layer: i8 = 1 => copy,
    pub heading: f32 => copy,
    pub target_heading: f32 => copy,
    pub turn_speed: f32 = 5. => copy,
    pub appearance: Appearance => clone,
    pub(crate) rendered_eye_frame: Option<u8> => copy,
    pub wings: Option<crate::Wings> => clone,
    pub cull_outside_view: bool = true => copy,
    /// Script overrides are separate from the actor's initial visibility policy.
    pub(crate) culling_flags: [Option<bool>; 2] => copy,
    /// Last actor update's view test; animation and secondary motion share it.
    pub animation_culled: bool => copy,
    pub grounded: bool = true => copy,
    /// Surface flags published by field navigation before the scripts run.
    pub ground_attributes: u32 => copy,
    pub collidable: bool = true => copy,
    /// Script readback; axis-separated contacts already settle without repulsion.
    pub overlap_repulsion_disabled: bool => copy,
    /// Native contact shape; disabling walking collision does not remove it.
    pub contact: ActorContact = ActorContact::Cylinder => copy,
    /// Touching the player invokes registry (0, -2), enabled by property 20.
    pub contact_event: bool => copy,
    /// Enabled by native property 18; separate from the actor's contact cylinder.
    pub model_collision: Option<std::sync::Arc<resonance_content::field::ModelCollision>> => clone,
    /// Mesh extents used when a movable model has only padded walking barriers.
    pub model_bounds: Option<[[f32; 3]; 2]> => copy,
    /// Parent bone's rigid frame; script coordinates remain local to the attachment.
    pub(crate) collision_parent: Option<resonance_content::animation::Matrix> => copy,
    pub radius: f32 = Self::DEFAULT_RADIUS => copy,
    pub path: crate::autonomy::Path => clone,
    pub casts_shadow: bool = true => copy,
    pub shadow_alpha: u8 = 64 => copy,
    /// Last resolved field light, shared by rendering and native color queries.
    pub light: Option<crate::effect::CharacterLight> => clone,
    pub ambient_sound: Option<crate::AmbientSound> => clone,
    pub enemy: Option<Enemy> => clone,
    pub(crate) enemy_source: Option<crate::enemy_source::EnemySource> => clone,
    pub(crate) emitter: Option<crate::emitter::Emitter> => clone,
    pub ring_station: bool => copy,
    pub attachment: Option<Attachment> => clone,
    pub(crate) attachment_uses_model_axes: bool => copy,
    /// Native equipment choreography and its actual owner survive detached throws.
    pub field_weapon: Option<FieldWeapon> => copy,
    pub field_weapon_owner: Option<resonance_content::characters::Key> => clone,
    pub motion: Option<ActorMotion> => clone,
    pub(crate) motion_control: MotionControl = MotionControl::Scenario => copy,
    /// Native movement rate remains readable after a scripted destination ends.
    pub(crate) movement_speed: f32 => copy,
    pub autonomy: Option<crate::Autonomy> => clone,
    pub scripted_animation: bool => copy,
    pub idle_animation: u16 = slot::IDLE => copy,
}
}

pub const ACTOR_CONTACT_HEIGHT: f32 = 150.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActorContact {
    None,
    Cylinder,
}
#[derive(Debug, Clone)]
#[cfg_attr(test, derive(Default))]
pub struct Enemy {
    pub event: u16,
    pub behavior: u8,
    pub normal_speed: f32,
    pub alert_speed: f32,
    pub random_turns: u8,
    pub alert_response: u8,
    pub sight_angle: f32,
    pub sight_distance: f32,
    /// Result of the field's most recent native sight query (property 49).
    pub alerted: bool,
    pub event_parameters: [symphonia_script::vm::NativeValue; 2],
    /// Ring/script stun timer (property 54); negatives pause indefinitely.
    pub pause_ticks: i16,
    pub pause_outside_view: bool,
    /// A script-controlled marker, independent of movement and reaction state.
    pub script_flag: bool,
    pub reaction: crate::effect::StunEffect,
}
impl Enemy {
    pub fn stun_effect(&self) -> Option<crate::effect::StunEffect> {
        (self.pause_ticks != 0).then_some(self.reaction)
    }
}
impl Actor {
    pub const DEFAULT_RADIUS: f32 = 42.;

    /// Simulation slots retain their order when an actor is replaced.
    pub fn update_order(&self) -> usize {
        self.update_order
    }

    pub(crate) fn particle_blend(&self) -> Option<crate::effect::Blend> {
        self.emitter_blend
            .or(self.blend)
            .and_then(crate::effect::Blend::particle_override)
    }

    /// Custom lighting retains script colours and also disables view culling.
    pub fn keeps_script_lighting(&self) -> bool {
        self.culling_flags[1] == Some(true)
    }

    /// Last actor update's ambient-enable bit, retained when custom lighting clears.
    pub fn ambient_modulation_enabled(&self) -> bool {
        self.ambient_modulation
    }

    /// Native model-less emitters draw particles instead of an actor model.
    pub fn is_model_less_emitter(&self) -> bool {
        self.resource.is_none() && self.emitter.is_some()
    }

    pub fn model_resource(&self) -> Option<u32> {
        self.appearance.model.or(self.resource)
    }

    fn model_position(&self) -> [f32; 3] {
        // Convert before the parent rotation. Keep the script coordinates
        // intact for position reads and for the eventual detach.
        if self.attachment.is_some() && self.attachment_uses_model_axes {
            let [x, y, z] = self.position;
            [x, z, -y]
        } else {
            self.position
        }
    }

    fn live_field_pose(&self) -> FieldModelPose {
        FieldModelPose {
            draw_layer: self.draw_layer,
            tint: self.tint,
            blend: self.blend,
            depth_write: self.depth_write,
            toon_lighting: self.toon_lighting,
            secondary_motion_disabled: self.appearance.secondary_motion_disabled,
            position: self.model_position(),
            actor_visible: self.visible,
            model_hidden: self.appearance.model_hidden,
            opacity: self.opacity,
            casts_shadow: self.casts_shadow,
            shadow_alpha: self.shadow_alpha,
            shadow_radius: self.radius,
            texture_variant: self.appearance.expression,
            texture_variant_frames: self.appearance.texture_variant_frames,
            costume_frame: self.appearance.costume_frame,
            mouth: self.appearance.mouth,
        }
    }

    /// Scripts run after the field models update and can immediately read their own writes.
    pub fn sample_field_model(&mut self, controlled: bool) {
        // Reset out-of-range expressions when sampling the model.
        if let Some(frames) = self.appearance.texture_variant_frames
            && self.appearance.expression >= frames
        {
            self.appearance.expression = 0;
        }
        self.sampled_field_model = Some(FieldModelSample {
            pose: self.live_field_pose(),
            animation: self.animation.clone(),
            controlled,
        });
    }

    pub fn field_model_pose(&self) -> FieldModelPose {
        self.sampled_field_model
            .as_ref()
            .map_or_else(|| self.live_field_pose(), |sample| sample.pose)
    }

    pub fn field_model_animation(&self) -> Option<&Animation> {
        match &self.sampled_field_model {
            Some(sample) => sample.animation.as_ref(),
            None => self.animation.as_ref(),
        }
    }

    /// The outgoing leader keeps the player's size until the replacement model appears.
    pub fn field_model_player_scale(&self, world: &GameWorld, id: i32) -> f32 {
        if self
            .sampled_field_model
            .as_ref()
            .map_or(id == world.controlled_actor, |sample| sample.controlled)
        {
            world.player_size.model_scale()
        } else {
            1.
        }
    }

    pub fn model_scale(&self) -> [f32; 3] {
        self.model_scale_percent().map(|scale| scale as f32 / 100.)
    }
    /// The model can keep facing one way while the actor moves in another.
    pub fn model_heading(&self) -> f32 {
        self.rendered_heading
            .or(self.appearance.fixed_heading)
            .unwrap_or(self.heading)
    }
    fn model_scale_percent(&self) -> [i32; 3] {
        if self.wings.is_some() {
            [100; 3]
        } else {
            self.rendered_scale.unwrap_or(self.scale_percent)
        }
    }
    pub fn tilt_degrees(&self) -> [f32; 2] {
        self.rendered_tilt
            .unwrap_or(self.tilt)
            .map(|angle| angle as f32)
    }
    pub(crate) fn rotation_locked(&self) -> bool {
        self.heading_lock != 0 || self.movement_rotation_lock
    }
    pub(crate) fn update_rotation_lock(&mut self, tick: u32) {
        if self.rotation_locked() {
            self.appearance.fixed_heading = Some(self.model_heading());
        } else {
            if tick < self.first_update_tick {
                self.rendered_tilt = None;
            } else if self.appearance.fixed_heading.is_some() {
                self.rendered_heading = Some(self.model_heading());
            }
            self.appearance.fixed_heading = None;
        }
    }
    /// Restore an upright model facing the actor's current heading immediately.
    pub fn reset_model_rotation(&mut self) {
        self.heading_lock = 0;
        self.movement_rotation_lock = false;
        self.appearance.fixed_heading = None;
        self.rendered_heading = None;
        self.tilt = [0; 2];
        self.rendered_tilt = None;
    }
    pub fn ring_contact_enabled(&self) -> bool {
        !self.ring_contact_disabled
    }

    /// Model displacement does not move the actor's navigation or script origin.
    pub fn visual_position(&self) -> [f32; 3] {
        let mut position = self.field_model_pose().position;
        if let Some(lift) = &self.visual_lift
            && lift.operation.is_pending()
        {
            position[2] += lift.height;
        }
        position
    }

    pub fn world_point(&self, point: [f32; 3]) -> [f32; 3] {
        let transform_vector =
            self.local_transform(self.tilt.map(|angle| angle as f32), self.heading);
        let vector = transform_vector(point);
        std::array::from_fn(|i| vector[i] + self.position[i])
    }

    fn local_transform(
        &self,
        [tilt_x, tilt_y]: [f32; 2],
        heading: f32,
    ) -> impl Fn([f32; 3]) -> [f32; 3] {
        let scale = self.model_scale_percent();
        let (sx, cx) = tilt_x.to_radians().sin_cos();
        let (sy, cy) = tilt_y.to_radians().sin_cos();
        let (sz, cz) = heading.to_radians().sin_cos();
        move |point| {
            let [x, y, z] = std::array::from_fn(|i| point[i] * scale[i] as f32 / 100.);
            let (y, z) = (cx * y - sx * z, sx * y + cx * z);
            let (x, z) = (cy * x + sy * z, -sy * x + cy * z);
            [cz * x - sz * y, sz * x + cz * y, z]
        }
    }

    pub fn contains_solid(
        &self,
        point: [f32; 3],
        query: resonance_content::field::CollisionQuery,
    ) -> bool {
        self.solid_contact(point, point, query).is_some()
    }
    /// Clip a segment against every outward plane of each convex solid.
    pub fn solid_contact(
        &self,
        start: [f32; 3],
        end: [f32; 3],
        query: resonance_content::field::CollisionQuery,
    ) -> Option<f32> {
        self.model_collision
            .as_ref()?
            .solids
            .iter()
            .filter_map(|group| {
                if !query.accepts(group.surface) || group.triangles.is_empty() {
                    return None;
                }
                let planes = self
                    .collision_triangles(group)
                    .map(crate::collision::Plane::triangle);
                crate::collision::segment_contact(planes, start, end)
            })
            .min_by(f32::total_cmp)
    }

    pub fn collision_triangles<'a>(
        &'a self,
        group: &'a resonance_content::field::CollisionGroup,
    ) -> impl Iterator<Item = [[f32; 3]; 3]> + 'a {
        let transform = self.collision_transform();
        group
            .triangles
            .iter()
            .map(move |triangle| triangle.map(|i| transform(group.vertices[usize::from(i)])))
    }

    pub fn collision_bounds(&self) -> ([f32; 3], [f32; 3]) {
        if let Some(bounds) = self.block_mesh_bounds() {
            return bounds;
        }
        let points = self
            .model_collision
            .iter()
            .flat_map(|mesh| {
                if self.pushable && !mesh.floors.is_empty() {
                    &mesh.floors
                } else {
                    &mesh.solids
                }
            })
            .flat_map(|group| {
                group
                    .vertices
                    .iter()
                    .copied()
                    .map(self.collision_transform())
            });
        let mut bounds = None;
        for point in points {
            let (low, high) = bounds.get_or_insert((point, point));
            for i in 0..3 {
                low[i] = low[i].min(point[i]);
                high[i] = high[i].max(point[i]);
            }
        }
        bounds.unwrap_or_else(|| {
            let [x, y, z] = self.position;
            (
                [x - self.radius, y - self.radius, z],
                [x + self.radius, y + self.radius, z + ACTOR_CONTACT_HEIGHT],
            )
        })
    }

    pub fn block_mesh_bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        if !self.pushable || !self.model_collision.as_ref()?.floors.is_empty() {
            return None;
        }
        let [low, high] = self.model_bounds?;
        let mut bounds = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        let transform = self.collision_transform();
        for corner in 0..8 {
            let point = transform(std::array::from_fn(|axis| {
                if corner & (1 << axis) == 0 {
                    low[axis]
                } else {
                    high[axis]
                }
            }));
            for (axis, value) in point.into_iter().enumerate() {
                bounds.0[axis] = bounds.0[axis].min(value);
                bounds.1[axis] = bounds.1[axis].max(value);
            }
        }
        Some(bounds)
    }

    pub fn collision_point(&self, point: [f32; 3]) -> [f32; 3] {
        self.collision_transform()(point)
    }

    fn collision_transform(&self) -> impl Fn([f32; 3]) -> [f32; 3] {
        // Physical model surfaces follow the displayed pose, even when the
        // actor's travel heading turns independently of the model.
        let transform_vector = self.local_transform(self.tilt_degrees(), self.model_heading());
        let position = self.model_position();
        move |point| {
            let vector = transform_vector(point);
            let point = std::array::from_fn(|axis| vector[axis] + position[axis]);
            self.collision_parent.map_or(point, |parent| {
                resonance_content::animation::transform_point(parent, point)
            })
        }
    }

    /// Local model frame, including a visual heading lock when present.
    pub(crate) fn local_matrix(&self) -> resonance_content::animation::Matrix {
        let transform_vector = self.local_transform(self.tilt_degrees(), self.model_heading());
        std::array::from_fn(|column| {
            if column == 3 {
                let [x, y, z] = self.model_position();
                return [x, y, z, 1.];
            }
            let mut axis = [0.; 3];
            axis[column] = 1.;
            let point = transform_vector(axis);
            [point[0], point[1], point[2], 0.]
        })
    }

    pub fn new(resource: u32, position: [f32; 3]) -> Self {
        Self {
            resource: Some(resource),
            ..Self::empty(position)
        }
    }
    pub fn empty(position: [f32; 3]) -> Self {
        Self {
            position,
            ..Self::default()
        }
    }
    pub fn face(&mut self, heading: f32) {
        self.heading = heading.rem_euclid(360.);
        self.target_heading = self.heading;
    }
    pub(crate) fn set_script_heading(&mut self, heading: f32) {
        // Relative placements in the same script update use the displayed pose.
        self.rendered_heading = Some(self.model_heading());
        self.face(heading);
    }
    pub fn has_authored_motion(&self) -> bool {
        self.motion.is_some()
            && matches!(
                self.motion_control,
                MotionControl::Speed | MotionControl::Timed(_)
            )
    }
    /// Authored KeepHeading belongs to one move. Original scenarios can
    /// deliberately carry a held pose into the next movement command.
    pub fn interrupt_motion(&mut self) {
        if self.has_authored_motion() {
            self.finish_motion();
        } else {
            self.motion = None;
        }
    }
    fn set_motion(&mut self, motion: Option<ActorMotion>, control: MotionControl) {
        self.interrupt_motion();
        self.motion_control = control;
        self.motion = motion;
    }
    pub fn set_input_motion(&mut self, motion: Option<ActorMotion>) {
        self.set_motion(motion, MotionControl::Input);
    }
    pub(crate) fn set_script_motion(&mut self, motion: ActorMotion) {
        self.set_movement_speed(motion.speed);
        self.set_motion(Some(motion), MotionControl::Scenario);
    }
    pub(crate) fn move_toward(
        &mut self,
        target: [f32; 3],
        pace: i32,
        authored: bool,
    ) -> Result<(), String> {
        let mut from = self.position;
        // Imported commands use the spatial distance even for grounded movement.
        if self.grounded && authored {
            from[2] = target[2];
        }
        let motion = ActorMotion::toward(from, target, pace)?;
        // A typed move has its own pace. Only scenario commands change patrol speed.
        if !authored {
            self.set_script_motion(motion);
        } else if pace < 0 {
            self.set_motion(
                Some(motion),
                MotionControl::Timed(ActorMotion::duration(pace)),
            );
        } else {
            self.set_motion(Some(motion), MotionControl::Speed);
        }
        Ok(())
    }
    pub fn movement_speed(&self) -> f32 {
        self.motion.as_ref().map_or_else(
            || {
                self.autonomy
                    .as_ref()
                    .map_or(self.movement_speed, |ai| ai.speed)
            },
            |motion| motion.speed,
        )
    }
    pub fn set_movement_speed(&mut self, speed: f32) {
        self.movement_speed = speed;
        if let Some(motion) = &mut self.motion {
            motion.speed = speed;
        }
        if let Some(ai) = &mut self.autonomy {
            ai.speed = speed;
        }
    }
    /// Choose the turn direction from raw angles before truncating the target
    /// to whole degrees. Snap when both headings share a 20-degree sector.
    pub(crate) fn step_player_heading(&mut self) {
        const SPEED: f32 = 20.;
        let current = self.heading;
        let delta = (360. + current) - (360. + self.target_heading);
        let mut step = if delta.trunc() == 0. {
            0.
        } else if delta.abs() >= 180. {
            SPEED.copysign(delta)
        } else {
            -SPEED.copysign(delta)
        };
        let target = (self.target_heading as i32).rem_euclid(360) as f32;
        self.target_heading = target;
        let positive = if current < 0. {
            current + 360.
        } else {
            current
        };
        let distance = (target - positive).abs();
        if distance < SPEED {
            step = if step < 0. { -distance } else { distance };
        }
        let next = ((current + step) as i32 % 360) as f32;
        let sector = |angle: f32| (angle.rem_euclid(360.) as i32) / SPEED as i32;
        self.heading = if sector(next) == sector(target) {
            target
        } else {
            next
        };
    }
    pub(crate) fn step_heading(&mut self, controlled: bool, moving: bool) {
        if self.wings.is_some() {
            return;
        }
        let speed = if controlled {
            20.
        } else if self.enemy.is_some() && self.motion.is_none() {
            4.
        } else {
            self.turn_speed
                * if moving && self.enemy.is_none() {
                    2.
                } else {
                    1.
                }
        };
        let delta = self.heading_delta();
        self.target_heading = self.target_heading.rem_euclid(360.);
        if speed > 0. {
            self.heading = if delta.abs() <= speed {
                self.target_heading
            } else {
                (self.heading + delta.signum() * speed).rem_euclid(360.)
            };
        }
    }
    fn heading_delta(&self) -> f32 {
        let delta = (self.target_heading - self.heading) % 360.;
        // At exactly half a turn, move opposite the sign of the requested change.
        if delta.abs() >= 180. {
            delta - delta.signum() * 360.
        } else {
            delta
        }
    }
    pub(crate) fn turn_direction(&self) -> f32 {
        let delta = self.heading_delta();
        if delta == 0. { 0. } else { delta.signum() }
    }
    pub(crate) fn step_motion(&mut self, battle_space: bool) {
        let Some(motion) = &self.motion else {
            return;
        };
        let mut delta: [f32; 3] = std::array::from_fn(|i| motion.target[i] - self.position[i]);
        if self.grounded {
            delta[if battle_space { 1 } else { 2 }] = 0.;
        }
        let distance = delta.iter().map(|v| v * v).sum::<f32>().sqrt();
        // Timed moves consume a tick even if a fractional step rounds back to
        // the same position. The last tick covers the remaining displacement.
        let fraction = match &mut self.motion_control {
            MotionControl::Timed(remaining) => {
                let fraction = 1. / *remaining as f32;
                *remaining -= 1;
                if distance == 0. {
                    return;
                }
                fraction
            }
            MotionControl::Input | MotionControl::Scenario if distance < 1. => {
                self.finish_motion();
                return;
            }
            _ if distance == 0. => return,
            _ => (motion.speed / distance).min(1.),
        };
        let heading = if battle_space {
            delta[2].atan2(delta[0])
        } else {
            delta[0].atan2(-delta[1])
        };
        self.target_heading = heading.to_degrees().rem_euclid(360.);
        for (i, delta) in delta.into_iter().enumerate() {
            self.position[i] += delta * fraction;
        }
    }
    // Let collision resolve the final step as scripted movement, then wake
    // polling tasks in this same update.
    pub(crate) fn finish_authored_motion(&mut self, previous: [f32; 3]) {
        let Some(motion) = &self.motion else { return };
        let finished = match self.motion_control {
            MotionControl::Timed(0) => true,
            MotionControl::Speed => {
                // Stop when collision prevented the entire step. A slide
                // along either axis still counts as progress.
                let axes = if self.grounded { 2 } else { 3 };
                let position = &self.position[..axes];
                position == &motion.target[..axes] || position == &previous[..axes]
            }
            _ => false,
        };
        if finished {
            self.finish_motion();
        }
    }

    fn finish_motion(&mut self) {
        if self.movement_rotation_lock {
            // A backwards move ends in the held pose, ready for the next turn.
            self.face(self.model_heading());
            if !self.grounded {
                self.tilt = self.rendered_tilt.unwrap_or(self.tilt);
            }
            self.movement_rotation_lock = false;
            if self.heading_lock == 0 {
                self.appearance.fixed_heading = None;
                self.rendered_tilt = None;
            }
        }
        self.motion = None;
    }
}
#[derive(Debug, Clone)]
pub struct ActorMotion {
    pub target: [f32; 3],
    pub speed: f32,
}
impl ActorMotion {
    fn duration(pace: i32) -> u32 {
        (pace as u32 & 0x7fff_ffff).max(1)
    }

    pub(crate) fn toward(
        from: [f32; 3],
        target: [f32; 3],
        speed_or_duration: i32,
    ) -> Result<Self, String> {
        let distance = (0..3)
            .map(|axis| (target[axis] - from[axis]).powi(2))
            .sum::<f32>()
            .sqrt();
        let speed = if speed_or_duration < 0 {
            distance / Self::duration(speed_or_duration) as f32
        } else {
            speed_or_duration as f32
        };
        if !(speed > 0. || distance < 1.) {
            return Err("actor movement has zero speed".into());
        }
        Ok(Self { target, speed })
    }
}
#[derive(Debug, Clone)]
pub struct Attachment {
    pub actor: i32,
    pub bone: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldWeapon {
    pub character: symphonia_constants::PartyCharacterId,
    pub slot: u8,
}

impl FieldWeapon {
    /// Weapon joints also carry scene props; only known placeholders follow equipment.
    pub fn from_attachment(resource: u32, character: u32, bone: &str) -> Option<Self> {
        symphonia_constants::FieldEquipmentModelId::try_from(resource).ok()?;
        let character = symphonia_constants::PartyCharacterId::try_from(character).ok()?;
        let slot = bone.strip_prefix("kk")?.parse::<u8>().ok()?;
        (slot < 8).then_some(Self { character, slot })
    }
}
#[derive(Debug, Clone, Default)]
pub struct Appearance {
    pub fixed_heading: Option<f32>,
    pub face: Face,
    pub eyes: Option<crate::EyeBlink>,
    pub mouth: Option<Face>,
    pub expression: u8,
    /// Script override for the model's two- or four-row body texture.
    pub texture_variant_frames: Option<u8>,
    pub costume_frame: u8,
    pub model: Option<u32>,
    pub model_hidden: bool,
    pub secondary_motion_disabled: bool,
    pub hidden_nodes: std::collections::BTreeSet<u16>,
    pub bone_adjustments: BTreeMap<u8, BoneAdjustment>,
}
#[derive(Debug, Clone, Copy, Default)]
pub enum Face {
    Disabled,
    #[default]
    Blink,
    Frame(u8),
}
#[derive(Debug, Clone)]
pub enum BoneTarget {
    Name(String),
    Index(u16),
}
#[derive(Debug, Clone)]
pub struct BoneAdjustment {
    pub bone: BoneTarget,
    /// Native node setters replace the local rotation; skeletal adjustments add to it.
    pub absolute_rotation: bool,
    /// Angles in model coordinates, after the native's integer half-angle conversion.
    pub angles: [f32; 3],
    pub from: [f32; 3],
    pub duration_ticks: u32,
    pub start_tick: u32,
    pub translation: Option<BoneTranslation>,
    pub scale: Option<BoneScale>,
}
/// Absolute local scale, retaining the bind-pose contribution until the tween ends.
/// The renderer supplies the model's bind scale; interrupted tweens stay continuous.
#[derive(Debug, Clone)]
pub struct BoneScale {
    from: [f32; 3],
    bind_weight: f32,
    to: [f32; 3],
    duration: u32,
    start: u32,
}
impl BoneScale {
    pub fn new(previous: Option<&Self>, to: [f32; 3], duration: u32, tick: u32) -> Self {
        Self::from_sample(previous, to, duration, tick, tick)
    }
    pub(crate) fn from_sample(
        previous: Option<&Self>,
        to: [f32; 3],
        duration: u32,
        tick: u32,
        start: u32,
    ) -> Self {
        Self {
            from: previous.map_or([0.; 3], |p| p.sample(tick, [0.; 3])),
            bind_weight: previous.map_or(1., |p| p.bind_weight * (1. - p.fraction(tick))),
            to,
            duration: duration.max(1),
            start,
        }
    }
    fn fraction(&self, tick: u32) -> f32 {
        bone_fraction(tick, self.start, self.duration)
    }
    pub fn sample(&self, tick: u32, bind_scale: [f32; 3]) -> [f32; 3] {
        let fraction = self.fraction(tick);
        std::array::from_fn(|i| {
            (self.from[i] + bind_scale[i] * self.bind_weight) * (1. - fraction)
                + self.to[i] * fraction
        })
    }
}
#[derive(Debug, Clone)]
pub struct BoneTranslation {
    /// Replace the node's local position; otherwise apply a world-space offset.
    pub absolute: bool,
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub duration_ticks: u32,
    pub start_tick: u32,
}
impl BoneAdjustment {
    pub fn translation(&self, tick: u32) -> [f32; 3] {
        self.translation.as_ref().map_or([0.; 3], |translation| {
            let fraction = bone_fraction(tick, translation.start_tick, translation.duration_ticks);
            std::array::from_fn(|i| {
                translation.from[i] + (translation.to[i] - translation.from[i]) * fraction
            })
        })
    }
    pub fn sample(&self, tick: u32) -> [f32; 3] {
        let fraction = bone_fraction(tick, self.start_tick, self.duration_ticks);
        std::array::from_fn(|i| self.from[i] + (self.angles[i] - self.from[i]) * fraction)
    }
}
fn bone_fraction(tick: u32, first_tick: u32, duration: u32) -> f32 {
    let updates = tick
        .checked_sub(first_tick)
        .map_or(0, |age| age.saturating_add(1));
    updates.min(duration) as f32 / duration.max(1) as f32
}
#[derive(Debug, Clone)]
pub struct CameraTrack {
    pub resource: u32,
    pub start_tick: u32,
    pub(crate) frame: f32,
    pub(crate) sampled_frames: [f32; 2],
    pub(crate) rate: f32,
    pub(crate) playing: bool,
    pub(crate) repeat: u8,
    pub(crate) completed: bool,
    pub(crate) target_actor: i32,
    pub(crate) target_offset: [f32; 3],
}
world_state! {
pub struct GameWorld {
    /// Distinct nonfatal lookup failures, retained for diagnostics and logged once.
    pub warnings: std::collections::BTreeSet<String> => clone,
    pub(crate) authored_actors: BTreeMap<i32, i32> => clone,
    pub(crate) ring: crate::ring::Controller => fork,
    pub(crate) fog_effects: BTreeMap<i32, crate::camera::FogEffect> => fork,
    pub tick: u32 => copy,
    /// Published by the scene owner; includes time spent in menus and movies.
    pub played_ticks: u64 => copy,
    pub reset_play_time: bool => copy,
    pub effect_tick: u32 => copy,
    /// The owning scene's map, also available to its nested skit scripts.
    pub current_field: Option<resonance_content::field::document::Key> => clone,
    pub ring_scenery: resonance_content::field::RingScenery => copy,
    /// Debug sessions are disabled for ordinary starts and New Game Plus.
    pub debug_session: bool => copy,
    pub skit: Option<crate::skit::Scene> => clone,
    pub skit_request: Option<crate::skit::Request> => fork,
    pub menu_request: Option<crate::menu::Request> => fork,
    pub screen_request: Option<crate::session_screen::Request> => fork,
    pub actors: BTreeMap<i32, Actor> => fork,
    /// Model instances retained across script edits until the next field model update.
    pub(crate) retained_field_models: BTreeMap<i32, Actor> => fork,
    /// Incoming instances as configured on the update that still displayed their predecessors.
    pub(crate) field_model_starts: BTreeMap<i32, FieldModelStart> => clone,
    pub(crate) sampled_angel_progress: Option<i32> => copy,
    pub(crate) duplicate_actors: BTreeMap<i32, i32> => clone,
    pub(crate) automatic_wings: Option<(u64, u64)> => copy,
    pub(crate) actor_order: Vec<i32> => clone,
    pub(crate) next_actor_instance: u64 => copy,
    pub camera: Option<CameraTrack> => clone,
    pub fade: Option<Fade> => clone,
    pub scene_dissolve: Option<SceneDissolve> => clone,
    /// Nonzero applies the field's monochrome flashback treatment and border.
    pub frame_feedback: u8 => copy,
    /// Nonzero skips distant unattached model-contact candidates; reset per field.
    pub model_contact_distance_cull: i8 => copy,
    pub next_transition_white: Option<bool> => copy,
    pub overlays: BTreeMap<i32, Overlay> => clone,
    pub effect_settings: BTreeMap<(i32, i32), [i32; 3]> => clone,
    pub character_lights: BTreeMap<i32, crate::effect::CharacterLight> => clone,
    pub texture_bindings: BTreeMap<i32, i32> => clone,
    pub texture_animation_enabled: bool => copy,
    /// Texture clock, held while texture animation is disabled.
    pub texture_animation_tick: u64 => copy,
    /// Running clock sampled by the last enabled field texture callback.
    pub texture_animation_effect_tick: u32 => copy,
    pub texture_animation_states: Vec<resonance_content::field::TextureAnimationState> => clone,
    pub environment_wind: BTreeMap<u32, [f32; 3]> => clone,
    /// Two enlarged framebuffer copies, selected by their native depth test.
    /// Zero disables a pass; values are orthographic screen depths.
    pub screen_copy_depth: [f32; 2] => copy,
    pub dialogue: BTreeMap<u8, crate::dialogue::Dialogue> => fork,
    pub choices: BTreeMap<u8, crate::dialogue::Choice> => fork,
    pub party: Option<crate::party::Party> => clone,
    pub field_transition: Option<FieldTransition> => fork,
    pub world_transition: Option<WorldTransition> => fork,
    pub(crate) field_exit: Option<crate::field_exit::DoorExit> => fork,
    pub preload_field: Option<resonance_content::field::document::Key> => clone,
    pub movie: Option<crate::dialogue::Movie> => fork,
    /// Spoken dialogue duration is supplied by the game audio adapter.
    pub voice: Option<VoicePlayback> => fork,
    pub voice_durations: std::sync::Arc<BTreeMap<u32, u32>> => clone,
    pub voice_key_durations: std::sync::Arc<BTreeMap<resonance_content::sound::Key, u32>> => clone,
    pub field_camera: Option<crate::camera::CameraRig> => clone,
    /// Present only in the encounter-owned event runtime.
    pub battle_event: Option<crate::battle_event::State> => clone,
    pub input_enabled: bool => copy,
    pub menu_disabled: bool => copy,
    pub input: crate::input::Input => copy,
    /// Native event pause, independent of an authored task's input ownership.
    pub mapped_input_disabled: bool => copy,
    pub(crate) mapped_input_foreground: Option<i32> => copy,
    pub controlled_actor: i32 => copy,
    /// Block retained by the player's grab action, independent of script targets.
    pub grabbed_block: Option<i32> => copy,
    pub player_size: PlayerSize => copy,
    pub event_flags: std::collections::BTreeSet<u16> => clone,
    pub script_state: symphonia_script::authored::ScriptState => clone,
    pub event_records: BTreeMap<u8, EventRecord> => clone,
    /// Optional Unix time supplied by a replay; live events use the system clock.
    pub calendar_time: Option<i64> => copy,
    pub triggers: Vec<Trigger> => clone,
    pub save_points: Vec<SavePoint> => clone,
    pub treasures: Vec<TreasureChest> => clone,
    pub(crate) treasure_models: [Option<ActorModel>; 2] => copy,
    /// Search distance for automatic scenery-door interactions; absent uses 250.
    pub door_interaction_radius: Option<f32> => copy,
    /// Explicit scenery door for scripted exits, independent of proximity.
    pub exit_door: Option<u16> => copy,
    pub audio_commands: Vec<AudioCommand> => clone,
    pub rumble: Option<crate::rumble::Rumble> => copy,
    pub(crate) ambient_voices: [Option<crate::ambient::Voice>; 2] => clone,
    pub voice_banks: [Option<u16>; 2] => copy,
    /// Independent emote instances in first-free draw-slot order. Script IDs may repeat.
    pub emotes: BTreeMap<usize, Emote> => clone,
    pub damage_numbers: crate::field_damage::DamageNumbers => clone,
    pub paralysis: Option<crate::effect::Paralysis> => copy,
    pub billboards: BTreeMap<i32, crate::effect::BillboardEffect> => fork,
    pub(crate) station_transfers: Vec<crate::effect::station::Transfer> => fork,
    pub(crate) effect_changes: Vec<(i32, u32, crate::effect::property::Change)> => clone,
    pub(crate) particles_before_update: i32 => copy,
    pub effect_palette: crate::effect::Palette => clone,
    pub effect_textures: BTreeMap<u8, (u32, u8)> => clone,
    pub model_particles: BTreeMap<i32, crate::model_particle::ModelParticle> => fork,
    pub refractions: BTreeMap<i32, crate::effect::RefractionPulse> => fork,
    pub random_state: u32 => copy,
    pub gameplay_random: crate::GameplayRandom => copy,
    pub battle_request: Option<crate::battle::Request> => fork,
    /// Brief contact/movement grace after battle; independent of ring stun and tint.
    pub(crate) enemy_encounter_cooldown: u8 => copy,
    pub(crate) restore_battle_music: bool => copy,
    pub(crate) loaded_resources: BTreeMap<i32, (crate::ResourceKind, u32)> => clone,
    pub resource_requests: Vec<crate::ResourceRequest> => fork,
    pub(crate) operations: crate::operation::OperationScope => fork,
    pub(crate) next_particle: i32 => copy,
}
}

#[derive(Debug, Clone)]
pub struct VoicePlayback {
    pub resource: symphonia_script::vm::NativeValue,
    /// Live dialogue reports playback completion. Silent playback uses the clip clock.
    pub completion: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// Unprepared dynamic voices receive their clock before the next simulation update.
    pub end_tick: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct SavePoint {
    pub actor: i32,
    pub position: [f32; 3],
    pub resource: u32,
    pub born: u32,
    pub active: bool,
    /// A sealed circle is inert until its persistent unlock flag is set.
    pub unlock_flag: Option<u16>,
    /// Vertical texture scale of the glow; the circle's geometry stays unchanged.
    pub glow_scale: f32,
}

impl SavePoint {
    pub fn is_open(&self, flags: &std::collections::BTreeSet<u16>) -> bool {
        self.unlock_flag.is_none_or(|flag| flags.contains(&flag))
    }
}

#[derive(Debug, Clone)]
pub struct FieldTransition {
    pub map: resonance_content::field::document::Key,
    pub position: [f32; 3],
    pub heading: f32,
    pub camera: Option<crate::camera::EntryCamera>,
    pub operation: crate::Operation,
}

/// A validated request carries a real resource identity after native adaptation.
#[derive(Debug, Clone)]
pub struct WorldTransition {
    pub target: WorldTarget,
    pub operation: crate::Operation,
}
#[derive(Debug, Clone, PartialEq)]
pub enum WorldTarget {
    Resume,
    Landmark {
        key: resonance_content::overworld::landmarks::Key,
        direction: i16,
    },
    Cinematic {
        key: resonance_content::overworld::document::cinematics::Key,
        original: Option<u16>,
        following: SceneDestination,
    },
}
#[derive(Debug, Clone, PartialEq)]
pub enum SceneDestination {
    Field {
        field: resonance_content::field::document::Key,
        position: [f32; 3],
        heading: f32,
    },
    Landmark {
        key: resonance_content::overworld::landmarks::Key,
        direction: i16,
    },
    ResumeWorld,
}

impl GameWorld {
    pub fn party_actor(
        &self,
        owner: &resonance_content::characters::Key,
    ) -> Result<Option<i32>, String> {
        let mut actors = self.actors.iter().filter(|(_, actor)| {
            actor.party_member && !actor.retiring && actor.character.as_ref() == Some(owner)
        });
        let first = actors.next().map(|(&id, _)| id);
        if actors.next().is_some() {
            return Err(format!("character {owner} has multiple live party actors"));
        }
        Ok(first)
    }
    pub fn party_actor_slot(
        &self,
        resources: &crate::ResourceLibrary,
        owner: &resonance_content::characters::Key,
    ) -> Result<i32, String> {
        if let Some(actor) = self.party_actor(owner)? {
            return Ok(actor);
        }
        if let Some(slot) = resources.entry(owner)?.native_actor_slot {
            if self
                .actors
                .get(&slot)
                .is_some_and(|actor| actor.character.as_ref() != Some(owner))
            {
                return Err(format!(
                    "native party slot {slot} is occupied by another actor"
                ));
            }
            return Ok(slot);
        }
        // Keep event actor IDs positive and representable in an i16. Allocate
        // from the top down, clear of native party slots and field selectors.
        self.free_actor_key((1..=i32::from(i16::MAX)).rev())
    }
}

impl GameWorld {
    pub(crate) fn remove_actor(&mut self, id: i32) {
        self.actors.remove(&id);
        self.billboards.retain(|_, p| p.owner != Some(id));
        // A movement wait can remove the anchor after this tick's emote update.
        self.emotes.retain(|_, emote| emote.actor != id);
        self.overlays.remove(&id);
        self.remove_emotes(id);
    }

    fn remove_emotes(&mut self, script_id: i32) {
        if crate::emote::SCRIPT_IDS.contains(&script_id) {
            self.emotes.retain(|_, emote| emote.id != script_id);
        }
    }

    pub fn validate_destination(
        &self,
        destination: &SceneDestination,
        resources: &crate::ResourceLibrary,
    ) -> Result<(), String> {
        match destination {
            SceneDestination::Field {
                field,
                position,
                heading,
            } => {
                if resources.fields.resolve(field).is_err() {
                    return Err(format!("field {field} is not available"));
                }
                if !position.iter().chain([heading]).all(|n| n.is_finite()) {
                    return Err("invalid field destination".into());
                }
            }
            SceneDestination::Landmark { key, .. } => {
                resources.entry(key)?;
            }
            SceneDestination::ResumeWorld => {
                if self
                    .party
                    .as_ref()
                    .and_then(|party| party.travel.overworld.as_ref())
                    .is_none()
                {
                    return Err("world resume has no return position".into());
                }
            }
        }
        Ok(())
    }
    pub(crate) fn transition_pending(&self) -> bool {
        self.field_transition.is_some()
            || self.world_transition.is_some()
            || self.field_exit.is_some()
    }
    pub(crate) fn check_transition(&self) -> Result<(), String> {
        if self.transition_pending() {
            return Err("scene transition is already pending".into());
        }
        Ok(())
    }
    /// Completion reserves and publishes before its caller commits prevalidated effects.
    pub fn request_destination(
        &mut self,
        destination: SceneDestination,
        resources: &crate::ResourceLibrary,
    ) -> Result<(), String> {
        self.check_transition()?;
        self.validate_destination(&destination, resources)?;
        match destination {
            SceneDestination::Field {
                field,
                position,
                heading,
            } => {
                let operation = self.operations.begin()?;
                self.field_transition = Some(FieldTransition {
                    map: field,
                    position,
                    heading: heading.rem_euclid(360.),
                    camera: None,
                    operation,
                });
                self.input_enabled = false;
            }
            SceneDestination::Landmark { key, direction } => {
                self.request_world_target(WorldTarget::Landmark { key, direction }, resources)?;
            }
            SceneDestination::ResumeWorld => {
                self.request_world_target(WorldTarget::Resume, resources)?;
            }
        }
        Ok(())
    }
    pub fn request_world_target(
        &mut self,
        target: WorldTarget,
        resources: &crate::ResourceLibrary,
    ) -> Result<crate::Operation, String> {
        self.check_transition()?;
        resources
            .namespace()?
            .catalogue::<resonance_content::overworld::document::Definition>()
            .and_then(|catalogue| catalogue.get(&resonance_content::resources::Key::new("world")?))
            .map_err(|e| format!("{e:#}"))?;
        match &target {
            WorldTarget::Resume => {
                self.validate_destination(&SceneDestination::ResumeWorld, resources)?
            }
            WorldTarget::Landmark { key, direction } => self.validate_destination(
                &SceneDestination::Landmark {
                    key: key.clone(),
                    direction: *direction,
                },
                resources,
            )?,
            WorldTarget::Cinematic {
                key,
                original,
                following,
            } => {
                use resonance_content::overworld::document::cinematics;
                resources.entry(key)?;
                if let Some(original) = original {
                    let bindings = resources.namespace()?.document::<resonance_content::resources::NativeBindings<cinematics::Presentation>>(cinematics::BINDINGS).map_err(|e| format!("{e:#}"))?;
                    if bindings
                        .target(u32::from(*original))
                        .map_err(|e| format!("{e:#}"))?
                        != key
                    {
                        return Err("cinematic provenance does not match its binding".into());
                    }
                }
                if matches!(following, SceneDestination::ResumeWorld) {
                    if self.party.is_none() {
                        return Err("cinematic requires a party".into());
                    }
                    // Its selected world is staged and checked by the receiver before activation.
                } else {
                    self.validate_destination(following, resources)?;
                }
            }
        }
        let operation = self.operations.begin()?;
        self.world_transition = Some(WorldTransition {
            target,
            operation: operation.clone(),
        });
        self.input_enabled = false;
        Ok(operation)
    }
    /// The original selector is decoded once; ordinary requests never retain it as identity.
    pub fn request_world(
        &mut self,
        location: u16,
        direction: i16,
        following: Option<SceneDestination>,
        resources: &crate::ResourceLibrary,
    ) -> Result<crate::Operation, String> {
        let target = if (513..=526).contains(&location) {
            WorldTarget::Cinematic {
                key: resources.native_key("world_cinematic", u32::from(location))?,
                original: Some(location),
                following: following.ok_or("cinematic requires a destination")?,
            }
        } else {
            if following.is_some() {
                return Err("ordinary world entry cannot have a cinematic continuation".into());
            }
            if location == 0 {
                WorldTarget::Resume
            } else {
                WorldTarget::Landmark {
                    key: resources.native_key("world_location", u32::from(location))?,
                    direction,
                }
            }
        };
        self.request_world_target(target, resources)
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EventRecord {
    pub value: u8,
    pub extra: u8,
    /// Story tick of the current unlock, independent of later script writes.
    pub tick: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    /// UTC seconds at the script write, independent of saved play time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recorded_at: Option<i64>,
}
impl EventRecord {
    pub fn unlocked(&self) -> bool {
        (1..=3).contains(&self.value)
    }
}
#[derive(Debug, Clone)]
pub struct Emote {
    pub id: i32,
    pub phase: u32,
    pub actor: i32,
    pub kind: crate::emote::Kind,
    pub offset: [f32; 3],
    pub start_tick: u32,
    pub duration: Option<u32>,
}
/// Music requests decoded at the native script boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicCommand {
    Play(u16),
    PlayJingle(u16),
    Stop,
    Suspend,
    Resume,
}

impl TryFrom<i16> for MusicCommand {
    type Error = &'static str;

    fn try_from(command: i16) -> Result<Self, Self::Error> {
        // Dispatch these wire values before ordinary track IDs.
        Ok(match MusicControl::try_from(i32::from(command)) {
            Ok(MusicControl::Stop) => Self::Stop,
            Ok(MusicControl::Suspend) => Self::Suspend,
            Ok(MusicControl::Resume) => Self::Resume,
            Err(_) if i32::from(command) == i32::from(MusicId::HaveASweatDream) => {
                Self::PlayJingle(MusicId::HaveASweatDream.raw())
            }
            Err(_) if command >= 0 => Self::Play(command as u16),
            _ => return Err("unknown native music command"),
        })
    }
}

#[derive(Debug, Clone)]
pub enum AudioCommand {
    Named(NamedAudioCommand),
    SoundReverb(u8),
    Voice {
        resource: u32,
        completion: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    },
    StopVoice,
    SelectBank(u8),
    StopSound(u16),
    SoundVolume {
        slot: u16,
        volume: u8,
    },
    SoundPan {
        slot: u16,
        pan: u8,
    },
    Music(MusicCommand),
    MusicVolume {
        volume: u8,
        duration_ticks: u32,
    },
    Sound {
        id: i16,
        pan: u8,
        volume: u8,
        slot: Option<u8>,
    },
    /// Restart a vehicle engine whenever its original sound program ends.
    /// StopSound or replacing the owning scene retires this lease.
    RepeatSound {
        id: i16,
        pan: u8,
        volume: u8,
        slot: u8,
    },
}
#[derive(Debug, Clone)]
pub enum NamedAudioCommand {
    Sound {
        sound: resonance_content::sound::Key,
        pan: u8,
        volume: u8,
        slot: Option<u8>,
        repeat: bool,
    },
    Voice {
        sound: resonance_content::sound::Key,
        sample_rate: Option<u32>,
        completion: Option<VoiceCompletion>,
    },
    Music {
        music: resonance_content::music::Key,
        mode: MusicMode,
    },
}
#[derive(Debug, Clone)]
pub struct VoiceCompletion {
    pub signal: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub operation: crate::Operation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicMode {
    Background,
    Jingle,
}

impl AudioCommand {
    pub fn voice(resource: u32) -> Self {
        Self::Voice {
            resource,
            completion: None,
        }
    }
}
#[derive(Debug, Clone)]
pub struct Trigger {
    pub ring_barrier: bool,
    /// Transient native contact count, shared by player and projectile queries.
    pub activations: u16,
    pub key: u32,
    /// Automatic contact using registry 2, shared with confirmed triggers.
    pub automatic_event: bool,
    pub shape: TriggerShape,
    /// Vertical extent above the line, not a horizontal activation radius.
    pub height: f32,
    /// Confirmed trigger records contain an interaction indicator followed by
    /// destination/preload hints.
    pub transition: Option<[u32; 3]>,
    /// Touch-trigger action and destination/preload hints, independent of activation.
    pub touch_metadata: [u32; 3],
}
pub(crate) use symphonia_constants::TriggerKind;
impl Trigger {
    pub(crate) fn registry_kind(&self) -> u32 {
        match self.kind() {
            TriggerKind::Confirmed => TriggerKind::Automatic as u32,
            kind => kind as u32,
        }
    }

    pub(crate) fn kind(&self) -> TriggerKind {
        if self.transition.is_some() {
            TriggerKind::Confirmed
        } else if self.automatic_event {
            TriggerKind::Automatic
        } else {
            TriggerKind::Touch
        }
    }
}
#[derive(Debug, Clone)]
pub enum TriggerShape {
    Circle { center: [f32; 3], radius: f32 },
    Line([[f32; 3]; 2]),
    Triangle([[f32; 3]; 3]),
    Quad([[f32; 3]; 4]),
}
#[derive(Debug, Clone)]
pub enum TreasureId {
    Original(u16),
    Named(String),
}

impl TreasureId {
    pub(crate) fn from_argument(value: &symphonia_script::vm::NativeValue) -> Result<Self, String> {
        use symphonia_script::vm::NativeValue;
        match value {
            NativeValue::Scalar(id) if (0..1024).contains(id) => Ok(Self::Original(*id as u16)),
            NativeValue::Asset(flag) => Ok(Self::Named(flag.key.clone())),
            _ => Err("invalid treasure flag".into()),
        }
    }

    pub fn is_opened(&self, travel: &crate::party::Travel) -> bool {
        match self {
            Self::Original(id) => travel.opened_treasures.contains(id),
            Self::Named(key) => travel.named_flags.contains(key),
        }
    }

    pub(crate) fn open(self, travel: &mut crate::party::Travel) {
        match self {
            Self::Original(id) => travel.opened_treasures.insert(id),
            Self::Named(key) => travel.named_flags.insert(key),
        };
    }
}

#[derive(Debug, Clone)]
pub struct TreasureChest {
    pub actor: i32,
    pub flag: TreasureId,
    pub reward: TreasureReward,
    pub kind: TreasureKind,
}
pub use symphonia_constants::TreasureKind;
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreasureReward {
    Item(resonance_content::items::Key),
    Gald(u16),
}
impl TreasureReward {
    pub fn from_source(value: u16, resources: &crate::ResourceLibrary) -> Result<Self, String> {
        Ok(match value.checked_sub(1024) {
            Some(amount) => Self::Gald(amount),
            None => Self::Item(
                resources.item(&symphonia_script::vm::NativeValue::Scalar(i32::from(value)))?,
            ),
        })
    }
}
impl GameWorld {
    /// Instance keys belonging to a script actor, including duplicate scene models.
    pub fn scene_actor_ids(&self, script: i32) -> impl Iterator<Item = i32> + '_ {
        std::iter::once(script).chain(
            self.duplicate_actors
                .iter()
                .filter_map(move |(&id, &key)| (key == script).then_some(id)),
        )
    }

    pub(crate) fn scene_actor_key(&self, script: i32) -> Result<i32, String> {
        // Retired models survive one presentation, but no longer own the script ID.
        if self.actors.get(&script).is_none_or(|actor| actor.retiring) {
            return Ok(script);
        }
        self.unaddressable_actor_key()
    }

    pub(crate) fn unaddressable_actor_key(&self) -> Result<i32, String> {
        // Field services reserve the preceding 2048 negative IDs. Duplicates
        // keep separate render/animation instances without replacing the first.
        self.free_actor_key(i32::MIN + 2048..)
    }

    fn free_actor_key(&self, slots: impl Iterator<Item = i32>) -> Result<i32, String> {
        slots
            .take(4096)
            .find(|id| !self.actors.contains_key(id))
            .ok_or_else(|| "scene actor instance limit exceeded".into())
    }

    pub(crate) fn despawn_scene_actors(&mut self, script: i32, resources: &crate::ResourceLibrary) {
        self.remove_emotes(script);
        let mut ids = vec![script];
        self.duplicate_actors.retain(|&id, key| {
            if *key == script {
                ids.push(id);
                false
            } else {
                true
            }
        });
        for id in ids {
            let actor = self.actors.remove(&id);
            let clear_particles = actor
                .as_ref()
                .and_then(|a| a.emitter.as_ref())
                .is_none_or(crate::emitter::Emitter::clear_particles);
            for particle in self.billboards.values_mut() {
                if particle.owner != Some(id) {
                    continue;
                }
                let age = self.tick.saturating_sub(particle.born);
                if clear_particles {
                    // Retire submitted particles after their final presentation.
                    particle.lifetime = particle.lifetime.min(age + 2);
                    // A pending release must not renew a retired particle's lifetime.
                    if matches!(
                        particle.controller,
                        Some(crate::effect::BillboardController::Guided(_))
                    ) {
                        particle.controller = None;
                    }
                } else if let crate::effect::OwnerTail::Fade(updates) = particle.owner_tail {
                    particle.rgba[3] = particle.alpha(self.tick) as u8;
                    particle.lifetime = particle.lifetime.min(age + updates);
                    particle.fade = crate::effect::Fade::Proportional;
                }
            }
            for particle in self.refractions.values_mut() {
                if particle.owner != Some(id) {
                    continue;
                }
                if clear_particles {
                    let age = self.tick.saturating_sub(particle.born);
                    particle.lifetime = particle.lifetime.min(age + 2);
                }
            }
            if let Some(mut actor) = actor
                && resources.actor_model(&actor).is_some()
            {
                actor.retiring = true;
                actor.emitter = None;
                self.actors.insert(id, actor);
            }
            self.overlays.remove(&id);
        }
    }

    /// Keep the first sampled instance when a script changes model data in place.
    pub(crate) fn retain_field_model(&mut self, id: i32) {
        if let Some(actor) = self.actors.get(&id) {
            Self::retain_sampled_actor(&mut self.retained_field_models, id, actor);
        }
    }

    pub(crate) fn retain_sampled_actor(
        retained: &mut BTreeMap<i32, Actor>,
        id: i32,
        actor: &Actor,
    ) {
        if actor.sampled_field_model.is_some() {
            retained.entry(id).or_insert_with(|| actor.clone());
        }
    }

    pub(crate) fn advance_field_models(&mut self) {
        self.field_model_starts.retain(|id, start| {
            self.actors.get(id).is_some_and(|actor| {
                actor.instance == start.instance
                    && actor.animation.as_ref().is_some_and(|animation| {
                        animation.start_tick <= actor.first_update_tick
                            && animation.blend_weight(self.tick) < 1.
                    })
            })
        });
        for (id, previous) in std::mem::take(&mut self.retained_field_models) {
            if let Some(actor) = self.actors.get(&id)
                && actor.instance != previous.instance
            {
                self.field_model_starts.insert(
                    id,
                    FieldModelStart {
                        instance: actor.instance,
                        model_resource: actor.model_resource(),
                        tick: self.tick,
                        effect_tick: self.effect_tick,
                        animation: actor.field_model_animation().cloned(),
                        scenery_animations: actor.scenery_animations.values().cloned().collect(),
                        wings: actor.wings.clone(),
                    },
                );
            }
        }
        self.actors.retain(|_, actor| {
            if actor.retiring {
                return false;
            }
            actor.sampled_field_model = None;
            actor.rendered_eye_frame = None;
            actor.rendered_scale = None;
            actor.rendered_heading = None;
            if !actor.rotation_locked() {
                actor.rendered_tilt = None;
            }
            true
        });
    }

    /// Animation setup to sample when binding a replacement actor's new skeleton.
    pub fn field_model_start(&self, id: i32) -> Option<&FieldModelStart> {
        let current = self.field_model_actor(id)?;
        let start = self.field_model_starts.get(&id)?;
        (start.instance == current.instance
            && start.model_resource == current.model_resource()
            && current
                .field_model_animation()
                .is_none_or(|animation| animation.start_tick <= current.first_update_tick))
        .then_some(start)
    }

    pub fn field_model_actor(&self, id: i32) -> Option<&Actor> {
        let actor = self.actors.get(&id)?;
        Some(self.retained_field_models.get(&id).unwrap_or(actor))
    }

    /// Isolate capture subjects even when the field is paused on an earlier model pose.
    pub fn isolate_field_models(&mut self, visible: &[i32]) {
        let models = self
            .actors
            .iter_mut()
            .chain(&mut self.retained_field_models);
        for (id, actor) in models {
            let hidden = !visible.contains(id);
            actor.appearance.model_hidden = hidden;
            actor.casts_shadow = false;
            if let Some(sample) = &mut actor.sampled_field_model {
                sample.pose.model_hidden = hidden;
                sample.pose.casts_shadow = false;
            }
        }
    }

    /// Present an explicitly staged actor immediately when capturing a pose between updates.
    pub fn resample_field_model(&mut self, id: i32) {
        self.retained_field_models.remove(&id);
        if let Some(actor) = self.actors.get_mut(&id) {
            actor.sample_field_model(id == self.controlled_actor);
        }
    }

    pub fn field_model_actors(&self) -> impl Iterator<Item = (&i32, &Actor)> {
        self.actors
            .iter()
            .map(|(id, actor)| (id, self.retained_field_models.get(id).unwrap_or(actor)))
    }

    /// Controlled actor first, followed by stable simulation order.
    pub fn actor_order(&self) -> &[i32] {
        &self.actor_order
    }
    pub fn insert_actor(&mut self, id: i32, mut actor: Actor) {
        self.next_actor_instance += 1;
        actor.instance = self.next_actor_instance;
        actor.first_update_tick = self.tick + 1;
        actor.visible_from = self
            .actors
            .get(&id)
            .filter(|previous| {
                previous.visible
                    && !previous.appearance.model_hidden
                    && previous.model_resource() == actor.model_resource()
            })
            .map_or(actor.first_update_tick, |previous| previous.visible_from);
        actor.update_order = self.actors.get(&id).map_or_else(
            || {
                (0..=self.actors.len())
                    .find(|order| self.actors.values().all(|a| a.update_order != *order))
                    .unwrap()
            },
            |previous| previous.update_order,
        );
        actor.authored_handle = None;
        if !self.actor_order.contains(&id) {
            self.actor_order.push(id);
        }
        match self.actors.insert(id, actor) {
            Some(previous) if previous.sampled_field_model.is_some() => {
                self.retained_field_models.entry(id).or_insert(previous);
            }
            None => {
                self.retained_field_models.remove(&id);
            }
            Some(_) => {}
        }
    }
    pub(crate) fn sync_actor_order(&mut self) {
        self.actor_order.retain(|id| self.actors.contains_key(id));
        for &id in self.actors.keys() {
            if !self.actor_order.contains(&id) {
                self.actor_order.push(id);
            }
        }
        self.actor_order
            .sort_by_key(|id| self.actors[id].update_order);
        if let Some(index) = self
            .actor_order
            .iter()
            .position(|id| *id == self.controlled_actor)
        {
            self.actor_order[..=index].rotate_right(1);
        }
    }
    pub fn random(&mut self) -> u32 {
        // Scene state owns the random seed, independent of rendering.
        random(&mut self.random_state)
    }
    pub fn blocked_by_movie(&self) -> bool {
        self.movie
            .as_ref()
            .is_some_and(|movie| movie.operation.is_pending())
    }
    pub fn brightness(&self) -> f32 {
        1. - self.fade.as_ref().map_or(255., |f| f.alpha(self.tick)) as u8 as f32 / 255.
    }
    pub(crate) fn actor_is_moving(&self, id: i32) -> bool {
        if let Some(scene) = &self.skit {
            return scene
                .portraits
                .values()
                .find(|p| p.id == id)
                .is_some_and(|p| p.motion.is_some());
        }
        self.actors
            .get(&id)
            .is_some_and(|actor| actor.motion.is_some())
    }
    pub fn actor_for_resource(&self, resource: u32) -> Option<&Actor> {
        self.actors.values().find(|a| a.resource == Some(resource))
    }
}

/// Random stream shared by field effects and stat growth.
pub fn random(state: &mut u32) -> u32 {
    *state = state.wrapping_mul(0x41c64e6d).wrapping_add(0x3039);
    (*state >> 16) & 0x7fff
}

#[derive(Debug, Clone)]
pub struct Fade {
    pub start_tick: u32,
    pub duration: u32,
    pub from: f32,
    pub to: f32,
    pub white: bool,
}

/// Native transition mode 4 freezes the preceding field image, then reveals
/// the live scene beneath it. Its first presentation retains full opacity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneDissolve {
    pub start_tick: u32,
    pub duration: u32,
}
impl SceneDissolve {
    pub fn alpha(&self, tick: u32) -> f32 {
        (255. - tick.saturating_sub(self.start_tick) as f32 * 256. / self.duration.max(1) as f32)
            .max(0.)
    }
}
impl Fade {
    pub(crate) fn new(start_tick: u32, duration: u32, from: f32, target: f32, white: bool) -> Self {
        // Fade-out wakes the overlay at opacity one while retaining the rate
        // calculated from its previous opacity toward 256 (display clips at 255).
        let initial = if target > from && from as i32 == 0 {
            1.
        } else {
            from
        };
        Self {
            start_tick,
            duration: if duration == 0 { 10 } else { duration },
            from: initial,
            to: target + (initial - from),
            white,
        }
    }
    /// Commands see the preceding presentation, or an earlier command this update.
    pub(crate) fn before_update(&self, tick: u32) -> f32 {
        if tick <= self.start_tick {
            self.from
        } else {
            self.alpha(tick - 1)
        }
    }
    pub fn alpha(&self, tick: u32) -> f32 {
        if self.duration == 0 {
            return self.to.clamp(0., 255.);
        }
        // The controller advances before drawing, including its creation update.
        let elapsed = tick
            .checked_sub(self.start_tick)
            .map_or(0, |n| n.saturating_add(1));
        (self.from
            + (self.to - self.from) * elapsed.min(self.duration) as f32 / self.duration as f32)
            .clamp(0., 255.)
    }
}
#[derive(Debug, Clone)]
pub struct Overlay {
    /// Prepared image-bank handle; independent of the actor's absent 3D model.
    pub resource: u32,
    pub born: u32,
    pub size: [i32; 2],
    /// Tint and target alpha; `alpha` supplies the displayed alpha.
    pub rgba: [u8; 4],
    pub duration: u32,
    pub kind: OverlayKind,
}
#[derive(Debug, Clone)]
pub enum OverlayKind {
    Sprite(SpriteOverlay),
    LocationCaption { hold_ticks: u32 },
}
#[derive(Debug, Clone)]
pub struct SpriteOverlay {
    pub depth: i32,
    pub image: u8,
    pub scale: [f32; 3],
    /// Alpha units per game tick.
    pub alpha_step: f32,
    alpha: f32,
    drawn_alpha: u8,
}
impl SpriteOverlay {
    pub(crate) fn new(depth: i32, alpha: u8, duration: i32) -> Self {
        let immediate = matches!(duration, 0 | 1);
        Self {
            depth,
            image: 0,
            scale: [1.; 3],
            alpha_step: if immediate {
                0.
            } else {
                f32::from(alpha) / duration as f32
            },
            alpha: if immediate { f32::from(alpha) } else { 0. },
            drawn_alpha: if immediate { alpha } else { 0 },
        }
    }
    pub(crate) fn step(&mut self, target: u8) {
        self.drawn_alpha = self.alpha as u8;
        self.alpha += self.alpha_step;
        if self.alpha_step != 0. {
            if self.alpha >= f32::from(target) {
                self.alpha = f32::from(target);
                self.alpha_step = 0.;
            }
            if self.alpha < 0. {
                self.alpha = 0.;
                self.alpha_step = 0.;
            }
        }
    }
}
impl Overlay {
    pub fn alpha(&self, tick: u32) -> u8 {
        match &self.kind {
            OverlayKind::Sprite(sprite) => sprite.drawn_alpha,
            OverlayKind::LocationCaption { hold_ticks } => {
                let fade = tick.saturating_sub(self.born).saturating_sub(*hold_ticks);
                self.rgba[3].saturating_sub(fade.saturating_mul(4).min(255) as u8)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Actor;

    #[test]
    fn battle_event_walk_uses_the_same_facing_as_script_placement() {
        for (target, script, battle) in [
            ([0., 0., -100.], 270., 0.),
            ([0., 0., 100.], 90., 180.),
            ([100., 0., 0.], 0., 90.),
            ([-100., 0., 0.], 180., 270.),
        ] {
            let mut actor = Actor::new(17, [0.; 3]);
            actor.motion = Some(super::ActorMotion { target, speed: 2. });
            actor.step_motion(true);
            assert_eq!(actor.target_heading, script);
            assert_eq!(
                crate::battle_event::battle_heading(actor.target_heading),
                battle
            );
        }
    }

    #[test]
    fn half_turn_animation_matches_the_first_heading_step() {
        for (start, target, direction, next_heading) in [
            (180., 0., 1., 185.),
            (0., 180., -1., 355.),
            (90., -90., 1., 95.),
            (-180., 0., -1., 175.),
        ] {
            let mut actor = Actor::new(4, [0.; 3]);
            actor.heading = start;
            actor.target_heading = target;
            assert_eq!(actor.turn_direction(), direction);
            actor.step_heading(false, false);
            assert_eq!(actor.heading, next_heading);
        }
    }
}
