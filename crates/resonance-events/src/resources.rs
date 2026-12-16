use resonance_content::{
    characters, costumes,
    field::document::{Model, ModelKey, ResourceSelection},
    items,
    resources::{Key, NativeBindings, Resource},
    titles,
};
use std::collections::{BTreeMap, BTreeSet};
use symphonia_script_vm::NativeValue;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceKind {
    Model,
    Animation,
    UnboundGeometry,
    Camera,
    Overlay,
}
#[derive(Clone, Default)]
pub struct MemoryCircleText {
    pub tutorial: Vec<resonance_content::font::TextSpan>,
    pub unlock: Vec<resonance_content::font::TextSpan>,
    pub no_gem: Vec<resonance_content::font::TextSpan>,
}
#[derive(Clone, Default)]
pub struct ResourceLibrary {
    pub library: Option<resonance_content::library::Library>,
    pub dynamic_resources: bool,
    pub local_resources: BTreeSet<u32>,
    pub joint_mappings: std::sync::Arc<BTreeMap<String, String>>,
    pub texture_animations: Vec<resonance_content::field::FieldTextureAnimation>,
    pub field_wind: Option<resonance_content::field::FieldWind>,
    pub rising_light_destination: Option<[f32; 3]>,
    pub memory_circle_text: MemoryCircleText,
    pub station_script: Option<std::sync::Arc<symphonia_script::Program>>,
    pub landmark_modules: BTreeMap<String, std::sync::Arc<symphonia_script::Program>>,
    pub blink: Option<resonance_content::effect::BlinkCycle>,
    pub menu_data: Option<std::sync::Arc<resonance_content::menu_data::MenuData>>,
    pub skits: Option<std::sync::Arc<resonance_content::skit::SkitCatalog>>,
    pub bindings: BTreeMap<i32, (ResourceKind, u32)>,
    pub models: BTreeMap<u32, ModelResource>,
    pub animations: BTreeMap<u32, BTreeMap<u16, AnimationClip>>,
    pub particles: BTreeMap<i32, ParticleKind>,
    pub actor_names: BTreeMap<i32, String>,
    pub text: std::sync::Arc<resonance_content::session::GameText>,
    pub movies: BTreeSet<resonance_content::movie::Key>,
    pub locators: BTreeSet<i32>,
    pub session_data: Option<std::sync::Arc<resonance_content::session::SessionData>>,
    pub fields: resonance_content::field::document::Catalogue,
    pub doors: Vec<resonance_content::field::Door>,
    pub camera_tracks: BTreeMap<u32, resonance_content::camera_motion::CameraMotion>,
}
#[derive(Clone)]
pub enum ParticleKind {
    Glow,
    Flutter(resonance_content::effect::FlutterRecipe),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceAction {
    Load { handle: i32 },
    Prepare,
}
/// Preparation is scene-owned; only actual native loads publish a transient handle.
#[derive(Debug, Clone)]
pub struct ResourceRequest {
    pub selection: resonance_content::field::document::ResourceSelection,
    pub action: ResourceAction,
    pub operation: crate::Operation,
}
impl crate::GameWorld {
    pub fn request_resource(
        &mut self,
        selection: resonance_content::field::document::ResourceSelection,
        action: ResourceAction,
    ) -> Result<crate::Operation, String> {
        if let Some(request) = self.resource_requests.iter().find(|request| {
            request.selection == selection
                && request.action == action
                && request.operation.is_pending()
        }) {
            return Ok(request.operation.clone());
        }
        let operation = self.operations.begin()?;
        self.resource_requests.push(ResourceRequest {
            selection,
            action,
            operation: operation.clone(),
        });
        Ok(operation)
    }
}
impl ResourceLibrary {
    pub(crate) fn prepared_model(&self, model: &ModelKey) -> Result<Option<u32>, String> {
        let index = self
            .namespace()?
            .catalogue::<Model>()
            .and_then(|catalogue| catalogue.resolve(model))
            .map_err(|e| e.to_string())?;
        let handle = u32::try_from(index).map_err(|_| "model handle exceeds range")?;
        Ok(self.models.contains_key(&handle).then_some(handle))
    }
    pub fn selection(
        &self,
        selection: &ResourceSelection,
    ) -> Result<Option<(ResourceKind, u32)>, String> {
        Ok(match selection {
            ResourceSelection::Model { model, .. } => self
                .prepared_model(model)?
                .map(|handle| (ResourceKind::Model, handle)),
            ResourceSelection::NativeAnimation(resource) => self
                .animations
                .contains_key(resource)
                .then_some((ResourceKind::Animation, *resource)),
            ResourceSelection::NativeCamera { resource, .. } => self
                .camera_tracks
                .contains_key(resource)
                .then_some((ResourceKind::Camera, *resource)),
        })
    }
    pub fn namespace(&self) -> Result<&resonance_content::library::Library, String> {
        let library = self
            .library
            .as_ref()
            .ok_or("captured resource namespace is missing")?;
        if let Some(namespace) = self
            .session_data
            .as_ref()
            .and_then(|data| data.namespace.as_ref())
            && !library.same_namespace(namespace)
        {
            return Err("scene and party use different resource namespaces".into());
        }
        Ok(library)
    }
    pub(crate) fn entry<T: Resource>(&self, key: &Key<T>) -> Result<&T, String> {
        self.namespace()?
            .catalogue::<T>()
            .and_then(|catalogue| catalogue.get(key))
            .map_err(|e| format!("{e:#}"))
    }

    fn character_bindings<T: Resource>(
        &self,
        path: &str,
        owner: &characters::Key,
    ) -> Result<Option<&NativeBindings<T>>, String> {
        Ok(self
            .namespace()?
            .document::<BTreeMap<characters::Key, NativeBindings<T>>>(path)
            .map_err(|e| e.to_string())?
            .get(owner))
    }

    fn native_title(&self, number: i32) -> Result<Option<titles::Key>, String> {
        let Ok(number) = u16::try_from(number) else {
            return Ok(None);
        };
        let library = self.namespace()?;
        let Some(owner) = library
            .native_asset_if_bound(characters::Entry::FAMILY, u32::from((number >> 8) + 1))
            .map_err(|e| e.to_string())?
        else {
            return Ok(None);
        };
        if !library.contains_key("bindings/titles.jsonc") {
            return Ok(None);
        }
        let owner = characters::Key::new(owner.key).map_err(|e| e.to_string())?;
        let key = self
            .character_bindings::<titles::Entry>("bindings/titles.jsonc", &owner)?
            .and_then(|bindings| bindings.find(u32::from(number & 255)))
            .cloned();
        if let Some(key) = &key
            && self.entry(key)?.character != owner
        {
            return Err("native title binding belongs to another character".into());
        }
        Ok(key)
    }
    /// Bind an original selector in its command-specific domain, then require a prepared entry.
    pub(crate) fn native_key<T: Resource>(&self, domain: &str, id: u32) -> Result<Key<T>, String> {
        let reference = self
            .namespace()?
            .native_asset(domain, id)
            .map_err(|e| format!("{e:#}"))?;
        self.key(&NativeValue::Asset(reference))
    }
    pub fn key<T: Resource>(&self, value: &NativeValue) -> Result<Key<T>, String> {
        self.key_if_bound(value)?
            .ok_or_else(|| format!("unbound {} resource {value:?}", T::FAMILY))
    }
    pub fn key_if_bound<T: Resource>(&self, value: &NativeValue) -> Result<Option<Key<T>>, String> {
        let path = match value {
            NativeValue::Asset(reference) => {
                if reference.family != T::FAMILY {
                    return Err(format!("expected {}, got {}", T::FAMILY, reference.family));
                }
                Some(reference.key.clone())
            }
            NativeValue::Scalar(id) if T::FAMILY == titles::Entry::FAMILY => {
                self.native_title(*id)?.map(|key| key.as_str().to_owned())
            }
            NativeValue::Scalar(id) => {
                let Some(id) = native_selector(T::FAMILY, *id) else {
                    return Ok(None);
                };
                self.namespace()?
                    .native_asset_if_bound(T::FAMILY, id)
                    .map_err(|e| e.to_string())?
                    .map(|reference| reference.key)
            }
        };
        path.map(|path| {
            let key = Key::<T>::new(path).map_err(|e| e.to_string())?;
            self.entry(&key)?;
            Ok(key)
        })
        .transpose()
    }
    pub fn asset<T: Resource>(key: &Key<T>) -> NativeValue {
        NativeValue::Asset(symphonia_script::authored::AssetReference {
            family: T::FAMILY.into(),
            key: key.as_str().into(),
        })
    }
    pub fn actor(
        &self,
        resource: u32,
        position: [f32; 3],
        party: Option<&crate::party::Party>,
    ) -> Result<crate::Actor, String> {
        let mut actor = crate::Actor::new(resource, position);
        let base = self.model(resource).ok_or("actor model is not prepared")?;
        {
            actor.character = base.character.clone();
            let selected = if let Some(owner) = &base.character
                && let Some(member) = party.and_then(|party| party.member(owner))
                && let Some(initial) = &self.entry(owner)?.initial
                && let Some(default_model) = &self.entry(&initial.costume)?.field
                && base.key.as_ref() == Some(default_model)
            {
                self.costume_model(&member.costume)?
            } else {
                resource
            };
            let model = self
                .model(selected)
                .ok_or("selected model is not prepared")?;
            actor.appearance.model = (selected != resource).then_some(selected);
            actor.native_resource = model.native_resource;
            actor
                .appearance
                .hidden_nodes
                .clone_from(&model.hidden_nodes);
        }
        Ok(actor)
    }
    pub fn costume_model_key(
        &self,
        costume: &costumes::Key,
    ) -> Result<resonance_content::field::document::ModelKey, String> {
        costume
            .field_model(self.namespace()?)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "costume has no declared field model".into())
    }
    pub fn costume_model(&self, costume: &costumes::Key) -> Result<u32, String> {
        let key = self.costume_model_key(costume)?;
        self.prepared_model(&key)?
            .ok_or_else(|| format!("selected costume model {key} is not prepared"))
    }
    pub fn item(&self, value: &NativeValue) -> Result<items::Key, String> {
        self.key(value)
    }
    pub fn costume(
        &self,
        owner: &characters::Key,
        value: &NativeValue,
    ) -> Result<costumes::Key, String> {
        let key = match value {
            NativeValue::Asset(_) => self.key(value)?,
            NativeValue::Scalar(id) => self
                .character_bindings::<costumes::Entry>("bindings/costumes.jsonc", owner)?
                .ok_or("character has no native costume selectors")?
                .target(*id as u32)
                .map_err(|e| e.to_string())?
                .clone(),
        };
        if &self.entry(&key)?.character != owner {
            return Err("costume belongs to another character".into());
        }
        Ok(key)
    }
    pub(crate) fn names(&self, world: &crate::GameWorld) -> crate::dialogue::Names {
        let mut characters = self.text.characters.clone();
        if let Some(party) = &world.party {
            for member in &party.members {
                if let Some(name) = &member.name {
                    characters.insert(member.character.clone(), name.clone());
                }
            }
        }
        let mut actors = self.actor_names.clone();
        let mut owners = BTreeMap::new();
        for (&id, actor) in &world.actors {
            if let Some(owner) = &actor.character {
                owners.insert(id, owner.clone());
                if let Some(name) = characters.get(owner) {
                    actors.insert(id, name.clone());
                }
            }
        }
        crate::dialogue::Names {
            actors,
            characters,
            owners,
        }
    }
    pub fn character_names() -> BTreeMap<i32, String> {
        [
            "Lloyd", "Colette", "Genis", "Raine", "Sheena", "Zelos", "Presea", "Regal", "Kratos",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, name)| (i as i32 + 1, name.into()))
        .collect()
    }
    pub fn resolve(&self, script_id: i32, kind: ResourceKind) -> Result<u32, String> {
        if matches!(
            self.bindings.get(&script_id),
            Some((ResourceKind::UnboundGeometry, _))
        ) {
            return Err(format!(
                "geometry resource {script_id:#x} requires caller-supplied textures"
            ));
        }
        self.bindings
            .get(&script_id)
            .filter(|(k, _)| *k == kind)
            .map(|(_, id)| *id)
            .ok_or_else(|| format!("unmapped {kind:?} resource {script_id}"))
    }
    pub fn request(&self, script_id: i32) -> Result<(ResourceKind, u32), String> {
        self.binding(script_id)
            .ok_or_else(|| format!("unmapped script resource {:#x}", script_id as u32))
    }

    pub fn binding(&self, script_id: i32) -> Option<(ResourceKind, u32)> {
        let id = script_id as u32;
        // Native field-owned entries in the standalone-ID range are models.
        // In particular field model 33 shadows the global rock-motion bank 33.
        if id < symphonia_constants::FIRST_SHARED_FIELD_RESOURCE {
            if self.local_resources.contains(&id) {
                return self.bindings.get(&script_id).copied();
            }
            let model = resonance_content::field::STANDALONE_MODEL_RESOURCE_BASE | id;
            return self
                .animations
                .contains_key(&id)
                .then_some((ResourceKind::Animation, id))
                .or_else(|| {
                    self.bindings
                        .get(&(model as i32))
                        .copied()
                        .filter(|(kind, target)| {
                            *kind == ResourceKind::Model && self.models.contains_key(target)
                        })
                })
                .or_else(|| {
                    self.bindings
                        .get(&script_id)
                        .copied()
                        .filter(|(kind, _)| *kind != ResourceKind::Model)
                });
        }
        self.animations
            .contains_key(&(script_id as u32))
            .then_some((ResourceKind::Animation, script_id as u32))
            .or_else(|| self.bindings.get(&script_id).copied())
    }
    pub fn model(&self, asset: u32) -> Option<&ModelResource> {
        self.models.get(&asset)
    }
    pub fn actor_model(&self, actor: &crate::Actor) -> Option<&ModelResource> {
        actor
            .model_resource()
            .and_then(|resource| self.model(resource))
    }

    pub fn clips(
        &self,
        resource: u32,
        source: crate::animation::AnimationSource,
    ) -> Option<&BTreeMap<u16, AnimationClip>> {
        match source {
            crate::animation::AnimationSource::Model => {
                self.models.get(&resource).map(|model| &model.clips)
            }
            crate::animation::AnimationSource::Resource => self.animations.get(&resource),
        }
    }

    pub fn clip_duration(
        &self,
        actor: &crate::Actor,
        resource: u32,
        source: crate::animation::AnimationSource,
        slot: u16,
    ) -> Option<u32> {
        if source == crate::animation::AnimationSource::Resource
            && let Some(model) = self.actor_model(actor)
            && let Some(&duration) = model.bank_durations.get(&(resource, slot))
        {
            return Some(duration);
        }
        Some(self.clips(resource, source)?.get(&slot)?.duration_ticks)
    }

    pub fn attachment_point(
        &self,
        actor: &crate::Actor,
        node: usize,
        tick: u32,
    ) -> Result<[f32; 3], String> {
        let model = self.actor_model(actor).ok_or("actor model is missing")?;
        let name = model.names.get(node).ok_or("bone index is missing")?;
        let matrix = self
            .bone_matrix(actor, name, tick)
            .map_err(|e| format!("{e:#}"))?;
        let point = matrix[3][..3].try_into().unwrap();
        Ok(resonance_content::animation::transform_point(
            actor.local_matrix(),
            point,
        ))
    }

    /// Local node position, independent of the actor's placement and its parents.
    pub(crate) fn node_translation(
        &self,
        actor: &crate::Actor,
        name: &str,
        tick: u32,
    ) -> anyhow::Result<[f32; 3]> {
        use anyhow::Context;
        let model = self.actor_model(actor).context("node model missing")?;
        let skeleton = model
            .attachments
            .skeleton
            .as_ref()
            .context("node skeleton missing")?;
        let bone = skeleton.bone(name).context("node missing")?;
        let bind = skeleton.bones[usize::from(bone)].bind;
        let mut position = bind.translation;
        for animation in actor
            .animation
            .iter()
            .chain(actor.scenery_animations.values())
            .rev()
        {
            let pose = self
                .attachment_animation_pose(actor, animation)
                .context("node animation pose missing")?;
            if let Some(track) = pose.motion.tracks.iter().find(|track| track.bone == bone) {
                let elapsed = animation.sample(
                    tick,
                    model.attachment_pose_delay,
                    animation.duration_ticks as f32,
                );
                position = track.sample(pose.frame(elapsed), bind)?.translation;
                break;
            }
        }
        for adjustment in actor.appearance.bone_adjustments.values() {
            let matches = match &adjustment.bone {
                crate::BoneTarget::Name(target) => target == name,
                crate::BoneTarget::Index(target) => *target == bone,
            };
            if matches
                && adjustment
                    .translation
                    .as_ref()
                    .is_some_and(|translation| translation.absolute)
            {
                position = adjustment.translation(tick);
            }
        }
        Ok(position)
    }

    pub(crate) fn bone_matrix(
        &self,
        actor: &crate::Actor,
        name: &str,
        tick: u32,
    ) -> anyhow::Result<resonance_content::animation::Matrix> {
        use anyhow::Context;
        let model = self
            .actor_model(actor)
            .context("attachment model is missing")?;
        let skeleton = match actor
            .scenery_animations
            .values()
            .next()
            .or(actor.animation.as_ref())
        {
            Some(animation) => {
                &self
                    .attachment_animation_pose(actor, animation)
                    .context("attachment pose is not prepared")?
                    .skeleton
            }
            None => model
                .attachments
                .skeleton
                .as_ref()
                .context("attachment rest pose is not prepared")?,
        };
        let bone = skeleton.bone(name).context("attachment bone is missing")?;
        let layers = actor
            .animation
            .iter()
            .chain(actor.scenery_animations.values())
            .map(|animation| {
                let pose = self
                    .attachment_animation_pose(actor, animation)
                    .context("attachment pose is not prepared")?;
                let elapsed = animation.sample(
                    tick,
                    model.attachment_pose_delay,
                    animation.duration_ticks as f32,
                );
                Ok((pose.motion.as_ref(), pose.frame(elapsed)))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        skeleton.sample_adjusted_matrix(&layers, bone, &|index, bone, local| {
            actor.adjust_bone_pose(index, bone, local, tick)
        })
    }

    pub fn attachment_pose(&self, actor: &crate::Actor) -> Option<&AttachmentPose> {
        let animation = actor.animation.as_ref()?;
        self.attachment_animation_pose(actor, animation)
    }

    fn attachment_animation_pose(
        &self,
        actor: &crate::Actor,
        animation: &crate::Animation,
    ) -> Option<&AttachmentPose> {
        let resource = if animation.source == crate::animation::AnimationSource::Model
            && Some(animation.resource) == actor.resource
        {
            actor.model_resource()?
        } else {
            animation.resource
        };
        self.actor_model(actor)?
            .attachments
            .clips
            .get(&(animation.source, resource, animation.slot))
            .or_else(|| self.animation(animation)?.attachments.as_ref())
    }

    pub fn animation(&self, animation: &crate::Animation) -> Option<&AnimationClip> {
        self.clips(animation.resource, animation.source)?
            .get(&animation.slot)
    }
}
#[derive(Clone, Default)]
pub struct ModelResource {
    pub key: Option<resonance_content::field::document::ModelKey>,
    pub service_motions: BTreeMap<resonance_content::field::ServiceMotion, crate::Animation>,
    pub character: Option<characters::Key>,
    pub native_resource: Option<u32>,
    pub collision: std::sync::Arc<resonance_content::field::ModelCollision>,
    pub has_eyes: bool,
    pub toon_lighting: bool,
    /// Attachment queries observe the scene's last evaluated model pose.
    pub attachment_pose_delay: u32,
    pub names: Vec<String>,
    pub hidden_nodes: BTreeSet<u16>,
    pub clips: BTreeMap<u16, AnimationClip>,
    /// Only external bank slots whose duration differs from the shared clip.
    pub bank_durations: BTreeMap<(u32, u16), u32>,
    /// Pose bindings belong to the receiving skeleton, including external motion banks.
    pub attachments: ModelAttachments,
}
impl ModelResource {
    pub fn service_animation(
        &self,
        role: resonance_content::field::ServiceMotion,
        tick: u32,
    ) -> Result<crate::Animation, String> {
        let mut animation = self.service_motions.get(&role).cloned().ok_or_else(|| {
            format!(
                "model {:?} has no declared {role:?} service motion",
                self.key
            )
        })?;
        animation.start_tick = tick;
        animation.phase_tick = tick;
        Ok(animation)
    }
}
#[derive(Clone, Default)]
pub struct ModelAttachments {
    pub skeleton: Option<std::sync::Arc<resonance_content::animation::Skeleton>>,
    pub mesh_bounds: Option<[[f32; 3]; 2]>,
    pub clips: BTreeMap<(crate::animation::AnimationSource, u32, u16), AttachmentPose>,
}
#[derive(Clone)]
pub struct AnimationClip {
    pub duration_ticks: u32,
    pub attachments: Option<AttachmentPose>,
}
impl From<&resonance_content::SceneClip> for AnimationClip {
    fn from(clip: &resonance_content::SceneClip) -> Self {
        Self {
            duration_ticks: clip.duration_ticks(),
            attachments: None,
        }
    }
}
impl AnimationClip {
    pub fn sample_tick(&self, elapsed: u32, repeat: bool) -> u32 {
        if repeat && self.duration_ticks > 0 && elapsed > self.duration_ticks {
            let phase = elapsed % self.duration_ticks;
            if phase == 0 {
                self.duration_ticks
            } else {
                phase
            }
        } else {
            elapsed.min(self.duration_ticks)
        }
    }
}
#[derive(Clone)]
pub struct AttachmentPose {
    skeleton: std::sync::Arc<resonance_content::animation::Skeleton>,
    motion: std::sync::Arc<resonance_content::animation::Motion>,
}
impl From<resonance_content::field::attachments::Clip> for AttachmentPose {
    fn from(clip: resonance_content::field::attachments::Clip) -> Self {
        let (skeleton, motion) = clip.into_parts();
        Self { skeleton, motion }
    }
}

impl AttachmentPose {
    pub fn new(
        skeleton: std::sync::Arc<resonance_content::animation::Skeleton>,
        motion: std::sync::Arc<resonance_content::animation::Motion>,
    ) -> anyhow::Result<Self> {
        skeleton.validate()?;
        motion.validate(&skeleton)?;
        Ok(Self { skeleton, motion })
    }

    pub fn sample(&self, name: &str, tick: f32) -> anyhow::Result<[f32; 3]> {
        self.sample_offset(name, tick, [0.; 3])
    }

    pub fn sample_offset(
        &self,
        name: &str,
        tick: f32,
        offset: [f32; 3],
    ) -> anyhow::Result<[f32; 3]> {
        let point =
            resonance_content::animation::transform_point(self.sample_matrix(name, tick)?, offset);
        anyhow::ensure!(
            point.iter().all(|v| v.is_finite()),
            "invalid attachment position"
        );
        Ok(point)
    }

    pub fn sample_matrix(
        &self,
        name: &str,
        tick: f32,
    ) -> anyhow::Result<resonance_content::animation::Matrix> {
        anyhow::ensure!(tick.is_finite() && tick >= 0., "invalid attachment time");
        let bone = self
            .skeleton
            .bone(name)
            .ok_or_else(|| anyhow::anyhow!("missing attachment bone {name}"))?;
        self.skeleton
            .sample_matrix(&self.motion, self.frame(tick), bone)
    }

    fn frame(&self, tick: f32) -> f32 {
        (tick * resonance_content::animation::FRAME_HZ / resonance_content::ANIMATION_HZ)
            .min(self.motion.duration_frames)
    }
}

impl crate::Actor {
    /// Apply authored joint controllers to a sampled local pose before hierarchy composition.
    pub fn adjust_bone_pose(
        &self,
        index: u16,
        bone: &resonance_content::animation::Bone,
        mut local: resonance_content::animation::pose::LocalPose,
        tick: u32,
    ) -> resonance_content::animation::pose::LocalPose {
        use resonance_content::animation::{euler_rotation, pose::LocalPose};
        for adjustment in self
            .appearance
            .bone_adjustments
            .values()
            .filter(|adjustment| match &adjustment.bone {
                crate::BoneTarget::Name(name) => name == &bone.name,
                crate::BoneTarget::Index(target) => *target == index,
            })
        {
            let angles = adjustment.sample(tick);
            let rotation = euler_rotation(angles);
            if adjustment.absolute_rotation {
                let mut value = match local {
                    LocalPose::Trs(value) => value,
                    LocalPose::Affine(_) => bone.bind,
                };
                value.rotation = rotation;
                local = LocalPose::Trs(value);
            } else if angles != [0.; 3] {
                local = local.rotate(rotation);
            }
            if let Some(scale) = &adjustment.scale {
                local = local.with_scale(scale.sample(tick, bone.bind.scale));
            }
            if adjustment
                .translation
                .as_ref()
                .is_some_and(|translation| translation.absolute)
            {
                let position = adjustment.translation(tick);
                match &mut local {
                    LocalPose::Trs(value) => value.translation = position,
                    LocalPose::Affine(matrix) => matrix[3][..3].copy_from_slice(&position),
                }
            }
        }
        local
    }
}

// Item queries can carry a signed or unsigned 16-bit representation.
fn native_selector(family: &str, number: i32) -> Option<u32> {
    if family == items::Entry::FAMILY {
        (i32::from(i16::MIN)..=i32::from(u16::MAX))
            .contains(&number)
            .then_some(u32::from(number as u16))
    } else {
        Some(number as u32)
    }
}

impl symphonia_script_vm::NativeAssetResolver for ResourceLibrary {
    fn matches_native(
        &self,
        asset: &symphonia_script::authored::AssetReference,
        number: i32,
    ) -> Result<bool, String> {
        let library = self.namespace()?;
        library.validate_asset(asset).map_err(|e| e.to_string())?;
        if asset.family == titles::Entry::FAMILY {
            return Ok(self
                .native_title(number)?
                .is_some_and(|key| key.as_str() == asset.key));
        }
        if asset.family == costumes::Entry::FAMILY {
            let key = Key::<costumes::Entry>::new(asset.key.clone()).map_err(|e| e.to_string())?;
            let owner = &self.entry(&key)?.character;
            if !library.contains_key("bindings/costumes.jsonc") {
                return Ok(false);
            }
            return Ok(self
                .character_bindings::<costumes::Entry>("bindings/costumes.jsonc", owner)?
                .and_then(|bindings| bindings.find(number as u32))
                == Some(&key));
        }
        let Some(id) = native_selector(&asset.family, number) else {
            return Ok(false);
        };
        library
            .native_asset_matches(asset, id)
            .map_err(|e| e.to_string())
    }
    fn project_native(
        &self,
        asset: &symphonia_script::authored::AssetReference,
    ) -> Result<i32, String> {
        let library = self.namespace()?;
        library.validate_asset(asset).map_err(|e| e.to_string())?;
        if asset.family == titles::Entry::FAMILY {
            let key = Key::<titles::Entry>::new(asset.key.clone()).map_err(|e| e.to_string())?;
            let owner = &self.entry(&key)?.character;
            let local = self
                .character_bindings::<titles::Entry>("bindings/titles.jsonc", owner)?
                .ok_or("character has no native title selectors")?
                .original(&key)
                .map_err(|e| e.to_string())?;
            let original = library
                .original_asset(Self::asset(owner).asset_ref().unwrap())
                .map_err(|e| e.to_string())?;
            if !(1..=256).contains(&original) || local > 255 {
                return Err("native title selector exceeds packed16 layout".into());
            }
            return Ok((((original - 1) << 8) | local) as i32);
        }
        let id = if asset.family == costumes::Entry::FAMILY {
            let key = Key::<costumes::Entry>::new(asset.key.clone()).map_err(|e| e.to_string())?;
            let owner = &self.entry(&key)?.character;
            self.character_bindings::<costumes::Entry>("bindings/costumes.jsonc", owner)?
                .ok_or("character has no native costume selectors")?
                .original(&key)
                .map_err(|e| e.to_string())?
        } else {
            library.original_asset(asset).map_err(|e| e.to_string())?
        };
        Ok(if asset.family == items::Entry::FAMILY {
            i32::from(u16::try_from(id).map_err(|_| "native item selector exceeds 16 bits")? as i16)
        } else {
            id as i32
        })
    }
}
