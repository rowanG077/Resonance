//! Named field resources use the same prepared clips, camera tracks and image
//! banks as native scenes. Handles belong to a single captured catalogue.
use super::*;
use crate::{
    library::{Library, Snapshot},
    preparation::ASSET_LIMIT,
    resources::{Key, Resource},
};

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Animation {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bindings: Vec<AnimationBinding>,
    /// Scenery tracks always use the idle slot on the selected scene section.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub scenery: BTreeMap<ScenerySection, SceneryMotion>,
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
#[repr(i32)]
pub enum ScenerySection {
    Main = ActorSelector::MainScenery.raw(),
    Second = ActorSelector::SecondScenery.raw(),
    Third = ActorSelector::ThirdScenery.raw(),
    Fourth = ActorSelector::FourthScenery.raw(),
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct SceneryMotion {
    pub motion: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub joints: crate::JointMap,
}

impl Resource for Animation {
    const FAMILY: &'static str = "animation";
    const ROOT: &'static str = "animations";
    const ENTRY: &'static str = "animation.jsonc";

    fn validate(&self) -> Result<()> {
        for motion in self
            .bindings
            .iter()
            .map(|b| &b.motion)
            .chain(self.scenery.values().map(|b| &b.motion))
        {
            validate_path(motion)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub motion: String,
}
impl Resource for Camera {
    const FAMILY: &'static str = "camera";
    const ROOT: &'static str = "cameras";
    const ENTRY: &'static str = "camera.jsonc";

    fn validate(&self) -> Result<()> {
        validate_path(&self.motion)
    }
}

pub type Overlay = crate::effect::OverlayArt;
impl Resource for Overlay {
    const FAMILY: &'static str = "overlay";
    const ROOT: &'static str = "overlays";
    const ENTRY: &'static str = "overlay.jsonc";

    fn validate(&self) -> Result<()> {
        Overlay::validate(self)?;
        ensure!(
            self.textures.iter().flatten().all(|t| t.size.is_some()),
            "overlay needs authored image coordinates"
        );
        Ok(())
    }
}

// These three families share the same transient field binding table.
// Keep each in a distinct range, clear of native selectors and temporary slots.
pub trait SceneResource: Resource {
    const BASE: u32;
}
impl SceneResource for Animation {
    const BASE: u32 = 0x8000_0000;
}
impl SceneResource for Camera {
    const BASE: u32 = 0x9000_0000;
}
impl SceneResource for Overlay {
    const BASE: u32 = 0xa000_0000;
}

pub fn handle<T: SceneResource>(library: &Library, key: &Key<T>) -> Result<u32> {
    let index = u32::try_from(library.catalogue()?.resolve(key)?)?;
    ensure!(index < 1 << 28, "field resource catalogue is too large");
    Ok(T::BASE | index)
}

pub fn capture_model(
    snapshot: &mut Snapshot,
    assets: &mut FieldAssets,
    model: &ModelKey,
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    let handle = u32::try_from(snapshot.catalogue::<Model>()?.resolve(model)?)?;
    if !assets.actors.iter().any(|actor| actor.resource == handle) {
        let actors = Actors::capture_resource(
            snapshot,
            assets,
            &ResourceSelection::Model {
                model: model.clone(),
                binding: None,
            },
            cancelled,
        )?;
        assets.actors.extend(actors);
    }
    Ok(())
}

/// Resolve additional scene dependencies after the script and scene workers join.
/// Each animation brings its target models, independent of declaration order.
pub fn capture<'a>(
    snapshot: &mut Snapshot,
    field: &mut FieldAssets,
    references: impl IntoIterator<Item = &'a symphonia_script::authored::AssetReference>,
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    let library = snapshot.library().clone();
    let mut seen = BTreeSet::new();
    let mut motions = Motions::new();
    let actor_count = field.actors.len();
    for asset in references {
        if !seen.insert((&asset.family, &asset.key)) {
            continue;
        }
        ensure!(!cancelled(), "field resource preparation cancelled");
        let path = &asset.key;
        match asset.family.as_str() {
            Model::FAMILY => {
                capture_model(snapshot, field, &ModelKey::new(path)?, cancelled)?;
            }
            crate::characters::Entry::FAMILY => {
                // A script can spawn the base model before recruitment and
                // the member's starting outfit immediately afterwards.
                let key = crate::characters::Key::new(path)?;
                let entry = library.catalogue()?.get(&key)?;
                let Some(initial) = &entry.initial else {
                    continue;
                };
                for costume in
                    std::iter::once(&initial.costume).chain(&entry.title_carry_reset_costume)
                {
                    if let Some(model) = costume.field_model(&library)? {
                        capture_model(snapshot, field, &model, cancelled)?;
                    }
                }
            }
            crate::costumes::Entry::FAMILY => {
                let key = crate::costumes::Key::new(path)?;
                if let Some(model) = key.field_model(&library)? {
                    capture_model(snapshot, field, &model, cancelled)?;
                }
            }
            Animation::FAMILY => {
                let key = Key::<Animation>::new(path)?;
                let id = handle(&library, &key)?;
                let bank = snapshot.capture_resource(&key)?;
                for model in bank.bindings.iter().flat_map(|binding| &binding.actors) {
                    capture_model(snapshot, field, model, cancelled)?;
                }
                for (section, binding) in bank.scenery {
                    let Some(part) = field
                        .parts
                        .iter_mut()
                        .find(|part| scenery_actor(part.resource) == section as i32)
                    else {
                        continue;
                    };
                    part.clips.push(crate::SceneClip {
                        motion: binding.motion,
                        joints: binding.joints,
                        resource_slot: symphonia_constants::AnimationSlot::Idle.raw(),
                        duration_seconds: 0.,
                        animation_resource: Some(id),
                        pose_chains: Vec::new(),
                    });
                }
                let mut read = |path: &str| {
                    ensure!(!cancelled(), "field animation preparation cancelled");
                    snapshot.read(path, ASSET_LIMIT)
                };
                Actors::bind_animations(
                    BTreeSet::new(),
                    BTreeMap::from([(id, bank.bindings)]),
                    &mut field.actors,
                    &library,
                    &mut read,
                )?;
                prepare_clips(
                    field
                        .parts
                        .iter_mut()
                        .chain(field.actors.iter_mut().flat_map(|actor| &mut actor.parts)),
                    &mut read,
                    Some(id),
                    None,
                    &mut motions,
                )?;
            }
            Camera::FAMILY => {
                let key = Key::<Camera>::new(path)?;
                let id = handle(&library, &key)?;
                let camera = snapshot.capture_resource(&key)?;
                let track = crate::camera_motion::CameraMotion::decode(
                    &snapshot.read(&camera.motion, ASSET_LIMIT)?,
                )?;
                ensure!(
                    field.camera_tracks.insert(id, track).is_none(),
                    "duplicate camera handle for {key}"
                );
            }
            Overlay::FAMILY => {
                let key = Key::<Overlay>::new(path)?;
                let id = handle(&library, &key)?;
                let overlay = snapshot.capture_resource(&key)?;
                for image in overlay.textures.iter().flatten().flat_map(|t| &t.images) {
                    snapshot.read(image, ASSET_LIMIT)?;
                }
                ensure!(
                    field.overlays.insert(id as i32, key.entry_path()).is_none(),
                    "duplicate overlay handle for {key}"
                );
            }
            crate::effect::Particle::FAMILY => {
                let key = Key::<crate::effect::Particle>::new(path)?;
                let particle = snapshot.capture_resource(&key)?;
                snapshot.read(&particle.sprite.texture, ASSET_LIMIT)?;
            }
            _ => {}
        }
    }
    if actor_count != field.actors.len() {
        field
            .validate()
            .with_context(|| format!("field {} script models", field.key))?;
    }
    Ok(())
}
