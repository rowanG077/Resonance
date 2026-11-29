//! Immutable model layout, prepared once by the existing glTF loader.
//! Reserve mapped entities at spawn so each view binds its draws and skeleton once.
use crate::materials::{MaterialSlot, TitleSurface};
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::{
    asset::{AssetPath, LoadContext},
    gltf::{
        GltfAssetLabel, GltfExtras, GltfLoaderSettings,
        extensions::{ErasedGltfExtensionHandler, GltfExtensionHandler, GltfExtensionHandlers},
        gltf,
    },
    mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes},
    prelude::*,
};
use resonance_content::{SceneMaterial, ScenePart};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

/// Source-world metadata is never copied into a live scene by reflection.
#[derive(Component)]
#[component(clone_behavior = Ignore)]
struct Model(Result<Arc<Data>, String>);

pub(super) fn prepared(scene: &WorldAsset) -> Result<Arc<Data>> {
    let mut query = scene
        .world
        .try_query::<&Model>()
        .context("scene layout missing")?;
    let model = query.single(&scene.world).context("scene layout missing")?;
    model
        .0
        .as_ref()
        .cloned()
        .map_err(|error| anyhow::anyhow!(error.clone()))
}

#[derive(Default)]
pub(super) struct Data {
    pub nodes: Vec<Node>,
    pub meshes: Vec<Vec<Handle<Mesh>>>,
    pub bones: Vec<usize>,
    pub render: Vec<usize>,
    pub named: BTreeMap<String, usize>,
}
pub(super) struct Node {
    pub source: Entity,
    pub name: Option<Name>,
    pub transform: Transform,
    pub parent: Option<usize>,
    pub draw: Option<Draw>,
    pub bone: Option<usize>,
    pub suffix: Mat4,
    pub global: Mat4,
    pub camera_facing: bool,
    /// Top-level authored node beneath a scene or non-authored wrapper.
    pub particle_origin: bool,
}
pub(super) struct Draw {
    pub mesh: Handle<Mesh>,
    pub slot: MaterialSlot,
    pub skin: Option<Skin>,
}
pub(super) struct Skin {
    pub joints: Vec<usize>,
    pub inverse_bindposes: Handle<SkinnedMeshInverseBindposes>,
}

impl Data {
    /// Visibility follows this draw's nearest joint and its indexed ancestors.
    /// Skip editor groups and mesh wrappers that inherit the same joint.
    pub fn bone_chain(&self, node: &Node) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(node.bone, |&bone| {
            let parent = self.nodes[self.bones[bone]].parent?;
            self.nodes[parent].bone
        })
    }

    pub fn check_bones(&self, count: usize) -> Result<()> {
        ensure!(
            count == 0 || count == self.bones.len(),
            "incomplete cooked animation skeleton: expected {count} bones, found {}",
            self.bones.len()
        );
        Ok(())
    }
    fn capture(world: &World, root: Entity, meshes: Vec<Vec<Handle<Mesh>>>) -> Result<Self> {
        profile_span!("model metadata");
        let mut query = world
            .try_query::<(Entity, &Transform)>()
            .context("model has no transforms")?;
        // Entity order fixes the public layout independently of Bevy archetypes.
        let mut sources: Vec<_> = query.iter(world).collect();
        sources.sort_unstable_by_key(|&(entity, _)| entity);
        let indices: HashMap<_, _> = sources
            .iter()
            .enumerate()
            .map(|(i, &(e, _))| (e, i))
            .collect();
        let mut bones = BTreeMap::new();
        let mut nodes = Vec::with_capacity(sources.len());
        let mut render = std::collections::BTreeSet::new();
        let mut authored = vec![None; sources.len()];
        for (index, (source, &transform)) in sources.into_iter().enumerate() {
            ensure!(transform.is_finite(), "invalid model transform");
            let entity = world.entity(source);
            let mut camera_facing = false;
            let extras = entity.get::<GltfExtras>();
            if let Some(extras) = extras {
                let value: serde_json::Value = serde_json::from_str(&extras.value)?;
                camera_facing = value["resonance_camera_facing"] == true;
                if let Some(b) = value.get("resonance_bone") {
                    let bone = usize::try_from(b.as_u64().context("invalid cooked bone index")?)?;
                    ensure!(
                        bone <= usize::from(u16::MAX),
                        "cooked bone index exceeds native range"
                    );
                    ensure!(
                        bones.insert(bone, index).is_none(),
                        "duplicate cooked bone index"
                    );
                    authored[index] = Some(bone);
                }
            }
            let parent = entity.get::<ChildOf>().map(ChildOf::parent);
            let particle_origin =
                extras.is_some() && parent.is_none_or(|p| world.get::<GltfExtras>(p).is_none());
            let parent = parent
                .map(|e| {
                    indices
                        .get(&e)
                        .copied()
                        .context("model has an unbound parent")
                })
                .transpose()?;
            let draw = match (entity.get::<Mesh3d>(), entity.get::<MaterialSlot>()) {
                (None, None) => None,
                (None, Some(_)) => anyhow::bail!("material slot has no mesh"),
                (Some(_), None) => anyhow::bail!("model mesh has no material slot"),
                (Some(mesh), Some(&slot)) => {
                    slot.index(meshes.len())?;
                    render.insert(index);
                    let mut skin = None;
                    if let Some(source) = entity.get::<SkinnedMesh>() {
                        let mut joints = Vec::with_capacity(source.joints.len());
                        for joint in &source.joints {
                            let &i = indices
                                .get(joint)
                                .context("model has an unbound skin joint")?;
                            joints.push(i);
                            render.insert(i);
                        }
                        skin = Some(Skin {
                            joints,
                            inverse_bindposes: source.inverse_bindposes.clone(),
                        });
                    }
                    Some(Draw {
                        mesh: mesh.0.clone(),
                        slot,
                        skin,
                    })
                }
            };
            nodes.push(Node {
                source,
                name: entity.get::<Name>().cloned(),
                transform,
                parent,
                draw,
                bone: None,
                suffix: Mat4::IDENTITY,
                global: Mat4::IDENTITY,
                camera_facing,
                particle_origin,
            });
        }
        ensure!(
            bones.keys().copied().eq(0..bones.len()),
            "incomplete cooked skeleton"
        );
        // Preserve the leaf-to-root multiplication order. No valid path can
        // exceed the node count, so cycle checks need no per-node allocation.
        for index in 0..nodes.len() {
            let (mut current, mut suffix, mut global, mut bone) =
                (Some(index), Mat4::IDENTITY, Mat4::IDENTITY, None);
            let mut depth = 0;
            while let Some(i) = current {
                depth += 1;
                ensure!(depth <= nodes.len(), "cyclic scene transform ancestry");
                let local = nodes[i].transform.to_matrix();
                bone = bone.or(authored[i]);
                if bone.is_none() {
                    suffix = local * suffix;
                }
                global = local * global;
                current = nodes[i].parent;
            }
            ensure!(
                global.is_finite() && suffix.is_finite(),
                "invalid scene transform matrix"
            );
            let node = &mut nodes[index];
            node.bone = bone;
            node.suffix = suffix;
            node.global = global;
        }
        ensure!(indices.contains_key(&root), "model scene root missing");
        // Match the existing breadth-first name resolution, excluding geometry wrappers.
        let mut named = BTreeMap::new();
        let mut pending = std::collections::VecDeque::from([root]);
        while let Some(entity) = pending.pop_front() {
            let children = world.get::<Children>(entity);
            pending.extend(children.into_iter().flat_map(|children| children.iter()));
            let node = &nodes[indices[&entity]];
            if node.draw.is_none()
                && node.parent.is_some()
                && !children.is_some_and(|children| {
                    children
                        .iter()
                        .any(|child| world.get::<Mesh3d>(child).is_some())
                })
                && let Some(name) = &node.name
            {
                named.insert(name.as_str().to_owned(), indices[&entity]);
            }
        }
        Ok(Self {
            nodes,
            meshes,
            bones: bones.into_values().collect(),
            render: render.into_iter().collect(),
            named,
        })
    }
}

#[derive(Clone, Default)]
struct Prepared {
    usage: bevy::asset::RenderAssetUsages,
    rotate: bool,
    meshes: Vec<Vec<Handle<Mesh>>>,
}
impl GltfExtensionHandler for Prepared {
    fn dyn_clone(&self) -> Box<dyn ErasedGltfExtensionHandler> {
        Box::new(self.clone())
    }
    fn on_root(
        &mut self,
        context: &mut LoadContext<'_>,
        gltf: &gltf::Gltf,
        settings: &GltfLoaderSettings,
    ) {
        self.usage = settings.load_meshes;
        self.rotate = settings
            .convert_coordinates
            .unwrap_or_default()
            .rotate_meshes;
        self.meshes = gltf
            .meshes()
            .map(|mesh| {
                mesh.primitives()
                    .map(|primitive| {
                        context.get_label_handle(
                            GltfAssetLabel::Primitive {
                                mesh: mesh.index(),
                                primitive: primitive.index(),
                            }
                            .to_string(),
                        )
                    })
                    .collect()
            })
            .collect();
    }
    async fn on_gltf_primitive(
        &mut self,
        _: &mut LoadContext<'_>,
        _: &gltf::Gltf,
        _: &gltf::Mesh<'_>,
        primitive: &gltf::Primitive<'_>,
        buffers: &[Vec<u8>],
        _: &bevy::platform::collections::HashMap<Box<str>, bevy::mesh::MeshVertexAttribute>,
        skinned: bool,
        _: bool,
        mesh: &mut Option<Mesh>,
    ) {
        if mesh.is_none() {
            *mesh = crate::materials::vertex::load(
                primitive,
                buffers,
                self.usage,
                self.rotate,
                skinned,
            );
        }
    }

    fn on_spawn_mesh_and_material(
        &mut self,
        _: &mut LoadContext<'_>,
        _: &gltf::Primitive,
        mesh: &gltf::Mesh,
        _: &gltf::Material,
        entity: &mut EntityWorldMut,
        _: &str,
    ) {
        entity.insert(MaterialSlot(mesh.index()));
    }
    fn on_scene_completed(
        &mut self,
        _: &mut LoadContext<'_>,
        _: &gltf::Scene<'_>,
        root: Entity,
        world: &mut World,
    ) {
        let data = Data::capture(world, root, self.meshes.clone())
            .map(Arc::new)
            .map_err(|error| format!("{error:#}"));
        world.entity_mut(root).insert(Model(data));
    }
}

pub(super) fn install(app: &mut App) {
    app.world_mut()
        .resource_mut::<GltfExtensionHandlers>()
        .0
        .write_blocking()
        .push(Box::new(Prepared::default()));
}

#[cfg(test)]
mod tests;

pub(super) struct Part {
    pub(super) spec: ScenePart,
    pub(super) has_eye_material: bool,
    // Retain all scenes, meshes and skins for the field's lifetime.
    // Resolve labeled assets only after this canonical model load finishes.
    pub(super) gltf: Handle<bevy::gltf::Gltf>,
    pub layout: Option<Arc<Data>>,
    pub(super) scene: Handle<WorldAsset>,
    pub(super) motions: Vec<Arc<resonance_content::animation::Motion>>,
    /// Only referenced textures need to be resident. Index by the authored
    /// texture number, independently of how many materials share each image.
    pub(super) textures: Vec<Option<Handle<Image>>>,
    pub(super) views: Vec<[Option<Handle<Image>>; 2]>,
}

pub(super) fn sample_views(
    material: &SceneMaterial,
    images: &mut Assets<Image>,
    cache: &mut super::scene::SampledImages,
    mut texture: impl FnMut(usize) -> Result<Handle<Image>>,
) -> Result<[Option<Handle<Image>>; 2]> {
    let mut views = [None, None];
    for (view, binding) in views.iter_mut().zip([&material.color, &material.multiply]) {
        if let Some(binding) = binding {
            let source = texture(binding.texture)?;
            *view = super::scene::sampled_image(Some((source, binding.clone())), images, cache);
        }
    }
    Ok(views)
}

/// Resolution owns sampler views alongside their source model. Every consumer
/// then borrows the same uploaded images, including models hidden by scripts.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct ModelAssets<'w> {
    pub server: Res<'w, AssetServer>,
    gltfs: Res<'w, Assets<bevy::gltf::Gltf>>,
    scenes: Res<'w, Assets<WorldAsset>>,
    pub images: ResMut<'w, Assets<Image>>,
    sampled: ResMut<'w, super::scene::SampledImages>,
}
impl Part {
    #[cfg(test)]
    pub(crate) fn fixture(spec: ScenePart) -> Self {
        Self {
            spec,
            has_eye_material: false,
            gltf: default(),
            scene: default(),
            layout: None,
            textures: vec![],
            views: vec![],
            motions: vec![],
        }
    }

    pub(super) fn group(
        parts: &[ScenePart],
        server: &AssetServer,
        loads: &crate::loading::LoadTasks,
    ) -> Vec<Self> {
        parts
            .iter()
            .cloned()
            .map(|spec| Self::load(spec, server, loads))
            .collect()
    }

    pub(super) fn load(
        spec: ScenePart,
        server: &AssetServer,
        loads: &super::loading::LoadTasks,
    ) -> Self {
        Self::load_in(spec, server, loads, crate::texture::model_path)
    }

    pub(super) fn load_in(
        spec: ScenePart,
        server: &AssetServer,
        loads: &super::loading::LoadTasks,
        path: impl Fn(&str) -> AssetPath<'static>,
    ) -> Self {
        let gltf = server
            .load_builder()
            .with_guard(loads.ticket())
            .load(path(&spec.mesh));
        let mut textures = vec![None; spec.textures.len()];
        for binding in spec
            .materials
            .iter()
            .flat_map(|m| m.color.iter().chain(&m.multiply))
        {
            textures[binding.texture].get_or_insert_with(|| {
                server
                    .load_builder()
                    .with_guard(loads.ticket())
                    .load(path(&spec.textures[binding.texture]))
            });
        }
        let has_eye_material = spec
            .appearance
            .as_ref()
            .and_then(|a| a.eyes)
            .is_some_and(|eyes| textures.get(eyes).is_some_and(Option::is_some));
        Self {
            gltf,
            layout: None,
            scene: Handle::default(),
            // The CPU preparation has already selected and bound each named clip.
            motions: spec.prepared_motion_snapshot().unwrap_or_default(),
            textures,
            views: Vec::new(),
            has_eye_material,
            spec,
        }
    }

    pub(super) fn resolve(&mut self, assets: &mut ModelAssets) -> Result<bool> {
        profile_span!("model resolution");
        let ModelAssets {
            server,
            gltfs,
            scenes,
            images,
            sampled,
        } = assets;
        if let Some(error) = self.load_error(server) {
            anyhow::bail!("{error}");
        }
        ensure!(
            self.motions.len() == self.spec.clips.len(),
            "model is missing prepared animation clips: {}",
            self.spec.mesh
        );
        if !server.is_loaded_with_dependencies(self.gltf.id())
            || !self
                .textures
                .iter()
                .flatten()
                .all(|h| images.contains(h.id()))
        {
            return Ok(false);
        }
        if self.layout.is_none() {
            let gltf = gltfs.get(&self.gltf).context("loaded model missing")?;
            self.scene = gltf.scenes.first().context("model has no scene")?.clone();
            if !server.is_loaded_with_dependencies(self.scene.id()) {
                return Ok(false);
            }
            let layout = prepared(scenes.get(&self.scene).context("loaded scene missing")?)?;
            ensure!(
                layout.meshes.len() == self.spec.materials.len(),
                "model material recipe differs: {}",
                self.spec.mesh
            );
            layout.check_bones(self.spec.bone_names.len())?;
            // A prefetched view remains alive until the field is ready.
            // SampledImages reuses it by source and sampler, even across parts.
            self.views = self
                .spec
                .materials
                .iter()
                .map(|material| {
                    sample_views(material, images, sampled, |i| {
                        self.textures[i].clone().context("missing model texture")
                    })
                })
                .collect::<Result<_>>()?;
            self.layout = Some(layout);
        }
        Ok(true)
    }

    fn load_error(&self, server: &AssetServer) -> Option<String> {
        std::iter::once(self.gltf.id().untyped())
            .chain(self.textures.iter().flatten().map(|h| h.id().untyped()))
            .find_map(|id| match server.get_load_states(id) {
                Some((bevy::asset::LoadState::Failed(error), _, _))
                | Some((_, _, bevy::asset::RecursiveDependencyLoadState::Failed(error))) => {
                    Some(format!("{}: {error}", self.spec.mesh))
                }
                _ => None,
            })
    }

    pub(super) fn spawn(&self, commands: &mut Commands, bundle: impl Bundle) -> (Entity, Instance) {
        let root = commands.spawn(bundle).id();
        (root, self.instantiate(commands, root))
    }

    pub(super) fn instantiate(&self, commands: &mut Commands, root: Entity) -> Instance {
        let data = self
            .layout
            .as_ref()
            .expect("model must resolve before spawning");
        instantiate(commands, root, self.scene.clone(), data.clone())
    }

    pub(super) fn pose_chains(&self, clip: Option<usize>) -> &[String] {
        clip.and_then(|i| self.spec.clips.get(i))
            .map_or(&[], |clip| &clip.pose_chains)
    }

    pub(super) fn outline_tint(&self, material: &resonance_content::SceneMaterial) -> Vec4 {
        self.spec
            .outline_color_for(material)
            .map_or(Vec4::ONE, |color| {
                Vec4::from_array(color.map(|c| f32::from(c) / 255.))
            })
    }

    pub(super) fn hides_material(
        &self,
        slot: usize,
        mut hidden: impl FnMut(&String) -> bool,
    ) -> bool {
        self.spec.material_nodes.get(slot).is_some_and(|nodes| {
            nodes
                .iter()
                .any(|&i| hidden(&self.spec.bone_names[usize::from(i)]))
        })
    }

    pub(super) fn sampled_images(&self) -> impl Iterator<Item = AssetId<Image>> {
        self.views.iter().flatten().flatten().map(Handle::id)
    }

    /// One handle per authored material. Mesh primitives sharing that slot
    /// retain a common binding even when their visibility differs.
    pub(super) fn materials<M: Asset>(
        &self,
        mut prepare: impl FnMut(usize, &SceneMaterial, TitleSurface) -> Handle<M>,
    ) -> Vec<Handle<M>> {
        self.spec
            .materials
            .iter()
            .zip(&self.views)
            .enumerate()
            .map(|(i, (spec, views))| {
                prepare(
                    i,
                    spec,
                    TitleSurface::model(&self.spec, spec, views.clone()),
                )
            })
            .collect()
    }
    pub(super) fn field_materials(
        &self,
        surfaces: &mut Assets<TitleSurface>,
        mut configure: impl FnMut(&mut TitleSurface, &SceneMaterial),
    ) -> Vec<Handle<TitleSurface>> {
        self.materials(|_, spec, mut surface| {
            surface.field_fog = true;
            configure(&mut surface, spec);
            surfaces.add(surface)
        })
    }
}

/// Session teardown needs only a tag, not a retained node map.
#[derive(Component)]
pub(super) struct Root;

/// Temporary mapping from a prepared model to its live entities.
#[derive(Component)]
pub(super) struct Instance {
    pub data: Arc<Data>,
    pub nodes: Vec<Entity>,
}
impl Instance {
    /// Slot bounds were checked at capture and the material count at resolution.
    pub fn draws(&self) -> impl Iterator<Item = (usize, Entity, usize)> {
        self.data
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, node)| Some((i, self.nodes[i], node.draw.as_ref()?.slot.0)))
    }

    pub fn bind_materials<M: Asset>(
        &self,
        commands: &mut Commands,
        materials: &[Handle<M>],
        mut configure: impl FnMut(bevy::ecs::system::EntityCommands, usize, usize),
    ) {
        for (index, entity, slot) in self.draws() {
            let mut draw = commands.entity(entity);
            draw.insert(crate::native::MeshMaterial3d(materials[slot].clone()));
            configure(draw, index, slot);
        }
    }

    /// The indexed skeleton may contain repeated names. Equipment historically
    /// resolves the last indexed joint by name, independently of mesh wrappers.
    pub fn indexed_joint(&self, spec: &ScenePart, name: &str) -> Option<(Entity, Entity)> {
        let i = spec.bone_names.iter().rposition(|bone| bone == name)?;
        let index = self.data.bones[i];
        Some((
            self.nodes[index],
            self.nodes[self.data.nodes[index].parent?],
        ))
    }

    pub fn binding(&self, count: usize) -> Result<crate::sparse_animation::Binding> {
        self.data.check_bones(count)?;
        Ok(crate::sparse_animation::Binding(
            self.data
                .bones
                .iter()
                .take(count)
                .map(|&index| (self.nodes[index], self.data.nodes[index].transform))
                .collect(),
        ))
    }
    /// Shadows may target named mesh wrappers as well as joints.
    pub fn named_entity(&self, name: &str) -> Option<Entity> {
        let i = self
            .data
            .nodes
            .iter()
            .rposition(|node| node.name.as_ref().is_some_and(|n| n.as_str() == name))?;
        Some(self.nodes[i])
    }

    /// Reuse the loader's name index for dynamics and attachments.
    pub fn joint(&self, name: &str) -> Option<(Entity, Entity)> {
        let &i = self.data.named.get(name)?;
        Some((self.nodes[i], self.nodes[self.data.nodes[i].parent?]))
    }

    #[cfg(test)]
    pub(crate) fn skeleton(world: &World, root: Entity) -> Result<Self> {
        let data = Arc::new(Data::capture(world, root, Vec::new())?);
        let nodes = data.nodes.iter().map(|node| node.source).collect();
        Ok(Self { data, nodes })
    }

    pub fn facing(&self) -> Vec<Entity> {
        self.data
            .bones
            .iter()
            .filter(|&&index| self.data.nodes[index].camera_facing)
            .map(|&index| self.nodes[index])
            .collect()
    }
}

/// Bevy honors an existing entity map, including mapped skin joints. Reserve
/// node IDs before the deferred scene copy so callers can enqueue their view
/// components immediately after the copy, without a second discovery system.
fn instantiate(
    commands: &mut Commands,
    root: Entity,
    handle: Handle<WorldAsset>,
    data: Arc<Data>,
) -> Instance {
    commands
        .entity(root)
        .insert(Root)
        .insert_if_new(Visibility::Inherited);
    let mut entities = bevy::ecs::entity::EntityHashMap::default();
    let nodes = data
        .nodes
        .iter()
        .map(|node| {
            let entity = commands.spawn_empty().id();
            entities.insert(node.source, entity);
            entity
        })
        .collect();
    commands.queue(move |world: &mut World| {
        profile_span!("scene cloning");
        let result = world.resource_scope(|world, scenes: Mut<Assets<WorldAsset>>| -> Result<()> {
            let scene = scenes
                .get(&handle)
                .context("prepared model scene missing")?;
            let registry = world.resource::<AppTypeRegistry>().clone();
            scene.write_to_world_with(world, &mut entities, &registry)?;
            for &entity in entities.values() {
                if world.get::<ChildOf>(entity).is_none() {
                    world.entity_mut(entity).insert(ChildOf(root));
                }
            }
            Ok(())
        });
        if let Err(error) = result {
            crate::diagnostics::fatal(world, "model instantiation", error);
        }
    });
    Instance { data, nodes }
}
