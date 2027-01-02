//! Reusable draws with every material and pipeline prepared before entry.
//! Particle state and submission order are supplied by the scene animation owner.
#[cfg(test)]
use crate::native::Stream;
use crate::native::{GeometryStream, StreamWriter};
use crate::prelude::*;
use resonance_events::effect::Blend;
#[path = "effects_geometry.rs"]
mod geometry;
mod lighting;
#[path = "effects_resident.rs"]
pub(super) mod resident;

use super::{ActorOrder, Batch, LAYER};
use crate::{
    draw_order::{DrawOrder, Layer},
    gpu_prepare as gpu,
    lighting::Lights,
    materials::TitleSurface,
    scene::SampledImages,
};
use anyhow::{Context as ContextExt, Result};
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use resonance_battle::{BattleFrame, ModelFrame, ParticleFrame, ResourceId};
use resonance_content::{
    CullFace, TextureBinding, TextureWrap,
    battle_effect::{
        EffectImage, EffectTexture as Texture, ParticleBlend, ParticleTemplate, SourceBank,
        declaration::Declaration,
        visual::{ModelVisual, ParticleVisual},
    },
};
use resonance_game::battle::encounter::{EffectVariants, ModelAccessory, RenderEffect};

// Render banks keep the authored texture descriptions intact. GPU handles
// are sparse because an encounter may use just one page of a large palette.
type Page = (u8, usize, usize); // slot, color/opacity channel, page
type Pages = BTreeSet<Page>;

/// Only successfully validated declarations and their material variants reach the renderer.
struct Bank {
    render: RenderEffect,
    images: BTreeMap<Page, Handle<Image>>,
    unlit: BTreeSet<u16>,
}

/// Both the encounter and the resident cache use the actual texture pages.
/// Bank numbers and palette indexes are local to the source declaration.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Panel {
    image: Handle<Image>,
    region: Option<[u32; 4]>,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct MaterialKey {
    pages: [Option<Panel>; 2],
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
    pub(super) fn variants(visual: &ModelVisual) -> [Self; 2] {
        [false, true].map(|opaque| Self::new(visual, opaque))
    }
    pub(super) fn surface(self, base: &TitleSurface, toon: &Handle<Image>) -> TitleSurface {
        let mut surface = base.clone();
        surface.toon_ramp =
            (self.lit && !surface.constant_color && surface.color.is_some()).then(|| toon.clone());
        surface.blend = Some(self.blend);
        surface.depth_test = self.depth_test;
        surface.depth_write = self.depth_write;
        surface.depth_equal = true;
        if !surface.constant_color {
            surface.cull = if self.cull_back {
                CullFace::Back
            } else {
                CullFace::None
            };
        }
        surface
    }
    pub(super) fn new(visual: &ModelVisual, opaque: bool) -> Self {
        Self {
            lit: visual.lit,
            blend: visual.blend.into(),
            depth_test: visual.depth_test,
            depth_write: visual.blend == ParticleBlend::Alpha && opaque && visual.depth_test,
            cull_back: visual.cull_back,
        }
    }
}

impl Bank {
    fn load(
        render: RenderEffect,
        wanted: Pages,
        load_image: &mut impl FnMut(&EffectImage) -> Result<Handle<Image>>,
    ) -> Result<Self> {
        let mut images = BTreeMap::new();
        for key @ (slot, channel, page) in wanted {
            let image = render.source.textures()[&slot][channel]
                .images
                .get(page)
                .context("particle texture page missing")?;
            images.insert(key, load_image(image)?);
        }
        let unlit = lighting::unlit(&render.source);
        Ok(Self {
            render,
            images,
            unlit,
        })
    }

    fn members(&self) -> impl Iterator<Item = (&Declaration, &EffectVariants)> {
        self.render
            .members
            .iter()
            .map(|(&id, variants)| (&self.render.source.actors[usize::from(id)], variants))
    }

    fn declaration(&self, id: u16) -> Option<&Declaration> {
        self.render.members.get(&id)?;
        self.render.source.actors.get(usize::from(id))
    }

    fn material(
        &self,
        visual: &ParticleVisual,
        template: &ParticleTemplate,
        palettes: [u8; 2],
        cull_back: bool,
        blend: Option<ParticleBlend>,
    ) -> Result<(MaterialKey, [u32; 2])> {
        let mut key = MaterialKey::sprite(
            visual,
            template.state.effect_group.is_some(),
            blend.unwrap_or(visual.blend).into(),
            cull_back,
        );
        let Some(slot) = visual.texture.slot() else {
            return Ok((key, [1; 2]));
        };
        let pages = &self.render.source.textures()[&slot];
        let [color, alpha] = palette_pages(visual, pages, palettes)?;
        key.pages[0] = Some(self.panel(slot, 0, color)?);
        if visual.texture.dual() {
            key.pages[1] = Some(self.panel(slot, 1, alpha)?);
        }
        Ok((key, pages[0].images[color].size))
    }
    fn panel(&self, slot: u8, channel: usize, page: usize) -> Result<Panel> {
        Ok(Panel {
            image: self
                .images
                .get(&(slot, channel, page))
                .context("unprepared particle texture page")?
                .clone(),
            region: self.render.source.textures()[&slot][channel].images[page].region,
        })
    }

    fn wing(&self, palette: u8) -> Result<MaterialKey> {
        let color = self.render.source.textures()[&0][0].palette_image(0, palette)?;
        Ok(MaterialKey {
            pages: [Some(self.panel(0, 0, color)?), None],
            cull_back: false,
            ..shadow_key(true)
        })
    }
}

fn palette_pages(
    visual: &ParticleVisual,
    textures: &[Texture],
    pair: [u8; 2],
) -> Result<[usize; 2]> {
    let set = visual.texture.palette_set();
    let color = textures[0].palette_image(set, pair[0])?;
    let alpha = if visual.texture.dual() {
        textures[1].palette_image(set, pair[1])?
    } else {
        0
    };
    Ok([color, alpha])
}

impl MaterialKey {
    fn sprite(
        visual: &ParticleVisual,
        clip_below_floor: bool,
        blend: Blend,
        cull_back: bool,
    ) -> Self {
        Self {
            pages: [None, None],
            blend,
            depth_test: visual.depth_test,
            depth_write: visual.depth_write,
            clip_below_floor,
            cull_back,
        }
    }
}

/// Sprites are built in the same coordinates as their owner and its bones.
/// A detached viewport places that entire space on its own render layer.
#[derive(Clone, Copy)]
pub(super) struct Placement {
    pub layer: usize,
    pub transform: Mat4,
}

#[derive(Clone, Copy)]
pub(super) enum View<'a> {
    Battle {
        frame: &'a BattleFrame,
        camera: Mat3,
        trails: Option<(
            &'a super::trails::Trails,
            &'a super::interpolation::Input<'a>,
        )>,
        enhanced: bool,
    },
    Menu(&'a [ModelFrame], Placement),
}

/// Sprites, wing sparkles and model particles share one scene lifecycle.
pub(super) struct Effects {
    pub(super) models: super::model_particles::Pool,
    diagnostics: Diagnostics,
    banks: BTreeMap<ResourceId, Bank>,
    materials: BTreeMap<MaterialKey, Handle<TitleSurface>>,
    stream: GeometryStream,
    wing_resource: Option<ResourceId>,
    prepared: bool,
}

impl Effects {
    fn model_styles(&self) -> BTreeSet<ModelStyle> {
        self.banks
            .values()
            .flat_map(Bank::members)
            .filter_map(|(declaration, _)| declaration.model_visual().ok())
            .flat_map(ModelStyle::variants)
            .collect()
    }

    pub fn load(
        banks: Vec<RenderEffect>,
        wings: Option<&ModelAccessory>,
        loader: &super::Loader,
        diagnostics: Diagnostics,
    ) -> Result<Self> {
        Self::load_with(banks, wings, diagnostics, |page| Ok(loader.sprite(page)))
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
        for mut bank in banks {
            let resource = bank.resource;
            let mut wanted = Pages::new();
            for member in bank.members.keys().copied().collect::<Vec<_>>() {
                match diagnostics.attempt(
                    &format!("battle particle {resource}:{member}"),
                    select_declaration(&mut bank, member),
                )? {
                    Some(pages) => wanted.extend(pages),
                    None => {
                        bank.members.remove(&member);
                    }
                }
            }
            let Some(loaded) = diagnostics.attempt(
                &format!("battle particle textures {resource}"),
                Bank::load(bank, wanted, &mut load_image),
            )?
            else {
                continue;
            };
            if prepared.contains_key(&resource) {
                diagnostics.report(
                    "battle particles",
                    anyhow::anyhow!("duplicate particle resource {resource}"),
                )?;
                continue;
            }
            prepared.insert(resource, loaded);
        }
        if let Some(wings) = wings {
            let spec = wings
                .sparkle_texture()
                .context("wing sparkle texture is missing")?
                .clone();
            let pages = ModelAccessory::SPARKLE_PALETTES
                .into_iter()
                .map(|palette| spec.palette_image(0, palette).map(|page| (0, 0, page)))
                .collect::<Result<_>>()?;
            let bank = Bank::load(
                RenderEffect {
                    resource: wings.resource,
                    source: SourceBank::with_textures([(0, vec![spec])].into()).into(),
                    members: default(),
                },
                pages,
                &mut load_image,
            )?;
            prepared
                .insert(wings.resource, bank)
                .is_none()
                .require("duplicate wing particle resource")?;
        }
        Ok(Self {
            diagnostics,
            banks: prepared,
            models: default(),
            materials: BTreeMap::new(),
            stream: Default::default(),
            wing_resource: wings.map(|wings| wings.resource),
            prepared: false,
        })
    }

    pub fn images(&self) -> impl Iterator<Item = &Handle<Image>> {
        self.models
            .images()
            .chain(self.banks.values().flat_map(|bank| bank.images.values()))
    }
    pub fn images_mut(&mut self) -> impl Iterator<Item = &mut Handle<Image>> {
        self.models.images_mut().chain(
            self.banks
                .values_mut()
                .flat_map(|bank| bank.images.values_mut()),
        )
    }

    pub(super) fn hide(&self, commands: &mut Commands) {
        self.models.hide_all(commands);
        if let Some(root) = self.stream.root {
            commands.entity(root).insert(Visibility::Hidden);
        }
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

    /// Resolve all live effect templates before exposing the first frame.
    /// Draw slots are allocated when first used by a visible scene.
    pub(super) fn prepare(
        &mut self,
        server: &AssetServer,
        assets: &mut super::AssetsForView,
        sampled: &mut SampledImages,
        toon: &Handle<Image>,
        mut report: Option<&mut gpu::Report>,
    ) -> Result<bool> {
        if self.prepared {
            return Ok(true);
        }
        let styles = self.model_styles();
        if !self.models.prepare(
            report.as_deref_mut(),
            server,
            assets,
            sampled,
            toon,
            styles,
            &self.diagnostics,
        )? {
            return Ok(false);
        }
        self.prepare_bindings(
            &mut assets.surfaces,
            &mut assets.images,
            sampled,
            assets.effect_bindings.as_deref(),
            false,
        )?;
        if let Some(report) = report {
            // Scene distortion samples its mask directly, outside the material list.
            report.images.extend(self.images().map(Handle::id));
            for handle in self.materials.values() {
                let surface = assets
                    .surfaces
                    .get(handle)
                    .expect("prepared battle effect material");
                report.battle(None, surface);
            }
        }
        self.prepared = true;
        Ok(true)
    }

    fn prepare_bindings(
        &mut self,
        surfaces: &mut Assets<TitleSurface>,
        images: &mut Assets<Image>,
        sampled: &mut SampledImages,
        resident: Option<&resident::ResidentBindings>,
        warming: bool,
    ) -> Result<()> {
        self.images()
            .all(|h| images.contains(h))
            .require("particle textures are still loading")?;
        let mut keys: BTreeSet<_> = [false, true].map(shadow_key).into();
        for bank in self.banks.values() {
            keys.extend(material_keys(bank)?);
        }
        if let Some(resource) = self.wing_resource {
            for palette in ModelAccessory::SPARKLE_PALETTES {
                keys.insert(self.banks[&resource].wing(palette)?);
            }
        }
        // Particle atlases clamp even when the shared image requests tiling.
        let binding = TextureBinding {
            texture: 0,
            wrap_u: TextureWrap::Clamp,
            wrap_v: TextureWrap::Clamp,
            nearest_min: false,
            nearest_mag: false,
            mipmapped: false,
            scale: TextureBinding::unscaled(),
        };
        for key in keys {
            let surface = resident
                .and_then(|cache| cache.get(&key, warming))
                .unwrap_or_else(|| {
                    let [color, alpha] = key.pages.each_ref().map(|page| {
                        page.as_ref()
                            .map(|p| sampled.sample(images, &p.image, &binding))
                    });
                    surfaces.add(particle_surface(&key, color, alpha))
                });
            self.materials.insert(key, surface);
        }
        Ok(())
    }

    pub(super) fn retain_bindings(&self, resident: &mut resident::ResidentBindings) {
        for (key, surface) in &self.materials {
            resident.retain(key.clone(), surface.clone());
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply<'s>(
        &mut self,
        view: View<'_>,
        models: &BTreeMap<ResourceId, super::Model>,
        particles: &[ParticleFrame],
        sparkles: impl IntoIterator<Item = &'s super::accessories::Sparkle> + Clone,
        light: [f32; 3],
        order: &ActorOrder,
        commands: &mut Commands,
        batches: &mut Query<&mut Batch>,
        surfaces: &mut Assets<TitleSurface>,
    ) -> Result<Lights> {
        let (bodies, camera, placement) = match view {
            View::Battle { frame, camera, .. } => (frame.models.as_slice(), camera, None),
            View::Menu(bodies, placement) => {
                // Billboards face the viewport camera in the actor's space.
                // Undo only the rotation so their authored sizes still scale.
                let (_, rotation, _) = placement.transform.to_scale_rotation_translation();
                (bodies, Mat3::from_quat(rotation.inverse()), Some(placement))
            }
        };
        let mut lights = Lights::default();
        let illuminated = match view {
            View::Battle {
                frame,
                enhanced: true,
                ..
            } if frame.hourglass_remaining == 0 => Some(frame),
            _ => None,
        };
        self.models.placement = placement;
        self.models.retain(particles, commands, batches, surfaces);
        // Bind models first. Their joint poses must be retained even if a later
        // sprite fails validation, and diagnostics follow submission order.
        for (index, p) in particles.iter().enumerate() {
            let Some(model) = &p.model else {
                continue;
            };
            let mut draw = || {
                let bank = self
                    .banks
                    .get(&p.resource)
                    .context("unprepared model particle resource")?;
                let member = bank
                    .declaration(p.member)
                    .context("unprepared model particle declaration")?;
                let visual = member.model_visual()?;
                let pass = order.effect(p.draw_after, !visual.before_actor)?;
                let style = ModelStyle::new(visual, p.state.colors[0][3] == 255);
                let drawn = self
                    .models
                    .apply(p, style, pass, index, light, commands, batches, surfaces)?;
                if drawn
                    && style.blend == Blend::Additive
                    && let Some(frame) = illuminated
                    && !bank.unlit.contains(&p.member)
                {
                    lighting::model(&mut lights, frame, p, model);
                }
                Ok(())
            };
            if let Err(error) = draw() {
                self.models.hide((p.id, model.resource), commands);
                let label = format!("battle model particle {}:{}", p.resource, p.member);
                self.diagnostics.report(&label, error)?;
            }
        }
        let mut stream = self.stream.record();
        let mut draw = |index, p: &ParticleFrame| -> Result<()> {
            let bank = self
                .banks
                .get(&p.resource)
                .context("unprepared particle render resource")?;
            let declaration = bank
                .declaration(p.member)
                .context("unprepared particle render member")?;
            let Declaration::Particle { visual, template } = declaration else {
                matches!(declaration, Declaration::ModelParticle { .. })
                    .require("invalid particle declaration")?;
                return Ok(());
            };
            let state = &p.state;
            let (key, size) = bank.material(
                visual,
                template,
                state.palettes,
                state.cull_back,
                state.blend,
            )?;
            let owner = || {
                bodies
                    .iter()
                    .find(|m| m.actor == p.owner)
                    .context("missing particle owner model")
            };
            let bone = |model: &ModelFrame, index: usize| -> Result<Mat4> {
                let local = model
                    .bones
                    .get(index)
                    .context("missing particle owner bone")?;
                Ok(Mat4::from_cols_array_2d(&model.world) * Mat4::from_cols_array_2d(local))
            };
            let anchor = p
                .owner_bone
                .map(|index| bone(owner()?, usize::from(index)))
                .transpose()?;
            let geometry = geometry::Draw::new(p, visual, template, size, camera);
            let (surface, sample, layer) = if visual.scene_sample.is_some() {
                key.pages[0]
                    .is_some()
                    .require("scene particle has no atlas")?;
                let mask = key.pages[1]
                    .as_ref()
                    .context("scene particle has no opacity palette")?;
                let sample = crate::native::SceneSample {
                    mask: Some(mask.image.clone()),
                    mask_region: mask.region,
                    depth_test: visual.depth_test,
                    ..default()
                };
                (self.materials.values().next(), Some(sample), Layer::Effects)
            } else {
                let layer = order.effect(p.draw_after, visual.after_actor)?;
                (self.materials.get(&key), None, layer)
            };
            let surface = surface.context("particle selected an unprepared material")?;
            let emit = |out: &mut geometry::Vertices| {
                if let Some(group) = state.effect_group {
                    let owner = owner()?;
                    if !owner.visible {
                        return Ok(());
                    }
                    let bones = models
                        .get(&owner.resource)
                        .and_then(|m| m.effect_groups.get(usize::from(group)))
                        .context("unprepared particle effect group")?;
                    let points = bones
                        .iter()
                        .map(|&i| Ok(bone(owner, i)?.transform_point3(Vec3::ZERO)));
                    geometry.group(out, points)?;
                } else {
                    (template.owner_bone.is_some() == anchor.is_some())
                        .require("particle owner bone is not bound")?;
                    geometry.particle(out, p.origin, anchor)?;
                }
                if let Some([x, y]) = visual.scene_sample {
                    // Equal-mask particles batch together. Normals carry displacement.
                    for v in out.iter_mut() {
                        v.normal = [f32::from(x), f32::from(y), 0., 0.];
                    }
                } else if key.blend == Blend::Additive
                    && let Some(frame) = illuminated
                    && !bank.unlit.contains(&p.member)
                {
                    lighting::sprite(&mut lights, frame, p, visual, out);
                }
                Ok(())
            };
            stream.publish(surface, sample, DrawOrder(layer, index, 0), emit)
        };
        let sprites = particles.iter().enumerate().try_for_each(|(i, p)| {
            draw(i, p).or_else(|error| {
                let label = format!("battle particle draw {}:{}", p.resource, p.member);
                self.diagnostics.report(&label, error)
            })
        });
        let sprites = sprites.and_then(|()| {
            if let Some(resource) = self.wing_resource {
                for (i, palette) in ModelAccessory::SPARKLE_PALETTES.into_iter().enumerate() {
                    let group = sparkles
                        .clone()
                        .into_iter()
                        .filter(|s| s.palette() == palette);
                    let key = self.banks[&resource].wing(palette)?;
                    let surface = self
                        .materials
                        .get(&key)
                        .context("wing sparkle palette is not prepared")?;
                    let order = DrawOrder(Layer::Effects, particles.len() + i, 0);
                    stream.publish(surface, None, order, |out| {
                        geometry::wing_sparkles(out, group, camera);
                        Ok(())
                    })?;
                }
            }
            Ok(())
        });
        let result = match view {
            View::Menu(..) => sprites,
            View::Battle {
                frame,
                trails,
                enhanced,
                ..
            } => {
                match sprites {
                    Ok(()) => Self::shadows(&self.materials, &mut stream, frame, models, enhanced)?,
                    Err(error) => self.diagnostics.report("battle effects", error)?,
                }
                if let Some((trails, input)) = trails {
                    self.diagnostics.attempt(
                        "battle trails",
                        trails.apply(frame, input, &mut stream, order, models),
                    )?;
                }
                Ok(())
            }
        };
        let pose = placement.map_or(GlobalTransform::IDENTITY, |p| {
            GlobalTransform::from(bevy::math::Affine3A::from_mat4(p.transform))
        });
        stream.submit(
            commands,
            pose,
            RenderLayers::layer(placement.map_or(LAYER, |p| p.layer)),
        );
        result?;
        if let Some(frame) = illuminated {
            lighting::casting(&mut lights, frame);
        }
        Ok(lights)
    }

    fn shadows(
        materials: &BTreeMap<MaterialKey, Handle<TitleSurface>>,
        stream: &mut StreamWriter,
        frame: &BattleFrame,
        models: &BTreeMap<ResourceId, super::Model>,
        enhanced: bool,
    ) -> Result<()> {
        for additive in [false, true] {
            let surface = &materials[&shadow_key(additive)];
            let order = DrawOrder(Layer::Shadows, usize::from(additive), 0);
            stream.publish(surface, None, order, |out| {
                if !additive {
                    for body in frame
                        .models
                        .iter()
                        .filter(|m| m.visible && super::actor_visible(frame, m.actor))
                    {
                        if let Some(shadow) = body.shadow
                            && let Some(bounds) = super::shadow_bounds(models, body)?
                            && let Some((point, radius)) = bounds.sample(
                                Mat4::from_cols_array_2d(&body.world),
                                &body.bones,
                                shadow.scale,
                                shadow.position[1],
                            )
                        {
                            if enhanced {
                                // The interpolated root follows jumps and carried actors.
                                // Grounding the soles is a drawing correction, not lift.
                                let lift = body.world[3][1] - body.sole_lift;
                                geometry::contact_shadow(out, point, radius, shadow.color, lift);
                            } else {
                                geometry::shadows(out, [(point, radius, shadow.color)]);
                            }
                        }
                    }
                }
                let projectiles = frame
                    .projectile_shadows
                    .iter()
                    .filter(|s| s.appearance.additive == additive)
                    .map(|s| (s.position, s.appearance.radius, s.appearance.color));
                geometry::shadows(out, projectiles);
                Ok(())
            })?;
        }
        Ok(())
    }

    pub fn despawn(self, commands: &mut Commands) {
        self.models.despawn(commands);
        if let Some(root) = self.stream.root {
            commands.entity(root).despawn();
        }
    }
}

fn particle_surface(
    key: &MaterialKey,
    color: Option<Handle<Image>>,
    alpha: Option<Handle<Image>>,
) -> TitleSurface {
    TitleSurface {
        tint: Vec4::new(2., 2., 2., 1.),
        uv_regions: key
            .pages
            .each_ref()
            .map(|p| p.as_ref().and_then(|p| p.region)),
        multiply_alpha_only: alpha.is_some(),
        multiply: alpha,
        blend: Some(key.blend),
        depth_test: key.depth_test,
        depth_write: key.depth_write,
        clip_below_floor: key.clip_below_floor,
        depth_equal: true,
        cull: if key.cull_back {
            CullFace::Back
        } else {
            CullFace::None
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
        .map(|additive| particle_surface(&shadow_key(additive), None, None))
        .to_vec();
    for declaration in banks.flat_map(|bank| &bank.actors) {
        let Declaration::Particle { template, visual } = declaration else {
            continue;
        };
        if visual.scene_sample.is_some() {
            continue;
        }
        let blend = visual.blend.into();
        for blend in [blend, Blend::Alpha, Blend::Additive] {
            for cull_back in [false, true] {
                let clip = template.state.effect_group.is_some();
                let key = MaterialKey::sprite(visual, clip, blend, cull_back);
                let color = visual.texture.slot().map(|_| image.clone());
                let alpha = visual.texture.dual().then(|| image.clone());
                surfaces.push(particle_surface(&key, color, alpha));
            }
        }
    }
    surfaces
}

fn select_declaration(bank: &mut RenderEffect, member: u16) -> Result<Pages> {
    let mut selected_pages = Pages::new();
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
    let EffectVariants {
        palettes: pairs,
        blends,
    } = bank
        .members
        .get_mut(&member)
        .context("unselected particle")?;
    (!blends.contains(&ParticleBlend::Subtractive) && (!is_model || blends.is_empty()))
        .require_with(|| format!("particle {member} blend variants are not prepared"))?;
    pairs.extend(template.palettes());
    if let Declaration::Particle { visual, .. } = declaration {
        if visual.scene_sample.is_some() {
            (!visual.depth_write
                && !template.state.cull_back
                && !visual.after_actor
                && visual.blend == ParticleBlend::Alpha
                && blends.iter().all(|&mode| mode == ParticleBlend::Alpha))
            .require("scene particle requires unsupported render state")?;
        }
        blends.insert(visual.blend);
        if let Some(slot) = visual.texture.slot() {
            let textures = bank.source.textures().get(&slot).with_context(|| {
                format!(
                    "particle {}:{member}, missing bound texture slot {slot}",
                    bank.resource
                )
            })?;
            let color = textures
                .first()
                .context("particle texture has no color image")?;
            validate_texture(color)?;
            let dual = visual.texture.dual();
            if dual {
                validate_texture(
                    textures
                        .get(1)
                        .context("particle texture has no alpha image")?,
                )?;
            }
            for &pair in pairs.iter() {
                let [c, a] = palette_pages(visual, textures, pair)?;
                selected_pages.insert((slot, 0, c));
                if dual {
                    (color.images[c].size == textures[1].images[a].size)
                        .require("particle color and alpha atlas dimensions differ")?;
                    selected_pages.insert((slot, 1, a));
                }
            }
        }
    }
    Ok(selected_pages)
}

fn validate_texture(texture: &Texture) -> Result<()> {
    texture.sampler.validate()?;
    (!texture.images.is_empty()).require("empty particle texture")?;
    for image in &texture.images {
        image.validate()?;
    }
    Ok(())
}

fn shadow_key(additive: bool) -> MaterialKey {
    MaterialKey {
        pages: [None, None],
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

fn material_keys(bank: &Bank) -> Result<BTreeSet<MaterialKey>> {
    let mut keys = BTreeSet::new();
    for (declaration, member) in bank.members() {
        let Declaration::Particle { visual, template } = declaration else {
            continue;
        };
        if visual.scene_sample.is_some() {
            continue;
        }
        for &pair in &member.palettes {
            let (base, _) = bank.material(visual, template, pair, false, None)?;
            for &blend in &member.blends {
                let blend = blend.into();
                keys.extend([false, true].map(|cull_back| MaterialKey {
                    blend,
                    cull_back,
                    ..base.clone()
                }));
            }
        }
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::fixtures::actor_id;
    use crate::test_support::prelude::*;
    use resonance_content::{
        battle_effect::{
            EffectImage,
            visual::{ParticleShape, ParticleTexture},
        },
        texture::Sampler,
    };

    use super::super::fixtures::{masked_particle, particles, visual};

    fn sprite(resource: u32, actor: Declaration, textures: Vec<Texture>) -> RenderEffect {
        let pages = if textures.is_empty() {
            default()
        } else {
            [(0, textures)].into()
        };
        RenderEffect {
            resource: ResourceId(resource),
            source: SourceBank {
                actors: vec![actor],
                ..SourceBank::with_textures(pages)
            }
            .into(),
            members: [(0, default())].into(),
        }
    }

    fn plain() -> Declaration {
        let mut actor = masked_particle();
        visual(&mut actor).texture = ParticleTexture::Untextured;
        actor
    }

    fn mixed(resource: u32, diagnostics: Diagnostics) -> Result<Effects> {
        let healthy = plain();
        let mut bad_geometry = healthy.clone();
        visual(&mut bad_geometry).geometry = ParticleShape::Unsupported {
            reason: "unsupported drawing geometry".into(),
        };
        let mut members: BTreeMap<u16, EffectVariants> = (0..5).map(|id| (id, default())).collect();
        members
            .entry(1)
            .or_default()
            .blends
            .insert(ParticleBlend::Subtractive);
        let mut missing_texture = healthy.clone();
        visual(&mut missing_texture).texture = ParticleTexture::Atlas {
            slot: 1,
            dual: false,
            palette_set: 0,
        };
        let bank = RenderEffect {
            resource: ResourceId(resource),
            source: SourceBank {
                actors: vec![bad_geometry, healthy.clone(), healthy, missing_texture],
                ..SourceBank::with_textures(default())
            }
            .into(),
            members,
        };
        Effects::load_with(vec![bank], None, diagnostics, |_| {
            unreachable!("no bound textures")
        })
    }

    #[test]
    fn menu_billboards_face_the_camera_in_their_own_layer_and_retire() -> Result<()> {
        let mut actor = plain();
        visual(&mut actor).geometry = ParticleShape::Quad;
        let bank = sprite(7, actor, vec![]);
        let mut particle = particles(1)?.remove(0);
        particle.resource = bank.resource;
        particle.member = 0;
        particle.origin = [0., 50., 220.];
        if let resonance_battle::ParticleGeometry::Size { value, .. } = &mut particle.state.geometry
        {
            *value = [24., 48., 0.];
        }
        particle.draw_after = Some(actor_id(1));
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
        let mut state =
            bevy::ecs::system::SystemState::<(Commands, Query<&mut Batch>)>::new(&mut world);
        let (mut commands, mut batches) = state.get_mut(&mut world).unwrap();
        effects.apply(
            View::Menu(&[], placement),
            &default(),
            &[particle],
            &[],
            [0.; 3],
            &ActorOrder::preview(vec![3, 3]),
            &mut commands,
            &mut batches,
            &mut default(),
        )?;
        state.apply(&mut world);
        let draw = effects.stream.root.unwrap();
        observe!("menu particle";
            world.get::<RenderLayers>(draw) => Some(&RenderLayers::layer(placement.layer));
            world.component::<Visibility>(draw) => &Visibility::Inherited;
            world.component::<Stream>(draw).draws()[0].order.0 => Layer::Actor(3, super::super::ActorLayer::Behind);
        );
        let global = world.component::<Stream>(draw).pose;
        let draws = world.component::<Stream>(draw).draws();
        assert_eq!(draws[0].vertices.len(), 6);
        for v in draws[0].vertices.iter() {
            let offset = global.transform_point(Vec3::from_slice(&v.position)) - center;
            assert!(offset.z.abs() < 0.001);
            assert!((offset.x.abs() - 12.).abs() < 0.001);
            assert!((offset.y.abs() - 6.).abs() < 0.001);
        }
        drop(draws);
        effects.hide(&mut world.commands());
        world.flush();
        assert_eq!(world.component::<Visibility>(draw), &Visibility::Hidden);
        effects.despawn(&mut world.commands());
        world.flush();
        assert!(!world.entities().contains_spawned(draw));
        Ok(())
    }

    #[test]
    fn resident_effect_bindings_survive_battles_and_do_not_admit_encounter_materials() -> Result<()>
    {
        let mut world = World::new();
        let mut surfaces = Assets::<TitleSurface>::default();
        let mut images = Assets::<Image>::default();
        let mut sampled = SampledImages::default();
        let mut resident = resident::ResidentBindings::default();
        let mut startup = mixed(7, default())?;
        startup.prepare_startup(&mut surfaces, &mut images, &mut sampled, &resident)?;
        world.flush();
        startup.retain_bindings(&mut resident);
        for key in startup.materials.keys() {
            assert!(
                resident.get(key, false).is_none(),
                "encounters cannot reuse bindings before the startup GPU fence"
            );
        }
        resident.finish_startup();
        let retained = resident.len();
        let bindings = startup.materials.clone();
        startup.despawn(&mut world.commands());
        world.flush();
        let before = surfaces.len();
        let mut prepare = |effects: &mut Effects, surfaces: &mut Assets<_>| {
            effects.prepare_bindings(surfaces, &mut images, &mut sampled, Some(&resident), false)
        };
        let mut encounter = mixed(77, default())?;
        prepare(&mut encounter, &mut surfaces)?;
        world.flush();
        observe!("common material reuse";
            encounter.materials == bindings;
            surfaces.len() => before;
            resident.hits() > 0;
        );
        // Encounter-only styles stay owned by the encounter, never by the fixed cache.
        let bank = encounter.banks.get_mut(&ResourceId(77)).unwrap();
        visual(&mut std::sync::Arc::make_mut(&mut bank.render.source).actors[2]).depth_test = false;
        prepare(&mut encounter, &mut surfaces)?;
        resonance_content::observe!(surfaces.len() > before, resident.len() => retained);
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
        let mut original = None;
        for id in [7, 77, 78] {
            let mut pages = texture(2);
            for (x, page) in [1, 2].into_iter().zip(&mut pages.images) {
                page.path = format!("sparks#page-{x}");
                page.source = Some("_packed/sheet.ktx2".into());
                page.region = Some([x, 0, 1, 2]);
            }
            if id == 78 {
                // Same source and render state, different page selection.
                pages.images.swap(0, 1);
            }
            let input = sprite(id, masked_particle(), vec![pages.clone(), pages]);
            let mut loads = 0;
            let mut effects =
                Effects::load_with(vec![input], None, Diagnostics::new(true), |_| {
                    loads += 1;
                    Ok(sheet.clone())
                })?;
            assert_eq!(loads, 1);
            effects.prepare_startup(&mut surfaces, &mut images, &mut sampled, &resident)?;
            // The same pages alias across resources, swapped regions do not.
            if let Some(first) = &original {
                assert_eq!(&effects.materials == first, id == 77);
            } else {
                original = Some(effects.materials.clone());
            }
            let bank = &effects.banks[&ResourceId(id)];
            let pages = &bank.render.source.textures()[&0];
            assert_eq!(bank.images[&(0, 0, 0)], sheet);
            assert_eq!(bank.images[&(0, 1, 1)], sheet);
            for (key, handle) in &effects.materials {
                if key.pages[0].is_some() {
                    let recipe = surfaces.get(handle).unwrap();
                    resonance_content::observe!(
                        recipe.color => recipe.multiply,
                        recipe.uv_regions => [pages[0].images[0].region, pages[1].images[1].region],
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
        let page = |image| {
            Some(Panel {
                image,
                region: None,
            })
        };
        let mut key = shadow_key(false);
        key.pages = [page(color), page(alpha)];
        // Logical aliases are exercised by the shared sheet and resident tests.
        for change in [
            (|k: &mut MaterialKey| k.pages.swap(0, 1)) as fn(&mut MaterialKey),
            |k| k.pages[1] = None,
            |k| k.blend = Blend::Additive,
            |k| k.depth_test = !k.depth_test,
            |k| k.depth_write = !k.depth_write,
            |k| k.clip_below_floor = !k.clip_below_floor,
            |k| k.cull_back = !k.cull_back,
        ] {
            let mut changed = key.clone();
            change(&mut changed);
            assert!(key != changed);
        }
    }

    #[test]
    fn tolerant_loading_keeps_healthy_members_and_paranoid_stops() {
        let diagnostics = Diagnostics::new(false);
        let effects = mixed(7, diagnostics.clone()).unwrap();
        let healthy = effects.banks[&ResourceId(7)].render.members.keys().copied();
        assert_eq!(healthy.collect::<Vec<_>>(), [2]);
        let entries = diagnostics.entries();
        assert_eq!(entries.len(), 4);
        for (entry, expected) in entries.iter().zip([
            "unsupported drawing geometry",
            "particle 1 blend variants are not prepared",
            "missing bound texture slot 1",
            "missing particle declaration 7:4",
        ]) {
            assert!(entry.message.contains(expected), "{}", entry.message);
        }
        let diagnostics = Diagnostics::new(true);
        let result = mixed(7, diagnostics.clone());
        assert!(format!("{:#}", result.err().unwrap()).contains("unsupported drawing geometry"));
        assert_eq!(diagnostics.entries().len(), 1);
    }

    #[test]
    fn palette_and_blend_overrides_have_prepared_materials() {
        let variants = || EffectVariants {
            palettes: [[26, 1]].into(),
            blends: [ParticleBlend::Alpha].into(),
        };
        let fixture = include_str!("../../../content/tests/fixtures/material-particle.json");
        let mut input = sprite(
            77,
            serde_json::from_str(fixture).unwrap(),
            vec![texture(64), texture(32)],
        );
        input.members.insert(0, variants());
        let pages = select_declaration(&mut input, 0).unwrap();
        let selected = &input.members[&0];
        resonance_content::observe!(
            selected.palettes => BTreeSet::from([[9, 1], [26, 1]]),
            selected.blends => BTreeSet::from([ParticleBlend::Alpha, ParticleBlend::Additive]),
        );
        let declaration = input.source.actors[0].clone();
        assert_eq!(pages, BTreeSet::from([(0, 0, 9), (0, 0, 26), (0, 1, 1)]));
        for depth_test in [false, true] {
            let mut sampled = declaration.clone();
            let visual = visual(&mut sampled);
            visual.scene_sample = Some([4, 4]);
            visual.blend = ParticleBlend::Alpha;
            visual.depth_test = depth_test;
            visual.depth_write = false;
            visual.after_actor = false;
            let Declaration::Particle { template, .. } = &mut sampled else {
                unreachable!();
            };
            template.state.cull_back = false;
            std::sync::Arc::make_mut(&mut input.source).actors[0] = sampled;
            input.members.insert(0, variants());
            let sampled_pages = select_declaration(&mut input, 0).unwrap();
            resonance_content::observe!(
                input.source.actors[0].particle_visual().unwrap().depth_test => depth_test,
                sampled_pages => pages,
            );
        }
        std::sync::Arc::make_mut(&mut input.source).actors[0] = declaration.clone();
        let mut images = Assets::<Image>::default();
        let mut effects = Effects::load_with(vec![input], None, Diagnostics::new(true), |_| {
            Ok(images.add(Image::default()))
        })
        .unwrap();
        let bank = effects.banks.get_mut(&ResourceId(77)).unwrap();
        let keys = material_keys(bank).unwrap();
        let Declaration::Particle { visual, template } = &declaration else {
            unreachable!()
        };
        for cull in [false, true] {
            for (color, blend) in [(9, None), (26, Some(ParticleBlend::Alpha))] {
                let (key, size) = bank
                    .material(visual, template, [color, 1], cull, blend)
                    .unwrap();
                let color_page = bank.panel(0, 0, usize::from(color)).unwrap();
                let mask_page = bank.panel(0, 1, 1).unwrap();
                observe!(format_args!("color {color}, blend {blend:?}, cull {cull}");
                    keys.contains(&key);
                    size => [512;2];
                    key.pages => [Some(color_page),Some(mask_page)];
                );
            }
        }
        bank.render.members.get_mut(&0).unwrap().palettes = BTreeSet::from([[64, 1]]);
        assert!(material_keys(bank).is_err());
    }

    #[test]
    fn subtractive_untextured_particles_prepare_both_cull_variants() {
        let mut declaration = plain();
        visual(&mut declaration).blend = ParticleBlend::Subtractive;
        let mut render = sprite(1, declaration.clone(), vec![]);
        assert!(select_declaration(&mut render, 0).unwrap().is_empty());
        let keys = material_keys(&Bank {
            render,
            images: default(),
            unlit: default(),
        })
        .unwrap();
        resonance_content::observe!(
            keys.len() => 2,
            keys.iter().all(|key| key.blend == Blend::Subtractive && key.pages == [None, None]),
        );

        let model = Declaration::ModelParticle {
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
                blend: ParticleBlend::Subtractive,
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
        let mut stored = serde_json::to_value(model).unwrap();
        stored["visual"]["blend"] = 3.into();
        assert!(serde_json::from_value::<Declaration>(stored).is_err());
    }

    fn texture(pages: usize) -> Texture {
        use resonance_content::battle_effect::Palette;
        Texture {
            palette_sets: vec![Palette::Choices((0..pages).map(Some).collect())],
            sampler: Sampler {
                wrap: [TextureWrap::Clamp; 2],
                ..default()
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
