//! Load GLB meshes, palettes and indexed poses without instantiating a temporary scene.
//! One entity owns the model, including its joints in authored order.
use crate::{
    draw_order::{DrawOrder, Layer},
    materials::{MaterialSlot, TitleSurface},
    sparse_animation::affine::{Joint, Locals},
};
use anyhow::{Context as ContextExt, Result};
use bevy::{
    asset::{AssetLoader, AssetPath, LoadContext, io::Reader},
    prelude::*,
};
use resonance_content::{Required, SceneMaterial, ScenePart, model_preview::PreviewPart};
use std::{borrow::Cow, collections::BTreeMap, sync::Arc};

#[derive(Asset, TypePath)]
pub(super) struct Model(Arc<Data>);

#[cfg(test)]
impl Model {
    pub(super) fn layout(&self) -> Arc<Data> {
        self.0.clone()
    }
}

#[derive(Default)]
pub(super) struct Data {
    pub nodes: Vec<Node>,
    pub order: Vec<usize>,
    pub draws: Vec<Draw>,
    pub meshes: Vec<Vec<Handle<Mesh>>>,
    pub bones: Vec<usize>,
    pub render: Vec<usize>,
    pub named: BTreeMap<String, usize>,
}
#[derive(Default)]
pub(super) struct Node {
    pub geometry_leaf: bool,
    pub name: Option<Name>,
    pub transform: Transform,
    pub parent: Option<usize>,
    pub bone: Option<usize>,
    pub suffix: Mat4,
    pub global: Mat4,
    pub camera_facing: bool,
    /// Top-level authored node beneath a scene or non-authored wrapper.
    pub particle_origin: bool,
}
pub(super) struct Draw {
    pub node: usize,
    pub mesh: Handle<Mesh>,
    pub slot: MaterialSlot,
    pub skin: Option<Arc<Skin>>,
    pub bounds: Option<bevy::camera::primitives::Aabb>,
    pub morphed: bool,
}
pub(super) struct Skin {
    pub joints: Vec<usize>,
    pub inverse_bindposes: Box<[Mat4]>,
}

impl Data {
    #[cfg(test)]
    pub(crate) fn fixture(slots: impl IntoIterator<Item = usize>) -> Self {
        let mut layout = Self::default();
        for (node, slot) in slots.into_iter().enumerate() {
            layout.nodes.push(Node::default());
            layout.draws.push(Draw {
                node,
                mesh: default(),
                slot: MaterialSlot(slot),
                skin: None,
                bounds: None,
                morphed: false,
            });
            layout.render.push(node);
            layout.order.push(node);
        }
        layout
    }
    #[cfg(test)]
    pub(crate) fn instance(self, root: Entity) -> Instance {
        Instance {
            root,
            count: self.bones.len(),
            data: self.into(),
        }
    }

    /// Visibility follows this draw's nearest joint and its indexed ancestors.
    /// Skip editor groups and mesh wrappers that inherit the same joint.
    pub fn bone_chain(&self, node: &Node) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(node.bone, |&bone| {
            let parent = self.nodes[self.bones[bone]].parent?;
            self.nodes[parent].bone
        })
    }

    pub fn check_bones(&self, count: usize) -> Result<()> {
        (count == 0 || count == self.bones.len()).require_with(|| {
            format!(
                "incomplete cooked animation skeleton: expected {count} bones, found {}",
                self.bones.len()
            )
        })
    }
    // Build the first scene in authored depth-first order. Mesh instances are
    // leaves of the pose hierarchy and share buffers and skin palettes.
    fn assemble(
        document: &gltf::Document,
        meshes: Vec<Vec<Handle<Mesh>>>,
        buffers: &[Cow<'_, [u8]>],
    ) -> Result<Self> {
        let scene = document.scenes().next().context("model has no scene")?;
        let mut layout = Self {
            meshes,
            ..default()
        };
        layout.nodes.push(Node {
            name: Some(Name::new(scene.name().unwrap_or("Scene0").to_owned())),
            ..default()
        });
        let mut stack: Vec<_> = scene.nodes().map(|n| (n, 0, false)).collect();
        stack.reverse();
        let mut instances = vec![None; document.nodes().len()];
        let mut skins = Vec::new();
        while let Some((source, parent, parent_tagged)) = stack.pop() {
            let index = layout.nodes.len();
            instances[source.index()]
                .replace(index)
                .is_none()
                .require("cyclic or shared scene node")?;
            let transform = match source.transform() {
                gltf::scene::Transform::Matrix { matrix } => {
                    Transform::from_matrix(Mat4::from_cols_array_2d(&matrix))
                }
                gltf::scene::Transform::Decomposed {
                    translation,
                    rotation,
                    scale,
                } => Transform {
                    translation: translation.into(),
                    rotation: Quat::from_array(rotation),
                    scale: scale.into(),
                },
            };
            let name = source
                .name()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("GltfNode{}", source.index()));
            layout.nodes.push(Node::read(
                name,
                parent,
                transform,
                source.extras(),
                parent_tagged,
            )?);
            let tagged = source.extras().is_some();
            let start = stack.len();
            stack.extend(source.children().map(|child| (child, index, tagged)));
            stack[start..].reverse();
            let Some(mesh) = source.mesh() else { continue };
            let slot = MaterialSlot(mesh.index());
            let primitives = &layout.meshes[slot.index(layout.meshes.len())?];
            let label = mesh.name().unwrap_or("Mesh");
            for primitive in mesh.primitives() {
                let name = match primitive.material().name() {
                    Some(material) => format!("{label}.{material}"),
                    None => label.to_owned(),
                };
                let mut leaf =
                    Node::read(name, index, Transform::IDENTITY, primitive.extras(), tagged)?;
                leaf.geometry_leaf = leaf.bone.is_none();
                let bounds = primitive.bounding_box();
                if let Some(skin) = source.skin() {
                    skins.push((layout.draws.len(), skin.index()));
                }
                layout.draws.push(Draw {
                    node: layout.nodes.len(),
                    mesh: primitives[primitive.index()].clone(),
                    slot,
                    skin: None,
                    bounds: Some(bevy::camera::primitives::Aabb::from_min_max(
                        bounds.min.into(),
                        bounds.max.into(),
                    )),
                    morphed: primitive.morph_targets().len() != 0,
                });
                layout.nodes.push(leaf);
            }
        }
        // The original scene was sorted by Bevy Entity, which numbers a fresh
        // world in reverse spawn order. Preserve the tie-break for equal-depth
        // transparent draws and repeated joint names.
        let last = layout.nodes.len() - 1;
        layout.nodes.reverse();
        for node in &mut layout.nodes {
            node.parent = node.parent.map(|p| last - p);
        }
        for draw in &mut layout.draws {
            draw.node = last - draw.node;
        }
        // Joints may appear after the instanced mesh, or in a different branch.
        let mut palettes = vec![None; document.skins().len()];
        for (draw, id) in skins {
            if palettes[id].is_none() {
                let skin = document.skins().nth(id).context("missing skin")?;
                let joints = skin
                    .joints()
                    .map(|node| {
                        instances[node.index()]
                            .map(|i| last - i)
                            .context("model has an unbound skin joint")
                    })
                    .collect::<Result<_>>()?;
                // The layout and its immutable inverse matrices share one lifetime.
                let reader = skin.reader(|buffer| Some(&buffers[buffer.index()]));
                let inverse_bindposes = match reader.read_inverse_bind_matrices() {
                    Some(rows) => rows.map(|m| Mat4::from_cols_array_2d(&m)).collect(),
                    None => vec![Mat4::IDENTITY; skin.joints().len()].into(),
                };
                palettes[id] = Some(Arc::new(Skin {
                    joints,
                    inverse_bindposes,
                }));
            }
            layout.draws[draw].skin = palettes[id].clone();
        }
        layout.draws.reverse();
        layout.finish()
    }

    fn finish(mut self) -> Result<Self> {
        let nodes = &mut self.nodes;
        let mut bones = BTreeMap::new();
        let mut children = vec![vec![]; nodes.len()];
        let mut sockets = vec![true; nodes.len()];
        for (i, node) in nodes.iter().enumerate() {
            node.transform
                .is_finite()
                .require("invalid model transform")?;
            if let Some(bone) = node.bone {
                bones
                    .insert(bone, i)
                    .is_none()
                    .require("duplicate cooked bone index")?;
            }
            if let Some(parent) = node.parent {
                children[parent].push(i);
            } else {
                self.order.push(i);
                sockets[i] = false;
            }
        }
        bones
            .keys()
            .copied()
            .eq(0..bones.len())
            .require("incomplete cooked skeleton")?;
        self.bones = bones.into_values().collect();
        for draw in &self.draws {
            draw.slot.index(self.meshes.len())?;
            self.render.push(draw.node);
            sockets[draw.node] = false;
            if let Some(parent) = nodes[draw.node].parent {
                sockets[parent] = false;
            }
            if let Some(skin) = &draw.skin {
                self.render.extend_from_slice(&skin.joints);
            }
        }
        self.render.sort_unstable();
        self.render.dedup();
        // Keep breadth-first socket order and leaf-to-root multiplication.
        let authored: Vec<_> = nodes.iter().map(|node| node.bone).collect();
        let mut level = 0;
        for i in 0..nodes.len() {
            // Socket names resolve in authored sibling order. Pose updates
            // visit the same levels in the reverse sibling order.
            if i == level {
                level = self.order.len();
                for &index in self.order[i..level].iter().rev() {
                    if sockets[index]
                        && let Some(name) = &nodes[index].name
                    {
                        self.named.insert(name.as_str().to_owned(), index);
                    }
                }
            }
            let index = *self
                .order
                .get(i)
                .context("cyclic scene transform ancestry")?;
            self.order.extend_from_slice(&children[index]);
            let (mut suffix, mut global, mut bone) = (Mat4::IDENTITY, Mat4::IDENTITY, None);
            for current in std::iter::successors(Some(index), |&n| nodes[n].parent) {
                let local = nodes[current].transform.to_matrix();
                bone = bone.or(authored[current]);
                if bone.is_none() {
                    suffix = local * suffix;
                }
                global = local * global;
            }
            (global.is_finite() && suffix.is_finite()).require("invalid scene transform matrix")?;
            let node = &mut nodes[index];
            node.bone = bone;
            node.suffix = suffix;
            node.global = global;
        }
        Ok(self)
    }
}

impl Node {
    fn read(
        name: String,
        parent: usize,
        transform: Transform,
        extras: &gltf::json::Extras,
        parent_tagged: bool,
    ) -> Result<Self> {
        let mut node = Self {
            name: Some(Name::new(name)),
            parent: Some(parent),
            transform,
            ..default()
        };
        if let Some(extras) = extras {
            let value: serde_json::Value = serde_json::from_str(extras.get())?;
            node.particle_origin = !parent_tagged;
            node.camera_facing = value["resonance_camera_facing"] == true;
            if let Some(index) = value.get("resonance_bone") {
                node.bone = Some(u16::try_from(
                    index.as_u64().context("invalid cooked bone index")?,
                )? as usize);
            }
        }
        Ok(node)
    }
}

#[derive(TypePath)]
struct ModelLoader;
impl AssetLoader for ModelLoader {
    type Asset = Model;
    type Settings = ();
    type Error = anyhow::Error;
    fn extensions(&self) -> &[&str] {
        &["glb"]
    }
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        context: &mut LoadContext<'_>,
    ) -> Result<Model> {
        use base64::prelude::*;
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let (document, mut blob) = resonance_content::media::gltf_document(&bytes)?;
        let mut buffers = Vec::new();
        for buffer in document.buffers() {
            use gltf::buffer::Source::*;
            let data = match buffer.source() {
                Bin => Cow::Borrowed(blob.take().context("missing GLB buffer")?),
                Uri(uri) => Cow::Owned({
                    let uri = percent_encoding::percent_decode_str(uri).decode_utf8()?;
                    if let Some(data) = uri.strip_prefix("data:") {
                        let (mime, bytes) = data.split_once(',').context("invalid buffer URI")?;
                        let kind = mime.strip_suffix(";base64").unwrap_or(mime);
                        matches!(kind, "application/octet-stream" | "application/gltf-buffer")
                            .require("unsupported buffer URI")?;
                        if kind == mime {
                            bytes.as_bytes().to_vec()
                        } else {
                            BASE64_STANDARD.decode(bytes)?
                        }
                    } else {
                        context
                            .read_asset_bytes(context.path().resolve_embed_str(&uri)?)
                            .await?
                    }
                }),
            };
            (data.len() >= buffer.length()).require("truncated model buffer")?;
            buffers.push(data);
        }
        let mut skinned = vec![false; document.meshes().len()];
        for node in document.nodes() {
            if node.skin().is_some()
                && let Some(mesh) = node.mesh()
            {
                skinned[mesh.index()] = true;
            }
        }
        let mut meshes = Vec::new();
        for mesh in document.meshes() {
            let mut parts = Vec::new();
            for primitive in mesh.primitives() {
                let geometry =
                    crate::materials::vertex::load(&primitive, &buffers, skinned[mesh.index()])
                        .context("unsupported model primitive or missing positions")?;
                let label = format!("Mesh{}/Primitive{}", mesh.index(), primitive.index());
                parts.push(context.add_labeled_asset(label, geometry));
            }
            meshes.push(parts);
        }
        Ok(Model(Arc::new(Data::assemble(
            &document, meshes, &buffers,
        )?)))
    }
}

pub(super) fn install(app: &mut App) {
    app.init_asset::<Model>().register_asset_loader(ModelLoader);
}

#[cfg(test)]
mod tests;

/// A model keeps the GLB and the source images selected at admission. Actor
/// materials index by authored texture, so unused palette slots remain empty.
pub(super) struct Part<S = ScenePart> {
    pub spec: Arc<S>,
    pub gltf: Handle<Model>,
    pub textures: Vec<Option<Handle<Image>>>,
    pub has_eye_material: bool,
    pub plan: Option<Plan>,
}

pub(super) fn asset_ready(server: &AssetServer, id: bevy::asset::UntypedAssetId) -> Result<bool> {
    use bevy::asset::{DependencyLoadState, LoadState, RecursiveDependencyLoadState as Recursive};
    match server.get_load_states(id) {
        Some((LoadState::Failed(error), _, _)) => {
            anyhow::bail!("asset {:?} failed to load: {error}", server.get_path(id))
        }
        Some((_, _, Recursive::Failed(error))) => {
            anyhow::bail!("asset {:?} dependency failed: {error}", server.get_path(id))
        }
        Some((LoadState::Loaded, DependencyLoadState::Loaded, Recursive::Loaded)) => Ok(true),
        _ => Ok(false),
    }
}

pub(super) trait Definition {
    fn scene(&self) -> &ScenePart;
}
impl Definition for ScenePart {
    fn scene(&self) -> &ScenePart {
        self
    }
}
impl Definition for PreviewPart {
    fn scene(&self) -> &ScenePart {
        &self.scene
    }
}

/// The path resolver and the capture travel together for every dependency
/// of a model, including its palette, sprites and optional scenery.
pub(super) struct Loader<'a> {
    pub server: &'a AssetServer,
    pub tasks: crate::loading::LoadTasks,
    path: &'a dyn Fn(&str) -> AssetPath<'static>,
}
impl<'a> Loader<'a> {
    pub fn new(server: &'a AssetServer, tasks: crate::loading::LoadTasks) -> Self {
        Self {
            server,
            tasks,
            path: &crate::texture::model_path,
        }
    }
    pub fn paths(mut self, paths: &'a dyn Fn(&str) -> AssetPath<'static>) -> Self {
        self.path = paths;
        self
    }
    pub fn asset<A: Asset>(&self, name: &str) -> Handle<A> {
        self.server
            .load_builder()
            .with_guard(self.tasks.ticket())
            .load((self.path)(name))
    }
    pub fn sampled(&self, name: &str, sampler: bevy::image::ImageSampler) -> Handle<Image> {
        self.server
            .load_builder()
            .with_guard(self.tasks.ticket())
            .with_settings(move |s: &mut bevy::image::ImageLoaderSettings| {
                s.sampler = sampler.clone()
            })
            .load((self.path)(name))
    }
    pub fn linear(&self, name: &str) -> Handle<Image> {
        self.sampled(name, bevy::image::ImageSampler::linear())
    }
    pub fn parts(&self, parts: &[ScenePart]) -> Vec<Part> {
        parts.iter().cloned().map(|spec| self.part(spec)).collect()
    }
    pub fn part(&self, spec: ScenePart) -> Part {
        self.read(spec, false)
    }
    pub fn read<S: Definition>(&self, definition: S, full_palette: bool) -> Part<S> {
        let spec = definition.scene();
        let gltf = self.asset(&spec.mesh);
        let mut textures = vec![None; spec.textures.len()];
        if full_palette {
            // Battle material switches and preview overrides can select slots
            // unused by the initial mesh. Keep those images available too.
            for (slot, name) in textures.iter_mut().zip(&spec.textures) {
                *slot = Some(self.linear(name));
            }
        } else {
            for (_, binding) in spec.materials.iter().flat_map(SceneMaterial::stages) {
                let i = binding.texture;
                textures[i].get_or_insert_with(|| self.asset(&spec.textures[i]));
            }
        }
        Part::new(definition, gltf, textures)
    }
}

impl<S: Definition> Part<S> {
    pub fn new(spec: S, gltf: Handle<Model>, textures: Vec<Option<Handle<Image>>>) -> Self {
        let has_eye_material = spec
            .scene()
            .appearance
            .as_ref()
            .and_then(|a| a.eyes)
            .is_some_and(|eyes| textures.get(eyes).is_some_and(Option::is_some));
        Self {
            spec: Arc::new(spec),
            gltf,
            textures,
            has_eye_material,
            plan: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn fixture(spec: S) -> Self {
        Self::new(spec, default(), default())
    }

    pub fn images(&self) -> impl Iterator<Item = &Handle<Image>> {
        self.textures.iter().flatten()
    }

    /// Geometry, skeleton and sampled textures become available together.
    /// Preloading retains the views even when the script hides every instance.
    pub fn loaded(&self, server: &AssetServer) -> Result<bool> {
        asset_ready(server, self.gltf.id().untyped())
            .with_context(|| self.spec.scene().mesh.clone())
    }

    pub fn bind(
        &self,
        models: &Assets<Model>,
        images: &mut Assets<Image>,
        cache: &super::scene::SampledImages,
    ) -> Result<Option<Plan>> {
        let Some(Model(layout)) = models.get(&self.gltf) else {
            return Ok(None);
        };
        let spec = self.spec.scene();
        (layout.meshes.len() == spec.materials.len())
            .require_with(|| format!("model material recipe differs: {}", spec.mesh))?;
        let mut views = Vec::with_capacity(spec.materials.len());
        for material in &spec.materials {
            let mut slot = [None, None];
            for (i, binding) in material.stages() {
                let source = self
                    .textures
                    .get(binding.texture)
                    .and_then(Option::as_ref)
                    .with_context(|| format!("missing model texture {}", binding.texture))?;
                slot[i] = Some(cache.sample(images, source, binding));
            }
            views.push(slot);
        }
        Ok(Some(Plan {
            layout: layout.clone(),
            views,
        }))
    }
}

#[derive(Default)]
pub(super) struct Plan {
    pub layout: Arc<Data>,
    views: Vec<[Option<Handle<Image>>; 2]>,
}

impl Plan {
    /// Primitives sharing one slot use the same material, even if they have
    /// different visibility or skinning. Apply mutable draw policy last.
    pub fn surfaces<'a>(
        &'a self,
        spec: &'a ScenePart,
    ) -> impl Iterator<Item = (usize, &'a SceneMaterial, TitleSurface)> + 'a {
        spec.materials
            .iter()
            .zip(&self.views)
            .enumerate()
            .map(move |(i, (material, views))| {
                (
                    i,
                    material,
                    TitleSurface::model(spec, material, views.clone()),
                )
            })
    }
}

/// Resolution owns sampler views alongside their source model. Every consumer
/// then borrows the same uploaded images, including models hidden by scripts.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct ModelAssets<'w> {
    pub server: Res<'w, AssetServer>,
    models: Res<'w, Assets<Model>>,
    pub images: ResMut<'w, Assets<Image>>,
    sampled: Res<'w, super::scene::SampledImages>,
}
impl<S: Definition> Part<S> {
    pub(super) fn resolve(&mut self, assets: &mut ModelAssets) -> Result<bool> {
        profile_span!("model resolution");
        let server = &assets.server;
        let ready = self.loaded(server)?;
        for image in self.images() {
            asset_ready(server, image.id().untyped())
                .with_context(|| self.spec.scene().mesh.clone())?;
        }
        self.spec.scene().has_motions().require_with(|| {
            format!(
                "model is missing prepared animation clips: {}",
                self.spec.scene().mesh
            )
        })?;
        if !ready || !self.images().all(|h| assets.images.contains(h.id())) {
            return Ok(false);
        }
        if self.plan.is_none() {
            let plan = self
                .bind(&assets.models, &mut assets.images, &assets.sampled)?
                .with_context(|| {
                    format!("loaded model or scene missing: {}", self.spec.scene().mesh)
                })?;
            plan.layout
                .check_bones(self.spec.scene().bone_names.len())?;
            self.plan = Some(plan);
        }
        Ok(true)
    }

    /// Locals belong to a live pose. A rigid scenery batch can use the
    /// authored matrices directly, even when the file contains a skin.
    pub fn instantiate(&self, commands: &mut Commands, root: Entity, scenery: bool) -> Instance {
        let scene = self.spec.scene();
        let data = self.resolved().layout.clone();
        let count = scene.bone_names.len();
        let mut entity = commands.entity(root);
        entity.insert(Root);
        if !scenery || count != 0 || scene.secondary_motion.has_active_chains() {
            entity.insert(Locals::new(data.clone()));
        }
        Instance { data, root, count }
    }

    pub fn resolved(&self) -> &Plan {
        self.plan
            .as_ref()
            .expect("model must resolve before binding")
    }

    /// Scene publication checks that every authored clip has a matching bound curve.
    pub(super) fn motion(&self, index: usize) -> &resonance_content::animation::Motion {
        self.spec
            .scene()
            .motion(index)
            .expect("prepared animation clip")
    }

    pub(super) fn pose_chains(&self, clip: Option<usize>) -> &[String] {
        clip.and_then(|i| self.spec.scene().clips.get(i))
            .map_or(&[], |clip| &clip.pose_chains)
    }

    pub(super) fn outline_tint(&self, material: &resonance_content::SceneMaterial) -> Vec4 {
        self.spec
            .scene()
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
        self.spec
            .scene()
            .material_nodes
            .get(slot)
            .is_some_and(|nodes| {
                nodes
                    .iter()
                    .any(|&i| hidden(&self.spec.scene().bone_names[usize::from(i)]))
            })
    }

    pub(super) fn sampled_images(&self) -> impl Iterator<Item = AssetId<Image>> {
        self.resolved()
            .views
            .iter()
            .flatten()
            .flatten()
            .map(Handle::id)
    }

    /// One handle per authored material. Mesh primitives sharing that slot
    /// retain a common binding even when their visibility differs.
    pub(super) fn materials<M: Asset>(
        &self,
        mut prepare: impl FnMut(usize, &SceneMaterial, TitleSurface) -> Handle<M>,
    ) -> Vec<Slot<M>> {
        self.resolved()
            .surfaces(self.spec.scene())
            .map(|(i, material, base)| Slot::new(prepare(i, material, base)))
            .collect()
    }
    pub(super) fn field_materials(
        &self,
        surfaces: &mut Assets<TitleSurface>,
        mut configure: impl FnMut(&mut TitleSurface, &SceneMaterial),
    ) -> Vec<Slot> {
        self.materials(|_, spec, mut surface| {
            surface.field_fog = true;
            configure(&mut surface, spec);
            surfaces.add(surface)
        })
    }
}

/// A material is bound once per authored slot, even if several primitives or
/// bones draw it. Only visibility belongs to individual draw instances.
#[derive(Component)]
#[require(Visibility, Transform)]
pub(crate) struct Batch<M: Asset = TitleSurface> {
    pub data: Arc<Data>,
    /// Animated and sampled models publish final skin and draw matrices here.
    /// Rigid scenery uses the asset bind pose and root transform.
    pub transforms: Vec<GlobalTransform>,
    pub slots: Vec<Slot<M>>,
    pub visible: Vec<bool>,
    /// Shared interpolation factor for animated overworld materials.
    pub fraction: f32,
}
pub(crate) struct Slot<M: Asset = TitleSurface> {
    pub material: Handle<M>,
    pub order: DrawOrder,
    pub sample: Option<Box<crate::native::SceneSample>>,
}
impl<M: Asset> Slot<M> {
    pub fn new(material: Handle<M>) -> Self {
        Self {
            material,
            order: DrawOrder(Layer::Scene(0), 0, 0),
            sample: None,
        }
    }
}

impl<M: Asset> Batch<M> {
    pub fn new(data: Arc<Data>, slots: Vec<Slot<M>>) -> Self {
        let visible = vec![true; data.draws.len()];
        Self {
            data,
            visible,
            slots,
            transforms: Vec::new(),
            fraction: 0.,
        }
    }

    pub fn sampled(data: Arc<Data>, slots: Vec<Slot<M>>) -> Self {
        let mut batch = Self::new(data, slots);
        batch
            .transforms
            .resize(batch.data.nodes.len(), GlobalTransform::IDENTITY);
        batch
    }

    pub fn first_slot(&self) -> Option<&Slot<M>> {
        self.data.draws.first().map(|d| &self.slots[d.slot.0])
    }

    pub fn draws(&self) -> impl Iterator<Item = (&Draw, &Slot<M>)> {
        self.data
            .draws
            .iter()
            .zip(&self.visible)
            .filter(|(_, visible)| **visible)
            .map(|(draw, _)| (draw, &self.slots[draw.slot.0]))
    }

    pub fn set_visibility(&mut self, mut visible: impl FnMut(&Data, &Draw) -> bool) -> bool {
        let mut changed = false;
        for (draw, shown) in self.data.draws.iter().zip(&mut self.visible) {
            let next = visible(&self.data, draw);
            changed |= *shown != next;
            *shown = next;
        }
        changed
    }

    #[cfg(test)]
    pub(crate) fn fixture(data: Arc<Data>, materials: &[Handle<M>]) -> Self {
        Self::sampled(data, materials.iter().cloned().map(Slot::new).collect())
    }
}

/// Session teardown needs only a tag, not a retained node map.
#[derive(Component)]
pub(super) struct Root;

/// All instances address the same indexed bind transforms in the asset.
#[derive(Clone)]
pub(super) struct Instance {
    pub data: Arc<Data>,
    pub root: Entity,
    // Resolution verifies a complete skeleton or zero authored channels.
    pub count: usize,
}
impl Instance {
    pub fn node(&self, index: usize) -> Joint {
        Joint::new(self.root, index)
    }

    pub fn batch<M: Asset>(self, slots: Vec<Slot<M>>) -> Batch<M> {
        Batch::new(self.data, slots)
    }
    /// The indexed skeleton may contain repeated names. Equipment historically
    /// resolves the last indexed joint by name, independently of mesh wrappers.
    pub fn indexed_joint(&self, spec: &ScenePart, name: &str) -> Option<Joint> {
        let i = spec.bone_names.iter().rposition(|bone| bone == name)?;
        let index = self.data.bones[i];
        self.data.nodes[index].parent.map(|_| self.node(index))
    }

    pub fn channels(&self) -> &[usize] {
        &self.data.bones[..self.count]
    }

    pub fn bones(&self) -> impl ExactSizeIterator<Item = (Joint, Transform)> + '_ {
        self.channels()
            .iter()
            .map(|&i| (self.node(i), self.data.nodes[i].transform))
    }

    pub fn rest(&self, index: usize) -> Transform {
        self.data.nodes[self.channels()[index]].transform
    }

    /// Shadows may target named mesh wrappers as well as joints.
    pub fn named_entity(&self, name: &str) -> Option<Joint> {
        let i = self
            .data
            .nodes
            .iter()
            .rposition(|node| node.name.as_ref().is_some_and(|n| n.as_str() == name))?;
        Some(self.node(i))
    }

    /// Reuse the loader's name index for dynamics and attachments.
    pub fn joint(&self, name: &str) -> Option<Joint> {
        self.data.named.get(name).map(|&i| self.node(i))
    }

    #[cfg(test)]
    pub(crate) fn skeleton(nodes: serde_json::Value) -> Result<Self> {
        let scene =
            serde_json::json!({"asset":{"version":"2.0"},"scenes":[{"nodes":[0]}],"nodes":nodes});
        let gltf = gltf::Gltf::from_slice(&serde_json::to_vec(&scene)?)?;
        Ok(Data::assemble(&gltf.document, vec![], &[])?.instance(Entity::PLACEHOLDER))
    }

    pub fn facing(&self) -> impl Iterator<Item = Joint> + '_ {
        self.data
            .bones
            .iter()
            .filter(|&&index| self.data.nodes[index].camera_facing)
            .map(|&index| self.node(index))
    }
}

#[cfg(test)]
pub(crate) fn identity_skin() -> Arc<Skin> {
    Arc::new(Skin {
        joints: vec![0],
        inverse_bindposes: Box::new([Mat4::IDENTITY]),
    })
}

#[cfg(test)]
impl<M: Asset> Batch<M> {
    pub(crate) fn skinned(
        mesh: Handle<Mesh>,
        material: Handle<M>,
        skin: Arc<Skin>,
    ) -> (Self, Locals) {
        let mut layout = Data::fixture([0]);
        layout.draws[0].mesh = mesh;
        layout.draws[0].skin = Some(skin);
        let data = Arc::new(layout);
        (
            Self::sampled(data.clone(), vec![Slot::new(material)]),
            Locals::new(data),
        )
    }
}
