//! Camera-facing sprites from cooked recipes and live event state.
use super::sparse_animation::affine::Helper as TransformHelper;
use super::{
    draw_order::{DrawOrder, Layer},
    field_animation::Rig,
    field_audit::{Applied, Request},
    field_view::{ActorPart, State},
    materials::TitleSurface,
};
use crate::native::MeshMaterial3d;
use anyhow::{Context as ContextExt, Result};
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use resonance_content::{
    effect::{FieldEffects, RefractionRecipe, VerticalAnchor},
    field::{AmbientEmission, FieldAssets, HeatHaze},
};
use resonance_events::effect::{Blend, RotationOrder, SpriteOrientation};
use std::collections::BTreeMap;

const EMOTES: usize = 0;
const STATUS: usize = 1;

// Blend mode, then whether field fog is enabled.
type SpriteMaterials = [[usize; 2]; 3];
type Bindings = BTreeMap<(String, Blend, bool), usize>;

/// Fixed default bindings have one owner; live draws and overrides remain scene-owned.
#[derive(Resource)]
pub(crate) struct Shared(Artwork);

impl Shared {
    pub(crate) fn new(
        settings: &resonance_content::field::settings::Settings,
        server: &AssetServer,
        meshes: &mut Assets<Mesh>,
        surfaces: &mut Assets<TitleSurface>,
        files: &resonance_content::prepared::Files,
    ) -> Result<Self> {
        let mut spec = settings.effects.clone();
        merge_particles(&mut spec, &settings.particles)?;
        Ok(Self(Artwork::build(
            spec, None, server, meshes, surfaces, files, None,
        )?))
    }

    pub(crate) fn images(&self) -> impl Iterator<Item = &Handle<Image>> {
        self.0
            .textures
            .iter()
            .chain(&self.0.refraction_texture)
            .chain([&self.0.flashback_mask])
    }

    pub(crate) fn bindings(
        &self,
    ) -> impl Iterator<Item = (Handle<Mesh>, Handle<TitleSurface>)> + '_ {
        self.0.prepared_bindings()
    }
}

fn merge_particles(
    spec: &mut FieldEffects,
    particles: &BTreeMap<i32, resonance_content::effect::FlutterRecipe>,
) -> Result<()> {
    for (&kind, leaf) in particles {
        spec.sprites.insert(
            kind.try_into()?,
            resonance_content::effect::SpriteRecipe {
                texture: leaf.texture.clone(),
                uv: leaf.uv,
                additive: false,
                frames: Vec::new(),
                repeat: false,
            },
        );
    }
    Ok(())
}

#[derive(Component)]
pub(super) struct EffectDraw;

struct Draw {
    entity: Entity,
    mesh: Handle<Mesh>,
    order: DrawOrder,
    visible: bool,
}

#[derive(Resource)]
pub(super) struct Artwork {
    drawn: std::collections::BTreeSet<Request>,
    drawn_tick: Option<u32>,
    spec: FieldEffects,
    textures: Vec<Handle<Image>>,
    materials: Vec<Handle<TitleSurface>>,
    bindings: Bindings,
    warm_mesh: Handle<Mesh>,
    draws: Vec<Vec<Draw>>,
    sprite_materials: BTreeMap<u16, SpriteMaterials>,
    overlay_materials: BTreeMap<u32, Vec<Option<SpriteMaterials>>>,
    pub(super) flashback_mask: Handle<Image>,
    refraction_texture: [Handle<Image>; 2],
    heat_haze: Option<(HeatHaze, Handle<Image>)>,
    ambient: super::field_ambient::Ambient,
}
impl Artwork {
    pub(super) fn drawn(&self, request: &Request, tick: u32) -> bool {
        self.drawn_tick == Some(tick) && self.drawn.contains(request)
    }
    pub(super) fn diagnostic(&self, world: &resonance_events::GameWorld) -> serde_json::Value {
        serde_json::json!({
            "emotes": world.emotes.iter().filter(|(id, _)| self.drawn(&Request::Emote(**id), world.tick))
                .map(|(instance, emote)| serde_json::json!({"instance":instance,"id":emote.id,"actor":emote.actor,"kind":emote.kind})).collect::<Vec<_>>(),
            "billboards": world.billboards.iter().filter(|(id, _)| self.drawn(&Request::Billboard(**id), world.tick))
                .map(|(id, effect)| serde_json::json!({"id":id,"recipe":effect.recipe})).collect::<Vec<_>>()
        })
    }

    pub(super) fn palette(&self, index: u8) -> [u8; 4] {
        self.spec.palette[usize::from(index)]
    }
    pub(super) fn heat_haze(&self) -> Option<(&HeatHaze, &Handle<Image>)> {
        self.heat_haze
            .as_ref()
            .map(|(recipe, image)| (recipe, image))
    }
    pub(super) fn refraction(
        &self,
    ) -> (
        &RefractionRecipe,
        &resonance_content::effect::SpriteRecipe,
        &[Handle<Image>; 2],
    ) {
        (
            &self.spec.refraction,
            &self.spec.air_refraction,
            &self.refraction_texture,
        )
    }
    pub fn mouth_frame(&self, age: u32) -> u8 {
        self.spec.mouth_cycle[age as usize % self.spec.mouth_cycle.len()]
    }
    pub fn load(
        field: &FieldAssets,
        server: &AssetServer,
        meshes: &mut Assets<Mesh>,
        surfaces: &mut Assets<TitleSurface>,
        files: &resonance_content::prepared::Files,
        common: Option<&resonance_content::field::document::Common>,
        shared: Option<&Shared>,
    ) -> Result<Self> {
        let settings = resonance_content::field::document::Common::settings(
            &files.read(&field.effects)?,
            common,
        )
        .with_context(|| format!("decode {}", field.effects))?;
        let mut spec = settings.effects.clone();
        resonance_content::field::document::Common::validate_effects(&settings, common)?;
        merge_particles(&mut spec, &field.particles)?;
        Self::build(spec, Some(field), server, meshes, surfaces, files, shared)
    }

    fn build(
        spec: FieldEffects,
        field: Option<&FieldAssets>,
        server: &AssetServer,
        meshes: &mut Assets<Mesh>,
        surfaces: &mut Assets<TitleSurface>,
        files: &resonance_content::prepared::Files,
        shared: Option<&Shared>,
    ) -> Result<Self> {
        let base = shared.map(|shared| &shared.0).filter(|base| {
            base.spec.emote_texture == spec.emote_texture
                && base.spec.status_texture == spec.status_texture
        });
        let mut textures = base.map_or_else(
            || {
                vec![
                    load_image(server, &spec.emote_texture, false),
                    load_image(server, &spec.status_texture, true),
                ]
            },
            |base| base.textures.clone(),
        );
        let emotes = textures[EMOTES].clone();
        let status = textures[STATUS].clone();
        let mut materials: Vec<_> = base.map_or_else(
            || {
                [emotes.clone(), status]
                    .map(|color| {
                        surfaces.add(TitleSurface {
                            color: Some(color),
                            // World symbols share the UI atlas, with linear sampling.
                            sampling: Some(emotes.clone()),
                            blend: Some(Blend::Alpha),
                            depth_test: false,
                            depth_write: false,
                            cull: resonance_content::CullFace::None,
                            ..default()
                        })
                    })
                    .into()
            },
            |base| base.materials.clone(),
        );
        let mut bindings = base.map_or_else(BTreeMap::new, |base| base.bindings.clone());
        let mut register = |path: &str, blend, field_fog| {
            let key = (path.to_owned(), blend, field_fog);
            *bindings.entry(key).or_insert_with(|| {
                let index = materials.len();
                let color = load_image(server, path, false);
                textures.push(color.clone());
                materials.push(surfaces.add(TitleSurface {
                    color: Some(color.clone()),
                    sampling: Some(color),
                    field_fog,
                    blend: Some(blend),
                    clamp_color: true,
                    depth_test: true,
                    depth_write: false,
                    cull: resonance_content::CullFace::None,
                    ..default()
                }));
                index
            })
        };
        let mut variants = |path: &str| {
            Blend::ALL.map(|mode| std::array::from_fn(|fog| register(path, mode, fog != 0)))
        };
        let sprite_materials = spec
            .sprites
            .iter()
            .map(|(&kind, recipe)| (kind, variants(&recipe.texture)))
            .collect();
        let mut overlay_materials = BTreeMap::new();
        for (&resource, path) in field.into_iter().flat_map(|field| &field.overlays) {
            let overlay =
                resonance_content::effect::OverlayArt::load(path, |path| files.read(path))?;
            overlay_materials.insert(
                resource as u32,
                overlay
                    .textures
                    .iter()
                    .map(|t| t.as_ref().map(|t| variants(&t.images[0])))
                    .collect(),
            );
        }
        let mut ambient_bindings: Vec<_> = field
            .into_iter()
            .flat_map(|field| &field.environment.particles)
            .map(|recipe| {
                let blend = if recipe.sprite.additive {
                    Blend::Additive
                } else {
                    Blend::Alpha
                };
                (
                    recipe.clone(),
                    register(&recipe.sprite.texture, blend, true),
                )
            })
            .collect();
        for (recipe, material) in &mut ambient_bindings {
            if let AmbientEmission::Snow {
                fog_color,
                fog_range,
                ..
            } = recipe.emission
            {
                let mut surface = surfaces.get(&materials[*material]).unwrap().clone();
                surface.field_fog = false;
                surface.fog_color = Vec4::from_array(fog_color.map(|v| f32::from(v) / 255.));
                // Snow fades into exponential fog rather than the scene's lighting.
                surface.fog_range = Vec4::new(fog_range[0], fog_range[1], 1., 0.);
                *material = materials.len();
                materials.push(surfaces.add(surface));
            }
        }
        let ambient = super::field_ambient::Ambient::new(ambient_bindings);
        let refraction_texture = [
            &spec.refraction.sprite.texture,
            &spec.air_refraction.texture,
        ]
        .map(|path| load_image(server, path, false));
        let heat_haze = field
            .and_then(|field| field.environment.heat_haze.as_ref())
            .map(|recipe| {
                let image = load_image(server, &recipe.sprite.texture, false);
                textures.push(image.clone());
                (recipe.clone(), image)
            });
        let warm = Quad::new(
            Vec3::ZERO,
            Quat::IDENTITY,
            [1.; 2],
            [0., 0., 1., 1.],
            [1.; 4],
            VerticalAnchor::Center,
        );
        let flashback_mask = if let Some(base) =
            base.filter(|base| base.spec.flashback_mask == spec.flashback_mask)
        {
            base.flashback_mask.clone()
        } else if let Some(path) = &spec.flashback_mask {
            load_image(server, path, false)
        } else {
            // Older field libraries predate the optional mask. Keep their soft border.
            server.add(legacy_flashback_mask())
        };
        Ok(Self {
            drawn: Default::default(),
            drawn_tick: None,
            spec,
            textures,
            materials,
            bindings,
            warm_mesh: base.map_or_else(
                || meshes.add(Quad::mesh(std::iter::once(&warm))),
                |base| base.warm_mesh.clone(),
            ),
            draws: Vec::new(),
            sprite_materials,
            overlay_materials,
            flashback_mask,
            refraction_texture,
            heat_haze,
            ambient,
        })
    }
    pub fn despawn(&mut self, world: &mut World) {
        self.ambient.reset();
        for draw in self.draws.drain(..).flatten() {
            world.despawn(draw.entity);
        }
    }
    pub(super) fn prepared_bindings(
        &self,
    ) -> impl Iterator<Item = (Handle<Mesh>, Handle<TitleSurface>)> + '_ {
        self.materials
            .iter()
            .map(|material| (self.warm_mesh.clone(), material.clone()))
    }
}

fn legacy_flashback_mask() -> Image {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    const SIZE: u32 = 64;
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let uv = (Vec2::new(x as f32, y as f32) + 0.5) * (2. / SIZE as f32) - 1.;
            let corner = (uv.abs() - 0.48).max(Vec2::ZERO);
            let edge = ((corner.length() - 0.17) / 0.35).clamp(0., 1.);
            let opacity = edge * edge * (3. - 2. * edge);
            pixels.extend([255, 255, 255, (opacity * 255.).round() as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8Unorm,
        default(),
    )
}

fn load_image(server: &AssetServer, path: &str, nearest: bool) -> Handle<Image> {
    server
        .load_builder()
        .with_settings(move |s: &mut ImageLoaderSettings| {
            s.is_srgb = false;
            // AssetServer shares the first load's settings by path. Match the UI atlas.
            s.sampler = if nearest {
                ImageSampler::Descriptor(ImageSamplerDescriptor {
                    address_mode_u: ImageAddressMode::Repeat,
                    address_mode_v: ImageAddressMode::Repeat,
                    ..ImageSamplerDescriptor::nearest()
                })
            } else {
                ImageSampler::linear()
            };
        })
        .load(path.to_owned())
}

pub(super) struct Quad {
    center: Vec3,
    rotation: Quat,
    extents: Vec3,
    uv: [f32; 4],
    color: [f32; 4],
}

pub(super) struct ParticlePair<'a> {
    pub id: i32,
    pub current: Option<&'a resonance_events::effect::BillboardEffect>,
    pub next: Option<&'a resonance_events::effect::BillboardEffect>,
}
pub(super) fn particle_pairs<'a>(
    current: &'a BTreeMap<i32, resonance_events::effect::BillboardEffect>,
    next: Option<&'a BTreeMap<i32, resonance_events::effect::BillboardEffect>>,
) -> impl Iterator<Item = ParticlePair<'a>> {
    let matches = |a: &resonance_events::effect::BillboardEffect,
                   b: &resonance_events::effect::BillboardEffect| {
        (a.born, a.recipe, a.texture, a.uv) == (b.born, b.recipe, b.texture, b.uv)
    };
    current
        .iter()
        .map(move |(&id, p)| ParticlePair {
            id,
            current: Some(p),
            next: next.and_then(|n| n.get(&id)).filter(|n| matches(p, n)),
        })
        .chain(
            next.into_iter()
                .flat_map(|n| n.iter())
                .filter_map(move |(&id, p)| {
                    (!current.get(&id).is_some_and(|c| matches(c, p))).then_some(ParticlePair {
                        id,
                        current: None,
                        next: Some(p),
                    })
                }),
        )
}
impl Quad {
    /// Interpolate rotation separately from the quantized endpoint dimensions.
    /// Births/deaths fade without changing the surviving endpoint's geometry.
    pub(super) fn between(current: Option<Self>, next: Option<Self>, alpha: f32) -> Self {
        match (current, next) {
            (Some(mut a), Some(b)) => {
                a.center = a.center.lerp(b.center, alpha);
                a.rotation = a.rotation.slerp(b.rotation, alpha);
                a.extents = a.extents.lerp(b.extents, alpha);
                for (c, to) in a.color.iter_mut().zip(b.color) {
                    *c += (to - *c) * alpha;
                }
                a
            }
            (Some(mut a), None) => {
                a.color[3] *= 1. - alpha;
                a
            }
            (None, Some(mut b)) => {
                b.color[3] *= alpha;
                b
            }
            (None, None) => unreachable!("particle pair contains an endpoint"),
        }
    }
    pub(super) fn new(
        center: Vec3,
        rotation: Quat,
        size: [f32; 2],
        uv: [f32; 4],
        color: [f32; 4],
        anchor: VerticalAnchor,
    ) -> Self {
        let half_width = (size[0] / 2.).trunc();
        let [above, below] = match anchor {
            VerticalAnchor::Center => [(size[1] / 2.).trunc(); 2],
            VerticalAnchor::Bottom => [size[1], 0.],
            VerticalAnchor::Top => [0., size[1]],
        };
        Self {
            center,
            rotation,
            extents: Vec3::new(half_width, above, below),
            uv,
            color,
        }
    }
    pub(super) fn positions(&self) -> [[f32; 3]; 4] {
        let center = self.center;
        let right = self.rotation * Vec3::X * self.extents.x;
        let up = self.rotation * Vec3::Y * self.extents.y;
        let down = self.rotation * Vec3::Y * self.extents.z;
        [
            center - right + up,
            center + right + up,
            center + right - down,
            center - right - down,
        ]
        .map(|v| v.to_array())
    }
    fn visible(&self) -> bool {
        self.color[3] > 0.
            && self.extents.x.abs() * 2. > 1.
            && (self.extents.y + self.extents.z).abs() > 1.
    }
    pub(super) fn mesh<'a>(quads: impl IntoIterator<Item = &'a Self>) -> Mesh {
        let mut positions = Vec::new();
        let mut uv = Vec::new();
        let mut colors = Vec::new();
        let mut indices = Vec::new();
        for quad in quads {
            let base = positions.len() as u32;
            positions.extend(quad.positions());
            let [left, top, right, bottom] = quad.uv;
            uv.extend([[left, top], [right, top], [right, bottom], [left, bottom]]);
            colors.extend([quad.color; 4]);
            indices.extend([base, base + 2, base + 1, base, base + 3, base + 2]);
        }
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_indices(Indices::U32(indices))
    }
}

pub(super) fn effect_rotation(
    orientation: SpriteOrientation,
    angles: [f32; 3],
    order: RotationOrder,
    camera: Quat,
) -> Quat {
    let [x, y, z] = angles.map(f32::to_radians);
    let (order, [a, b, c]) = match order {
        RotationOrder::Zyx => (EulerRot::ZYX, [z, y, x]),
        RotationOrder::Zxy => (EulerRot::ZXY, [z, x, y]),
        RotationOrder::Xyz => (EulerRot::XYZ, [x, y, z]),
        RotationOrder::Xzy => (EulerRot::XZY, [x, z, y]),
        RotationOrder::Yxz => (EulerRot::YXZ, [y, x, z]),
        RotationOrder::Yzx => (EulerRot::YZX, [y, z, x]),
    };
    let rotation = Quat::from_euler(order, a, b, c);
    match orientation {
        SpriteOrientation::Camera => camera * rotation,
        SpriteOrientation::World => rotation,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render(
    mut prediction: Option<ResMut<crate::field_view::Prediction>>,
    mut commands: Commands,
    state: State,
    mut art: ResMut<Artwork>,
    images: Res<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    actors: Query<(&ActorPart, Option<&Rig>)>,
    names: Query<&Name>,
    helper: TransformHelper,
    mut applied: ResMut<Applied>,
) {
    if state.live.as_ref().is_some_and(|s| !s.ready_for_field) {
        return;
    }
    let world = &state.get().events.world;
    art.drawn.clear();
    art.drawn_tick = Some(world.tick);
    let Some(camera) = &world.field_camera else {
        return;
    };
    if art.textures.iter().any(|h| !images.contains(h)) {
        for &id in world.billboards.keys() {
            applied.loading(Request::Billboard(id));
        }
        for &id in world.emotes.keys() {
            applied.loading(Request::Emote(id));
        }
        if world.paralysis.is_some() {
            applied.loading(Request::Paralysis);
        }
        return;
    }
    let future_emotes = prediction.as_deref_mut().and_then(|p| {
        p.scratch(|n, alpha| {
            let next = &n.events.world;
            let sprites = world
                .emotes
                .iter()
                .filter_map(|(&id, e)| {
                    let target = next.emotes.get(&id)?;
                    if (target.actor, target.kind, target.start_tick)
                        != (e.actor, e.kind, e.start_tick)
                    {
                        return None;
                    }
                    Some((
                        id,
                        (
                            target.kind.next_sprites(
                                world.tick.saturating_sub(e.start_tick),
                                next.tick.saturating_sub(target.start_tick),
                                target.phase,
                            )?,
                            target.offset,
                        ),
                    ))
                })
                .collect::<BTreeMap<_, _>>();
            (sprites, alpha)
        })
    });
    let camera = prediction.as_ref().map_or_else(
        || super::field_view::camera_transform(camera),
        |p| p.camera_transform(camera),
    );
    let side = Vec3::new(camera.right().x, camera.right().y, 0.).normalize_or_zero();
    let forward = Vec3::Z.cross(side);
    let brightness = world.brightness();
    let future = prediction
        .as_ref()
        .and_then(|p| p.field().map(|f| (&f.events.world, p.alpha)));
    let mut quads = Vec::new();
    art.ambient.render(
        world,
        future.map(|(world, alpha)| (world, alpha, prediction.as_ref().unwrap().counts()[0])),
        camera.rotation,
        &mut quads,
    );
    let mut particles: Vec<_> =
        particle_pairs(&world.billboards, future.map(|(w, _)| &w.billboards)).collect();
    particles.sort_unstable_by_key(|p| {
        (
            p.current.or(p.next).unwrap().draw_order,
            p.current.is_none(),
            p.id,
        )
    });
    let mut previous_blend = Blend::Additive;
    for pair in particles {
        let effect = pair.current.or(pair.next).unwrap();
        let tick = if pair.current.is_some() {
            world.tick
        } else {
            future.unwrap().0.tick
        };
        if tick < effect.born {
            continue;
        }
        let Some(recipe) = art.spec.sprites.get(&effect.recipe) else {
            continue;
        };
        let mut mode = effect.blend.unwrap_or(if recipe.additive {
            Blend::Additive
        } else {
            Blend::Alpha
        });
        if mode == Blend::Previous {
            mode = previous_blend;
        }
        previous_blend = mode;
        let (materials, uv) = if let Some((resource, image)) = effect.texture {
            let Some(materials) = &art.overlay_materials[&resource][usize::from(image)] else {
                continue;
            };
            (materials, [0., 0., 1., 1.])
        } else {
            (
                &art.sprite_materials[&effect.recipe],
                recipe.uv_at(tick.saturating_sub(effect.born) + effect.texture_phase),
            )
        };
        let layer = materials[mode as usize][usize::from(effect.field_fog)];
        let endpoint = |p: &resonance_events::effect::BillboardEffect, tick, brightness| {
            let rgb = p.rgba.map(|v| f32::from(v) * 4. / 255. * brightness);
            Quad::new(
                Vec3::from_array(p.position),
                effect_rotation(p.orientation, p.rotation, p.rotation_order, camera.rotation),
                p.size,
                effect.uv.unwrap_or(uv),
                [rgb[0], rgb[1], rgb[2], p.alpha(tick).clamp(0., 255.) / 255.],
                p.anchor,
            )
        };
        let current = pair.current.map(|p| endpoint(p, world.tick, brightness));
        let next = pair.next.map(|p| {
            let (w, _) = future.unwrap();
            endpoint(p, w.tick, w.brightness())
        });
        let quad = Quad::between(current, next, future.map_or(0., |(_, a)| a));
        if quad.visible() && pair.current.is_some() {
            art.drawn.insert(Request::Billboard(pair.id));
        }
        quads.push((Layer::Effects, layer, quad));
        if pair.current.is_some() {
            applied.ack(Request::Billboard(pair.id));
        }
    }
    let roots: BTreeMap<_, _> = actors
        .iter()
        .filter(|(p, _)| p.part == 0)
        .map(|(p, rig)| (p.actor, (p, rig)))
        .collect();
    let brightness = future.map_or(brightness, |(w, a)| {
        brightness + (w.brightness() - brightness) * a
    });
    let emotes = world.emotes.iter().map(|(&id, emote)| {
        (
            Request::Emote(id),
            emote.actor,
            ("head", [0., 0., 128.]),
            resonance_events::emote::sprites(
                emote.kind,
                world.tick.saturating_sub(emote.start_tick),
                emote.phase,
            ),
            emote.offset,
            EMOTES,
        )
    });
    let paralysis = world.paralysis.map(|symbol| {
        (
            Request::Paralysis,
            symbol.actor,
            ("head", [0.; 3]),
            vec![resonance_events::emote::paralysis(symbol.frame)],
            [0.; 3],
            STATUS,
        )
    });
    for (request, actor_id, (anchor_name, fallback), sprites, offset, layer) in
        emotes.chain(paralysis)
    {
        if sprites.is_empty() {
            applied.ack(request);
            continue;
        }
        let Some((part, rig)) = roots.get(&actor_id) else {
            continue;
        };
        let Some(rig) = rig.filter(|_| part.prepared) else {
            applied.loading(request);
            continue;
        };
        let Some(actor) = world.field_model_actor(actor_id) else {
            continue;
        };
        let position = future
            .and_then(|(w, a)| {
                let next = w.field_model_actor(actor_id)?;
                crate::field_view::prediction::continuous_actor(actor, next).then(|| {
                    Vec3::from_array(actor.field_model_pose().position)
                        .lerp(Vec3::from_array(next.field_model_pose().position), a)
                        .to_array()
                })
            })
            .unwrap_or(actor.field_model_pose().position);
        let Some(anchor) = anchor_position(rig, anchor_name, fallback, position, &names, &helper)
        else {
            continue;
        };
        for (index, sprite) in sprites.iter().enumerate() {
            let future = future_emotes.as_ref().and_then(|(sprites, a)| {
                let Request::Emote(id) = request else {
                    return None;
                };
                let (sprites, offset) = sprites.get(&id)?;
                let next = sprites.get(index)?;
                Some((next, offset, *a))
            });
            let endpoint = |sprite: &resonance_content::effect::Sprite, offset: [f32; 3]| {
                let [x, y, z] = std::array::from_fn(|i| sprite.offset[i] + offset[i]);
                Quad::new(
                    (anchor + side * x + forward * y + Vec3::Z * z).trunc(),
                    camera.rotation * Quat::from_rotation_z(sprite.rotation.to_radians()),
                    sprite.size,
                    sprite.uv,
                    [
                        brightness,
                        brightness,
                        brightness,
                        f32::from(sprite.alpha) / 255.,
                    ],
                    sprite.vertical_anchor,
                )
            };
            let current = endpoint(sprite, offset);
            let quad = match future {
                Some((sprite, offset, alpha)) => {
                    Quad::between(Some(current), Some(endpoint(sprite, *offset)), alpha)
                }
                None => current,
            };
            if quad.visible() {
                art.drawn.insert(request.clone());
            }
            quads.push((Layer::EffectOverlay, layer, quad));
        }
        applied.ack(request);
    }
    let art = &mut *art;
    sync_draws(
        &mut commands,
        &mut meshes,
        &art.materials,
        &mut art.draws,
        &quads,
    );
}

fn sync_draws(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &[Handle<TitleSurface>],
    draws: &mut Vec<Vec<Draw>>,
    quads: &[(Layer, usize, Quad)],
) {
    // field_warm prepares every binding offscreen. Live draws only need meshes
    // for actual effects; rewriting placeholder meshes would upload all unused
    // material variants every frame, even in fields without any particles.
    draws.resize_with(materials.len(), Vec::new);
    // Only adjacent, compatible draws may merge; translucent overlap is ordered.
    let mut used = vec![0; materials.len()];
    for (order, run) in quads.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)).enumerate() {
        let (pass, layer, _) = run[0];
        let order = DrawOrder(pass, order, 0);
        let mesh = if let Some(draw) = draws[layer].get(used[layer]) {
            *meshes.get_mut(&draw.mesh).unwrap() = Quad::mesh(run.iter().map(|(_, _, quad)| quad));
            draw.mesh.clone()
        } else {
            meshes.add(Quad::mesh(run.iter().map(|(_, _, quad)| quad)))
        };
        if draws[layer].len() == used[layer] {
            let entity = commands
                .spawn((
                    Transform::default(),
                    NoFrustumCulling,
                    EffectDraw,
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(materials[layer].clone()),
                    Visibility::Inherited,
                    order,
                ))
                .id();
            draws[layer].push(Draw {
                entity,
                mesh: mesh.clone(),
                order,
                visible: true,
            });
        }
        let draw = &mut draws[layer][used[layer]];
        // The mesh asset changed in place; reinserting it marks the draw.
        draw.mesh = mesh.clone();
        commands.entity(draw.entity).insert(Mesh3d(mesh));
        if !draw.visible || draw.order != order {
            commands
                .entity(draw.entity)
                .insert((Visibility::Inherited, order));
            draw.visible = true;
            draw.order = order;
        }
        used[layer] += 1;
    }
    for (draws, used) in draws.iter_mut().zip(used) {
        for draw in draws.iter_mut().skip(used) {
            if draw.visible {
                commands.entity(draw.entity).insert(Visibility::Hidden);
                draw.visible = false;
            }
        }
    }
}

fn anchor_position(
    rig: &Rig,
    anchor: &str,
    fallback: [f32; 3],
    position: [f32; 3],
    names: &Query<&Name>,
    helper: &TransformHelper,
) -> Option<Vec3> {
    match rig.bone(anchor, names).ok()? {
        Some(bone) => helper
            .compute_global_transform(bone)
            .ok()
            .map(|t| t.translation()),
        None => Some(Vec3::from_array(position) + Vec3::from_array(fallback)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_effect_bindings_are_reused_without_retaining_field_overrides_or_draws() -> Result<()>
    {
        let root = tempfile::tempdir()?;
        std::fs::create_dir(root.path().join("effects"))?;
        std::fs::write(
            root.path().join("effects/default.ktx2"),
            resonance_asset_writer::ktx2::encode_levels(1, 1, &[&[255; 4]])?,
        )?;
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin {
                file_path: root.path().to_string_lossy().into_owned(),
                ..default()
            },
            bevy::image::ImagePlugin::default(),
        ));
        app.finish();
        app.cleanup();
        let server = app.world().resource::<AssetServer>().clone();
        let settings = resonance_content::field::settings::test_fixture();
        let mut meshes = Assets::<Mesh>::default();
        let mut surfaces = Assets::<TitleSurface>::default();
        let files = resonance_content::prepared::Files::default();
        let shared = Shared::new(&settings, &server, &mut meshes, &mut surfaces, &files)?;
        let counts = (meshes.len(), surfaces.len());
        let mut first = Artwork::build(
            settings.effects.clone(),
            None,
            &server,
            &mut meshes,
            &mut surfaces,
            &files,
            Some(&shared),
        )?;
        let second = Artwork::build(
            settings.effects.clone(),
            None,
            &server,
            &mut meshes,
            &mut surfaces,
            &files,
            Some(&shared),
        )?;
        assert_eq!(
            (meshes.len(), surfaces.len()),
            counts,
            "field reentry allocated default GPU bindings again"
        );
        assert_eq!(first.warm_mesh.id(), shared.0.warm_mesh.id());
        assert_eq!(first.materials, shared.0.materials);
        assert_eq!(second.materials, shared.0.materials);

        let mut overridden = settings.effects.clone();
        overridden.sprites.get_mut(&0).unwrap().texture = "effects/override.ktx2".into();
        let local = Artwork::build(
            overridden,
            None,
            &server,
            &mut meshes,
            &mut surfaces,
            &files,
            Some(&shared),
        )?;
        let key = ("effects/override.ktx2".into(), Blend::Alpha, false);
        assert!(local.bindings.contains_key(&key));
        assert!(
            !shared.0.bindings.contains_key(&key),
            "a local variant enlarged the startup inventory"
        );
        assert_eq!(shared.0.materials.len(), counts.1);
        first.draws.push(vec![Draw {
            entity: app.world_mut().spawn_empty().id(),
            mesh: meshes.add(Mesh::from(Rectangle::new(1., 1.))),
            order: DrawOrder(Layer::Effects, 0, 0),
            visible: true,
        }]);
        first.spec.palette[0] = [0; 4];
        assert!(second.draws.is_empty() && shared.0.draws.is_empty());
        assert_eq!(second.spec.palette[0], [255; 4]);
        assert_eq!(shared.0.spec.palette[0], [255; 4]);
        Ok(())
    }

    #[test]
    fn rotating_quads_keep_quantized_dimensions_and_anchor_offsets() {
        for anchor in [
            VerticalAnchor::Center,
            VerticalAnchor::Bottom,
            VerticalAnchor::Top,
        ] {
            for degrees in [6_f32, 90., 180.] {
                for alpha in [0., 0.25, 0.5, 0.75, 1.] {
                    let quad = |rotation| {
                        Quad::new(
                            Vec3::new(10., 20., 30.),
                            rotation,
                            [101., 51.],
                            [0., 0., 1., 1.],
                            [1.; 4],
                            anchor,
                        )
                    };
                    let a = quad(Quat::IDENTITY);
                    let mut b = quad(Quat::from_rotation_z(degrees.to_radians()));
                    b.uv = [0.5, 0., 1., 1.];
                    let expected_height = if matches!(anchor, VerticalAnchor::Center) {
                        50.
                    } else {
                        51.
                    };
                    let result = Quad::between(Some(a), Some(b), alpha);
                    assert_eq!(result.uv, [0., 0., 1., 1.]);
                    let vertices = result.positions().map(Vec3::from_array);
                    assert!((vertices[0].distance(vertices[1]) - 100.).abs() < 0.0001);
                    assert!((vertices[0].distance(vertices[3]) - expected_height).abs() < 0.0001);
                    let anchored = match anchor {
                        VerticalAnchor::Center => (vertices[0] + vertices[2]) * 0.5,
                        VerticalAnchor::Bottom => (vertices[2] + vertices[3]) * 0.5,
                        VerticalAnchor::Top => (vertices[0] + vertices[1]) * 0.5,
                    };
                    assert!(anchored.abs_diff_eq(result.center, 0.0001));
                }
            }
        }
    }

    #[test]
    fn inactive_effects_stop_uploading_and_reused_draws_preserve_order() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
            .init_asset::<Mesh>();
        let mut surfaces = Assets::<TitleSurface>::default();
        let materials: Vec<_> = (0..3)
            .map(|_| surfaces.add(TitleSurface::default()))
            .collect();
        let mut draws = Vec::new();
        let quad = |layer, x| {
            (
                Layer::Effects,
                layer,
                Quad::new(
                    Vec3::new(x, 0., 0.),
                    Quat::IDENTITY,
                    [16.; 2],
                    [0., 0., 1., 1.],
                    [1.; 4],
                    VerticalAnchor::Center,
                ),
            )
        };
        let mut update = |app: &mut App, quads: &[_]| {
            app.world_mut()
                .resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                    sync_draws(
                        &mut world.commands(),
                        &mut meshes,
                        &materials,
                        &mut draws,
                        quads,
                    );
                });
            app.world_mut().flush();
            app.update();
            app.world_mut()
                .resource_mut::<Messages<AssetEvent<Mesh>>>()
                .drain()
                .collect::<Vec<_>>()
        };
        assert!(update(&mut app, &[]).is_empty());
        assert!(app.world().resource::<Assets<Mesh>>().is_empty());
        update(&mut app, &[quad(1, 0.), quad(0, 10.), quad(1, 20.)]);
        let mut query = app
            .world_mut()
            .query::<(Entity, &Mesh3d, &MeshMaterial3d<TitleSurface>, &DrawOrder)>();
        let mut original: Vec<_> = query
            .iter(app.world())
            .map(|(e, mesh, material, order)| (order.1, e, mesh.0.clone(), material.0.clone()))
            .collect();
        original.sort_by_key(|(order, ..)| *order);
        assert_eq!(original.len(), 3);
        assert_eq!(
            original.iter().map(|(_, _, _, m)| m).collect::<Vec<_>>(),
            [&materials[1], &materials[0], &materials[1]]
        );
        for _ in 0..3 {
            assert!(
                update(&mut app, &[]).is_empty(),
                "inactive meshes must not be uploaded"
            );
            for (_, entity, mesh, _) in &original {
                assert_eq!(
                    app.world().get::<Visibility>(*entity),
                    Some(&Visibility::Hidden)
                );
                assert_eq!(
                    app.world()
                        .resource::<Assets<Mesh>>()
                        .get(mesh)
                        .unwrap()
                        .count_vertices(),
                    4
                );
            }
        }
        update(
            &mut app,
            &[quad(1, 30.), quad(1, 40.), quad(0, 50.), quad(1, 60.)],
        );
        assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 3);
        for (order, entity, mesh, _) in &original {
            assert_eq!(
                app.world().get::<Visibility>(*entity),
                Some(&Visibility::Inherited)
            );
            assert_eq!(app.world().get::<Mesh3d>(*entity).unwrap().0, *mesh);
            assert_eq!(app.world().get::<DrawOrder>(*entity).unwrap().1, *order);
            let mesh = app.world().resource::<Assets<Mesh>>().get(mesh).unwrap();
            assert_eq!(mesh.count_vertices(), if *order == 0 { 8 } else { 4 });
            let bevy::mesh::VertexAttributeValues::Float32x3(positions) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap()
            else {
                panic!("positions")
            };
            assert_eq!(positions[0][0], [22., 42., 52.][*order]);
        }
    }

    #[test]
    fn rotation_order_changes_the_bolt_axis_before_camera_orientation() {
        let axis = |order, orientation, camera| {
            effect_rotation(orientation, [90.; 3], order, camera) * Vec3::Y
        };
        assert!(
            axis(RotationOrder::Zyx, SpriteOrientation::World, Quat::IDENTITY)
                .abs_diff_eq(Vec3::Y, 0.0001)
        );
        assert!(
            axis(RotationOrder::Yxz, SpriteOrientation::World, Quat::IDENTITY)
                .abs_diff_eq(Vec3::Z, 0.0001)
        );
        let camera = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        assert!(
            axis(RotationOrder::Yxz, SpriteOrientation::Camera, camera)
                .abs_diff_eq(Vec3::NEG_Y, 0.0001)
        );
    }

    #[test]
    fn anchors_follow_the_presented_head_or_actor_origin_and_propagate_transform_errors() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        let root = world.spawn(Transform::from_xyz(900., 800., 700.)).id();
        let mut node = |name, position| {
            world
                .spawn((
                    Name::new(name),
                    Transform::from_translation(position),
                    ChildOf(root),
                ))
                .id()
        };
        let _geometry = node("head", Vec3::splat(999.));
        let prefix = node("Bone_atama_extra", Vec3::splat(1.));
        let wrong_case = node("bone_atama", Vec3::splat(2.));
        let head_a = node("head", Vec3::splat(3.));
        let head_b = node("head", Vec3::new(7., 8., 9.));
        let broken = world.spawn((Name::new("head"), ChildOf(root))).id();
        let unlabeled = world.spawn(Transform::IDENTITY).id();
        let mut sample = |nodes: &[Entity], offset| {
            let rig = Rig::new(nodes.iter().map(|&e| (e, Transform::IDENTITY)).collect());
            let mut actor = resonance_events::Actor::new(1, [10., 20., 30.]);
            actor.sample_field_model(false);
            actor.position = [40., 50., 60.];
            world
                .run_system_once(move |names: Query<&Name>, helper: TransformHelper| {
                    anchor_position(
                        &rig,
                        "head",
                        offset,
                        actor.field_model_pose().position,
                        &names,
                        &helper,
                    )
                })
                .unwrap()
        };
        assert_eq!(
            sample(&[prefix, head_b, head_a], [0., 0., 128.]),
            Some(Vec3::new(907., 808., 709.))
        );
        assert_eq!(
            sample(&[prefix, wrong_case], [0., 0., 128.]),
            Some(Vec3::new(10., 20., 158.))
        );
        assert_eq!(sample(&[], [0.; 3]), Some(Vec3::new(10., 20., 30.)));
        assert_eq!(sample(&[broken], [0., 0., 128.]), None);
        assert_eq!(sample(&[unlabeled], [0., 0., 128.]), None);
    }

    #[test]
    fn emote_vertical_anchors_preserve_odd_integer_heights() {
        for (anchor, expected) in [
            (VerticalAnchor::Center, [1., 1., -1., -1.]),
            (VerticalAnchor::Bottom, [3., 3., 0., 0.]),
            (VerticalAnchor::Top, [0., 0., -3., -3.]),
        ] {
            let quad = Quad::new(
                Vec3::ZERO,
                Quat::IDENTITY,
                [3.; 2],
                [0.; 4],
                [1.; 4],
                anchor,
            );
            assert_eq!(
                quad.positions().iter().map(|p| p[1]).collect::<Vec<_>>(),
                expected
            );
            assert_eq!(
                quad.positions().iter().map(|p| p[0]).collect::<Vec<_>>(),
                [-1., 1., 1., -1.]
            );
        }
    }
}
