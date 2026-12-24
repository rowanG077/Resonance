//! Reusable draws with every material and pipeline prepared before entry.
//! Particle state and submission order are supplied by the scene animation owner.
use crate::native::MeshMaterial3d;
use resonance_events::effect::Blend;
#[path = "effects_geometry.rs"]
mod geometry;
#[path = "effects_resident.rs"]
pub(super) mod resident;

use super::{ActorOrder, LAYER};
use crate::{
    draw_order::{DrawOrder, Layer},
    gpu_prepare as gpu,
    materials::TitleSurface,
    scene::{SampledImages, sampled_image},
};
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::{
    camera::visibility::{NoFrustumCulling, RenderLayers},
    image::{ImageLoaderSettings, ImageSampler},
    prelude::*,
};
use resonance_battle::{BattleFrame, ModelFrame, ParticleFrame, ResourceId};
use resonance_content::{
    TextureBinding, TextureWrap,
    battle_effect::{EffectImage, EffectTexture as Texture},
    battle_effect::{
        declaration::Declaration,
        visual::{ModelVisual, ParticleTexture},
    },
    diagnostics::Diagnostics,
};
use resonance_game::battle::encounter::{Common, ModelAccessory, RenderEffect};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn load_sprite(
    server: &AssetServer,
    common: Option<&Common>,
    page: &EffectImage,
    loads: Option<&crate::loading::LoadTasks>,
) -> Handle<Image> {
    let path = common.map_or(page.path.as_str(), |battle| battle.sprite_path(page));
    server
        .load_builder()
        .with_guard(loads.map(crate::loading::LoadTasks::ticket))
        .with_settings(|settings: &mut ImageLoaderSettings| {
            settings.sampler = ImageSampler::linear();
        })
        .load(crate::texture::model_path(path))
}

struct LoadedTexture {
    spec: Texture,
    images: BTreeMap<usize, Handle<Image>>,
}
impl LoadedTexture {
    fn load(
        spec: Texture,
        pages: impl IntoIterator<Item = usize>,
        load_image: &mut impl FnMut(&EffectImage) -> Result<Handle<Image>>,
    ) -> Result<Self> {
        let images = pages
            .into_iter()
            .map(|page| {
                let image = spec
                    .images
                    .get(page)
                    .context("particle texture page missing")?;
                Ok((page, load_image(image)?))
            })
            .collect::<Result<_>>()?;
        Ok(Self { spec, images })
    }
}

struct Bank {
    declarations: BTreeMap<u16, Declaration>,
    palettes: BTreeMap<u16, BTreeSet<[u8; 2]>>,
    blends: BTreeMap<u16, BTreeSet<u8>>,
    textures: BTreeMap<u8, Vec<LoadedTexture>>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Atlas {
    resource: ResourceId,
    slot: u8,
    color: usize,
    alpha: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct MaterialKey {
    atlas: Option<Atlas>,
    blend: Blend,
    depth_test: bool,
    depth_write: bool,
    clip_below_floor: bool,
    cull_back: bool,
}

/// Particle model rendering differs from textured particle geometry.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ModelStyle {
    pub lit: bool,
    pub blend: Blend,
    pub depth_test: bool,
    pub depth_write: bool,
    pub cull_back: bool,
}
impl ModelStyle {
    pub(super) fn surface(self, mut surface: TitleSurface, toon: &Handle<Image>) -> TitleSurface {
        surface.toon_ramp =
            (self.lit && !surface.constant_color && surface.color.is_some()).then(|| toon.clone());
        surface.blend = Some(self.blend);
        surface.depth_test = self.depth_test;
        surface.depth_write = self.depth_write;
        surface.depth_equal = true;
        if !surface.constant_color {
            surface.cull = if self.cull_back {
                resonance_content::CullFace::Back
            } else {
                resonance_content::CullFace::None
            };
        }
        surface
    }
    pub(super) fn new(visual: &ModelVisual, opaque: bool) -> Self {
        Self {
            lit: visual.lit,
            blend: Blend::try_from(i32::from(visual.blend))
                .expect("validated model particle blend"),
            depth_test: visual.depth_test,
            depth_write: visual.blend == 0 && opaque && visual.depth_test,
            cull_back: visual.cull_back,
        }
    }
}

impl Bank {
    fn material(
        &self,
        resource: ResourceId,
        declaration: &Declaration,
        palettes: [u8; 2],
        cull_back: bool,
        blend: Option<u8>,
    ) -> Result<(MaterialKey, [u32; 2])> {
        let visual = declaration.particle_visual()?;
        let (atlas, size) = match visual.texture {
            ParticleTexture::Untextured => (None, [1; 2]),
            ParticleTexture::Atlas {
                slot,
                dual,
                palette_set,
            } => {
                let textures = &self.textures[&slot];
                let color = textures[0].spec.palette_image(palette_set, palettes[0])?;
                let alpha = dual
                    .then(|| textures[1].spec.palette_image(palette_set, palettes[1]))
                    .transpose()?;
                let page = &textures[0].spec.images[color];
                (
                    Some(Atlas {
                        resource,
                        slot,
                        color,
                        alpha,
                    }),
                    page.size,
                )
            }
        };
        Ok((
            MaterialKey {
                atlas,
                blend: *Blend::ALL
                    .get(usize::from(blend.unwrap_or(visual.blend)))
                    .context("unsupported particle blend")?,
                depth_test: visual.depth_test,
                depth_write: visual.depth_write,
                clip_below_floor: declaration.template()?.state.effect_group.is_some(),
                cull_back,
            },
            size,
        ))
    }
}

struct Draw {
    entity: Entity,
    data: crate::materials::GeometryData,
}

/// Sprites are built in the same coordinates as their owner and its bones.
/// A detached viewport places that entire space on its own render layer.
#[derive(Clone, Copy)]
pub(super) struct Placement {
    pub layer: usize,
    pub transform: Mat4,
}

pub(super) enum View {
    Battle(Mat3),
    Menu(Placement),
}

pub(super) struct Effects {
    diagnostics: Diagnostics,
    banks: BTreeMap<ResourceId, Bank>,
    materials: BTreeMap<MaterialKey, Handle<TitleSurface>>,
    draws: Vec<Draw>,
    vertices: geometry::Vertices,
    wing_resource: Option<ResourceId>,
    prepared: bool,
    mesh: Handle<Mesh>,
}

impl Effects {
    pub fn model_styles(&self) -> BTreeSet<ModelStyle> {
        self.banks
            .values()
            .flat_map(|bank| bank.declarations.values())
            .filter_map(|d| d.model_visual().ok())
            .flat_map(|v| [ModelStyle::new(v, true), ModelStyle::new(v, false)])
            .collect()
    }

    pub fn apply_models(
        &self,
        pool: &mut super::model_particles::Pool,
        particles: &[ParticleFrame],
        order: &ActorOrder,
        light: [f32; 3],
        commands: &mut Commands,
        surfaces: &mut Assets<TitleSurface>,
    ) -> Result<()> {
        pool.retain(particles, commands, surfaces);
        pool.clear_pose();
        for (index, particle) in particles.iter().enumerate() {
            if particle.model.is_none() {
                continue;
            }
            let result = (|| {
                let (style, pass) = self.model_pass(particle, order)?;
                pool.apply(particle, style, pass, index, light, commands, surfaces)
            })();
            if result.is_err() {
                pool.hide(particle.id, commands);
            }
            self.diagnostics.attempt(
                &format!(
                    "battle model particle {}:{}",
                    particle.resource, particle.member
                ),
                result,
            )?;
        }
        Ok(())
    }

    fn model_pass(
        &self,
        particle: &ParticleFrame,
        actors: &ActorOrder,
    ) -> Result<(ModelStyle, Layer)> {
        let declaration = self
            .banks
            .get(&particle.resource)
            .and_then(|bank| bank.declarations.get(&particle.member))
            .context("unprepared model particle declaration")?;
        let visual = declaration.model_visual()?;
        let order = actors.effect(particle.draw_after, !visual.before_actor)?;
        Ok((
            ModelStyle::new(visual, particle.state.colors[0][3] == 255),
            order,
        ))
    }

    pub fn load(
        banks: Vec<RenderEffect>,
        wings: Option<&ModelAccessory>,
        server: &AssetServer,
        common: Option<&Common>,
        diagnostics: Diagnostics,
    ) -> Result<Self> {
        Self::load_with(banks, wings, diagnostics, |page| {
            Ok(load_sprite(server, common, page, None))
        })
    }

    pub(super) fn load_with(
        banks: Vec<RenderEffect>,
        wings: Option<&ModelAccessory>,
        diagnostics: Diagnostics,
        mut load_image: impl FnMut(&EffectImage) -> Result<Handle<Image>>,
    ) -> Result<Self> {
        // Each layer owns its sheets. All selected pages on a sheet share an upload.
        let mut images = BTreeMap::<resonance_content::media::StorageKey, Handle<Image>>::new();
        let mut load_image = |page: &EffectImage| {
            let key = page
                .source
                .clone()
                .unwrap_or_else(|| page.path.as_str().into());
            if let Some(image) = images.get(&key) {
                return Ok(image.clone());
            }
            let image = load_image(page)?;
            images.insert(key, image.clone());
            Ok(image)
        };
        let mut prepared = BTreeMap::new();
        for bank in banks {
            if !bank
                .palettes
                .keys()
                .chain(bank.blends.keys())
                .all(|m| bank.members.contains(m))
            {
                diagnostics.report(
                    "battle particle palettes",
                    anyhow::anyhow!(
                        "resource {}: palette variants reference an unselected particle",
                        bank.resource
                    ),
                )?;
            }
            let mut declarations = BTreeMap::new();
            let mut palettes = BTreeMap::new();
            let mut blends = BTreeMap::new();
            let mut wanted: BTreeMap<(u8, usize), BTreeSet<usize>> = BTreeMap::new();
            for &member in &bank.members {
                let selected = diagnostics.attempt(
                    &format!("battle particle {}:{member}", bank.resource),
                    select_declaration(&bank, member),
                )?;
                if let Some((declaration, pairs, pages)) = selected {
                    for (key, values) in pages {
                        wanted.entry(key).or_default().extend(values);
                    }
                    palettes.insert(member, pairs);
                    let mut modes = bank.blends.get(&member).cloned().unwrap_or_default();
                    modes.insert(match &declaration {
                        Declaration::Particle { visual, .. } => visual.blend,
                        Declaration::ModelParticle { visual, .. } => visual.blend,
                        _ => continue,
                    });
                    blends.insert(member, modes);
                    declarations.insert(member, declaration);
                }
            }
            let textures = diagnostics.attempt(
                &format!("battle particle textures {}", bank.resource),
                bank.textures
                    .into_iter()
                    .filter(|(slot, _)| wanted.keys().any(|(s, _)| s == slot))
                    .map(|(slot, textures)| {
                        let textures = textures
                            .into_iter()
                            .enumerate()
                            .map(|(index, spec)| {
                                LoadedTexture::load(
                                    spec,
                                    wanted.get(&(slot, index)).into_iter().flatten().copied(),
                                    &mut load_image,
                                )
                            })
                            .collect::<Result<_>>()?;
                        Ok((slot, textures))
                    })
                    .collect::<Result<_>>(),
            )?;
            let Some(textures) = textures else {
                continue;
            };
            if prepared.contains_key(&bank.resource) {
                diagnostics.report(
                    "battle particles",
                    anyhow::anyhow!("duplicate particle resource {}", bank.resource),
                )?;
                continue;
            }
            prepared.insert(
                bank.resource,
                Bank {
                    declarations,
                    palettes,
                    blends,
                    textures,
                },
            );
        }
        if let Some(wings) = wings {
            let spec = wings
                .sparkle_texture()
                .context("wing sparkle texture is missing")?
                .clone();
            let pages = ModelAccessory::SPARKLE_PALETTES
                .map(|palette| spec.palette_image(0, palette))
                .into_iter()
                .collect::<Result<Vec<_>>>()?;
            let texture = LoadedTexture::load(spec, pages, &mut load_image)?;
            ensure!(
                prepared
                    .insert(
                        wings.resource,
                        Bank {
                            declarations: BTreeMap::new(),
                            palettes: BTreeMap::new(),
                            blends: BTreeMap::new(),
                            textures: BTreeMap::from([(0, vec![texture])]),
                        }
                    )
                    .is_none(),
                "duplicate wing particle resource"
            );
        }
        Ok(Self {
            diagnostics,
            banks: prepared,
            materials: BTreeMap::new(),
            draws: Vec::new(),
            vertices: geometry::Vertices::default(),
            wing_resource: wings.map(|wings| wings.resource),
            prepared: false,
            mesh: Handle::default(),
        })
    }

    pub fn images(&self) -> impl Iterator<Item = &Handle<Image>> {
        self.banks
            .values()
            .flat_map(|b| b.textures.values())
            .flatten()
            .flat_map(|t| t.images.values())
    }
    pub fn images_mut(&mut self) -> impl Iterator<Item = &mut Handle<Image>> {
        self.banks
            .values_mut()
            .flat_map(|b| b.textures.values_mut())
            .flatten()
            .flat_map(|t| t.images.values_mut())
    }

    pub fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.draws.iter().map(|d| d.entity)
    }

    pub(super) fn hide(&self, commands: &mut Commands) {
        for entity in self.entities() {
            commands.entity(entity).insert(Visibility::Hidden);
        }
    }

    fn wing_slots(&self) -> usize {
        self.wing_resource
            .map_or(0, |_| ModelAccessory::SPARKLE_PALETTES.len())
    }

    // Shadows and wing sparkles have fixed slots. Particles grow after them.
    fn prepare_draws(
        &mut self,
        commands: &mut Commands,
        mesh: &Handle<Mesh>,
        layer: usize,
        shadows: usize,
    ) {
        self.mesh = mesh.clone();
        if let Some(surface) = self.materials.values().next() {
            for _ in 0..shadows + self.wing_slots() {
                self.draws
                    .push(spawn(commands, mesh.clone(), surface.clone(), layer));
            }
        }
    }

    pub(super) fn prepare_menu(
        &mut self,
        commands: &mut Commands,
        assets: &mut super::AssetsForView,
        sampled: &mut SampledImages,
        layer: usize,
    ) -> Result<()> {
        self.prepare_bindings(
            &mut assets.surfaces,
            &mut assets.images,
            sampled,
            assets.effect_bindings.as_deref(),
            false,
        )?;
        self.prepare_draws(commands, &assets.geometry_mesh.0, layer, 0);
        Ok(())
    }

    /// Startup retains material bindings without allocating live draw slots.
    pub(super) fn prepare_startup(
        &mut self,
        surfaces: &mut Assets<TitleSurface>,
        images: &mut Assets<Image>,
        sampled: &mut SampledImages,
        resident: &resident::ResidentBindings,
    ) -> Result<()> {
        if !self.prepared {
            self.prepare_bindings(surfaces, images, sampled, Some(resident), true)?;
            self.prepared = true;
        }
        Ok(())
    }

    pub fn prepare(
        &mut self,
        commands: &mut Commands,
        mesh: &Handle<Mesh>,
        (surfaces, images): (&mut Assets<TitleSurface>, &mut Assets<Image>),
        sampled: &mut SampledImages,
        resident: Option<&resident::ResidentBindings>,
        report: &mut gpu::Report,
    ) -> Result<()> {
        if self.prepared {
            return Ok(());
        }
        self.prepare_bindings(surfaces, images, sampled, resident, false)?;
        // Scene distortion samples its mask directly, outside the material list.
        report.images.extend(self.images().map(Handle::id));
        self.prepare_draws(commands, mesh, LAYER, 2);
        for material in self.materials.values() {
            report.prepare(
                gpu::View::Battle,
                mesh.id(),
                surfaces
                    .get(material)
                    .expect("prepared battle effect material"),
                true,
                None,
            );
        }
        self.prepared = true;
        Ok(())
    }

    fn prepare_bindings(
        &mut self,
        surfaces: &mut Assets<TitleSurface>,
        images: &mut Assets<Image>,
        sampled: &mut SampledImages,
        resident: Option<&resident::ResidentBindings>,
        warming: bool,
    ) -> Result<()> {
        ensure!(
            self.images().all(|h| images.contains(h)),
            "particle textures are still loading"
        );
        let mut keys: BTreeSet<_> = [false, true].map(shadow_key).into();
        for (&resource, bank) in &self.banks {
            keys.extend(material_keys(resource, bank)?);
        }
        if let Some(resource) = self.wing_resource {
            let texture = &self.banks[&resource].textures[&0][0].spec;
            for palette in ModelAccessory::SPARKLE_PALETTES {
                keys.insert(wing_key(resource, texture.palette_image(0, palette)?));
            }
        }
        for key in keys {
            let binding_key = self.binding_key(key);
            if let Some(surface) = resident.and_then(|resident| resident.get(&binding_key, warming))
            {
                self.materials.insert(key, surface);
                continue;
            }
            let texture = |index: usize,
                           page: usize,
                           images: &mut Assets<Image>,
                           sampled: &mut SampledImages| {
                let atlas = key.atlas?;
                let t = &self.banks[&atlas.resource].textures[&atlas.slot][index];
                sampled_image(
                    Some((
                        t.images[&page].clone(),
                        // Particle atlases clamp even when the shared image requests tiling.
                        TextureBinding {
                            texture: 0,
                            wrap_u: TextureWrap::Clamp,
                            wrap_v: TextureWrap::Clamp,
                            nearest_min: false,
                            nearest_mag: false,
                            mipmapped: false,
                            scale: TextureBinding::unscaled(),
                        },
                    )),
                    images,
                    sampled,
                )
            };
            let color = key
                .atlas
                .and_then(|atlas| texture(0, atlas.color, images, sampled));
            let alpha = key
                .atlas
                .and_then(|atlas| atlas.alpha)
                .and_then(|page| texture(1, page, images, sampled));
            let mut recipe = particle_surface(key, color, alpha);
            recipe.uv_regions = binding_key.regions;
            let surface = surfaces.add(recipe);
            self.materials.insert(key, surface);
        }
        Ok(())
    }

    fn binding_key(&self, key: MaterialKey) -> resident::Key {
        let Some(atlas) = key.atlas else {
            return resident::Key::new(key, None, None);
        };
        let textures = &self.banks[&atlas.resource].textures[&atlas.slot];
        let mut binding = resident::Key::new(
            key,
            Some(&textures[0].images[&atlas.color]),
            atlas.alpha.map(|page| &textures[1].images[&page]),
        );
        binding.regions = [
            textures[0].spec.images[atlas.color].region,
            atlas
                .alpha
                .and_then(|page| textures[1].spec.images[page].region),
        ];
        binding
    }

    pub(super) fn retain_bindings(&self, resident: &mut resident::ResidentBindings) {
        for (&key, surface) in &self.materials {
            resident.retain(self.binding_key(key), surface.clone());
        }
    }

    pub(super) fn apply_particles(
        &mut self,
        bodies: &[ModelFrame],
        models: &BTreeMap<ResourceId, super::Model>,
        (particles, wing_sparkles): (&[ParticleFrame], &[super::accessories::Sparkle]),
        view: View,
        commands: &mut Commands,
        actor_order: &ActorOrder,
    ) -> Result<()> {
        self.hide(commands);
        let (camera, layer, placement, wing_start) = match view {
            View::Battle(camera) => (camera, LAYER, None, 2),
            View::Menu(Placement { layer, transform }) => {
                // Billboards face the viewport camera in the actor's space.
                // Undo only the rotation so their authored sizes still scale.
                let (_, rotation, _) = transform.to_scale_rotation_translation();
                let camera = Mat3::from_quat(rotation.inverse());
                let global = GlobalTransform::from(bevy::math::Affine3A::from_mat4(transform));
                (camera, layer, Some(global), 0)
            }
        };
        let mut count = wing_start + self.wing_slots();
        for (order, particle) in particles.iter().enumerate() {
            let result = (|| -> Result<()> {
                let bank = self
                    .banks
                    .get(&particle.resource)
                    .context("unprepared particle render resource")?;
                let declaration = bank
                    .declarations
                    .get(&particle.member)
                    .context("unprepared particle render member")?;
                if matches!(declaration, Declaration::ModelParticle { .. }) {
                    return Ok(());
                }
                let (key, size) = bank.material(
                    particle.resource,
                    declaration,
                    particle.state.palettes,
                    particle.state.cull_back,
                    particle.state.blend,
                )?;
                let bone_world = particle
                    .owner_bone
                    .map(|index| -> Result<Mat4> {
                        let model = bodies
                            .iter()
                            .find(|model| model.actor == particle.owner)
                            .context("missing particle owner model")?;
                        let bone = model
                            .bones
                            .get(usize::from(index))
                            .context("missing particle owner bone")?;
                        Ok(Mat4::from_cols_array_2d(&model.world) * Mat4::from_cols_array_2d(bone))
                    })
                    .transpose()?;
                let scene_sample = declaration.particle_visual()?.scene_sample;
                if count == self.draws.len() {
                    let surface = if scene_sample.is_some() {
                        self.materials.values().next()
                    } else {
                        self.materials.get(&key)
                    }
                    .context("particle selected an unprepared material")?;
                    self.draws
                        .push(spawn(commands, self.mesh.clone(), surface.clone(), layer));
                }
                self.vertices.clear();
                let visible = (|vertices: &mut geometry::Vertices| -> Result<bool> {
                    if let Some(group) = particle.state.effect_group {
                        let model = bodies
                            .iter()
                            .find(|model| model.actor == particle.owner)
                            .context("missing particle group owner")?;
                        if !model.visible {
                            vertices.clear();
                            return Ok(false);
                        }
                        let bones = models
                            .get(&model.resource)
                            .and_then(|model| model.effect_groups.get(usize::from(group)))
                            .context("unprepared particle effect group")?;
                        let world = Mat4::from_cols_array_2d(&model.world);
                        let points = bones.iter().map(|&index| {
                            let bone = model
                                .bones
                                .get(index)
                                .context("missing particle group bone")?;
                            Ok((world * Mat4::from_cols_array_2d(bone))
                                .transform_point3(Vec3::ZERO))
                        });
                        geometry::group(
                            vertices,
                            &particle.state,
                            particle.heading,
                            declaration,
                            geometry::Uv::particle(particle, size),
                            camera,
                            points,
                        )?;
                    } else {
                        geometry::particle(
                            vertices,
                            particle,
                            declaration,
                            size,
                            camera,
                            bone_world,
                        )?;
                    }
                    Ok(!vertices.positions.is_empty())
                })(&mut self.vertices)?;
                if !visible {
                    return Ok(());
                }
                if let Some(offset) = scene_sample {
                    // Sampling does not use normals. Keep displacement per vertex,
                    // so equal-mask particles can share one contiguous native draw.
                    self.vertices
                        .normals
                        .fill([f32::from(offset[0]), f32::from(offset[1]), 0.]);
                }
                self.draws[count].data.replace(self.vertices.packed());
                if let Some(placement) = placement {
                    commands.entity(self.draws[count].entity).insert(placement);
                }
                if scene_sample.is_some() {
                    let atlas = key.atlas.context("scene particle has no atlas")?;
                    let alpha = atlas
                        .alpha
                        .context("scene particle has no opacity palette")?;
                    commands.entity(self.draws[count].entity).insert((
                        crate::native::SceneSample {
                            mask: Some(bank.textures[&atlas.slot][1].images[&alpha].clone()),
                            mask_region: bank.textures[&atlas.slot][1].spec.images[alpha].region,
                            depth_test: declaration.particle_visual()?.depth_test,
                            ..default()
                        },
                        Visibility::Inherited,
                        DrawOrder(Layer::Effects, order, 0),
                    ));
                    count += 1;
                    return Ok(());
                }
                commands
                    .entity(self.draws[count].entity)
                    .remove::<crate::native::SceneSample>();
                let surface = self
                    .materials
                    .get(&key)
                    .context("particle selected an unprepared material")?;
                let visual = declaration.particle_visual()?;
                let major = actor_order.effect(particle.draw_after, visual.after_actor)?;
                commands.entity(self.draws[count].entity).insert((
                    MeshMaterial3d(surface.clone()),
                    Visibility::Inherited,
                    DrawOrder(major, order, 0),
                ));
                count += 1;
                Ok(())
            })();
            if let Err(error) = result {
                self.diagnostics.report(
                    &format!(
                        "battle particle draw {}:{}",
                        particle.resource, particle.member
                    ),
                    error,
                )?;
            }
        }
        if let Some(resource) = self.wing_resource {
            let texture = &self.banks[&resource].textures[&0][0].spec;
            for (index, palette) in ModelAccessory::SPARKLE_PALETTES.into_iter().enumerate() {
                let mut sparkles = wing_sparkles
                    .iter()
                    .filter(|sparkle| sparkle.palette() == palette)
                    .peekable();
                if sparkles.peek().is_none() {
                    continue;
                }
                geometry::wing_sparkles(&mut self.vertices, sparkles, camera);
                let draw = &self.draws[wing_start + index];
                draw.data.replace(self.vertices.packed());
                if let Some(placement) = placement {
                    commands.entity(draw.entity).insert(placement);
                }
                let key = wing_key(resource, texture.palette_image(0, palette)?);
                let material = self
                    .materials
                    .get(&key)
                    .context("wing sparkle palette is not prepared")?;
                commands.entity(draw.entity).insert((
                    MeshMaterial3d(material.clone()),
                    Visibility::Inherited,
                    DrawOrder(Layer::Effects, particles.len() + index, 0),
                ));
            }
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        clippy::type_complexity,
        reason = "Keep sampled scene inputs separate from render resources and commands."
    )]
    pub fn apply(
        &mut self,
        (frame, actor_shadows): (&BattleFrame, &[([f32; 3], f32, [u8; 4])]),
        models: &BTreeMap<ResourceId, super::Model>,
        particles: &[ParticleFrame],
        wing_sparkles: &[super::accessories::Sparkle],
        camera: Mat3,
        commands: &mut Commands,
        actor_order: &ActorOrder,
    ) -> Result<()> {
        self.apply_particles(
            &frame.models,
            models,
            (particles, wing_sparkles),
            View::Battle(camera),
            commands,
            actor_order,
        )?;
        let shadows = actor_shadows
            .iter()
            .copied()
            .map(|(position, radius, color)| (position, radius, color, false))
            .chain(frame.projectile_shadows.iter().map(|shadow| {
                (
                    shadow.position,
                    shadow.appearance.radius,
                    shadow.appearance.color,
                    shadow.appearance.additive,
                )
            }));
        for additive in [false, true] {
            let mut footprints = shadows
                .clone()
                .filter(|s| s.3 == additive)
                .map(|(p, r, c, _)| (p, r, c))
                .peekable();
            if footprints.peek().is_none() {
                continue;
            }
            geometry::shadows(&mut self.vertices, footprints);
            self.draws[usize::from(additive)]
                .data
                .replace(self.vertices.packed());
            let draw = &self.draws[usize::from(additive)];
            let surface = &self.materials[&shadow_key(additive)];
            commands.entity(draw.entity).insert((
                MeshMaterial3d(surface.clone()),
                Visibility::Inherited,
                DrawOrder(Layer::Shadows, usize::from(additive), 0),
            ));
        }
        Ok(())
    }

    pub fn despawn(self, commands: &mut Commands) {
        for entity in self.entities() {
            commands.entity(entity).despawn();
        }
    }
}

fn particle_surface(
    key: MaterialKey,
    color: Option<Handle<Image>>,
    alpha: Option<Handle<Image>>,
) -> TitleSurface {
    TitleSurface {
        tint: Vec4::new(2., 2., 2., 1.),
        multiply_alpha_only: alpha.is_some(),
        multiply: alpha,
        blend: Some(key.blend),
        depth_test: key.depth_test,
        depth_write: key.depth_write,
        clip_below_floor: key.clip_below_floor,
        depth_equal: true,
        cull: if key.cull_back {
            resonance_content::CullFace::Back
        } else {
            resonance_content::CullFace::None
        },
        ..TitleSurface::textured(color)
    }
}

/// Compile declared common sprite features without retaining per-palette draws.
/// Texture identities, floor clipping and tint are uniforms, not pipeline keys.
pub(super) fn startup_surfaces<'a>(
    banks: impl Iterator<Item = &'a resonance_content::battle_effect::SourceBank>,
    image: &Handle<Image>,
) -> Vec<TitleSurface> {
    let mut surfaces = [false, true]
        .map(|additive| particle_surface(shadow_key(additive), None, None))
        .to_vec();
    for declaration in banks.flat_map(|bank| &bank.actors) {
        let Declaration::Particle { template, visual } = declaration else {
            continue;
        };
        if visual.scene_sample.is_some() {
            continue;
        }
        let Some(&blend) = Blend::ALL.get(usize::from(visual.blend)) else {
            continue;
        };
        for blend in [blend, Blend::Alpha, Blend::Additive] {
            for cull_back in [false, true] {
                surfaces.push(particle_surface(
                    MaterialKey {
                        atlas: None,
                        blend,
                        depth_test: visual.depth_test,
                        depth_write: visual.depth_write,
                        clip_below_floor: template.state.effect_group.is_some(),
                        cull_back,
                    },
                    visual.texture.slot().map(|_| image.clone()),
                    visual.texture.dual().then(|| image.clone()),
                ));
            }
        }
    }
    surfaces
}

type Pages = BTreeMap<(u8, usize), BTreeSet<usize>>;

fn select_declaration(
    bank: &RenderEffect,
    member: u16,
) -> Result<(Declaration, BTreeSet<[u8; 2]>, Pages)> {
    let mut selected_pages: Pages = BTreeMap::new();
    let declaration = bank
        .source
        .actors
        .get(usize::from(member))
        .with_context(|| format!("missing particle declaration {}:{member}", bank.resource))?;
    geometry::validate(declaration)
        .with_context(|| format!("particle {}:{member}", bank.resource))?;
    let template = declaration.template()?;
    template.validate()?;
    let is_model = matches!(declaration, Declaration::ModelParticle { .. });
    ensure!(
        bank.blends.get(&member).is_none_or(
            |modes| modes.iter().all(|&mode| mode <= 1) && (!is_model || modes.is_empty())
        ),
        "particle {member} blend variants are not prepared"
    );
    let mut pairs = bank.palettes.get(&member).cloned().unwrap_or_default();
    pairs.insert(template.state.palettes);
    if let Declaration::Particle { visual, .. } = declaration {
        if visual.scene_sample.is_some() {
            ensure!(
                !visual.depth_write
                    && !template.state.cull_back
                    && !visual.after_actor
                    && visual.blend == 0
                    && bank
                        .blends
                        .get(&member)
                        .is_none_or(|modes| modes.iter().all(|&mode| mode == 0)),
                "scene particle requires unsupported render state"
            );
        }
        if let Some(resonance_content::battle_effect::UvAnimation::Frames { frames, .. }) =
            &template.uv_animation
        {
            for frame in frames {
                if let resonance_content::battle_effect::UvChange::Palette { index } = frame.change
                {
                    pairs.insert([index, template.state.palettes[1]]);
                }
            }
        }
        if let Some(slot) = visual.texture.slot() {
            let textures = bank.textures.get(&slot).with_context(|| {
                format!(
                    "particle {}:{member}, missing bound texture slot {slot}",
                    bank.resource
                )
            })?;
            let color = textures
                .first()
                .context("particle texture has no color image")?;
            validate_texture(color)?;
            let set = visual.texture.palette_set();
            for pair in &pairs {
                let page = color.palette_image(set, pair[0])?;
                selected_pages.entry((slot, 0)).or_default().insert(page);
                if visual.texture.dual() {
                    let alpha = textures
                        .get(1)
                        .context("particle texture has no alpha image")?;
                    validate_texture(alpha)?;
                    let alpha_page = alpha.palette_image(set, pair[1])?;
                    ensure!(
                        color.images[page].size == alpha.images[alpha_page].size,
                        "particle color and alpha atlas dimensions differ"
                    );
                    selected_pages
                        .entry((slot, 1))
                        .or_default()
                        .insert(alpha_page);
                }
            }
        }
    }
    Ok((declaration.clone(), pairs, selected_pages))
}

fn validate_texture(texture: &Texture) -> Result<()> {
    texture.sampler.validate()?;
    ensure!(!texture.images.is_empty(), "empty particle texture");
    for image in &texture.images {
        image.validate()?;
    }
    Ok(())
}

fn shadow_key(additive: bool) -> MaterialKey {
    MaterialKey {
        atlas: None,
        blend: if additive {
            Blend::Additive
        } else {
            Blend::Alpha
        },
        depth_test: true,
        depth_write: false,
        clip_below_floor: false,
        // Cull back faces for the shadow fan.
        cull_back: true,
    }
}

fn wing_key(resource: ResourceId, color: usize) -> MaterialKey {
    MaterialKey {
        atlas: Some(Atlas {
            resource,
            slot: 0,
            color,
            alpha: None,
        }),
        blend: Blend::Additive,
        depth_test: true,
        depth_write: false,
        clip_below_floor: false,
        cull_back: false,
    }
}

fn spawn(
    commands: &mut Commands,
    mesh: Handle<Mesh>,
    surface: Handle<TitleSurface>,
    layer: usize,
) -> Draw {
    let data = crate::materials::GeometryData::default();
    let entity = commands
        .spawn((
            Mesh3d(mesh),
            MeshMaterial3d(surface),
            data.clone(),
            Transform::default(),
            Visibility::Hidden,
            NoFrustumCulling,
            RenderLayers::layer(layer),
            DrawOrder(Layer::Effects, 0, 0),
        ))
        .id();
    Draw { entity, data }
}

fn material_keys(resource: ResourceId, bank: &Bank) -> Result<BTreeSet<MaterialKey>> {
    let mut keys = BTreeSet::new();
    for (&member, declaration) in &bank.declarations {
        let Declaration::Particle { visual, .. } = declaration else {
            continue;
        };
        if visual.scene_sample.is_some() {
            continue;
        }
        for pair in &bank.palettes[&member] {
            for cull in [false, true] {
                for &blend in &bank.blends[&member] {
                    keys.insert(
                        bank.material(resource, declaration, *pair, cull, Some(blend))?
                            .0,
                    );
                }
            }
        }
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::{
        battle_effect::EffectImage,
        battle_effect::visual::{ParticleShape, ParticleVisual},
        texture::{Filter, Sampler, TextureLod},
    };

    fn masked_particle() -> Declaration {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/masked-particle.json")).unwrap();
        serde_json::from_value(fixture["declaration"].clone()).unwrap()
    }

    fn visual(declaration: &mut Declaration) -> &mut ParticleVisual {
        let Declaration::Particle { visual, .. } = declaration else {
            panic!("sprite fixture");
        };
        visual
    }

    fn mixed_bank() -> RenderEffect {
        let mut healthy = masked_particle();
        visual(&mut healthy).texture = ParticleTexture::Untextured;
        let mut bad_geometry = healthy.clone();
        visual(&mut bad_geometry).geometry = ParticleShape::Unsupported {
            reason: "unsupported drawing geometry".into(),
        };
        let mut bad_blend = healthy.clone();
        visual(&mut bad_blend).blend = 9;
        let mut missing_texture = healthy.clone();
        visual(&mut missing_texture).texture = ParticleTexture::Atlas {
            slot: 1,
            dual: false,
            palette_set: 0,
        };
        RenderEffect {
            resource: ResourceId(7),
            source: std::sync::Arc::new(resonance_content::battle_effect::SourceBank {
                template_names: Vec::new(),
                document: None,
                programs: vec![],
                actors: vec![bad_geometry, bad_blend, healthy, missing_texture],
                art: None,
            }),
            textures: BTreeMap::new(),
            members: BTreeSet::from([0, 1, 2, 3, 4]),
            palettes: BTreeMap::new(),
            blends: BTreeMap::new(),
        }
    }

    #[test]
    fn menu_billboards_face_the_camera_in_their_own_layer_and_retire() -> Result<()> {
        let mut bank = mixed_bank();
        bank.members = [2].into();
        let declaration = &mut std::sync::Arc::make_mut(&mut bank.source).actors[2];
        visual(declaration).geometry = ParticleShape::Quad;
        let mut particle = super::super::model_particles::tests::particles(1)?.remove(0);
        particle.resource = bank.resource;
        particle.member = 2;
        particle.origin = [0., 50., 220.];
        if let resonance_battle::ParticleGeometry::Size { value, .. } = &mut particle.state.geometry
        {
            *value = [24., 48., 0.];
        }
        particle.draw_after = Some(resonance_battle::ActorId::from_index(1)?);
        let mut effects = Effects::load_with(vec![bank], None, Diagnostics::new(true), |_| {
            unreachable!("untextured fixture")
        })?;
        effects.prepare_bindings(&mut default(), &mut default(), &mut default(), None, false)?;
        let mut world = World::new();
        let transform = Mat4::from_scale_rotation_translation(
            Vec3::splat(0.5),
            Quat::from_rotation_x(0.15) * Quat::from_rotation_y(1.2),
            Vec3::new(-65., -40., 0.),
        );
        let placement = Placement {
            layer: LAYER + 1,
            transform,
        };
        let center = transform.transform_point3(Vec3::from_array(particle.origin));
        effects.apply_particles(
            &[],
            &default(),
            (&[particle], &[]),
            View::Menu(placement),
            &mut world.commands(),
            &ActorOrder {
                actors: vec![3, 3],
                independent: vec![],
            },
        )?;
        world.flush();
        let draw = effects.entities().next().unwrap();
        assert_eq!(
            world.get::<RenderLayers>(draw),
            Some(&RenderLayers::layer(placement.layer))
        );
        assert_eq!(world.get::<Visibility>(draw), Some(&Visibility::Inherited));
        assert_eq!(
            world.get::<DrawOrder>(draw).unwrap().0,
            Layer::Actor(3, super::super::ActorLayer::Behind)
        );
        let global = world.get::<GlobalTransform>(draw).unwrap();
        assert_eq!(effects.vertices.positions.len(), 6);
        for &position in &effects.vertices.positions {
            let offset = global.transform_point(Vec3::from_array(position)) - center;
            assert!(offset.z.abs() < 0.001);
            assert!((offset.x.abs() - 12.).abs() < 0.001);
            assert!((offset.y.abs() - 6.).abs() < 0.001);
        }
        effects.hide(&mut world.commands());
        world.flush();
        assert_eq!(world.get::<Visibility>(draw), Some(&Visibility::Hidden));
        effects.despawn(&mut world.commands());
        world.flush();
        assert!(!world.entities().contains_spawned(draw));
        Ok(())
    }

    #[test]
    fn resident_effect_bindings_survive_battles_and_do_not_admit_encounter_materials() -> Result<()>
    {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let load = |resource| {
            let mut bank = mixed_bank();
            bank.resource = resource;
            Effects::load(
                vec![bank],
                None,
                app.world().resource(),
                None,
                Diagnostics::default(),
            )
        };
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<crate::materials::GeometryMesh>();
        let mesh = world.resource::<crate::materials::GeometryMesh>().0.clone();
        let mut surfaces = Assets::<TitleSurface>::default();
        let mut images = Assets::<Image>::default();
        let mut sampled = SampledImages::default();
        let mut resident = resident::ResidentBindings::default();
        let mut startup = load(ResourceId(7))?;
        startup.prepare_startup(&mut surfaces, &mut images, &mut sampled, &resident)?;
        world.flush();
        startup.retain_bindings(&mut resident);
        for &key in startup.materials.keys() {
            assert!(
                resident.get(&startup.binding_key(key), false).is_none(),
                "encounters cannot reuse bindings before the startup GPU fence"
            );
        }
        resident.finish_startup();
        let retained = resident.len();
        let bindings = startup.materials.clone();
        startup.despawn(&mut world.commands());
        world.flush();
        let before = surfaces.len();
        let mut encounter = load(ResourceId(77))?;
        encounter.prepare(
            &mut world.commands(),
            &mesh,
            (&mut surfaces, &mut images),
            &mut sampled,
            Some(&resident),
            &mut gpu::Report::default(),
        )?;
        world.flush();
        assert!(encounter.materials == bindings);
        assert_eq!(
            surfaces.len(),
            before,
            "entry must reuse the actual materials"
        );
        assert!(resident.hits() > 0);
        // Encounter-only styles stay owned by the encounter, never by the fixed cache.
        let bank = encounter.banks.get_mut(&ResourceId(77)).unwrap();
        visual(bank.declarations.get_mut(&2).unwrap()).depth_test = false;
        encounter.prepared = false;
        encounter.prepare(
            &mut world.commands(),
            &mesh,
            (&mut surfaces, &mut images),
            &mut sampled,
            Some(&resident),
            &mut gpu::Report::default(),
        )?;
        assert!(surfaces.len() > before);
        assert_eq!(resident.len(), retained);
        encounter.despawn(&mut world.commands());
        world.flush();
        assert!(bindings.values().all(|handle| surfaces.contains(handle)));
        Ok(())
    }

    #[test]
    fn shared_sheet_preserves_independent_color_and_mask_pages() -> Result<()> {
        use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
        let mut images = Assets::<Image>::default();
        let sheet = images.add(Image::new(
            Extent3d {
                width: 3,
                height: 2,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            (0..24).collect(),
            TextureFormat::Rgba8Unorm,
            default(),
        ));
        let mut sampled = SampledImages::default();
        let mut resident = resident::ResidentBindings::default();
        let mut surfaces = Assets::<TitleSurface>::default();
        for id in [7, 77, 78] {
            let mut input = mixed_bank();
            input.resource = ResourceId(id);
            input.members = BTreeSet::from([2]);
            std::sync::Arc::make_mut(&mut input.source).actors[2] = masked_particle();
            let mut pages = texture(true, 2);
            for (x, page) in [1, 2].into_iter().zip(&mut pages.images) {
                page.path = format!("sparks#page-{x}");
                page.source = Some("_packed/sheet.ktx2".into());
                page.region = Some([x, 0, 1, 2]);
            }
            if id == 78 {
                // Same source and render state, different page selection.
                pages.images.swap(0, 1);
            }
            input.textures.insert(0, vec![pages.clone(), pages]);
            let mut loads = 0;
            let mut effects =
                Effects::load_with(vec![input], None, Diagnostics::new(true), |_| {
                    loads += 1;
                    Ok(sheet.clone())
                })?;
            assert_eq!(loads, 1);
            effects.prepare_startup(&mut surfaces, &mut images, &mut sampled, &resident)?;
            let pages = &effects.banks[&ResourceId(id)].textures[&0];
            assert_eq!(pages[0].images[&0], sheet);
            assert_eq!(pages[1].images[&1], sheet);
            for (key, handle) in &effects.materials {
                if let Some(atlas) = key.atlas {
                    let recipe = surfaces.get(handle).unwrap();
                    assert_eq!(recipe.color, recipe.multiply);
                    assert_eq!(
                        recipe.uv_regions,
                        [
                            pages[0].spec.images[atlas.color].region,
                            pages[1].spec.images[atlas.alpha.unwrap()].region,
                        ]
                    );
                }
            }
            effects.retain_bindings(&mut resident);
        }
        assert!(resident.textured_hits() > 0);
        Ok(())
    }

    #[test]
    fn resident_binding_identity_uses_texture_pages_and_every_immutable_render_flag() {
        let mut images = Assets::<Image>::default();
        let color = images.add(Image::default());
        let alpha = images.add(Image::default());
        let mut state = shadow_key(false);
        state.atlas = Some(Atlas {
            resource: ResourceId(7),
            slot: 0,
            color: 3,
            alpha: Some(4),
        });
        let key = resident::Key::new(state, Some(&color), Some(&alpha));
        let mut alias = state;
        alias.atlas = Some(Atlas {
            resource: ResourceId(77),
            slot: 8,
            color: 0,
            alpha: Some(1),
        });
        assert!(key == resident::Key::new(alias, Some(&color), Some(&alpha)));
        assert!(key != resident::Key::new(state, Some(&alpha), Some(&color)));
        assert!(key != resident::Key::new(state, Some(&color), None));
        for changed in [
            MaterialKey {
                blend: Blend::Additive,
                ..state
            },
            MaterialKey {
                depth_test: !state.depth_test,
                ..state
            },
            MaterialKey {
                depth_write: !state.depth_write,
                ..state
            },
            MaterialKey {
                clip_below_floor: !state.clip_below_floor,
                ..state
            },
            MaterialKey {
                cull_back: !state.cull_back,
                ..state
            },
        ] {
            assert!(key != resident::Key::new(changed, Some(&color), Some(&alpha)));
        }
    }

    #[test]
    fn tolerant_loading_keeps_healthy_members_and_paranoid_stops() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let diagnostics = Diagnostics::new(false);
        let effects = Effects::load(
            vec![mixed_bank()],
            None,
            app.world().resource(),
            None,
            diagnostics.clone(),
        )
        .unwrap();
        assert_eq!(
            effects.banks[&ResourceId(7)]
                .declarations
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            vec![2]
        );
        let entries = diagnostics.entries();
        assert_eq!(entries.len(), 4);
        for (entry, expected) in entries.iter().zip([
            "unsupported drawing geometry",
            "blend 9",
            "missing bound texture slot 1",
            "missing particle declaration 7:4",
        ]) {
            assert!(entry.message.contains(expected), "{}", entry.message);
        }
        let diagnostics = Diagnostics::new(true);
        let result = Effects::load(
            vec![mixed_bank()],
            None,
            app.world().resource(),
            None,
            diagnostics.clone(),
        );
        assert!(format!("{:#}", result.err().unwrap()).contains("unsupported drawing geometry"));
        assert_eq!(diagnostics.entries().len(), 1);
    }

    #[test]
    fn palette_and_blend_overrides_have_prepared_materials() {
        let source = resonance_content::battle_effect::SourceBank {
            template_names: Vec::new(),
            document: None,
            programs: vec![],
            actors: vec![
                serde_json::from_str(include_str!(
                    "../../../content/tests/fixtures/material-particle.json"
                ))
                .unwrap(),
            ],
            art: None,
        };
        let mut input = RenderEffect {
            resource: ResourceId(77),
            source: std::sync::Arc::new(source),
            textures: BTreeMap::from([(0, vec![texture(true, 64), texture(true, 32)])]),
            members: BTreeSet::from([0]),
            palettes: BTreeMap::from([(0, BTreeSet::from([[26, 1]]))]),
            blends: BTreeMap::from([(0, BTreeSet::from([0]))]),
        };
        let (declaration, pairs, pages) = select_declaration(&input, 0).unwrap();
        assert_eq!(pairs, BTreeSet::from([[9, 1], [26, 1]]));
        assert_eq!(
            pages,
            BTreeMap::from([
                ((0, 0), BTreeSet::from([9, 26])),
                ((0, 1), BTreeSet::from([1]))
            ])
        );
        for depth_test in [false, true] {
            let mut sampled = declaration.clone();
            let visual = visual(&mut sampled);
            visual.scene_sample = Some([4, 4]);
            visual.blend = 0;
            visual.depth_test = depth_test;
            visual.depth_write = false;
            visual.after_actor = false;
            let Declaration::Particle { template, .. } = &mut sampled else {
                unreachable!();
            };
            template.state.cull_back = false;
            std::sync::Arc::make_mut(&mut input.source).actors[0] = sampled;
            let (prepared, _, sampled_pages) = select_declaration(&input, 0).unwrap();
            assert_eq!(prepared.particle_visual().unwrap().depth_test, depth_test);
            assert_eq!(sampled_pages, pages);
        }
        let mut bank = Bank {
            declarations: BTreeMap::from([(0, declaration.clone())]),
            palettes: BTreeMap::from([(0, pairs)]),
            blends: BTreeMap::from([(0, BTreeSet::from([0, 1]))]),
            textures: input
                .textures
                .into_iter()
                .map(|(slot, textures)| {
                    (
                        slot,
                        textures
                            .into_iter()
                            .map(|spec| LoadedTexture {
                                spec,
                                images: BTreeMap::new(),
                            })
                            .collect(),
                    )
                })
                .collect(),
        };
        let keys = material_keys(ResourceId(77), &bank).unwrap();
        for cull in [false, true] {
            for (color, blend) in [(9, None), (26, Some(0))] {
                let (key, size) = bank
                    .material(ResourceId(77), &declaration, [color, 1], cull, blend)
                    .unwrap();
                assert!(keys.contains(&key));
                assert_eq!(size, [512; 2]);
                let atlas = key.atlas.unwrap();
                assert_eq!(
                    (atlas.resource, atlas.slot, atlas.color, atlas.alpha),
                    (ResourceId(77), 0, usize::from(color), Some(1))
                );
            }
        }
        bank.palettes.insert(0, BTreeSet::from([[64, 1]]));
        assert!(material_keys(ResourceId(77), &bank).is_err());
    }

    #[test]
    fn subtractive_untextured_particles_prepare_both_cull_variants() {
        let mut declaration = masked_particle();
        let visual = visual(&mut declaration);
        visual.texture = ParticleTexture::Untextured;
        visual.blend = 2;
        let bank = Bank {
            declarations: BTreeMap::from([(0, declaration.clone())]),
            palettes: BTreeMap::from([(0, BTreeSet::from([[0, 0]]))]),
            blends: BTreeMap::from([(0, BTreeSet::from([2]))]),
            textures: BTreeMap::new(),
        };
        geometry::validate(&declaration).unwrap();
        let keys = material_keys(ResourceId(1), &bank).unwrap();
        assert_eq!(keys.len(), 2);
        assert!(
            keys.iter()
                .all(|key| key.blend == Blend::Subtractive && key.atlas.is_none())
        );

        let mut model = Declaration::ModelParticle {
            template: declaration.template().unwrap().clone(),
            binding: resonance_content::battle_effect::ModelBinding {
                slot: 0,
                animation: None,
                repeat: false,
                reverse_at: None,
                program_animation: false,
                attachment: None,
            },
            visual: ModelVisual {
                blend: 2,
                lit: false,
                depth_test: true,
                cull_back: true,
                before_actor: false,
            },
        };
        geometry::validate(&model).unwrap();
        for opaque in [false, true] {
            let style = ModelStyle::new(model.model_visual().unwrap(), opaque);
            assert_eq!(style.blend, Blend::Subtractive);
            assert!(!style.depth_write);
            assert!(style.cull_back && style.depth_test);
        }
        let Declaration::ModelParticle { visual, .. } = &mut model else {
            unreachable!();
        };
        visual.blend = 3;
        assert!(geometry::validate(&model).is_err());
    }

    fn texture(indexed: bool, pages: usize) -> Texture {
        Texture {
            palette_sets: vec![if indexed {
                (0..pages).map(Some).collect()
            } else {
                vec![Some(0); 256]
            }],
            sampler: Sampler {
                wrap: [TextureWrap::Clamp; 2],
                min_filter: Filter::Linear,
                mag_filter: Filter::Linear,
                lod: TextureLod::default(),
            },
            images: (0..pages)
                .map(|i| EffectImage {
                    path: format!("page-{i}.ktx2"),
                    size: [512; 2],
                    source: None,
                    region: None,
                })
                .collect(),
        }
    }
}
