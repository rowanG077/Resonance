use crate::prelude::*;
use crate::{Animation, BoneAdjustment, BoneTarget, animation::AnimationSource};
use resonance_content::animation::{
    Bone, Matrix, Motion, euler_rotation, pose::LocalPose, transform_point,
};
use resonance_content::field::attachments::Inputs;
use resonance_content::{
    characters::{self, CharacterBound},
    costumes,
    field::document::{Model, ModelKey, ResourceSelection},
    items,
    resources::{Key, Resource},
    titles,
};
use resonance_content::{field::ServiceMotion, library::Library, session::SessionData};
use symphonia_script::authored::AssetReference;

mod scene;

type Binding = (ResourceKind, u32);
type Clips = BTreeMap<u16, u32>;
type Lookup<T> = Result<T, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceKind {
    Model,
    Animation,
    UnboundGeometry,
    Camera,
    Overlay,
}
/// Title and battle scripts only need admitted metadata. A playable scene
/// always resolves names and selectors against its party's own namespace.
#[derive(Clone, Default)]
pub enum SceneContent {
    #[default]
    Empty,
    Metadata(Library),
    Session(Arc<SessionData>),
}

impl From<Library> for SceneContent {
    fn from(library: Library) -> Self {
        Self::Metadata(library)
    }
}
impl From<Arc<SessionData>> for SceneContent {
    fn from(data: Arc<SessionData>) -> Self {
        Self::Session(data)
    }
}

#[derive(Clone, Default)]
pub struct ResourceLibrary {
    pub content: SceneContent,
    pub dynamic_resources: bool,
    pub local_resources: BTreeSet<u32>,
    pub joint_mappings: Arc<BTreeMap<String, String>>,
    pub texture_animations: Vec<resonance_content::field::FieldTextureAnimation>,
    pub field_wind: Option<resonance_content::field::FieldWind>,
    pub rising_light_destination: Option<[f32; 3]>,
    pub single_tick_column_stacks: bool,
    pub halve_actor_tint_writes: bool,
    pub particle_only_actor_blend: bool,
    pub memory_circle_text: resonance_content::field::settings::SavePointText,
    pub field_scripts: Option<Arc<crate::FieldScripts>>,
    pub landmark_tasks: BTreeMap<String, crate::FieldTask>,
    pub blink: Option<resonance_content::effect::BlinkCycle>,
    pub skits: Option<Arc<resonance_content::skit::SkitCatalog>>,
    pub bindings: BTreeMap<i32, Binding>,
    pub models: BTreeMap<u32, Arc<ModelResource>>,
    pub animations: BTreeMap<u32, Clips>,
    /// Scenery supplies a bank default only until the first actor claims that slot.
    pub scenery_slots: BTreeSet<(u32, u16)>,
    pub particles: BTreeMap<i32, ParticleKind>,
    pub actor_names: BTreeMap<i32, String>,
    pub locators: BTreeSet<i32>,
    pub fields: resonance_content::field::document::Catalogue,
    pub doors: Vec<resonance_content::field::Door>,
    pub camera_tracks: BTreeMap<u32, resonance_content::camera_motion::CameraMotion>,
}
#[derive(Clone)]
pub enum ParticleKind {
    Glow,
    Flutter(resonance_content::effect::FlutterRecipe),
}

/// Preparation is scene-owned; only actual native loads publish a transient handle.
#[derive(Debug, Clone)]
pub struct ResourceRequest {
    pub selection: ResourceSelection,
    pub handle: Option<i32>,
    pub operation: crate::Operation,
}
impl GameWorld {
    pub fn request_resource(
        &mut self,
        selection: ResourceSelection,
        handle: Option<i32>,
    ) -> Lookup<crate::Operation> {
        if let Some(request) = self.resource_requests.iter().find(|request| {
            request.selection == selection
                && request.handle == handle
                && request.operation.is_pending()
        }) {
            return Ok(request.operation.clone());
        }
        let operation = self.operations.begin()?;
        self.resource_requests.push(ResourceRequest {
            selection,
            handle,
            operation: operation.clone(),
        });
        Ok(operation)
    }
}
/// Event banks belong to the receiving model. Field overrides may change
/// duration per actor, while battle events require one duration per bank slot.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModelKind {
    Actor,
    Scenery,
    Battle,
}

impl ResourceLibrary {
    pub(crate) fn prepared_model(&self, model: &ModelKey) -> Lookup<Option<u32>> {
        let index = self
            .namespace()?
            .catalogue::<Model>()
            .and_then(|catalogue| catalogue.resolve(model))
            .script()?;
        let handle = u32::try_from(index).map_err(|_| "model handle exceeds range")?;
        Ok(self.models.contains_key(&handle).then_some(handle))
    }
    pub fn selection(&self, selection: &ResourceSelection) -> Lookup<Option<Binding>> {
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
    pub fn session(&self) -> Option<&Arc<SessionData>> {
        match &self.content {
            SceneContent::Session(data) => Some(data),
            _ => None,
        }
    }
    pub fn rules(&self) -> Option<&resonance_content::menu_data::MenuData> {
        Some(&self.session()?.rules)
    }
    pub fn namespace(&self) -> Lookup<&Library> {
        match &self.content {
            SceneContent::Session(data) => Ok(&data.namespace),
            SceneContent::Metadata(library) => Ok(library),
            SceneContent::Empty => Err("captured resource namespace is missing".into()),
        }
    }
    pub(crate) fn entry<T: Resource>(&self, key: &Key<T>) -> Lookup<&T> {
        self.namespace()?.entry(key).script()
    }

    fn native_title(&self, number: i32) -> Lookup<Option<&titles::Key>> {
        // Negative query sentinels are unbound even without a loaded library.
        let Ok(packed) = u16::try_from(number) else {
            return Ok(None);
        };
        titles::Key::from_native(self.namespace()?, packed).script()
    }

    /// Bind an original selector in its command-specific domain.
    pub(crate) fn native_key<T: Resource>(&self, domain: &str, id: u32) -> Lookup<Key<T>> {
        self.namespace()?
            .native_binding(domain, id)
            .script()?
            .cloned()
            .ok_or_else(|| format!("unbound original {domain} selector {id}"))
    }
    pub fn key<T: Resource>(&self, value: &NativeValue) -> Lookup<Key<T>> {
        self.key_if_bound(value)?
            .ok_or_else(|| format!("unbound {} resource {value:?}", T::FAMILY))
    }
    pub fn key_if_bound<T: Resource>(&self, value: &NativeValue) -> Lookup<Option<Key<T>>> {
        let key = match value {
            NativeValue::Asset(reference) => {
                Some(self.namespace()?.resource_key(reference).script()?)
            }
            NativeValue::Scalar(id) if T::FAMILY == titles::Entry::FAMILY => {
                let Some(title) = self.native_title(*id)? else {
                    return Ok(None);
                };
                Some(
                    self.namespace()?
                        .catalogue::<T>()
                        .and_then(|rows| rows.named(title.as_str()))
                        .script()?,
                )
            }
            NativeValue::Scalar(id) => {
                let Some(id) = native_selector(T::FAMILY, *id) else {
                    return Ok(None);
                };
                self.namespace()?.native_binding(T::FAMILY, id).script()?
            }
        };
        Ok(key.cloned())
    }
    pub fn actor(
        &self,
        resource: u32,
        position: [f32; 3],
        party: Option<&crate::party::Party>,
    ) -> Lookup<Actor> {
        let mut actor = Actor::new(resource, position);
        let base = self.model(resource).ok_or("actor model is not prepared")?;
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
        Ok(actor)
    }
    pub fn costume_model_key(&self, costume: &costumes::Key) -> Lookup<ModelKey> {
        costume
            .field_model(self.namespace()?)
            .script()?
            .ok_or_else(|| "costume has no declared field model".into())
    }
    pub fn costume_model(&self, costume: &costumes::Key) -> Lookup<u32> {
        let key = self.costume_model_key(costume)?;
        self.prepared_model(&key)?
            .ok_or_else(|| format!("selected costume model {key} is not prepared"))
    }
    pub fn item(&self, value: &NativeValue) -> Lookup<items::Key> {
        self.key(value)
    }
    pub fn costume(&self, owner: &characters::Key, value: &NativeValue) -> Lookup<costumes::Key> {
        let key = match value {
            NativeValue::Asset(_) => self.key(value)?,
            NativeValue::Scalar(id) => owner
                .bindings::<costumes::Entry>(self.namespace()?)
                .script()?
                .ok_or("character has no native costume selectors")?
                .target(*id as u32)
                .script()?
                .clone(),
        };
        if &self.entry(&key)?.character != owner {
            return Err("costume belongs to another character".into());
        }
        Ok(key)
    }
    pub fn caption_name<T: resonance_content::menu::Captioned>(
        &self,
        key: &Key<T>,
    ) -> Option<&str> {
        self.namespace().ok()?.entry(key).ok()?.display_name()
    }
    pub fn character_name(&self, key: &characters::Key) -> Option<&str> {
        Some(&self.namespace().ok()?.entry(key).ok()?.name)
    }
    pub(crate) fn names(&self, world: &GameWorld) -> crate::dialogue::Names {
        // Message expressions can call scripts and mutate actors. Snapshot only
        // live overrides and ownership. Authored names belong to the library.
        let mut renamed = BTreeMap::new();
        if let Some(party) = &world.party
            && party.members.iter().any(|member| member.name.is_some())
        {
            let font = self
                .namespace()
                .ok()
                .and_then(resonance_content::font::DialogueArt::active_font);
            for member in &party.members {
                if let Some(name) = member.saved_name(font) {
                    renamed.insert(member.character.clone(), name.into_owned());
                }
            }
        }
        let owners = world
            .actors
            .iter()
            .filter_map(|(&id, actor)| Some((id, actor.character.clone()?)))
            .collect();
        crate::dialogue::Names { renamed, owners }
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
    pub fn resolve(&self, script_id: i32, kind: ResourceKind) -> Lookup<u32> {
        match self.bindings.get(&script_id) {
            Some((ResourceKind::UnboundGeometry, _)) => Err(format!(
                "geometry resource {script_id:#x} requires caller-supplied textures"
            )),
            Some(&(bound, handle)) if bound == kind => Ok(handle),
            _ => Err(format!("unmapped {kind:?} resource {script_id}")),
        }
    }
    pub fn request(&self, script_id: i32) -> Lookup<Binding> {
        self.binding(script_id)
            .ok_or_else(|| format!("unmapped script resource {:#x}", script_id as u32))
    }

    pub fn binding(&self, script_id: i32) -> Option<Binding> {
        let id = script_id as u32;
        // Native field-owned entries in the standalone-ID range are models.
        // In particular field model 33 shadows the global rock-motion bank 33.
        let direct = self.bindings.get(&script_id).copied();
        let standalone = id < symphonia_constants::FIRST_SHARED_FIELD_RESOURCE;
        if standalone && self.local_resources.contains(&id) {
            return direct;
        }
        if self.animations.contains_key(&id) {
            return Some((ResourceKind::Animation, id));
        }
        if !standalone {
            return direct;
        }
        let model = resonance_content::field::document::model_selector(id);
        self.bindings
            .get(&(model as i32))
            .copied()
            .filter(|(kind, handle)| {
                *kind == ResourceKind::Model && self.models.contains_key(handle)
            })
            .or_else(|| direct.filter(|(kind, _)| *kind != ResourceKind::Model))
    }
    pub fn model(&self, asset: u32) -> Option<&ModelResource> {
        self.models.get(&asset).map(Arc::as_ref)
    }
    pub fn actor_model(&self, actor: &Actor) -> Option<&ModelResource> {
        actor
            .model_resource()
            .and_then(|resource| self.model(resource))
    }

    pub fn clips(&self, resource: u32, source: AnimationSource) -> Option<&Clips> {
        match source {
            AnimationSource::Model => self.models.get(&resource).map(|model| &model.clips),
            AnimationSource::Resource => self.animations.get(&resource),
        }
    }

    pub fn clip_duration(
        &self,
        actor: &Actor,
        resource: u32,
        source: AnimationSource,
        slot: u16,
    ) -> Option<u32> {
        if source == AnimationSource::Resource
            && let Some(model) = self.actor_model(actor)
            && let Some(&duration) = model.bank_durations.get(&(resource, slot))
        {
            return Some(duration);
        }
        self.clips(resource, source)?.get(&slot).copied()
    }

    pub fn attachment_point(&self, actor: &Actor, node: usize, tick: u32) -> Lookup<[f32; 3]> {
        let model = self.actor_model(actor).ok_or("actor model is missing")?;
        let name = model.names.get(node).ok_or("bone index is missing")?;
        let matrix = self
            .bone_matrix(actor, name, tick)
            .map_err(|e| format!("{e:#}"))?;
        let point = matrix[3][..3].try_into().unwrap();
        Ok(transform_point(actor.local_matrix(), point))
    }

    /// Local node position, independent of the actor's placement and its parents.
    pub(crate) fn node_translation(
        &self,
        actor: &Actor,
        name: &str,
        tick: u32,
    ) -> anyhow::Result<[f32; 3]> {
        let model = self.actor_model(actor).context("node model missing")?;
        let rig = model
            .attachments
            .as_ref()
            .context("node skeleton missing")?;
        let skeleton = &rig.skeleton;
        let bone = skeleton.bone(name).context("node missing")?;
        let bind = skeleton.bones[usize::from(bone)].bind;
        let mut position = bind.translation;
        for layer in model.motion_layers(actor, tick).rev() {
            let (motion, frame) = layer.context("node animation pose missing")?;
            if let Some(track) = motion.tracks.iter().find(|track| track.bone == bone) {
                if model.reset_pose && !track.is_affine() && track.nodes[0].translation.is_none() {
                    continue;
                }
                position = track.sample(frame, bind)?.translation;
                break;
            }
        }
        for adjustment in actor.adjustments(bone, name) {
            if let Some(value) = adjustment.absolute_translation(tick) {
                position = value;
            }
        }
        Ok(position)
    }

    pub(crate) fn bone_matrix(
        &self,
        actor: &Actor,
        name: &str,
        tick: u32,
    ) -> anyhow::Result<Matrix> {
        let model = self
            .actor_model(actor)
            .context("attachment model is missing")?;
        let animated = actor.animation.is_some() || !actor.scenery_animations.is_empty();
        let rig = model.attachments.as_ref().context(if animated {
            "attachment pose is not prepared"
        } else {
            "attachment rest pose is not prepared"
        })?;
        let skeleton = &rig.skeleton;
        let bone = skeleton.bone(name).context("attachment bone is missing")?;
        let layers = model
            .motion_layers(actor, tick)
            .map(|layer| layer.context("attachment pose is not prepared"))
            .collect::<anyhow::Result<Vec<_>>>()?;
        skeleton.sample_adjusted_matrix(&layers, bone, model.reset_pose, &|index, bone, local| {
            actor.adjust_bone_pose(index, bone, local, tick)
        })
    }

    pub(crate) fn attachment_pose(&self, actor: &Actor) -> Option<&Motion> {
        self.actor_model(actor)?
            .motion(actor, actor.animation.as_ref()?)
    }
}
#[derive(Clone, Default)]
pub struct ModelResource {
    pub key: Option<ModelKey>,
    pub service_motions: BTreeMap<ServiceMotion, Animation>,
    pub character: Option<characters::Key>,
    pub native_resource: Option<u32>,
    pub collision: Arc<resonance_content::field::ModelCollision>,
    pub has_eyes: bool,
    pub toon_lighting: bool,
    /// Attachment queries observe the scene's last evaluated model pose.
    pub attachment_pose_delay: u32,
    /// Compose sparse field controllers by channel from the mesh's rest pose.
    pub reset_pose: bool,
    pub names: Vec<String>,
    pub hidden_nodes: BTreeSet<u16>,
    pub clips: Clips,
    /// Actor overrides and scenery's own playback times. A newly selected
    /// model can replace a scenery default without changing the scenery itself.
    pub bank_durations: BTreeMap<(u32, u16), u32>,
    /// Pose bindings belong to the receiving skeleton, including external motion banks.
    pub attachments: Option<Inputs>,
}
impl ModelResource {
    fn motion(&self, actor: &Actor, animation: &Animation) -> Option<&Motion> {
        // A costume can replace the active body without replacing an old
        // motion's resource selector. Foreign model slots cannot alias locals.
        let bank = match animation.source {
            AnimationSource::Resource => Some(animation.resource),
            AnimationSource::Model
                if Some(animation.resource) == actor.resource
                    || Some(animation.resource) == actor.model_resource() =>
            {
                None
            }
            AnimationSource::Model => return None,
        };
        self.attachments
            .as_ref()?
            .clips
            .get(&(bank, animation.slot))
            .map(Arc::as_ref)
    }

    // Node translations search backwards for the last authored channel. Matrix
    // sampling composes every layer in order. Resolve both from the same clock.
    fn motion_layers<'a>(
        &'a self,
        actor: &'a Actor,
        tick: u32,
    ) -> impl DoubleEndedIterator<Item = Option<(&'a Motion, f32)>> {
        actor
            .animation
            .iter()
            .chain(actor.scenery_animations.values())
            .map(move |animation| {
                let motion = self.motion(actor, animation)?;
                let tick = animation.sample(
                    tick,
                    self.attachment_pose_delay,
                    animation.duration_ticks as f32,
                );
                Some((motion, Inputs::frame(motion, tick)))
            })
    }

    /// Use the first available local clip. Service motions may instead reference
    /// an external bank, so they keep their prepared resource and source.
    pub(crate) fn local_animation(
        &self,
        resource: u32,
        slots: &[u16],
        tick: u32,
    ) -> Option<Animation> {
        slots.iter().find_map(|&slot| {
            let &duration = self.clips.get(&slot)?;
            Some(Animation::new(resource, slot, duration, tick))
        })
    }

    pub fn service_animation(&self, role: ServiceMotion, tick: u32) -> Lookup<Animation> {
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
impl BoneAdjustment {
    fn absolute_translation(&self, tick: u32) -> Option<[f32; 3]> {
        self.translation
            .as_ref()?
            .absolute
            .then(|| self.translation(tick))
    }
}

impl Actor {
    fn adjustments<'a>(
        &'a self,
        index: u16,
        name: &'a str,
    ) -> impl Iterator<Item = &'a BoneAdjustment> {
        self.appearance
            .bone_adjustments
            .values()
            .filter(move |adjustment| match &adjustment.bone {
                BoneTarget::Name(target) => target == name,
                BoneTarget::Index(target) => *target == index,
            })
    }

    /// Apply authored joint controllers to a sampled local pose before hierarchy composition.
    pub fn adjust_bone_pose(
        &self,
        index: u16,
        bone: &Bone,
        mut local: LocalPose,
        tick: u32,
    ) -> LocalPose {
        for adjustment in self.adjustments(index, &bone.name) {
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
            if let Some(position) = adjustment.absolute_translation(tick) {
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

impl symphonia_script::vm::NativeAssetResolver for ResourceLibrary {
    fn matches_native(&self, asset: &AssetReference, number: i32) -> Lookup<bool> {
        let library = self.namespace()?;
        if asset.family == titles::Entry::FAMILY {
            let title = library.resource_key::<titles::Entry>(asset).script()?;
            return Ok(self.native_title(number)? == Some(title));
        }
        if asset.family == costumes::Entry::FAMILY {
            let key = library.resource_key::<costumes::Entry>(asset).script()?;
            let owner = &self.entry(key)?.character;
            if !library.contains_key(costumes::Entry::BINDINGS) {
                return Ok(false);
            }
            return Ok(owner
                .bindings::<costumes::Entry>(library)
                .script()?
                .and_then(|bindings| bindings.find(number as u32))
                == Some(key));
        }
        let Some(id) = native_selector(&asset.family, number) else {
            library.validate_asset(asset).script()?;
            return Ok(false);
        };
        library.native_asset_matches(asset, id).script()
    }
    fn project_native(&self, asset: &AssetReference) -> Lookup<i32> {
        let library = self.namespace()?;
        if asset.family == titles::Entry::FAMILY {
            let key = library.resource_key::<titles::Entry>(asset).script()?;
            return key.native_id(library).map(i32::from).script();
        }
        let id = if asset.family == costumes::Entry::FAMILY {
            let key = library.resource_key::<costumes::Entry>(asset).script()?;
            let owner = &self.entry(key)?.character;
            owner
                .bindings::<costumes::Entry>(library)
                .script()?
                .ok_or("character has no native costume selectors")?
                .original(key)
                .script()?
        } else {
            library.original_asset(asset).script()?
        };
        Ok(if asset.family == items::Entry::FAMILY {
            i32::from(u16::try_from(id).map_err(|_| "native item selector exceeds 16 bits")? as i16)
        } else {
            id as i32
        })
    }
}
