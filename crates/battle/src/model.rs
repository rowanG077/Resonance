//! Scene-owned model playback with animation curves shared by the field renderer.
mod player;
pub(crate) use player::UpdatePhase;
pub use player::{CommonPose, ModelRequest, Models, Pose};
mod effect;
use crate::prelude::*;
pub use effect::{
    EffectModelAttachment, EffectModelDefinition, EffectModelFrame, EffectModelParent,
    PreparedEffectModel,
};
use resonance_content::animation::pose;
use resonance_content::battle_action::valid_animation_rate;
mod secondary;
mod weapon;
use crate::{
    ActorAvailability, MeleeAnchor, ResourceId,
    action::{finite, nonnegative},
};
use resonance_content::animation::{Bone, Matrix, Motion, Skeleton};
use resonance_content::battle_profile::ProfileBody;
use resonance_content::secondary_motion::{Chain, Simulation};
use weapon::Tracks;
pub use weapon::{
    WeaponAttachment, WeaponDefinition, WeaponFrame, WeaponLayerDefinition, WeaponPlayback,
    WeaponSlot, WeaponTextureAnimation, WeaponTextureFrame,
};

/// One presentation visit shared by the body and every equipment layer.
/// A scene supplies an absolute sample. Combat clocks can be held independently.
#[derive(Clone, Copy)]
struct DrawClocks {
    pose: bool,
    effects: bool,
    carried: bool,
    secondary: bool,
    scene: Option<(ModelSample, f32)>,
}

impl DrawClocks {
    fn together(advance: bool) -> Self {
        Self {
            pose: advance,
            effects: advance,
            carried: advance,
            secondary: advance,
            scene: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct DrawMovement {
    /// Draw root and secondary-motion origin, in that order.
    origins: [[f32; 3]; 2],
    end: [f32; 3],
}

fn bone_center(world: Matrix, bone: Matrix) -> [f32; 3] {
    let [x, y, z, _] = bone[3];
    resonance_content::animation::transform_point(world, [x, y, z])
}

impl Models {
    /// An empty player has no roster bindings. Individual slots may still
    /// be absent in a bound roster after a failed optional asset load.
    pub(crate) fn is_empty(&self) -> bool {
        self.models.is_empty()
    }

    pub(crate) fn require(&self, message: &'static str) -> Result<&Self> {
        (!self.is_empty()).require(message)?;
        Ok(self)
    }

    pub(crate) fn require_mut(&mut self, message: &'static str) -> Result<&mut Self> {
        self.require(message)?;
        Ok(self)
    }

    fn get(&self, actor: ActorId) -> Option<&Model> {
        self.models.get(actor.index())?.as_ref()
    }

    fn get_mut(&mut self, actor: ActorId) -> Option<&mut Model> {
        self.models.get_mut(actor.index())?.as_mut()
    }

    pub(crate) fn motion_duration(&self, actor: ActorId, clip: u16) -> Option<f32> {
        let model = self.get(actor)?;
        model.duration(model.definition.binding(clip)).ok()
    }

    pub(crate) fn release_hosted_body(
        &mut self,
        actor: ActorId,
        hurt: [Option<MotionBinding>; 2],
    ) -> Result<()> {
        let model = self
            .get_mut(actor)
            .context("released participant has no model")?;
        for binding in hurt.into_iter().flatten() {
            model.duration(binding)?;
        }
        model.released_hurt = Some(hurt.map(|binding| binding.map(|binding| binding.clip)));
        model.world_override = None;
        Ok(())
    }

    /// Secondary motion drives contact anchors, so it always uses the unadjusted mark.
    pub(crate) fn set_unison_start(&mut self, actor: ActorId, mark: [f32; 3], draw_resolved: bool) {
        if let Some(model) = self.get_mut(actor) {
            model.next_draw_origin = Some((mark, draw_resolved));
        }
    }

    /// Draw the actor at its starting position and contact shake for this movement update.
    pub(crate) fn begin_draw_movement(&mut self, actors: &[Actor], update: u64) {
        self.draw_update = Some(update);
        for (slot, actor) in self.models.iter_mut().zip(actors) {
            if let Some(model) = slot {
                let shake = actor.reaction.hit_shake_offset();
                let origins = match model.next_draw_origin.take() {
                    Some((mark, true)) => [actor.position, mark],
                    Some((mark, false)) => [mark; 2],
                    None => [actor.position; 2],
                };
                model.draw_movement = Some(DrawMovement {
                    origins: origins.map(|root| std::array::from_fn(|i| root[i] + shake[i])),
                    end: actor.position,
                });
                for weapon in &mut model.weapons {
                    weapon.normal_draw_hidden = actor
                        .hidden_normal_weapons
                        .contains(&weapon.definition.slot);
                }
            }
        }
    }

    /// Offset from the simulation root to the displayed root, unless the actor relocated.
    pub(crate) fn draw_root_offset(&self, id: ActorId, position: [f32; 3]) -> Option<[f32; 3]> {
        let draw = self.get(id)?.draw_movement?;
        (draw.end == position).then(|| std::array::from_fn(|i| draw.origins[0][i] - draw.end[i]))
    }

    /// Remember the completed simulation position so scene relocations apply immediately.
    pub(crate) fn finish_draw_movement(&mut self, actors: &[Actor]) {
        for (slot, actor) in self.models.iter_mut().zip(actors) {
            if let Some(draw) = slot.as_mut().and_then(|model| model.draw_movement.as_mut()) {
                draw.end = actor.position;
            }
        }
    }

    /// Scene-owned placements supersede the last ordinary movement visit.
    pub(crate) fn clear_draw_movement(&mut self) {
        self.draw_update = None;
        for model in self.models.iter_mut().flatten() {
            model.draw_movement = None;
            model.next_draw_origin = None;
        }
    }

    pub(crate) fn placements(&self) -> impl Iterator<Item = Option<Matrix>> + '_ {
        self.models
            .iter()
            .map(|model| model.as_ref().map(|model| model.shown.world))
    }

    #[cfg(test)]
    pub(crate) fn body_placements(&self) -> Vec<Option<Matrix>> {
        self.placements().collect()
    }

    /// Separation combines the completed pose with its placement before movement.
    pub(crate) fn body_collision_points(
        &self,
        actor: ActorId,
        placement: Matrix,
    ) -> Option<Vec<([f32; 3], f32)>> {
        let model = self.get(actor)?;
        (!model.definition.body_spheres.is_empty())
            .then(|| model.body_points_at(placement, false).collect())
    }

    pub(crate) fn body_gap(
        &self,
        first_id: ActorId,
        first: &Actor,
        second_id: ActorId,
        second: &Actor,
    ) -> Option<f32> {
        self.gap((first_id, first), (second_id, second), false)
    }

    fn gap(
        &self,
        first: (ActorId, &Actor),
        second: (ActorId, &Actor),
        approach: bool,
    ) -> Option<f32> {
        let projected = approach && self.approach_geometry_active;
        let points = |(id, actor)| {
            let model = self.get(id)?;
            let placement = model.world_override.unwrap_or_else(|| world(actor));
            (!model.definition.body_spheres.is_empty())
                .then(|| model.body_points_at(placement, projected))
        };
        let (first, second) = (points(first)?, points(second)?);
        let mut gap = f32::INFINITY;
        for (a, radius) in first {
            for (b, other) in second.clone() {
                gap = gap.min((a[0] - b[0]).hypot(a[2] - b[2]) - radius - other);
            }
        }
        Some(if gap < 0. { 0.01 } else { gap })
    }

    /// Prepared artwork can be shared by a scene event without borrowing combat playback.
    pub fn definition(&self, actor: ActorId) -> Option<&Arc<ModelDefinition>> {
        Some(&self.get(actor)?.definition)
    }

    pub(crate) fn reception_points(
        &self,
        id: ActorId,
        actor: &Actor,
        placement: Option<Matrix>,
    ) -> Option<impl Iterator<Item = crate::geometry::HurtPoint> + '_> {
        let model = self.get(id)?;
        let spheres = model.definition.reception_spheres.as_ref()?;
        let world = placement.unwrap_or_else(|| world(actor));
        let scale = actor.body.scale;
        Some(spheres.iter().map(move |sphere| {
            let bone = model.shown.bones[usize::from(sphere.bone)];
            crate::geometry::HurtPoint {
                center: bone_center(world, bone),
                radius: sphere.radius / scale,
            }
        }))
    }

    pub(crate) fn weapon_hand(
        &self,
        actor: ActorId,
        slot: WeaponSlot,
        placement: Option<Matrix>,
    ) -> Option<[f32; 3]> {
        let model = self.get(actor)?;
        let attachment = match model.weapon(Some(slot)) {
            Some(weapon) => weapon.definition.attachment,
            None => Some(*model.definition.weapon_fallbacks.get(&slot.0)?),
        };
        let world = placement.unwrap_or(model.shown.world);
        Some(match attachment {
            Some(bone) => bone_center(world, model.shown.bones[usize::from(bone)]),
            None => resonance_content::animation::transform_point(world, [0.; 3]),
        })
    }

    pub(crate) fn anchor(&self, actor: ActorId, anchor: MeleeAnchor) -> Result<[f32; 3]> {
        self.anchor_at(actor, anchor, None)
    }

    /// Draw at this update's start position with the current pose, scale and heading.
    /// Contacts and projectiles continue to use their simulation placements.
    pub(crate) fn draw_anchor(&self, actor: ActorId, anchor: MeleeAnchor) -> Result<[f32; 3]> {
        let model = self.get(actor).context("missing effect model")?;
        let mut world = model.shown.world;
        if model.world_override.is_none() {
            if let Some(draw) = model.draw_movement {
                world[3][..3].copy_from_slice(&draw.origins[0]);
            }
            world[3][1] += model.shown.floor_lift(world);
        }
        self.anchor_at(actor, anchor, Some(world))
    }

    pub(crate) fn replacement_markers(
        &self,
        actor: ActorId,
        anchor: MeleeAnchor,
    ) -> Option<&[MeleeAnchor]> {
        let model = self.get(actor)?;
        model
            .replacement_markers
            .as_ref()?
            .get(&anchor)
            .map(Vec::as_slice)
    }

    pub(crate) fn anchor_at(
        &self,
        actor: ActorId,
        anchor: MeleeAnchor,
        body_placement: Option<Matrix>,
    ) -> Result<[f32; 3]> {
        let model = self.get(actor).context("missing melee model")?;
        let (world, bones, bone) = if anchor.resource == model.definition.resource {
            (
                body_placement.unwrap_or(model.shown.world),
                &model.shown.bones,
                usize::from(anchor.bone),
            )
        } else {
            let live = model.weapons.iter().find_map(|weapon| {
                weapon
                    .frames()
                    .find(|frame| frame.resource == anchor.resource)
                    .map(|frame| (weapon, frame, usize::from(anchor.bone)))
            });
            // Sample live markers directly, even when a spare changed slots.
            // A retained single attachment may still refer to the old weapon.
            let (weapon, frame, bone) = if let Some(live) = live {
                live
            } else {
                // A carried effect identifies its marker by resource and bone alone.
                if let Some(marker) = model
                    .replacement_markers
                    .iter()
                    .flatten()
                    .find(|(old, _)| old.resource == anchor.resource && old.bone == anchor.bone)
                    .and_then(|(_, markers)| markers.first())
                {
                    return self.anchor_at(actor, *marker, body_placement);
                }
                let original = model
                    .definition
                    .weapons
                    .iter()
                    .find(|weapon| weapon.primary_resource() == anchor.resource)
                    .context("missing melee weapon")?;
                let Some(weapon) = model.weapon(original.slot) else {
                    return original
                        .slot
                        .and_then(|slot| self.weapon_hand(actor, slot, body_placement))
                        .context("missing melee weapon");
                };
                let selected = original.layers[0]
                    .skeleton
                    .bones
                    .get(usize::from(anchor.bone))
                    .context("missing replaced melee bone")?;
                let bone = weapon.definition.layers[0]
                    .skeleton
                    .bones
                    .iter()
                    .position(|bone| bone.name == selected.name)
                    .context("replacement weapon has no matching melee bone")?;
                (
                    weapon,
                    weapon.frames().next().context("missing melee weapon")?,
                    bone,
                )
            };
            let world = body_placement
                .filter(|_| weapon.enabled)
                .map_or(frame.world, |placement| {
                    weapon.world_at(&model.shown, placement)
                });
            (world, &frame.bones, bone)
        };
        let bone = bones.get(bone).context("missing melee bone")?;
        let matrix = resonance_content::animation::multiply(world, *bone);
        Ok([matrix[3][0], matrix[3][1], matrix[3][2]])
    }
    /// Copies the current primary track without sampling or advancing it.
    /// This can differ from ModelFrame's retained drawing pose. Missing models
    /// have no observation; reading never binds an idle or consumes randomness.
    pub fn main_motion_observation(&self, actor: ActorId) -> Option<MotionClock> {
        Some(self.get(actor)?.animation.clock)
    }

    /// Read active subtree tracks without advancing or sampling them.
    #[cfg(feature = "test-support")]
    pub fn partial_motion_observations(
        &self,
        actor: ActorId,
    ) -> impl Iterator<Item = (u16, u16, f32)> + '_ {
        self.get(actor)
            .into_iter()
            .flat_map(|model| model.parts.iter())
            .map(|part| {
                (
                    part.bones[0],
                    part.animation.clock.clip,
                    part.animation.clock.frame,
                )
            })
    }

    #[cfg(test)]
    pub(crate) fn motion_blending(&self, actor: ActorId) -> bool {
        self.get(actor)
            .is_some_and(|model| model.animation.clock.blending())
    }

    /// Locomotion clocks use readiness after this update's pose visit.
    pub(crate) fn motion_ready_this_update(&self, actor: ActorId) -> bool {
        self.get(actor).is_none_or(|model| {
            let clock = &model.animation.clock;
            clock.blend_age.saturating_add(1) >= clock.blend
        })
    }

    pub(crate) fn down_pose_ready(&self, actor: ActorId) -> bool {
        self.get(actor).is_none_or(|model| {
            model.definition.reactions.down == Some(model.clip())
                && !model.animation.clock.blending()
        })
    }

    pub(crate) fn waiting_for_idle_pose(&self, actor: ActorId) -> bool {
        self.get(actor).is_some_and(|model| {
            model.definition.idle_motions[0]
                .is_some_and(|idle| idle != model.clip() && !model.motion_disabled(idle))
        })
    }
}

/// How the actor's body is drawn after defeat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefeatAppearance {
    Retain,
    Darken,
    Fade,
}

impl DefeatAppearance {
    pub fn for_profile(profile: &ProfileBody, side: crate::Side) -> Self {
        match (profile.death_motion, profile.traits.retain_defeated_body) {
            (0, false) => Self::Fade,
            (0, true) if side == crate::Side::Enemy => Self::Darken,
            _ => Self::Retain,
        }
    }
}

type SolePoint = (u16, [f32; 3]);

/// Clip keys are local to the model that owns them.
pub type Motions = BTreeMap<u16, Arc<Motion>>;

state_record! {
    #[derive(Debug, Clone)]
    pub struct ModelDefinition {
        /// Start a neutral, unequipped rig. Bind clips before calling validate_bindings.
        pub fn new(resource: ResourceId, skeleton: Skeleton, initial: Playback) -> Self {}

        pub tint: [u8; 4] = [64, 64, 64, 255],
        pub defeat_appearance: DefeatAppearance = DefeatAppearance::Retain,
        pub resource: ResourceId = resource,
        /// Skeleton and clips are validated together by the content loader.
        pub skeleton: Skeleton = skeleton,
        /// Authored body spheres, bound to this skeleton during preparation.
        pub body_spheres: Vec<BodySphere>,
        /// Joint-local sole positions for visual floor contact.
        pub sole_points: Option<Arc<[SolePoint]>>,
        /// Authored reception markers. None retains the collider for unprepared bodies.
        pub reception_spheres: Option<Vec<BodySphere>>,
        pub motions: Motions,
        pub secondary_motion: Vec<Chain>,
        /// Motion slots select indices in this costume's prepared chain list.
        pub pose_attractions: BTreeMap<u16, Vec<usize>>,
        pub initial: Playback = initial,
        /// Optional poses selected from native actor state.
        pub reactions: ReactionMotions,
        /// Ordinary idle and optional party low-health idle.
        pub idle_motions: [Option<u16>; 2],
        pub idle_expression: [u8; 4],
        pub active_expression: [u8; 4],
        /// Story-selected eyes take precedence over ordinary expressions and blinking.
        pub forced_eye_frame: Option<u8>,
        pub blinks: Vec<resonance_content::battle_profile::Blink>,
        /// Action-local body clips keep the original slot for linked weapon animations.
        pub weapon_motion_slots: BTreeMap<u16, u16>,
        /// Body attachment joints for slots that can equip a nonvisual weapon.
        pub weapon_fallbacks: BTreeMap<u8, u16>,
        /// Fitted alternatives, indexed by the same keys as the party inventory.
        pub equipment: BTreeMap<resonance_content::items::Key, Vec<Arc<WeaponDefinition>>>,
        pub weapons: Vec<Arc<WeaponDefinition>>,
        pub shadow: Option<ShadowDefinition>,
        /// Observe root translation independently of drawn-root movement.
        pub suppress_root_translation: [bool; 3],
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BodySphere {
    pub bone: u16,
    /// Prepared battle-space radius; model scale applies to the bone position.
    pub radius: f32,
}

// All optional reaction slots participate in binding validation, including
// the alternate hit and guard slots.
macro_rules! reaction_slots {
    ($($slot:ident: $role:ident),* ; $($policy:ident),* $(,)?) => {
        /// Common actor poses resolved by scene playback.
        #[derive(Debug, Clone, Copy, Default)]
        pub struct ReactionMotions {
            /// Start a replacement full-body blend from the currently sampled pose.
            pub blend_from_current_pose: bool,
            $(pub $slot: Option<u16>,)*
            $(pub $policy: Option<u16>,)*
            pub hurt: [Option<u16>; 2],
            pub guard: [Option<u16>; 2],
            pub chant_once: bool,
            pub chant_rate: f32,
            pub chant_loop_start: f32,
            /// Simulation updates held while blending into a rising hit reaction.
            pub rising_blend: u8,
            /// Simulation updates held while blending into a falling hit reaction.
            pub falling_blend: u8,
        }
        impl ReactionMotions {
            fn assigned(role: impl Fn(resonance_content::battle_motion::MotionRole) -> Option<u16>) -> Self {
                use resonance_content::battle_motion::MotionRole::*;
                Self { $($slot: role($role),)* ..Self::default() }
            }
            fn slots(self) -> impl Iterator<Item = Option<u16>> {
                [$(self.$slot,)* $(self.$policy,)*].into_iter().chain(self.hurt).chain(self.guard)
            }
        }
    }
}

reaction_slots! {
    walk: Walk, run: Run, jump: Jump, backstep: Backstep, taunt: Taunt, stopping: Stop,
    cast: Cast, stunned: Stunned, rising: Rising, falling: Falling, stagger_down: Defeated,
    stagger_get_up: Revival, down: Down, breakfall: Breakfall, airborne: Fall, landing: Landing;
    returning, chant, cast_recovery, get_up, defeated,
}

/// An explicit override is required on the body and every mapped layer.
/// The implicit alternate-hurt slot can be missing on any of them.
fn aerial_guard(profile: &ProfileBody, bank: &Motions, offset: u16) -> Result<Option<u16>> {
    let Some(guard) = profile.aerial_guard_motion else {
        return Ok(resonance_content::battle_motion::MotionRole::AlternateHurt
            .id()
            .checked_add(offset)
            .filter(|id| bank.contains_key(id)));
    };
    let clip = guard
        .checked_add(offset)
        .context("aerial guard motion overflow")?;
    let motion = bank
        .get(&clip)
        .with_context(|| format!("missing aerial guard motion {clip}"))?;
    Playback::valid_duration(motion.duration_frames)
        .require_with(|| format!("invalid duration for aerial guard motion {clip}"))?;
    Ok(Some(clip))
}

impl ModelDefinition {
    /// Only a story body has no combat clips. Its poses come from the scene.
    pub fn body(
        resource: ResourceId,
        skeleton: Skeleton,
        initial: Playback,
        profile: &ProfileBody,
        side: crate::Side,
        motions: Option<Motions>,
    ) -> Result<Self> {
        use resonance_content::battle_motion::MotionRole::{self, *};
        use resonance_content::battle_profile::RecoilWeight::{Grounded, Heavy};
        let mut body = Self::new(resource, skeleton, initial);
        let guard = match motions {
            Some(bank) => {
                body.motions = bank;
                aerial_guard(profile, &body.motions, 0)?
            }
            None => None,
        };
        body.defeat_appearance = DefeatAppearance::for_profile(profile, side);
        if profile.traits.body_motion_disabled {
            body.reactions.blend_from_current_pose = profile.traits.blend_from_current_pose;
            return Ok(body);
        }
        let enemy = side == crate::Side::Enemy;
        let clip = |id| body.motions.contains_key(&id).then_some(id);
        let role = |slot: MotionRole| clip(slot.id());
        let hurt = role(Hurt);
        let casting = &profile.casting;
        let fallback = if profile.traits.retain_defeated_body {
            Defeated
        } else {
            Hurt
        };
        body.idle_motions = [role(Idle), role(WeakIdle).filter(|_| !enemy)];
        body.reactions = ReactionMotions {
            hurt: if profile.traits.suppress_hurt_motion {
                [None; 2]
            } else {
                [hurt, role(AlternateHurt).or(hurt)]
            },
            guard: [role(Guard), guard],
            returning: role(if enemy { Walk } else { Run }),
            chant: role(Chant).or_else(|| role(Cast)),
            chant_once: casting.chant_once,
            chant_rate: casting.release.rate,
            chant_loop_start: casting.chant_loop_start,
            cast_recovery: casting.recovery_motion.and_then(|id| clip(u16::from(id))),
            rising_blend: 4,
            falling_blend: if matches!(profile.recoil_weight, Heavy | Grounded) {
                12
            } else {
                16
            },
            get_up: role(GetUp).or_else(|| role(Revival)),
            defeated: match profile.death_motion {
                0 => role(fallback),
                id => clip(u16::from(id)).or_else(|| role(fallback)),
            },
            blend_from_current_pose: profile.traits.blend_from_current_pose,
            ..ReactionMotions::assigned(role)
        };
        Ok(body)
    }

    pub fn binding(&self, clip: u16) -> MotionBinding {
        MotionBinding {
            model: self.resource,
            clip,
        }
    }

    pub fn body_anchor(&self, bone: u16) -> MeleeAnchor {
        MeleeAnchor {
            group: None,
            resource: self.resource,
            bone,
        }
    }

    /// Bind the names selected by an imported motion to this body's chains.
    pub fn bind_pose_attractions(
        &mut self,
        slot: u16,
        selected: &[String],
        source: &resonance_content::secondary_motion::Definition,
    ) -> Result<()> {
        source.validate_selection(selected)?;
        // A shared event motion can target costumes with different secondary chains.
        self.pose_attractions.remove(&slot);
        for (index, chain) in self.secondary_motion.iter().enumerate() {
            if selected.contains(&chain.name) {
                self.pose_attractions.entry(slot).or_default().push(index);
            }
        }
        Ok(())
    }

    fn pose_chains(&self, clip: u16) -> &[usize] {
        self.pose_attractions.get(&clip).map_or(&[], Vec::as_slice)
    }

    /// Validate the initial sample against the decoded motion before applying
    /// the authored end, which can span several cycles of the clip.
    pub fn action_pose(
        &self,
        pose: resonance_content::battle_action::ActionPose,
    ) -> Result<crate::AttackPose> {
        let duration = self.motion(pose.clip)?.duration_frames;
        let play = Playback::new(pose.clip, pose.start, pose.rate, pose.repeat);
        MotionClock::new(play, duration, pose.blend).with_context(|| {
            format!(
                "clip {} starts at {} of {duration} frames",
                pose.clip, pose.start
            )
        })?;
        if let Some(end) = pose.end {
            MotionClock::new(play, end, pose.blend)?;
        }
        pose.try_map(|clip| Ok(self.binding(clip)))
    }

    fn motion(&self, clip: u16) -> Result<&Motion> {
        self.motions
            .get(&clip)
            .map(Arc::as_ref)
            .context("unprepared battle motion")
    }

    /// Bind authored contacts to the initial loadout.
    pub fn contact_anchors(
        &self,
        attachments: &resonance_content::battle_action::ContactAttachments,
    ) -> Result<Vec<MeleeAnchor>> {
        self.contact_anchors_with_weapons(attachments, &self.weapons, |group| {
            anyhow::bail!("missing melee attachment group {group}")
        })
    }

    /// Resolve the selected rig and let its owner decide which empty slots are valid.
    pub fn contact_anchors_with_weapons(
        &self,
        attachments: &resonance_content::battle_action::ContactAttachments,
        weapons: &[Arc<WeaponDefinition>],
        missing_group: impl Fn(u8) -> Result<()>,
    ) -> Result<Vec<MeleeAnchor>> {
        use resonance_content::battle_action::ContactAttachments;
        let groups = match attachments {
            ContactAttachments::BodyJoint(name) => {
                let bone = self
                    .skeleton
                    .bones
                    .iter()
                    .position(|bone| &bone.name == name)
                    .with_context(|| format!("missing melee body joint {name}"))?;
                return Ok(vec![self.body_anchor(bone.try_into()?)]);
            }
            ContactAttachments::BodyBone(bone) => {
                (usize::from(*bone) < self.skeleton.bones.len())
                    .require_with(|| format!("missing melee body bone {bone}"))?;
                return Ok(vec![self.body_anchor(*bone)]);
            }
            ContactAttachments::Groups(groups) => groups,
            ContactAttachments::BodyCenter {} => {
                anyhow::bail!("body-centered contact has no model attachment")
            }
        };
        let markers = self.contact_groups(weapons.iter().map(Arc::as_ref));
        let mut anchors = Vec::new();
        for &group in groups {
            if let Some(selected) = markers.get(&group) {
                anchors.extend_from_slice(selected);
            } else {
                missing_group(group)?;
            }
        }
        Ok(anchors)
    }

    /// Find the body's and carried weapons' markers for one contact group.
    pub fn contact_group_anchors(&self, group: u8) -> Vec<MeleeAnchor> {
        self.contact_groups(self.weapons.iter().map(Arc::as_ref))
            .remove(&group)
            .unwrap_or_default()
    }

    fn contact_groups<'a>(
        &self,
        weapons: impl Iterator<Item = &'a WeaponDefinition> + Clone,
    ) -> BTreeMap<u8, Vec<MeleeAnchor>> {
        let mut groups = BTreeMap::<u8, Vec<MeleeAnchor>>::new();
        let mut collect = |resource, skeleton: &Skeleton, digit: usize, primary_group: u8| {
            for (bone, source) in skeleton.bones.iter().enumerate() {
                let name = source.name.as_bytes();
                if name.get(..2).is_some_and(|s| s.eq_ignore_ascii_case(b"at"))
                    && let Some(marker) = name.get(digit).and_then(|c| c.checked_sub(b'0'))
                {
                    let group = if marker == 0 { primary_group } else { marker };
                    groups.entry(group).or_default().push(MeleeAnchor {
                        group: Some(group),
                        resource,
                        bone: bone as u16,
                    });
                }
            }
        };
        collect(self.resource, &self.skeleton, 3, 0);
        for weapon in weapons.clone() {
            let Some(slot) = weapon.slot else {
                continue;
            };
            // Contact markers belong to the primary layer, not its outline.
            // Its primary marker group belongs to the equipped weapon slot.
            let primary = &weapon.layers[0];
            collect(primary.resource, &primary.skeleton, 2, slot.0);
        }
        for (&group, &bone) in &self.weapon_fallbacks {
            if !weapons
                .clone()
                .any(|weapon| weapon.slot == Some(WeaponSlot(group)))
            {
                groups.entry(group).or_insert_with(|| {
                    vec![MeleeAnchor {
                        group: Some(group),
                        resource: self.resource,
                        bone,
                    }]
                });
            }
        }
        groups
    }
    /// Validate the selected pose, secondary chains and attachment slots.
    pub fn validate_bindings(&self) -> Result<()> {
        let bones = self.skeleton.bones.len();
        let mut spheres = self
            .body_spheres
            .iter()
            .chain(self.reception_spheres.iter().flatten());
        spheres
            .all(|s| usize::from(s.bone) < bones && nonnegative(s.radius))
            .require("invalid battle body sphere")?;
        for &(bone, point) in self.sole_points.as_deref().unwrap_or_default() {
            (usize::from(bone) < bones && finite(point)).require("invalid sole point")?;
        }
        for chain in &self.secondary_motion {
            chain.validate(bones)?;
        }
        let has_motion = |clip: &u16| self.motions.contains_key(clip);
        let mut reactions = self.reactions.slots().chain(self.idle_motions).flatten();
        self.pose_attractions
            .iter()
            .all(|(clip, indices)| {
                has_motion(clip) && indices.iter().all(|&i| i < self.secondary_motion.len())
            })
            .require("invalid body pose attraction")?;
        reactions
            .all(|clip| has_motion(&clip))
            .require("missing battle reaction motion")?;
        self.shadow
            .is_none_or(|s| s.scale.is_finite())
            .require("invalid actor shadow scale")?;
        WeaponDefinition::validate_slots(&self.weapons)?;
        let play = self.initial;
        let motion = self
            .motions
            .get(&play.clip)
            .context("missing initial battle motion")?;
        MotionClock::new(play, motion.duration_frames, 0)?;
        Ok(())
    }
}

impl crate::Battle {
    pub(crate) fn body_gap(&self, first: ActorId, second: ActorId) -> f32 {
        self.posed_gap(first, second, false)
    }

    pub(crate) fn approach_body_gap(&self, first: ActorId, second: ActorId) -> f32 {
        self.posed_gap(first, second, true)
    }

    fn posed_gap(&self, first: ActorId, second: ActorId, approach: bool) -> f32 {
        let a = &self.actors[first];
        let b = &self.actors[second];
        self.models
            .gap((first, a), (second, b), approach)
            .unwrap_or_else(|| crate::control::capsule_gap(a, b))
    }

    pub fn set_models(&mut self, mut models: Models) {
        for (index, setup) in self.prepared.actor_setup.iter().enumerate() {
            if let Some(crate::EnemyBehavior::ActionWeapons(weapons)) = setup
                .enemy_decision
                .as_ref()
                .and_then(|decision| decision.behavior.as_ref())
                && let Some(model) = models.get_mut(ActorId(index as u8))
            {
                // These contacts are already bound to each attack's own rig.
                model.replacement_markers = None;
                if weapons.idle_group.is_none() {
                    model.update_primary_weapons(|weapon| weapon.enabled = false);
                }
            }
        }
        self.models = models;
    }

    pub fn models(&self) -> Option<&Models> {
        (!self.models.is_empty()).then_some(&self.models)
    }

    /// Contact sampling and drawing share one player and one advance per update.
    pub fn advance_models(
        &mut self,
        frame: &mut crate::BattleFrame,
        clock: crate::BattleClock,
        settle: bool,
    ) -> Result<()> {
        let release_actor = if clock == crate::BattleClock::SpellTransition {
            self.volleys
                .values()
                .find_map(|volley| volley.advancing_cast_pose(self))
        } else {
            None
        };
        self.models.advance_phase(
            frame,
            clock,
            settle,
            UpdatePhase::Complete(release_actor),
            &self.hosted_participants,
            None,
        )?;
        for model in &mut frame.models {
            model.visible &= !self.capture_hidden(model.actor);
            if let Some(host) = self.grounded_host(model.actor) {
                model.grounded_host = Some(host);
                model.sole_points = None;
            }
        }
        frame.place_attachments();
        for weapon in &mut frame.weapons {
            if self.capture_hidden(weapon.owner)
                || weapon.slot.is_some_and(WeaponSlot::is_primary)
                    && self.cast_hides_primary_weapons(weapon.owner)
            {
                weapon.visible = false;
                weapon.normal_draw_override = None;
            }
        }
        Ok(())
    }

    /// Read the simulation links before moving any drawings. Captors can
    /// follow another actor and may be drawn before or after their victim.
    fn grounded_host(&self, actor: ActorId) -> Option<GroundedHost> {
        let parent = |actor| {
            self.hosted_participants
                .iter()
                .find(|child| child.actor == actor)
                .map(|child| (child.host, Some(child.anchor.bone)))
                .or_else(|| {
                    self.placed_captor(actor)
                        .or_else(|| self.attached_defense_core(actor))
                        .map(|host| (host, None))
                })
        };
        let (host, joint) = parent(actor)?;
        if let Some(bone) = joint {
            return Some(GroundedHost::Joint(host, bone));
        }
        let mut source = host;
        for _ in 0..self.actors.len() {
            let Some((next, _)) = parent(source) else {
                return Some(GroundedHost::Lift { host, source });
            };
            source = next;
        }
        None
    }
}

pub use resonance_content::battle_profile::Shadow as ShadowDefinition;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct ActorShadowFrame {
    pub position: [f32; 3],
    /// Authored scale applied to the rendered body's animated footprint.
    pub scale: f32,
    pub color: [u8; 4],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionBinding {
    pub model: ResourceId,
    pub clip: u16,
}

state_record! {
    /// Values are native clip frames, independent of action age and simulation time.
    #[derive(Debug, Clone, Copy)]
    pub struct Playback {
        pub fn new(clip: u16, frame: f32, rate: f32, repeat: bool) -> Self {}

        pub clip: u16 = clip,
        pub frame: f32 = frame,
        pub rate: f32 = rate,
        pub repeat: bool = repeat,
    }
}

impl Playback {
    fn from_pose(clip: u16, pose: Pose) -> Self {
        Self::new(clip, pose.frame, pose.rate, pose.repeat)
    }

    /// A positive clip of at most two minutes at 30 Hz lets the clock advance
    /// at every supported playback rate.
    pub fn valid_duration(frames: f32) -> bool {
        frames > 0. && frames <= 30. * 120.
    }

    /// Predict a non-looping clip's completion with the same clock as Model.
    /// The starting update retains its sample. Rate requests run before each step.
    pub fn completion_tick(
        self,
        start: u16,
        end: f32,
        blend: u8,
        controls: &[(u16, f32)],
    ) -> Result<u16> {
        (!self.repeat && self.rate >= 0.).require("pose continuation requires a forward motion")?;
        let mut clock = MotionClock::new(self, end, blend)?;
        let mut changes = controls
            .iter()
            .skip_while(|(at, _)| *at <= start)
            .peekable();
        for at in start..u16::MAX {
            let tick = at + 1;
            while let Some(&(_, rate)) = changes.next_if(|(at, _)| *at == tick) {
                (rate >= 0. && valid_animation_rate(rate))
                    .require("invalid pose continuation rate")?;
                clock.rate = rate;
            }
            (clock.rate != 0. || changes.peek().is_some())
                .require("continued pose remains held")?;
            clock.step();
            if clock.finished {
                return Ok(tick);
            }
        }
        anyhow::bail!("pose continuation exceeds timeline limit")
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelMaterial {
    #[default]
    Normal,
    RedChannel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroundedHost {
    /// A hosted participant follows the complete rendered joint.
    Joint(ActorId, u16),
    /// Keep the direct host for attachment changes, but take the vertical
    /// correction from the actor whose soles touch the floor.
    Lift { host: ActorId, source: ActorId },
}

state_record! {
    #[derive(Debug, Clone, PartialEq)]
    pub struct ModelFrame {
        fn initial(actor: ActorId, definition: &ModelDefinition, placement: Matrix) -> Self {}

        pub actor: ActorId = actor,
        pub visible: bool = true,
        /// Defeat fades stop writing depth; authored body opacity does not.
        pub depth_write: bool = true,
        pub tint: [u8; 4] = definition.tint,
        pub material: ModelMaterial,
        /// Expression atlas frame indices for prepared profile channels.
        pub texture_layers: [u8; 4],
        /// Elapsed body presentation updates, independent of the current skeletal clip.
        pub texture_tick: u64,
        /// Model light position; None uses the prepared stage light.
        pub light: Option<[f32; 3]>,
        pub shadow: Option<ActorShadowFrame>,
        pub resource: ResourceId = definition.resource,
        pub clip: u16 = definition.initial.clip,
        pub frame: f32 = definition.initial.frame,
        pub blend_weight: f32 = 1.,
        pub root_translation: [f32; 3],
        pub world: Matrix = placement,
        /// Placement sampled by following particles before the completed body is drawn.
        pub particle_world: Matrix = placement,
        pub bones: Arc<resonance_content::animation::pose::Palette>,
        /// Prepared points shared with the renderer for interpolated poses.
        pub sole_points: Option<Arc<[SolePoint]>> = definition.sole_points.clone(),
        /// Vertical correction to remove before interpolating the draw position.
        pub sole_lift: f32,
        /// A carried actor follows the grounded host until release.
        pub grounded_host: Option<GroundedHost>,
    }
}

impl crate::BattleFrame {
    /// Rebuild attachments from the final pose, including between simulation ticks.
    pub fn place_attachments(&mut self) {
        // A joint's host is drawn first. A capture or arm can come first,
        // so its binding names the root whose lift is already known.
        for index in 0..self.models.len() {
            let Some(binding) = self.models[index].grounded_host else {
                continue;
            };
            let (source, joint) = match binding {
                GroundedHost::Joint(actor, bone) => (actor, Some(bone)),
                GroundedHost::Lift { source, .. } => (source, None),
            };
            let Some(host) = self.models.iter().find(|m| m.actor == source) else {
                continue;
            };
            let lift = host.sole_lift;
            let world = joint.map(|bone| WeaponAttachment::Bone(bone).world(host));
            let child = &mut self.models[index];
            if let Some(world) = world {
                child.world = world;
            } else {
                child.world[3][1] += lift - child.sole_lift;
            }
            child.sole_lift = lift;
        }
        place_weapons(&mut self.weapons, &self.models);
    }
}

fn place_weapons(weapons: &mut [WeaponFrame], models: &[ModelFrame]) {
    for weapon in weapons {
        if let Some(attachment) = weapon.attachment
            && let Some(owner) = models.iter().find(|m| m.actor == weapon.owner)
        {
            weapon.world = attachment.world(owner);
        }
    }
}

impl ModelFrame {
    fn place_for_draw(&mut self, offset: [f32; 3]) {
        for (coordinate, delta) in self.world[3].iter_mut().zip(offset) {
            *coordinate += delta;
        }
        self.ground_soles();
    }

    /// Raise only the drawing before placing attached equipment. A straightening
    /// leg can cross the floor even between two grounded animation samples.
    pub fn ground_soles(&mut self) {
        self.sole_lift = self.floor_lift(self.world);
        self.world[3][1] += self.sole_lift;
    }

    fn floor_lift(&self, world: Matrix) -> f32 {
        let mut lift = 0_f32;
        for &(bone, point) in self.sole_points.as_deref().unwrap_or_default() {
            use resonance_content::animation::transform_point;
            let local = transform_point(self.bones[usize::from(bone)], point);
            let height = transform_point(world, local)[1];
            lift = lift.max(-height);
        }
        lift
    }
}

state_record! {
    /// The selected motion and its progress. A retained drawing can still
    /// show the outgoing sample while this clock owns its replacement.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct MotionClock {
        fn new(play: Playback, end: f32, blend: u8) -> Result<Self> {
            (Playback::valid_duration(end)
                    && (0. ..=end).contains(&play.frame)
                    && valid_animation_rate(play.rate)).require("invalid battle animation interval or rate")?;
        }

        /// Requested slot remains observable when an alias supplies the artwork.
        pub clip: u16 = play.clip,
        bound: u16 = play.clip,
        pub frame: f32 = play.frame,
        pub end: f32 = end,
        pub loop_start: f32 = play.frame,
        pub rate: f32 = play.rate,
        pub repeat: bool = play.repeat,
        pub stopped: bool,
        pub finished: bool,
        blend: u8 = blend,
        pub(crate) blend_age: u8,
        advance_during_blend: bool,
    }
}

impl MotionClock {
    /// Validate the complete interval before replacing any visible track. A
    /// linked component has its own duration, even when it shares this pose.
    fn selected(clip: u16, duration: f32, pose: Pose) -> Result<Self> {
        let mut clock = Self::new(Playback::from_pose(clip, pose), duration, pose.blend)?;
        if let Some(end) = pose.end {
            clock.end_at(end)?;
        }
        clock.loop_start = pose.loop_start.max(pose.frame);
        (clock.loop_start <= clock.end).require("invalid battle animation loop start")?;
        Ok(clock)
    }

    fn end_at(&mut self, end: f32) -> Result<()> {
        // Playback intervals may span more than one cycle of their motion curves.
        (Playback::valid_duration(end) && self.frame <= end)
            .require("invalid battle animation interval or rate")?;
        self.end = end;
        Ok(())
    }

    fn playback(&self, clip: u16) -> Playback {
        Playback::new(clip, self.frame, self.rate, self.repeat)
    }

    fn blending(&self) -> bool {
        self.blend > 1 && self.blend_age < self.blend
    }

    /// Projection and actual playback must agree on replacements and holds.
    /// A one-update blend explicitly replaces the current sample. Longer
    /// blends retain the outgoing sample until their first advancing visit.
    fn sample_step(&mut self, pending: bool, advance: bool) -> Option<(f32, bool)> {
        if pending {
            return (self.blend == 1).then_some((1., false));
        }
        let blending = self.blending();
        advance.then(|| (self.step(), blending))
    }

    fn step(&mut self) -> f32 {
        let weight = if self.blending() {
            self.blend_age += 1;
            let weight = f32::from(self.blend_age) / (f32::from(self.blend) + 1.);
            if !self.advance_during_blend {
                return weight;
            }
            weight
        } else {
            1.
        };
        if !self.stopped {
            let frame = self.frame + self.rate;
            let lower = if self.repeat { self.loop_start } else { 0. };
            let end = self.end;
            self.frame = if frame < (if self.rate < 0. { lower } else { 0. }) || frame > end {
                self.finished = true;
                if self.repeat && lower < end {
                    lower + (frame - lower).rem_euclid(end - lower)
                } else {
                    self.stopped = !self.repeat;
                    frame.clamp(lower, end)
                }
            } else {
                frame
            };
        }
        weight
    }
}

/// Partial poses hand off one joint at a time. Its displayed value, last authored
/// blend source and the supplying clip must travel together, even across a hold.
#[derive(Debug, Clone, Copy)]
struct JointSample {
    pose: pose::BonePose,
    baseline: pose::BonePose,
    clip: u16,
    secondary: bool,
    /// Missing tracks keep the last authored baseline until the chain resumes.
    resuming: bool,
}

state_record! {
    /// A model's animation clock and retained local pose, independent of its owner.
    #[derive(Debug, Clone)]
    struct AnimatedPose {
        fn new(
            skeleton: &Skeleton,
            motion: &Motion,
            play: Playback,
            chains: &[Chain],
        ) -> Result<Self> {
            let mut clock = MotionClock::new(play, motion.duration_frames, 0)?;
            // Initial phase is not the loop origin (entry randomization supplies it).
            clock.loop_start = 0.;
            let mut local: Vec<_> = pose::sample(skeleton, motion, play.frame)?
                .into_iter()
                .map(|pose| JointSample {
                    pose, baseline: pose, clip: play.clip, secondary: false, resuming: false,
                })
                .collect();
            for joint in chains.iter().flat_map(|chain| &chain.joints) {
                local[usize::from(joint.node)].secondary = true;
            }
        }

        clock: MotionClock = clock,
        /// Mapped body layers that sample alongside the main pose.
        linked_body: bool,
        local: Vec<JointSample> = local,
        pending_sample: bool,
    }
}

impl AnimatedPose {
    fn finished_this_update(&self, advance: bool) -> bool {
        let mut clock = self.clock;
        clock.sample_step(self.pending_sample, advance);
        clock.finished
    }

    fn start(&mut self, clock: MotionClock) {
        self.clock = clock;
        self.pending_sample = true;
    }

    fn start_blend(&mut self, clock: MotionClock, from_current: bool) {
        if from_current && clock.blending() {
            // Simulated chains resume from their last authored targets.
            for joint in &mut self.local {
                if !joint.secondary {
                    joint.baseline = joint.pose;
                }
            }
        }
        self.start(clock);
    }

    fn uses_pose_target(&self, bone: usize, selected: Option<&ModelDefinition>) -> bool {
        self.local[bone].secondary
            && !self.local[bone].resuming
            && selected.is_some_and(|definition| {
                definition.pose_chains(self.clock.bound).iter().any(|&i| {
                    definition.secondary_motion[i]
                        .joints
                        .iter()
                        .any(|j| usize::from(j.node) == bone)
                })
            })
    }

    fn sample_slot(&mut self, definition: &ModelDefinition, advance: bool) -> Result<Option<f32>> {
        self.visit(
            &definition.skeleton,
            definition.motion(self.clock.bound)?,
            Some(definition),
            advance,
        )
    }

    fn visit(
        &mut self,
        skeleton: &Skeleton,
        motion: &Motion,
        selected: Option<&ModelDefinition>,
        advance: bool,
    ) -> Result<Option<f32>> {
        let pending = std::mem::take(&mut self.pending_sample);
        if let Some((weight, blending)) = self.clock.sample_step(pending, advance) {
            self.sample(skeleton, motion, weight, blending, selected)?;
            return Ok(Some(weight));
        }
        Ok(pending.then(|| {
            if self.clock.blending() {
                f32::from(self.clock.blend_age) / f32::from(self.clock.blend)
            } else {
                1.
            }
        }))
    }

    fn sample(
        &mut self,
        skeleton: &Skeleton,
        motion: &Motion,
        weight: f32,
        blending: bool,
        selected: Option<&ModelDefinition>,
    ) -> Result<()> {
        // A replacement keeps the outgoing pose until its blend advances.
        if blending && weight == 0. {
            self.pending_sample = false;
            return Ok(());
        }
        // The same sparse sample feeds body, equipment and effect rigs. A failed
        // sample cannot alter any of the displayed transforms or blend history.
        for (bone, sample) in pose::sample(skeleton, motion, self.clock.frame)?
            .into_iter()
            .enumerate()
        {
            let pose = self.blend_bone(sample, bone, weight, blending, selected);
            let joint = &mut self.local[bone];
            joint.pose = pose;
            if selected.is_some() && weight > 0. {
                joint.clip = self.clock.bound;
            }
            if (selected.is_some() || self.linked_body) && joint.secondary && !sample.has_track() {
                joint.resuming = true;
            } else if !blending {
                joint.baseline = pose;
                joint.resuming = false;
            }
        }
        self.pending_sample = false;
        Ok(())
    }

    fn blend_bone(
        &self,
        mut sample: pose::BonePose,
        bone: usize,
        weight: f32,
        blending: bool,
        selected: Option<&ModelDefinition>,
    ) -> pose::BonePose {
        let from = &self.local[bone];
        if !sample.has_track() && from.secondary {
            // The solver needs its rest target from the first sampled blend frame.
            return sample;
        }
        if !blending || self.uses_pose_target(bone, selected) {
            sample.retain_unwritten(from.pose);
            sample
        } else if sample.has_track() {
            sample.blended(from.baseline.value().mix(sample.value(), weight))
        } else {
            from.pose
        }
    }

    fn projected_bone(
        &self,
        definition: &ModelDefinition,
        bone: usize,
        advance: bool,
    ) -> Result<pose::BonePose> {
        let motion = definition.motion(self.clock.bound)?;
        let mut clock = self.clock;
        let Some((weight, blending)) = clock.sample_step(self.pending_sample, advance) else {
            return Ok(self.local[bone].pose);
        };
        let track = motion
            .tracks
            .iter()
            .find(|track| usize::from(track.bone) == bone);
        let sampled = pose::sample_bone(definition.skeleton.bones[bone].bind, track, clock.frame)?;
        Ok(self.blend_bone(sampled, bone, weight, blending, Some(definition)))
    }

    /// Equipment and effects both render an optional animated rig. Unbound
    /// layers use the skeleton's bind pose and have no root suppression.
    fn palette(
        skeleton: &Skeleton,
        animation: Option<&Self>,
        chains: &[Chain],
        simulations: &mut [Simulation],
        placement: secondary::Placement,
        advance: bool,
    ) -> Result<pose::Palette> {
        let mut palette = if let Some(animation) = animation {
            pose::Palette::from_bones(skeleton, animation.local.iter().map(|joint| joint.pose))?
        } else {
            pose::Palette::bind(skeleton)?
        };
        secondary::apply(chains, simulations, &mut palette, placement, advance, None)?;
        Ok(palette)
    }
}

// A short closing/opening cycle every four seconds; stagger actors by a third second.
const BLINK_PERIOD_TICKS: u32 = 240;
const BLINK_FRAME_TICKS: u32 = 2;
const BLINK_STAGGER_TICKS: u32 = 20;

#[derive(Debug, Clone)]
struct PosePart {
    bones: Vec<u16>,
    animation: AnimatedPose,
}

state_record! {
    #[derive(Debug, Clone)]
    pub(crate) struct Model {
        fn initial(
            definition: Arc<ModelDefinition>, actor_id: ActorId, actor: &Actor,
        ) -> Result<Self> {
            actor.body.validate()?;
            definition.validate_bindings()?;
            let play = definition.initial;
            let animation = AnimatedPose::new(
                &definition.skeleton,
                &definition.motions[&play.clip],
                play,
                &definition.secondary_motion,
            )?;
            let shown = ModelFrame::initial(actor_id, &definition, world(actor));
            let approach_centers = vec![[0.; 3]; definition.body_spheres.len()];
            let secondary = vec![Default::default(); definition.secondary_motion.len()];
        }

        pub definition: Arc<ModelDefinition> = definition,
        motion_aliases: BTreeMap<u16, Option<u16>>,
        blink_ticks: u32 = (actor_id.index() as u32 * BLINK_STAGGER_TICKS) % BLINK_PERIOD_TICKS,
        animation: AnimatedPose = animation,
        parts: Vec<PosePart>,
        bone_scales: Vec<(u16, [f32; 3])>,
        secondary: Vec<Simulation> = secondary,
        /// Sampled body pose used by attached artwork.
        pub shown: ModelFrame = shown,
        approach_centers: Vec<[f32; 3]> = approach_centers,
        weapons: Vec<weapon::Weapon>,
        saved_weapons: Option<player::SavedWeapons>,
        replacement_markers: Option<BTreeMap<MeleeAnchor, Vec<MeleeAnchor>>> =
            Some(BTreeMap::new()),
        in_results: bool,
        #[cfg(feature = "test-support")]
        fixture_defeated_hidden: bool,
        tint_flash: Option<[u8; 3]>,
        defeat_alpha: Option<u8>,
        hit_stopped: bool,
        /// Additional haste visits reuse the eligibility of the ordinary pose visit.
        pose_eligible: bool,
        outgoing_pose_finished: bool,
        preserve_pose_update: Option<u64>,
        world_override: Option<Matrix>,
        draw_movement: Option<DrawMovement>,
        next_draw_origin: Option<([f32; 3], bool)>,
        released_hurt: Option<[Option<u16>; 2]>,
        idle_pose_delay: Option<u8> = Some(0),
        /// Immutable pre-dynamics result shared across draw passes and predictions.
        palette: Option<Arc<pose::Palette>>,
    }
}

impl Model {
    fn clip(&self) -> u16 {
        self.animation.clock.clip
    }

    fn bone_animation<'a>(
        body: &'a AnimatedPose,
        parts: &'a [PosePart],
        bone: u16,
    ) -> &'a AnimatedPose {
        parts
            .iter()
            .find(|part| part.bones.binary_search(&bone).is_ok())
            .map_or(body, |part| &part.animation)
    }

    fn projected_bone(&self, bone: u16, advance: bool) -> Result<Matrix> {
        let index = usize::from(bone);
        let animation = Self::bone_animation(&self.animation, &self.parts, bone);
        let mut local = animation
            .projected_bone(&self.definition, index, advance)?
            .value();
        if let Some((_, scale)) = self.bone_scales.iter().rev().find(|(id, _)| *id == bone) {
            local = local.with_scale(*scale);
        }
        if bone == 0 {
            local.suppress_translation(self.definition.suppress_root_translation);
        }
        let local = local.matrix();
        Ok(
            if let Some(parent) = self.definition.skeleton.bones[index].parent {
                resonance_content::animation::multiply(self.projected_bone(parent, advance)?, local)
            } else {
                local
            },
        )
    }

    fn body_points_at(
        &self,
        world: Matrix,
        projected: bool,
    ) -> impl Iterator<Item = ([f32; 3], f32)> + Clone + '_ {
        self.definition
            .body_spheres
            .iter()
            .enumerate()
            .map(move |(i, sphere)| {
                let center = if projected {
                    self.approach_centers[i]
                } else {
                    bone_center(world, self.shown.bones[usize::from(sphere.bone)])
                };
                (center, sphere.radius)
            })
    }

    /// Retain shadow appearance; the renderer supplies the drawn body's footprint.
    pub(crate) fn sample_shadow(&mut self, actor: &Actor) {
        self.shown.shadow = self
            .definition
            .shadow
            .filter(|_| actor.body_top() > 0.)
            .map(|shadow| {
                let altitude = (1. - actor.position[1] / 800.).max(0.25);
                ActorShadowFrame {
                    position: [actor.position[0], 1.1, actor.position[2]],
                    scale: shadow.scale * altitude,
                    color: shadow.color,
                }
            });
    }

    pub fn new(definition: Arc<ModelDefinition>, actor_id: ActorId, actor: &Actor) -> Result<Self> {
        let mut model = Self::initial(definition, actor_id, actor)?;
        model.set_expression(model.definition.idle_expression);
        let advance = actor.availability != ActorAvailability::Petrified;
        model.step(actor, advance)?;
        // Shadow appearance is available with the first drawn pose.
        model.sample_shadow(actor);
        model.weapons = model
            .definition
            .weapons
            .iter()
            .map(|definition| {
                let mut component = weapon::Weapon::new(Arc::clone(definition), &model.shown)?;
                if definition.is_body() {
                    component.step(&model.shown, advance)?;
                }
                Ok(component)
            })
            .collect::<Result<_>>()?;
        Ok(model)
    }

    fn play(&mut self, binding: MotionBinding, pose: Pose) -> Result<()> {
        self.start_pose(binding, pose, false, None)
    }

    fn weapon_motion_slot(&self, clip: u16) -> u16 {
        self.definition
            .weapon_motion_slots
            .get(&clip)
            .copied()
            .unwrap_or(clip)
    }

    /// Stage the body and every mapped layer before replacing any pose. A
    /// command may sample its predecessor first, once per draw visit.
    fn start_pose(
        &mut self,
        binding: MotionBinding,
        pose: Pose,
        keep_parts: bool,
        outgoing: Option<&mut bool>,
    ) -> Result<()> {
        if self.motion_disabled(binding.clip) {
            return Ok(());
        }
        let (bound, duration) = self.resolve_motion(binding, "empty battle motion")?;
        if !keep_parts && !pose.restart && self.clip() == binding.clip {
            return Ok(());
        }
        let mut clock = MotionClock::selected(binding.clip, duration, pose)?;
        clock.bound = bound;
        let slot = self.weapon_motion_slot(binding.clip);
        let layers = weapon::Weapon::stage(&self.weapons, slot, duration, pose)?;
        if let Some(advance) = outgoing {
            self.advance_outgoing(advance)?;
        }
        if !keep_parts && !self.parts.is_empty() {
            self.animation.local = self.composed_local();
            self.parts.clear();
        }
        let from_current = self.definition.reactions.blend_from_current_pose;
        self.animation.start_blend(clock, from_current);
        weapon::Weapon::apply(&mut self.weapons, layers, from_current);
        Ok(())
    }

    fn play_part(&mut self, binding: MotionBinding, pose: Pose, bones: Vec<u16>) -> Result<()> {
        if self.motion_disabled(binding.clip) {
            return Ok(());
        }
        (!bones.is_empty()
            && bones.windows(2).all(|pair| pair[0] < pair[1])
            && bones
                .iter()
                .all(|&bone| usize::from(bone) < self.definition.skeleton.bones.len()))
        .require("invalid partial-pose bone mask")?;
        let (bound_clip, duration) = self.resolve_motion(binding, "empty partial motion")?;
        pose.end
            .is_none_or(|end| end <= duration)
            .require("partial-pose end exceeds motion")?;
        let mut clock = MotionClock::selected(binding.clip, duration, pose)?;
        clock.bound = bound_clip;
        clock.advance_during_blend = true;
        let part = PosePart {
            bones,
            animation: AnimatedPose {
                clock,
                linked_body: false,
                local: self.composed_local(),
                pending_sample: true,
            },
        };
        if let Some(previous) = self
            .parts
            .iter_mut()
            .find(|previous| previous.bones == part.bones)
        {
            *previous = part;
        } else {
            self.parts.push(part);
        }
        Ok(())
    }

    /// Projection, secondary motion and pose replacement must see the same
    /// source on overlapping masks. Earlier prepared parts have precedence.
    fn displayed_joint(&self, bone: usize) -> &JointSample {
        &Self::bone_animation(&self.animation, &self.parts, bone as u16).local[bone]
    }

    fn displayed_joints(&self) -> impl Iterator<Item = &JointSample> {
        (0..self.animation.local.len()).map(|bone| self.displayed_joint(bone))
    }

    fn composed_local(&self) -> Vec<JointSample> {
        let mut local: Vec<_> = self.displayed_joints().copied().collect();
        for &(bone, scale) in &self.bone_scales {
            let value = &mut local[usize::from(bone)].pose;
            *value = value.with_value(value.value().with_scale(scale));
        }
        local
    }

    pub(crate) fn set_bone_scales(&mut self, scales: Vec<(u16, [f32; 3])>) -> Result<()> {
        scales
            .iter()
            .all(|&(bone, scale)| {
                usize::from(bone) < self.definition.skeleton.bones.len()
                    && scale.into_iter().all(nonnegative)
            })
            .require("invalid persistent bone scale")?;
        self.bone_scales = scales;
        Ok(())
    }

    fn weapon(&self, slot: Option<WeaponSlot>) -> Option<&weapon::Weapon> {
        self.weapons.iter().find(|weapon| weapon.slot() == slot)
    }

    fn weapon_mut(&mut self, slot: Option<WeaponSlot>) -> Option<&mut weapon::Weapon> {
        self.weapons.iter_mut().find(|weapon| weapon.slot() == slot)
    }

    fn carried_track(&mut self, slot: WeaponSlot) -> Result<&mut weapon::Weapon> {
        self.weapon_mut(Some(slot))
            .context("unprepared carried animation slot")
    }

    fn hurt_clip(&self, alternate: bool) -> Option<u16> {
        self.released_hurt.unwrap_or(self.definition.reactions.hurt)[usize::from(alternate)]
            .filter(|&clip| !self.motion_disabled(clip))
    }

    fn resolve_clip(&self, clip: u16) -> Option<u16> {
        self.motion_aliases
            .get(&clip)
            .copied()
            .unwrap_or(Some(clip))
    }

    fn set_motion_aliases(&mut self, aliases: BTreeMap<u16, Option<u16>>) {
        let parts = self.parts.iter_mut().map(|part| &mut part.animation.clock);
        for clock in std::iter::once(&mut self.animation.clock).chain(parts) {
            if let Some(clip) = aliases
                .get(&clock.clip)
                .copied()
                .unwrap_or(Some(clock.clip))
            {
                clock.bound = clip;
            }
        }
        self.motion_aliases = aliases;
    }

    fn motion_disabled(&self, clip: u16) -> bool {
        self.motion_aliases.get(&clip) == Some(&None)
    }

    pub fn hurt(&mut self, alternate: bool) -> Result<()> {
        let Some(clip) = self.hurt_clip(alternate) else {
            return Ok(());
        };
        self.play(self.definition.binding(clip), Pose::default())
    }

    pub fn duration(&self, binding: MotionBinding) -> Result<f32> {
        self.resolve_motion(binding, "empty battle motion")
            .map(|(_, duration)| duration)
    }

    fn resolve_motion(&self, binding: MotionBinding, missing: &'static str) -> Result<(u16, f32)> {
        (binding.model == self.definition.resource)
            .require("motion belongs to another battle model")?;
        let clip = self.resolve_clip(binding.clip).context(missing)?;
        Ok((clip, self.definition.motion(clip)?.duration_frames))
    }

    fn set_expression(&mut self, mut layers: [u8; 4]) {
        if let Some(eyes) = self.definition.forced_eye_frame {
            layers[0] = eyes;
        }
        self.shown.texture_layers = layers;
    }

    pub(crate) fn render_frame(&self, actor: &Actor) -> ModelFrame {
        let mut frame = self.shown.clone();
        let blink_start = BLINK_PERIOD_TICKS - 3 * BLINK_FRAME_TICKS;
        if actor.available() && self.blink_ticks >= blink_start {
            for blink in &self.definition.blinks {
                if blink.channel == 0 && self.definition.forced_eye_frame.is_some() {
                    continue;
                }
                if let Some(expression) = frame.texture_layers.get_mut(usize::from(blink.channel))
                    && !blink.excluded_expressions.contains(expression)
                {
                    let stage = (self.blink_ticks - blink_start) / BLINK_FRAME_TICKS;
                    *expression = match stage {
                        1 => blink.frames[1],
                        _ => blink.frames[0],
                    };
                }
            }
        }
        frame
    }

    pub(crate) fn weapon_frames(&self) -> Vec<WeaponFrame> {
        self.weapons
            .iter()
            .flat_map(|weapon| weapon.frames().cloned())
            .collect()
    }

    pub(crate) fn weapon_visible(&mut self, slot: Option<WeaponSlot>, visible: bool) -> Result<()> {
        let owner_visible = self.shown.visible;
        let Some(weapon) = self.weapon_mut(slot) else {
            slot.is_some_and(|slot| self.definition.weapon_fallbacks.contains_key(&slot.0))
                .require("unprepared weapon visibility slot")?;
            return Ok(());
        };
        weapon.visible = visible;
        weapon.publish_visibility(owner_visible && visible && weapon.enabled);
        Ok(())
    }

    pub(crate) fn move_weapon(
        &mut self,
        source: WeaponSlot,
        destination: WeaponSlot,
    ) -> Result<()> {
        (source != destination).require("weapon replacement uses the same slot")?;
        let from = self
            .weapon(Some(source))
            .context("unprepared replacement weapon")?;
        let to = self
            .weapon(Some(destination))
            .context("unprepared replaced weapon slot")?;
        let mut definition = (*from.definition).clone();
        definition.slot = Some(destination);
        definition.attachment = to.definition.attachment;
        let mut replacement = self.prepare_weapons(&[Arc::new(definition)])?.remove(0);
        replacement.visible = true;
        replacement.publish_visibility(self.shown.visible);
        self.weapons
            .retain(|weapon| weapon.slot() != Some(source) && weapon.slot() != Some(destination));
        self.weapons.push(replacement);
        self.rebind_contacts();
        Ok(())
    }

    pub(crate) fn drop_weapon(&mut self, slot: WeaponSlot, world: Matrix) -> Result<()> {
        let weapon = self
            .weapon_mut(Some(slot))
            .context("unprepared dropped weapon slot")?;
        weapon.detach(Some(world));
        weapon.dropped = true;
        Ok(())
    }

    /// Stage child ownership while the body track stays live.
    pub(crate) fn prepare_weapons(
        &self,
        definitions: &[Arc<WeaponDefinition>],
    ) -> Result<Vec<weapon::Weapon>> {
        self.prepare_weapons_from(definitions.iter(), &self.weapons)
    }

    fn prepare_weapons_from<'a>(
        &self,
        definitions: impl Iterator<Item = &'a Arc<WeaponDefinition>> + Clone,
        previous: &[weapon::Weapon],
    ) -> Result<Vec<weapon::Weapon>> {
        WeaponDefinition::validate_slots(definitions.clone())?;
        let mut body = self
            .animation
            .clock
            .playback(self.weapon_motion_slot(self.clip()));
        if self.animation.clock.stopped {
            body.rate = 0.;
        }
        let duration = self
            .definition
            .motion(self.animation.clock.bound)?
            .duration_frames;
        definitions
            .map(|definition| {
                let previous = previous
                    .iter()
                    .find(|weapon| weapon.slot() == definition.slot);
                weapon::Weapon::rebind(
                    Arc::clone(definition),
                    &self.shown,
                    previous,
                    body,
                    duration,
                )
            })
            .collect()
    }

    fn restore_weapons(&mut self, mut weapons: Vec<weapon::Weapon>) {
        for saved in &mut weapons {
            if let Some(live) = self
                .weapons
                .iter_mut()
                .find(|weapon| Arc::ptr_eq(&weapon.definition, &saved.definition))
            {
                saved.retain_mapped_poses(live);
            }
        }
        self.install_weapons(weapons);
    }

    pub(crate) fn install_weapons(&mut self, weapons: Vec<weapon::Weapon>) {
        self.weapons = weapons;
        self.rebind_contacts();
    }

    fn rebind_contacts(&mut self) {
        let Some(replacements) = &mut self.replacement_markers else {
            return;
        };
        replacements.clear();
        let prepared = self
            .definition
            .contact_groups(self.definition.weapons.iter().map(Arc::as_ref));
        let mut live = self
            .definition
            .contact_groups(self.weapons.iter().map(|weapon| weapon.definition.as_ref()));
        for (group, markers) in prepared {
            let current = live.remove(&group).unwrap_or_default();
            if markers == current {
                continue;
            }
            // Preserve marker order. A shorter rig drops surplus contacts and a
            // longer one expands the final prepared marker to the remaining tips.
            let mut current = current.into_iter();
            for (index, marker) in markers.iter().enumerate() {
                let count = if index + 1 == markers.len() {
                    current.len()
                } else {
                    1
                };
                replacements.insert(*marker, current.by_ref().take(count).collect());
            }
        }
    }

    fn update_primary_weapons(&mut self, edit: impl Fn(&mut weapon::Weapon)) {
        for weapon in self
            .weapons
            .iter_mut()
            .filter(|w| w.slot().is_some_and(WeaponSlot::is_primary))
        {
            edit(weapon);
            weapon.publish_visibility(self.shown.visible && weapon.enabled && weapon.visible);
        }
    }

    fn body_clocks(&mut self) -> impl Iterator<Item = &mut MotionClock> {
        std::iter::once(&mut self.animation.clock).chain(
            self.weapons
                .iter_mut()
                .flat_map(weapon::Weapon::body_poses)
                .map(|pose| &mut pose.clock),
        )
    }

    #[cfg(feature = "test-support")]
    fn set_loop_start(&mut self, frame: f32) -> Result<()> {
        (frame.is_finite()
            && self
                .body_clocks()
                .all(|clock| (0. ..=clock.end).contains(&frame)))
        .require("invalid battle animation loop start")?;
        for clock in self.body_clocks() {
            clock.loop_start = frame;
        }
        Ok(())
    }

    /// Resume a bound idle pose without replacing its current sample or phase.
    fn loop_idle(&mut self) {
        for clock in self.body_clocks() {
            clock.loop_start = 0.;
            clock.repeat = true;
            clock.stopped = false;
        }
    }

    pub fn set_rate(&mut self, rate: f32) -> Result<()> {
        valid_animation_rate(rate).require("invalid battle animation rate")?;
        for clock in self.body_clocks() {
            clock.rate = rate;
        }
        Ok(())
    }

    fn idle_clip(&self, actor: &Actor) -> Option<u16> {
        // Keep the bound rest cycle until it completes before changing its pose.
        if self.definition.idle_motions.contains(&Some(self.clip()))
            && !self.animation.clock.finished
        {
            return Some(self.clip());
        }
        let ready = !actor.control.player() || self.idle_pose_delay == Some(0);
        let injured = actor.side == crate::Side::Party
            && ready
            && i64::from(actor.hp) * 4 < i64::from(actor.equipment.max_hp);
        self.definition.idle_motions[usize::from(injured)].or(self.definition.idle_motions[0])
    }

    fn idle_motion(&mut self, actor: &Actor, base: u8) -> (Option<u16>, u8) {
        self.set_expression(self.definition.idle_expression);
        let clip = self.idle_clip(actor);
        let injured = clip.is_some() && clip != self.definition.idle_motions[0];
        (clip, if injured { base + 4 } else { base })
    }

    /// Select ongoing feedback from completed native state. Discrete hits and actions
    /// still start their own poses; selecting a state pose never restarts its clock.
    /// Ongoing poses play at 30 frames/second; launch reactions use prepared blends.
    pub(crate) fn settle(
        &mut self,
        actor: &Actor,
        activity: Activity,
        outgoing: &mut bool,
    ) -> Result<()> {
        use crate::death::DefeatPose;
        use Activity::*;
        if matches!(
            actor.availability,
            ActorAvailability::Absent | ActorAvailability::Petrified
        ) || actor.time_stop != 0
        {
            return Ok(());
        }
        let m = self.definition.reactions;
        let recoil = actor.reaction.recoil.kind;
        let down = m.down.or(m.stagger_down);
        let (clip, blend) = match activity {
            Defeated if self.definition.defeat_appearance == DefeatAppearance::Fade => {
                (m.defeated.or(down), 4)
            }
            Defeated => match actor.reaction.defeat_pose {
                DefeatPose::Preserve => return Ok(()),
                DefeatPose::Hit => (self.hurt_clip(false), 4),
                _ => (m.defeated.or(down), 12),
            },
            Guarding => (
                m.guard[usize::from(actor.airborne() && !actor.movement.flying)],
                8,
            ),
            KnockedDown if !actor.airborne() && recoil.contact() => {
                // A grounded knockdown keeps the hit pose through its final sample.
                if !recoil.launching() && !self.animation.finished_this_update(*outgoing) {
                    return Ok(());
                }
                let blend = if recoil == crate::RecoilKind::Down {
                    12
                } else {
                    4
                };
                (down, blend)
            }
            GettingUp if recoil.contact() => (m.get_up, 4),
            GettingUp => (m.stagger_get_up, 4),
            Idle | Recovering if actor.hit_stop == 0 && !actor.needs_landing() => {
                let clock = &self.animation.clock;
                let initial = self.definition.initial;
                let initial_loop = initial.repeat && clock.repeat && clock.clip == initial.clip;
                let current = Some(clock.clip);
                let ready = if activity == Idle {
                    actor.movement.locomotion == crate::Locomotion::Idle
                        && actor.movement.forward == 0.
                        && ((clock.finished && !initial_loop)
                            || self.definition.idle_motions.contains(&current)
                            || [m.walk, m.run].contains(&current))
                } else {
                    actor.side == crate::Side::Party
                        && m.cast != current
                        && clock.finished
                        && !clock.repeat
                };
                if !ready {
                    return Ok(());
                }
                self.idle_motion(actor, if activity == Idle { 8 } else { 16 })
            }
            _ => return Ok(()),
        };
        let Some(clip) = clip.filter(|&clip| !self.motion_disabled(clip)) else {
            return Ok(());
        };
        let repeat = matches!(activity, Idle | Recovering);
        if repeat && clip == self.clip() {
            self.loop_idle();
        } else if self.clip() != clip || self.animation.clock.repeat != repeat {
            self.advance_outgoing(outgoing)?;
            self.play(
                self.definition.binding(clip),
                Pose::new(0., 0.5, repeat, blend),
            )?;
        }
        Ok(())
    }

    pub fn step(&mut self, actor: &Actor, advance: bool) -> Result<()> {
        self.present(actor, DrawClocks::together(advance), [0.; 3])
    }

    fn present(&mut self, actor: &Actor, clocks: DrawClocks, offset: [f32; 3]) -> Result<()> {
        if clocks.effects {
            if actor.available() {
                self.blink_ticks = (self.blink_ticks + 1) % BLINK_PERIOD_TICKS;
            }
            self.shown.texture_tick += 1;
        }
        self.sample_tracks(Tracks::Present(clocks.pose))?;
        self.present_body(
            actor,
            Some(clocks.secondary),
            offset,
            self.local_targets(true),
        )?;
        self.present_weapons(clocks, offset)
    }

    fn sample_for_geometry(&mut self, actor: &Actor, advance: bool) -> Result<()> {
        // Secondary chains retain their history until final placement is known.
        // A late request may replace the pose before presentation. Haste
        // also grants extra pose visits without ticking equipment or effects.
        self.sample_tracks(Tracks::Geometry(advance))?;
        self.present_body(actor, None, [0.; 3], self.local_targets(false))
    }

    /// A replacement captures this update's outgoing pose before its start sample.
    /// The caller shares one allowance across requests and respects paused clocks.
    fn advance_outgoing(&mut self, advance: &mut bool) -> Result<()> {
        if std::mem::take(advance) {
            self.sample_tracks(Tracks::Outgoing)?;
        }
        self.outgoing_pose_finished |= self.animation.clock.finished;
        Ok(())
    }

    fn sample_tracks(&mut self, tracks: Tracks) -> Result<()> {
        let advance = match tracks {
            Tracks::Geometry(advance) | Tracks::Present(advance) => advance,
            Tracks::Cinematic => false,
            Tracks::Outgoing | Tracks::Release => true,
        };
        if let Some(weight) = self.animation.sample_slot(&self.definition, advance)? {
            self.shown.clip = self.clip();
            self.shown.frame = self.animation.clock.frame;
            self.shown.blend_weight = weight;
        }
        if matches!(tracks, Tracks::Geometry(_) | Tracks::Present(_)) {
            for part in &mut self.parts {
                part.animation.sample_slot(&self.definition, advance)?;
            }
        }
        if !matches!(tracks, Tracks::Present(_)) {
            for weapon in &mut self.weapons {
                weapon.visit_tracks(tracks)?;
            }
        }
        Ok(())
    }

    pub(crate) fn sample_tint(&mut self, tint: [u8; 4]) {
        self.shown.tint = tint;
        for weapon in &mut self.weapons {
            for frame in weapon.frames_mut() {
                frame.tint = tint;
            }
        }
    }

    fn present_weapons(&mut self, clocks: DrawClocks, offset: [f32; 3]) -> Result<()> {
        for weapon in &mut self.weapons {
            weapon.present(&self.shown, clocks, offset)?;
        }
        Ok(())
    }

    fn local_targets(&self, use_rest_targets: bool) -> (Vec<pose::LocalPose>, Vec<usize>) {
        let (mut local, hidden) = pose::targets(self.displayed_joints().map(|joint| joint.pose));
        if use_rest_targets {
            // An unbound chain root selects resting child targets on the displayed body.
            for chain in &self.definition.secondary_motion {
                let (root, children) = chain.joints.split_first().expect("validated body chain");
                if !self
                    .displayed_joint(usize::from(root.node))
                    .pose
                    .has_track()
                {
                    for child in children {
                        let bone = usize::from(child.node);
                        if self.displayed_joint(bone).pose.has_track() {
                            local[bone] =
                                pose::LocalPose::Trs(self.definition.skeleton.bones[bone].bind);
                        }
                    }
                }
            }
        }
        for &(bone, scale) in &self.bone_scales {
            let value = &mut local[usize::from(bone)];
            *value = value.with_scale(scale);
        }
        (local, hidden)
    }

    fn present_body(
        &mut self,
        actor: &Actor,
        secondary_advance: Option<bool>,
        draw_offset: [f32; 3],
        (mut local, hidden): (Vec<pose::LocalPose>, Vec<usize>),
    ) -> Result<()> {
        let root = local[0].suppress_translation(self.definition.suppress_root_translation);
        let skeleton = &self.definition.skeleton;
        let palette = match &self.palette {
            Some(previous) if previous.matches(skeleton, &local, &hidden) => previous.clone(),
            _ => {
                let palette = Arc::new(pose::Palette::new(skeleton, local)?.with_hidden(hidden));
                self.palette = Some(palette.clone());
                palette
            }
        };
        let mut placement = secondary::Placement::actor(actor);
        if let Some(world) = self.world_override {
            placement.world = world;
        } else {
            for (axis, offset) in actor.reaction.hit_shake_offset().into_iter().enumerate() {
                placement.world[3][axis] += offset;
            }
        }
        let world = placement.world;
        let pose = if let Some(advance) = secondary_advance.filter(|_| !self.secondary.is_empty()) {
            let mut pose = pose::Palette::clone(&palette);
            for (coordinate, delta) in placement.world[3].iter_mut().zip(draw_offset) {
                *coordinate += delta;
            }
            let attraction = |index: usize, chain: &Chain| {
                let root = chain.joints[0].node;
                let source = Self::bone_animation(&self.animation, &self.parts, root);
                let clip = source.local[usize::from(root)].clip;
                if self.definition.pose_chains(clip).contains(&index) {
                    chain.pose_attraction
                } else {
                    chain.attraction
                }
            };
            secondary::apply(
                &self.definition.secondary_motion,
                &mut self.secondary,
                &mut pose,
                placement,
                advance,
                Some(&attraction),
            )?;
            Arc::new(pose)
        } else {
            palette
        };
        self.shown.root_translation = root;
        self.shown.world = world;
        self.shown.bones = pose;
        Ok(())
    }
}

/// A pose whose clock belongs to a scene event rather than combat.
#[derive(Debug, Clone, Copy)]
pub struct ModelSample {
    pub clip: u16,
    pub frame: f32,
    pub blend_weight: f32,
    pub restart: bool,
    pub rate: f32,
    pub repeat: bool,
    pub blend_ticks: u8,
}

impl ModelSample {
    fn apply(
        self,
        pose: &mut AnimatedPose,
        skeleton: &Skeleton,
        motion: &Motion,
        selected: Option<&ModelDefinition>,
    ) -> Result<()> {
        pose.clock.frame = self.frame;
        pose.sample(
            skeleton,
            motion,
            self.blend_weight,
            self.blend_weight < 1.,
            selected,
        )
    }
}

/// Independent presentation playback using the same poses and attachments as combat.
/// Sampling never changes the live battle's actor or animation state.
#[derive(Clone)]
pub struct ModelSampler(Model);
impl ModelSampler {
    pub fn new(definition: Arc<ModelDefinition>, id: ActorId, actor: &Actor) -> Result<Self> {
        Ok(Self(Model::new(definition, id, actor)?))
    }

    pub fn sample(
        &mut self,
        actor: &Actor,
        sample: ModelSample,
        advance: bool,
        adjust: &impl Fn(u16, &Bone, pose::LocalPose) -> pose::LocalPose,
    ) -> Result<(ModelFrame, Vec<WeaponFrame>)> {
        let model = &mut self.0;
        let bound = model
            .resolve_clip(sample.clip)
            .context("empty scene motion")?;
        let motion = model.definition.motion(bound)?;
        (valid_animation_rate(sample.rate)
            && (0. ..=motion.duration_frames).contains(&sample.frame)
            && (0. ..=1.).contains(&sample.blend_weight))
        .require("invalid scene actor sample")?;
        if sample.restart {
            let pose = Pose::new(sample.frame, sample.rate, sample.repeat, sample.blend_ticks);
            model.play(model.definition.binding(sample.clip), pose)?;
        }
        let motion = model.definition.motion(bound)?;
        let duration = motion.duration_frames;
        model.animation.clock.clip = sample.clip;
        model.animation.clock.bound = bound;
        sample.apply(
            &mut model.animation,
            &model.definition.skeleton,
            motion,
            Some(&model.definition),
        )?;
        model.shown.clip = sample.clip;
        model.shown.frame = sample.frame;
        model.shown.blend_weight = sample.blend_weight;
        // Apply scene controllers to displayed targets, preserving the authored blend source.
        let mut local = model.local_targets(true);
        for (index, (value, bone)) in local
            .0
            .iter_mut()
            .zip(model.definition.skeleton.bones.iter())
            .enumerate()
        {
            *value = adjust(index as u16, bone, *value);
        }
        model.present_body(actor, Some(advance), [0.; 3], local)?;
        let mut clocks = DrawClocks::together(advance);
        let clip = model.weapon_motion_slot(sample.clip);
        clocks.scene = Some((ModelSample { clip, ..sample }, duration));
        model.present_weapons(clocks, [0.; 3])?;
        model.sample_shadow(actor);
        let mut body = model.shown.clone();
        let mut weapons = model.weapon_frames();
        body.ground_soles();
        place_weapons(&mut weapons, std::slice::from_ref(&body));
        Ok((body, weapons))
    }
}

fn world(actor: &Actor) -> Matrix {
    world_at(actor, actor.position)
}

pub(crate) fn world_at(actor: &Actor, position: [f32; 3]) -> Matrix {
    let (sin, cos) = actor.heading.to_radians().sin_cos();
    let scale = actor.body.scale;
    // Model Z-up -> battle Y-up, then actor yaw and placement.
    [
        [cos * scale, 0., -sin * scale, 0.],
        [-sin * scale, 0., -cos * scale, 0.],
        [0., scale, 0., 0.],
        [position[0], position[1], position[2], 1.],
    ]
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
mod player_tests;
