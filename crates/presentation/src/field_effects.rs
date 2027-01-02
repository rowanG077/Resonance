//! Camera-facing sprites from cooked recipes and live event state.
use super::sparse_animation::affine::Helper as TransformHelper;
use super::{
    draw_order::{DrawOrder, Layer},
    field_animation::Rig,
    field_audit::{Applied, Request},
    field_view::{ActorPart, State},
    materials::TitleSurface,
};
use crate::model_asset::Loader;
use crate::{
    native::{GeometryStream, StreamMaterial},
    weapon_geometry::Vertices,
};
use anyhow::Result;
use bevy::prelude::*;
use resonance_content::{
    effect::{EmotePlacement, FieldEffects, RefractionRecipe, VerticalAnchor},
    field::{AmbientEmission, FieldAssets, HeatHaze},
};
use resonance_events::{
    GameWorld,
    effect::{BillboardEffect, Blend, RotationOrder, SpriteOrientation},
};
use std::{collections::BTreeMap, sync::Arc};

pub(super) mod sources;

const EMOTES: usize = 0;
const STATUS: usize = 1;

// Blend mode, then whether field fog is enabled.
type SpriteMaterials = [[usize; 2]; 3];
#[derive(Clone)]
struct Sprite {
    image: usize,
    layers: [[Option<usize>; 2]; 3],
}

/// Scene defaults stay shared. Language changes and field overrides fork only
/// the binding table, leaving the underlying textures and materials resident.
#[derive(Clone)]
pub(super) struct Sprites {
    textures: Vec<Handle<Image>>,
    materials: Vec<Handle<TitleSurface>>,
    bindings: BTreeMap<String, Sprite>,
}
impl Sprites {
    fn new(spec: &FieldEffects, loader: &Loader, surfaces: &mut Assets<TitleSurface>) -> Self {
        let textures = vec![
            loader.linear(&spec.emote_texture),
            // AssetServer shares the first sampler by path. Match the UI atlas.
            loader.sampled(
                &spec.status_texture,
                crate::field_ui::ui_sampler([true; 2], true),
            ),
        ];
        let materials = textures
            .iter()
            .map(|color| {
                surfaces.add(TitleSurface {
                    color: Some(color.clone()),
                    // World symbols share the UI atlas, with linear sampling.
                    sampling: Some(textures[EMOTES].clone()),
                    blend: Some(Blend::Alpha),
                    depth_test: false,
                    depth_write: false,
                    cull: resonance_content::CullFace::None,
                    ..default()
                })
            })
            .collect();
        Self {
            textures,
            materials,
            bindings: default(),
        }
    }

    fn register(
        bank: &mut Arc<Self>,
        loader: &Loader,
        surfaces: &mut Assets<TitleSurface>,
        path: &str,
        blend: Blend,
        field_fog: bool,
    ) -> usize {
        let (mode, fog) = (blend as usize, usize::from(field_fog));
        if let Some(index) = bank
            .bindings
            .get(path)
            .and_then(|sprite| sprite.layers[mode][fog])
        {
            return index;
        }
        let bank = Arc::make_mut(bank);
        let sprite = bank.bindings.entry(path.to_owned()).or_insert_with(|| {
            bank.textures.push(loader.linear(path));
            Sprite {
                image: bank.textures.len() - 1,
                layers: default(),
            }
        });
        let index = bank.materials.len();
        sprite.layers[mode][fog] = Some(index);
        let color = bank.textures[sprite.image].clone();
        bank.materials.push(surfaces.add(TitleSurface {
            field_fog,
            blend: Some(blend),
            clamp_color: true,
            depth_write: false,
            cull: resonance_content::CullFace::None,
            ..TitleSurface::textured(Some(color))
        }));
        index
    }

    fn variants(
        bank: &mut Arc<Self>,
        loader: &Loader,
        surfaces: &mut Assets<TitleSurface>,
        path: &str,
    ) -> SpriteMaterials {
        Blend::ALL.map(|mode| {
            std::array::from_fn(|fog| Self::register(bank, loader, surfaces, path, mode, fog != 0))
        })
    }
}
impl std::ops::Deref for Artwork {
    type Target = Sprites;
    fn deref(&self) -> &Sprites {
        &self.sprites
    }
}

fn sprite_blend(additive: bool) -> Blend {
    if additive {
        Blend::Additive
    } else {
        Blend::Alpha
    }
}

fn resolve_blend(previous: &mut Blend, additive: bool, mode: Option<Blend>) -> Blend {
    let mode = mode.unwrap_or_else(|| sprite_blend(additive));
    if mode != Blend::Previous {
        *previous = mode;
    }
    *previous
}

/// A billboard can point at the same image bank as a screen overlay. Select
/// its new variants without changing shared materials used by other effects.
pub(super) fn change_language(world: &mut World, changes: &[super::field_ui::OverlayChange]) {
    if !world.contains_resource::<Artwork>() || !changes.iter().any(|change| change.path.is_some())
    {
        return;
    }
    let server = world.resource::<AssetServer>().clone();
    world.resource_scope(|world, mut art: Mut<Artwork>| {
        let art = &mut *art;
        let mut surfaces = world.resource_mut::<Assets<TitleSurface>>();
        for change in changes {
            if let Some(path) = &change.path
                && let Some(bank) = art.overlay_materials.get_mut(&change.resource)
            {
                bank[change.index] = Some(Sprites::variants(
                    &mut art.sprites,
                    &Loader::new(&server, default()),
                    &mut surfaces,
                    path,
                ));
            }
        }
    });
}

/// Fixed default bindings have one owner; live draws and overrides remain scene-owned.
#[derive(Resource)]
pub(crate) struct Shared(pub(crate) Artwork);

impl Shared {
    pub(crate) fn new(
        settings: &resonance_content::field::settings::Settings,
        server: &AssetServer,
        surfaces: &mut Assets<TitleSurface>,
        files: &resonance_content::prepared::Files,
    ) -> Result<Self> {
        let mut spec = settings.effects.clone();
        merge_particles(&mut spec, &settings.particles)?;
        Ok(Self(Artwork::build(
            Arc::new(spec),
            None,
            &Loader::new(server, default()),
            surfaces,
            files,
            None,
        )?))
    }

    pub(crate) fn images(&self) -> impl Iterator<Item = &Handle<Image>> {
        self.0
            .textures
            .iter()
            .chain(&self.0.refraction_texture)
            .chain([&self.0.flashback_mask])
    }

    #[cfg(test)]
    pub(crate) fn bindings(&self) -> impl Iterator<Item = AssetId<TitleSurface>> + '_ {
        self.0.prepared_bindings()
    }
}

/// Bind the complete palette once, including map-specific and named sprites.
/// Gameplay, validation and the live renderer retain the same snapshot.
pub(crate) fn prepare(
    field: &FieldAssets,
    files: &resonance_content::prepared::Files,
) -> Result<Arc<FieldEffects>> {
    let settings =
        files.document_arc::<resonance_content::field::settings::Settings>(&field.effects)?;
    let mut spec = settings.effects.clone();
    merge_particles(&mut spec, &field.particles)?;
    spec.include_particles(files)?;
    Ok(Arc::new(spec))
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

#[derive(Resource)]
pub(super) struct Artwork {
    pub(crate) lights: crate::lighting::Lights,
    drawn: std::collections::BTreeSet<Request>,
    drawn_tick: Option<u32>,
    spec: Arc<FieldEffects>,
    sprites: Arc<Sprites>,
    stream: GeometryStream,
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
        let mut effects = world.effects.billboards.iter().collect::<Vec<_>>();
        effects.sort_unstable_by_key(|(_, effect)| effect.draw_order);
        let mut previous_blend = Blend::Additive;
        let billboards = effects
            .into_iter()
            .filter_map(|(id, effect)| {
                if world.tick < effect.born {
                    return None;
                }
                let recipe = self.spec.sprites.get(&effect.recipe)?;
                let blend = resolve_blend(&mut previous_blend, recipe.additive, effect.blend);
                self.drawn(&Request::Billboard(*id), world.tick).then(|| {
                    serde_json::json!({
                        "id": id, "recipe": effect.recipe,
                        "rgba": effect.rgba, "palette": effect.palette,
                        "position": effect.position, "size": effect.size,
                        "born": effect.born, "lifetime": effect.lifetime,
                        "alpha": effect.alpha(world.tick).clamp(0., 255.) / 255.,
                        "blend": blend, "blend_override": effect.blend,
                        "recipe_additive": recipe.additive, "texture": effect.texture
                    })
                })
            })
            .collect::<Vec<_>>();
        serde_json::json!({
            "brightness": world.brightness(),
            "emotes": world.emotes.iter().filter(|(id, _)| self.drawn(&Request::Emote(**id), world.tick))
                .map(|(instance, emote)| serde_json::json!({"instance":instance,"id":emote.id,"actor":emote.actor,"kind":emote.kind})).collect::<Vec<_>>(),
            "billboards": billboards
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
        package: &crate::new_game::FieldPackage,
        loader: &Loader,
        surfaces: &mut Assets<TitleSurface>,
        shared: Option<&Shared>,
    ) -> Result<Self> {
        Self::build(
            package.effects.clone(),
            Some(&package.assets),
            loader,
            surfaces,
            &package.menu().files,
            shared,
        )
    }

    fn build(
        spec: Arc<FieldEffects>,
        field: Option<&FieldAssets>,
        loader: &Loader,
        surfaces: &mut Assets<TitleSurface>,
        files: &resonance_content::prepared::Files,
        shared: Option<&Shared>,
    ) -> Result<Self> {
        let base = shared.map(|shared| &shared.0).filter(|base| {
            base.spec.emote_texture == spec.emote_texture
                && base.spec.status_texture == spec.status_texture
        });
        let mut sprites = base.map_or_else(
            || Arc::new(Sprites::new(&spec, loader, surfaces)),
            |b| b.sprites.clone(),
        );
        let mut variants = |path: &str| Sprites::variants(&mut sprites, loader, surfaces, path);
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
        let mut ambient_bindings = Vec::new();
        for recipe in field.into_iter().flat_map(|f| &f.environment.particles) {
            let sprite = &recipe.sprite;
            let material = Sprites::register(
                &mut sprites,
                loader,
                surfaces,
                &sprite.texture,
                sprite_blend(sprite.additive),
                true,
            );
            ambient_bindings.push((recipe.clone(), material));
        }
        for (recipe, material) in &mut ambient_bindings {
            if let AmbientEmission::Snow {
                fog_color,
                fog_range,
                ..
            } = recipe.emission
            {
                let materials = &mut Arc::make_mut(&mut sprites).materials;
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
        .map(|path| loader.linear(path));
        let heat_haze = field
            .and_then(|field| field.environment.heat_haze.as_ref())
            .map(|recipe| {
                let image = loader.linear(&recipe.sprite.texture);
                Arc::make_mut(&mut sprites).textures.push(image.clone());
                (recipe.clone(), image)
            });
        let flashback_mask = if let Some(base) =
            base.filter(|base| base.spec.flashback_mask == spec.flashback_mask)
        {
            base.flashback_mask.clone()
        } else {
            loader.linear(&spec.flashback_mask)
        };
        Ok(Self {
            lights: default(),
            drawn: Default::default(),
            drawn_tick: None,
            spec,
            sprites,
            stream: default(),
            sprite_materials,
            overlay_materials,
            flashback_mask,
            refraction_texture,
            heat_haze,
            ambient,
        })
    }
    pub fn despawn(&mut self, world: &mut World) {
        self.lights = default();
        self.ambient.reset();
        if let Some(root) = self.stream.root.take() {
            world.despawn(root);
        }
    }
    pub(crate) fn warm(
        &self,
        report: &mut crate::gpu_prepare::Report,
        surfaces: &Assets<TitleSurface>,
        shadow: Option<(Handle<Mesh>, Handle<TitleSurface>)>,
        samples: u32,
    ) {
        let surface = |material: &Handle<TitleSurface>| {
            surfaces
                .get(material)
                .expect("prepared field effect material")
        };
        for material in &self.materials {
            report.field(None, surface(material), samples);
        }
        if let Some((mesh, material)) = shadow {
            report.field(mesh.id(), surface(&material), samples);
        }
    }

    #[cfg(test)]
    pub(super) fn prepared_bindings(&self) -> impl Iterator<Item = AssetId<TitleSurface>> + '_ {
        self.materials.iter().map(Handle::id)
    }
}

pub(super) struct Quad {
    center: Vec3,
    rotation: Quat,
    extents: Vec3,
    uv: [f32; 4],
    color: [f32; 4],
}

/// Merge ordered emitter buffers without assigning new identities when a
/// particle dies. A missing endpoint fades in or out over one update.
pub(super) fn merge_pairs<'a, T>(
    from: &'a [T],
    to: &'a [T],
    compare: impl Fn(&T, &T) -> std::cmp::Ordering,
) -> impl Iterator<Item = (Option<&'a T>, Option<&'a T>)> {
    use std::cmp::Ordering::*;
    let (mut a, mut b) = (from.iter().peekable(), to.iter().peekable());
    std::iter::from_fn(move || match (a.peek(), b.peek()) {
        (Some(x), Some(y)) => Some(match compare(x, y) {
            Equal => (a.next(), b.next()),
            Less => (a.next(), None),
            Greater => (None, b.next()),
        }),
        (Some(_), None) => Some((a.next(), None)),
        (None, Some(_)) => Some((None, b.next())),
        _ => None,
    })
}

/// A particle is identified by its birth and artwork, not just its recycled ID.
/// Endpoints retain their own clocks and brightness for interpolation.
type Billboard<'a> = (&'a BillboardEffect, u32, f32);
pub(super) struct ParticlePair<'a> {
    id: i32,
    current: Option<Billboard<'a>>,
    next: Option<Billboard<'a>>,
    alpha: f32,
}
impl ParticlePair<'_> {
    fn active(&self) -> Billboard<'_> {
        self.current.or(self.next).unwrap()
    }
    pub(super) fn sample(
        &self,
        uv: [f32; 4],
        shade: impl Fn(&BillboardEffect, u32, f32) -> (Quat, [f32; 4]),
    ) -> Quad {
        let endpoint = |(particle, tick, brightness): Billboard| {
            let (rotation, color) = shade(particle, tick, brightness);
            Quad::new(
                Vec3::from_array(particle.position),
                rotation,
                particle.size,
                uv,
                color,
                particle.anchor,
            )
        };
        Quad::between(
            self.current.map(endpoint),
            self.next.map(endpoint),
            self.alpha,
        )
    }
}
pub(super) fn particle_pairs<'a>(
    live: &'a GameWorld,
    future: Option<(&'a GameWorld, f32)>,
) -> impl Iterator<Item = ParticlePair<'a>> {
    let identity = |p: &BillboardEffect| (p.born, p.recipe, p.texture, p.uv);
    let current = &live.effects.billboards;
    let alpha = future.map_or(0., |(_, a)| a);
    let brightness = live.brightness();
    let next_brightness = future.map_or(1., |(w, _)| w.brightness());
    let continuing = current.iter().map(move |(&id, p)| ParticlePair {
        id,
        current: Some((p, live.tick, brightness)),
        next: future.and_then(|(w, _)| {
            let next = w.effects.billboards.get(&id)?;
            (identity(next) == identity(p)).then_some((next, w.tick, next_brightness))
        }),
        alpha,
    });
    let births = future.into_iter().flat_map(move |(world, alpha)| {
        world.effects.billboards.iter().filter_map(move |(&id, p)| {
            current
                .get(&id)
                .is_none_or(|c| identity(c) != identity(p))
                .then_some(ParticlePair {
                    id,
                    current: None,
                    next: Some((p, world.tick, next_brightness)),
                    alpha,
                })
        })
    });
    continuing.chain(births)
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
    #[cfg(test)]
    fn white(center: Vec3, size: [f32; 2], anchor: VerticalAnchor) -> Self {
        Self::new(
            center,
            Quat::IDENTITY,
            size,
            [0., 0., 1., 1.],
            [1.; 4],
            anchor,
        )
    }
    fn place_emote(&mut self, frames: &[EmotePlacement]) {
        if let Some(frame) = frames.iter().find(|frame| frame.uv == self.uv) {
            let [left, top, right, bottom] = frame.rect;
            let height = self.extents.y + self.extents.z;
            self.center += self.rotation * Vec3::X * ((left + right - 1.) * self.extents.x);
            self.extents.x *= right - left;
            self.extents.y -= height * top;
            self.extents.z -= height * (1. - bottom);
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
    pub(super) fn write(&self, vertices: &mut Vertices) {
        vertices.billboard(self.positions(), self.uv, self.color);
    }
    fn visible(&self) -> bool {
        self.color[3] > 0.
            && self.extents.x.abs() * 2. > 1.
            && (self.extents.y + self.extents.z).abs() > 1.
    }
}

impl Vertices {
    /// Retain the native index order while writing directly to the triangle list.
    pub(super) fn billboard(
        &mut self,
        positions: [[f32; 3]; 4],
        [left, top, right, bottom]: [f32; 4],
        color: [f32; 4],
    ) {
        let uv = [[left, top], [right, top], [right, bottom], [left, bottom]];
        for index in [0, 2, 1, 0, 3, 2] {
            self.vertex(
                Vec3::from_array(positions[index]),
                Vec3::Z,
                uv[index],
                color,
            );
        }
    }

    pub(super) fn fan(
        &mut self,
        center: Vec3,
        color: [f32; 4],
        edge_alpha: f32,
        rim: impl Fn(u32) -> Vec3,
    ) {
        let mut edge = color;
        edge[3] = edge_alpha;
        let points: [_; 8] = std::array::from_fn(|i| rim(i as u32));
        for i in 0..8 {
            self.vertex(center, Vec3::Z, [0.; 2], color);
            self.vertex(points[i], Vec3::Z, [0.; 2], edge);
            self.vertex(points[(i + 1) % 8], Vec3::Z, [0.; 2], edge);
        }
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
    match orientation {
        SpriteOrientation::Camera => camera * Quat::from_euler(order, a, b, c),
        SpriteOrientation::World => Quat::from_euler(order, a, b, c),
        SpriteOrientation::WorldYUp => {
            // The source applies rotations in sequence to row vectors. Switching
            // to column vectors reverses their order. Reflecting Y/Z reverses
            // the rotation signs, cancelling the quaternion inversion.
            let q = Quat::from_euler(order, -a, -b, -c);
            Quat::from_xyzw(q.x, q.z, q.y, q.w)
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render(
    mut prediction: Option<ResMut<crate::field_view::Prediction>>,
    mut commands: Commands,
    state: State,
    mut art: ResMut<Artwork>,
    images: Res<Assets<Image>>,
    actors: Query<(
        Entity,
        &ActorPart,
        Option<&Rig>,
        &Visibility,
        &crate::model_asset::Batch,
    )>,
    views: Query<&Projection, With<crate::FieldCamera>>,
    options: Option<Res<crate::RunOptions>>,
    helper: TransformHelper,
    mut applied: ResMut<Applied>,
) {
    art.lights = default();
    if !state.ready_for_field {
        return;
    }
    let world = &state.events.world;
    art.drawn.clear();
    art.drawn_tick = Some(world.tick);
    if world.field_camera.is_none() {
        return;
    }
    if art.textures.iter().any(|h| !images.contains(h)) {
        for &id in world.effects.billboards.keys() {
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
    let camera = crate::field_view::prediction::view(world, prediction.as_deref());
    let side = Vec3::new(camera.right().x, camera.right().y, 0.).normalize_or_zero();
    let forward = Vec3::Z.cross(side);
    let brightness = world.brightness();
    let future = prediction
        .as_deref()
        .and_then(crate::field_view::Prediction::future);
    let brightness = future.map_or(brightness, |(w, a)| {
        brightness + (w.brightness() - brightness) * a
    });
    let mut lights = crate::lighting::enhanced(options.as_deref())
        .then(|| sources::Collector::new(camera, views.iter().next(), brightness));
    let mut roots = BTreeMap::new();
    for (root, part, rig, visibility, batch) in &actors {
        if part.part != 0 {
            continue;
        }
        roots.insert(part.actor, (part, rig));
        if let Some(lights) = &mut lights
            && part.pass == 0
            && part.prepared
            && !part.disabled
            && *visibility != Visibility::Hidden
        {
            lights.model(world, future, part, || {
                if !batch.visible.contains(&true) {
                    return None;
                }
                Some(helper.compute_global_transform(root).ok()?.translation())
            });
        }
    }
    let mut quads = Vec::new();
    art.ambient.render(
        world,
        future.map(|(world, alpha)| (world, alpha, prediction.as_ref().unwrap().counts()[0])),
        camera.rotation,
        &mut quads,
        lights.as_mut(),
    );
    let mut particles: Vec<_> = particle_pairs(world, future).collect();
    particles.sort_unstable_by_key(|p| (p.active().0.draw_order, p.current.is_none(), p.id));
    let mut previous_blend = Blend::Additive;
    for pair in particles {
        let (effect, tick, _) = pair.active();
        if tick < effect.born {
            continue;
        }
        let Some(recipe) = art.spec.sprites.get(&effect.recipe) else {
            continue;
        };
        let mode = resolve_blend(&mut previous_blend, recipe.additive, effect.blend);
        let (materials, uv) = if let Some((resource, image)) = effect.texture {
            let Some(Some(materials)) = art
                .overlay_materials
                .get(&resource)
                .and_then(|bank| bank.get(usize::from(image)))
            else {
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
        let quad = pair.sample(effect.uv.unwrap_or(uv), |p, tick, brightness| {
            let rotation =
                effect_rotation(p.orientation, p.rotation, p.rotation_order, camera.rotation);
            let mut color = p.rgba.map(|v| f32::from(v) * 4. / 255. * brightness);
            color[3] = p.alpha(tick).clamp(0., 255.) / 255.;
            (rotation, color)
        });
        if let Some(lights) = &mut lights
            && matches!(mode, Blend::Additive | Blend::AdditiveUnscaled)
            && effect.texture.is_none()
            && quad.visible()
        {
            lights.sprite(effect, tick, &quad);
        }
        if quad.visible() && pair.current.is_some() {
            art.drawn.insert(Request::Billboard(pair.id));
        }
        quads.push((Layer::Effects, layer, quad));
        if pair.current.is_some() {
            applied.ack(Request::Billboard(pair.id));
        }
    }
    if let Some(lights) = lights {
        art.lights = lights.result;
    }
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
        let anchor = if let Some(anchor) = locator_anchor_position(actor, position, fallback) {
            anchor
        } else {
            let Some((part, rig)) = roots.get(&actor_id) else {
                continue;
            };
            let Some(rig) = rig.filter(|_| part.prepared) else {
                applied.loading(request);
                continue;
            };
            let Some(anchor) =
                anchor_position(rig.joints(), anchor_name, fallback, position, &helper)
            else {
                continue;
            };
            anchor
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
                let mut quad = Quad::new(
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
                );
                if layer == EMOTES {
                    quad.place_emote(&art.spec.emote_placements);
                }
                quad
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
        &art.sprites.materials,
        &mut art.stream,
        &quads,
    );
}

fn sync_draws(
    commands: &mut Commands,
    materials: &[Handle<TitleSurface>],
    stream: &mut GeometryStream,
    quads: &[(Layer, usize, Quad)],
) {
    let mut stream = stream.record();
    // Only adjacent, compatible quads may merge.
    for (index, run) in quads.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)).enumerate() {
        let (pass, layer, _) = run[0];
        let vertices = stream.vertices();
        for (_, _, quad) in run {
            quad.write(vertices);
        }
        stream.draw(
            DrawOrder(pass, index, 0),
            StreamMaterial::Title(materials[layer].clone()),
        );
    }
    stream.submit(commands, GlobalTransform::IDENTITY, EffectDraw);
}

fn locator_anchor_position(
    actor: &resonance_events::Actor,
    position: [f32; 3],
    fallback: [f32; 3],
) -> Option<Vec3> {
    // A native locator has no model handle after the script resolves it.
    (actor.interaction_anchor && actor.model_resource().is_none())
        .then(|| Vec3::from_array(position) + Vec3::from_array(fallback))
}

fn anchor_position(
    joints: impl Iterator<Item = crate::sparse_animation::affine::Joint>,
    anchor: &str,
    fallback: [f32; 3],
    position: [f32; 3],
    helper: &TransformHelper,
) -> Option<Vec3> {
    for joint in joints {
        if helper.name(joint)? == anchor {
            return helper
                .compute_global_transform(joint)
                .ok()
                .map(|pose| pose.translation());
        }
    }
    Some(Vec3::from_array(position) + Vec3::from_array(fallback))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestApp;

    #[test]
    fn default_effect_bindings_are_reused_without_retaining_field_overrides_or_draws() -> Result<()>
    {
        let root = crate::test_support::Overlay::empty()?;
        root.write(
            "effects/default.ktx2",
            resonance_formats::ktx2::encode_levels(1, 1, &[&[255; 4]])?,
        )?;
        let mut app = crate::test_support::image_app(&root.path());
        app.finish();
        app.cleanup();
        let server = app.read_resource::<AssetServer>().clone();
        let settings = resonance_content::field::settings::test_fixture();
        let mut surfaces = Assets::<TitleSurface>::default();
        let files = resonance_content::prepared::Files::default();
        let shared = Shared::new(&settings, &server, &mut surfaces, &files)?;
        let count = surfaces.len();
        let build = |spec, surfaces: &mut _| {
            Artwork::build(
                Arc::new(spec),
                None,
                &Loader::new(&server, default()),
                surfaces,
                &files,
                Some(&shared),
            )
        };
        let mut first = build(settings.effects.clone(), &mut surfaces)?;
        let second = build(settings.effects.clone(), &mut surfaces)?;
        resonance_content::observe! {"field reentry";
            surfaces.len() => count, "allocated default GPU bindings again";
            first.materials => shared.0.materials;
            second.materials => shared.0.materials;
        }
        let mut overridden = settings.effects.clone();
        overridden.sprites.get_mut(&0).unwrap().texture = "effects/override.ktx2".into();
        let local = build(overridden, &mut surfaces)?;
        let binding = |bank: &Sprites| {
            bank.bindings
                .get("effects/override.ktx2")
                .and_then(|s| s.layers[Blend::Alpha as usize][0])
        };
        resonance_content::observe! {"local sprite override";
            binding(&local).is_some();
            binding(&shared.0).is_none(),"a local variant enlarged the startup inventory";
            shared.0.materials.len() => count;
        }
        first.stream.root = Some(app.spawn_node(()));
        Arc::make_mut(&mut first.spec).palette[0] = [0; 4];
        for untouched in [&second, &shared.0] {
            assert!(untouched.stream.root.is_none());
            assert_eq!(untouched.spec.palette[0], [255; 4]);
        }
        Ok(())
    }

    #[test]
    fn rotating_quads_keep_quantized_dimensions_and_anchor_offsets() {
        for (anchor, expected_height, [left, right]) in [
            (VerticalAnchor::Center, 50., [0, 2]),
            (VerticalAnchor::Bottom, 51., [2, 3]),
            (VerticalAnchor::Top, 51., [0, 1]),
        ] {
            for degrees in [6_f32, 90., 180.] {
                for alpha in [0., 0.25, 0.5, 0.75, 1.] {
                    let a = Quad::white(Vec3::new(10., 20., 30.), [101., 51.], anchor);
                    let b = Quad {
                        rotation: Quat::from_rotation_z(degrees.to_radians()),
                        uv: [0.5, 0., 1., 1.],
                        ..a
                    };
                    let result = Quad::between(Some(a), Some(b), alpha);
                    assert_eq!(result.uv, [0., 0., 1., 1.]);
                    let vertices = result.positions().map(Vec3::from_array);
                    assert!((vertices[0].distance(vertices[1]) - 100.).abs() < 0.0001);
                    assert!((vertices[0].distance(vertices[3]) - expected_height).abs() < 0.0001);
                    let anchored = (vertices[left] + vertices[right]) * 0.5;
                    assert!(anchored.abs_diff_eq(result.center, 0.0001));
                }
            }
        }
    }

    #[test]
    fn only_locators_without_models_use_the_fallback_offset() {
        // In field 522, Sheena's explanation places a question emote on
        // invisible actor 101, a locator with no head bone.
        let mut actor = resonance_events::Actor::empty([-464., 933., -87.]);
        actor.visible = false;
        actor.interaction_anchor = true;
        let anchor = |actor: &resonance_events::Actor| {
            locator_anchor_position(actor, actor.position, [0., 0., 128.])
        };
        assert_eq!(anchor(&actor), Some(Vec3::new(-464., 933., 41.)));
        actor.resource = Some(0);
        assert_eq!(anchor(&actor), None);
        actor.resource = None;
        actor.interaction_anchor = false;
        assert_eq!(anchor(&actor), None);
    }

    #[test]
    fn inactive_effects_stop_uploading_and_reused_draws_preserve_order() {
        use crate::native::Stream;
        let mut world = World::new();
        let mut surfaces = Assets::<TitleSurface>::default();
        let materials: Vec<_> = (0..3)
            .map(|_| surfaces.add(TitleSurface::default()))
            .collect();
        let mut stream = GeometryStream::default();
        let quad = |layer, x| {
            (
                Layer::Effects,
                layer,
                Quad::white(Vec3::X * x, [16.; 2], VerticalAnchor::Center),
            )
        };
        let mut update = |world: &mut World, quads: &[_]| {
            sync_draws(&mut world.commands(), &materials, &mut stream, quads);
            world.flush();
            stream.root
        };
        assert_eq!(update(&mut world, &[]), None);
        let root = update(&mut world, &[quad(1, 0.), quad(0, 10.), quad(1, 20.)]).unwrap();
        let geometry = |world: &World| {
            let mut frame = crate::materials::GeometryFrame::default();
            let draws = world.component::<Stream>(root).draws();
            assert_eq!(draws.len(), 3);
            for (index, draw) in draws.iter().enumerate() {
                let StreamMaterial::Title(surface) = &draw.source else {
                    panic!("billboard material")
                };
                assert_eq!(surface, &materials[[1, 0, 1][index]]);
                assert_eq!(draw.order.1, index);
                draw.append_to(&mut frame);
            }
            frame.finish();
            frame
        };
        let original = geometry(&world);
        for _ in 0..3 {
            assert_eq!(update(&mut world, &[]), Some(root));
            assert_eq!(*world.component::<Visibility>(root), Visibility::Hidden);
            assert_eq!(
                geometry(&world).sources,
                original.sources,
                "inactive draws must not re-upload"
            );
        }
        let resumed = update(
            &mut world,
            &[quad(1, 30.), quad(1, 40.), quad(0, 50.), quad(1, 60.)],
        );
        assert_eq!(resumed, Some(root));
        assert_eq!(*world.component::<Visibility>(root), Visibility::Inherited);
        let packed = geometry(&world);
        for (index, (_, range)) in packed.sources.iter().enumerate() {
            assert_eq!(range.len(), if index == 0 { 12 } else { 6 });
            assert_eq!(
                packed.vertices[range.start as usize].position[0],
                [22., 42., 52.][index]
            );
        }
    }

    #[test]
    fn rotation_order_changes_the_bolt_axis_before_camera_orientation() {
        use RotationOrder::{Yxz, Zyx};
        use SpriteOrientation::{Camera, World};
        let camera = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        for (order, orientation, view, expected) in [
            (Zyx, World, Quat::IDENTITY, Vec3::Y),
            (Yxz, World, Quat::IDENTITY, Vec3::Z),
            (Yxz, Camera, camera, Vec3::NEG_Y),
        ] {
            let axis = effect_rotation(orientation, [90.; 3], order, view) * Vec3::Y;
            assert!(
                axis.abs_diff_eq(expected, 0.0001),
                "{order:?} {orientation:?}"
            );
        }
        // Welgaia spins a vortex on the floor with RotationY and SpinY.
        let floor = effect_rotation(
            SpriteOrientation::WorldYUp,
            [0., 90., 0.],
            RotationOrder::Zyx,
            camera,
        );
        assert!((floor * Vec3::X).abs_diff_eq(Vec3::NEG_Y, 0.0001));
    }

    #[test]
    fn anchors_follow_the_presented_head_or_actor_origin_and_propagate_transform_errors() {
        let mut world = World::new();
        let root = world.spawn_node(Transform::from_xyz(900., 800., 700.));
        use crate::sparse_animation::affine::{Joint, PoseFixture};
        let mut data = crate::model_asset::Data::fixture([0; 6]);
        for (node, (name, position)) in data.nodes.iter_mut().zip([
            ("head", Vec3::splat(999.)),
            ("Bone_atama_extra", Vec3::splat(1.)),
            ("bone_atama", Vec3::splat(2.)),
            ("head", Vec3::splat(3.)),
            ("head", Vec3::new(7., 8., 9.)),
        ]) {
            node.name = Some(Name::new(name));
            node.transform = Transform::from_translation(position);
        }
        world.mount(root, data);
        let [prefix, wrong_case, head_a, head_b, unlabeled] =
            [1, 2, 3, 4, 5].map(|i| Joint::new(root, i));
        let broken = Joint::new(Entity::PLACEHOLDER, 0);
        let mut sample = |nodes: &[Joint], offset| {
            let joints = nodes.to_vec();
            let mut actor = resonance_events::Actor::new(1, [10., 20., 30.]);
            actor.sample_field_model(false);
            actor.position = [40., 50., 60.];
            world.run_once(move |helper: TransformHelper| {
                anchor_position(
                    joints.iter().copied(),
                    "head",
                    offset,
                    actor.field_model_pose().position,
                    &helper,
                )
            })
        };
        let offset = [0., 0., 128.];
        resonance_content::observe! {"head anchor";
            sample(&[prefix,head_b,head_a],offset) => Some(Vec3::new(907.,808.,709.));
            sample(&[prefix,wrong_case],offset) => Some(Vec3::new(10.,20.,158.));
            sample(&[],[0.;3]) => Some(Vec3::new(10.,20.,30.));
            sample(&[broken],offset) => None;
            sample(&[unlabeled],offset) => None;
        }
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_LIBRARY pointing to a cooked GameCube or Steam library"]
    fn emote_rays_draw_the_reference_silhouette_from_the_cooked_atlas() -> Result<()> {
        use resonance_content::field::settings::{PATH, Settings};
        use resonance_events::emote::{Kind, sprites};
        let root = std::path::PathBuf::from(
            std::env::var_os("RESONANCE_TEST_LIBRARY")
                .ok_or_else(|| anyhow::anyhow!("set RESONANCE_TEST_LIBRARY"))?,
        );
        let library = resonance_content::library::Library::open(&root, &[])?;
        let mut files = library.snapshot();
        let settings: Settings = files.json(PATH, resonance_content::preparation::JSON_LIMIT)?;
        let bytes = files.read(
            &settings.effects.emote_texture,
            resonance_content::preparation::ASSET_LIMIT,
        )?;
        let atlas = &resonance_formats::texture::ktx2(&bytes)?[0];
        for (kind, tick) in [
            (Kind::Surprise, 3),
            (Kind::ColorBurst, 1),
            (Kind::ColorBurst, 9),
        ] {
            for sprite in sprites(kind, tick, 0) {
                let mut quad = Quad::white(Vec3::ZERO, sprite.size, sprite.vertical_anchor);
                quad.uv = sprite.uv;
                if !quad.visible() {
                    continue;
                }
                let original = quad.positions();
                quad.place_emote(&settings.effects.emote_placements);
                let placed = quad.positions();
                let [u, v, s, t] = sprite.uv;
                let columns = (u * atlas.width as f32) as u32..(s * atlas.width as f32) as u32;
                let rows = (v * atlas.height as f32) as u32..(t * atlas.height as f32) as u32;
                let mut min = [columns.end, rows.end];
                let mut max = [columns.start, rows.start];
                for y in rows.clone() {
                    for x in columns.clone() {
                        if atlas.rgba[((y * atlas.width + x) * 4 + 3) as usize] >= 128 {
                            min = [min[0].min(x), min[1].min(y)];
                            max = [max[0].max(x + 1), max[1].max(y + 1)];
                        }
                    }
                }
                for (axis, range, expected) in [(0, columns, [11., 21.]), (1, rows, [9., 25.])] {
                    for (edge, expected) in [min[axis], max[axis]].into_iter().zip(expected) {
                        let t = (edge - range.start) as f32 / range.len() as f32;
                        let position = placed[0][axis] + t * (placed[2][axis] - placed[0][axis]);
                        let drawn = (position - original[0][axis])
                            / (original[2][axis] - original[0][axis]);
                        assert!(
                            (drawn * 32. - expected).abs() <= 1.,
                            "{kind:?} at {tick}, UV {u},{v}, edge {drawn}"
                        );
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn emote_vertical_anchors_preserve_odd_integer_heights() {
        for (anchor, expected) in [
            (VerticalAnchor::Center, [1., 1., -1., -1.]),
            (VerticalAnchor::Bottom, [3., 3., 0., 0.]),
            (VerticalAnchor::Top, [0., 0., -3., -3.]),
        ] {
            let mut quad = Quad::white(Vec3::ZERO, [3.; 2], anchor);
            quad.uv = [0.; 4];
            let positions = quad.positions();
            resonance_content::observe! {format_args!("odd anchor {anchor:?}");
                positions.map(|p| p[1]) => expected;
                positions.map(|p| p[0]) => [-1.,1.,1.,-1.];
            }
        }
    }
}
