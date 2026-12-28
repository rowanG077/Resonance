//! Weapon ribbons own their short pose history; drawing never advances it.
use super::*;
use crate::native::MeshMaterial3d;
use crate::weapon_geometry::Vertices;
use resonance_battle::WeaponSlot;
use resonance_battle::{ActorId, Cue, ResourceId, WeaponFrame};
use resonance_content::{
    battle_effect::EffectImage,
    battle_model::TrailMaterial,
    texture::{Filter, Sampler},
};
use resonance_events::effect::Blend;
use std::collections::VecDeque;

// Hardware wrapping and filtering must cross the page's own edges.
// Clamped trails can share the sprite sheet.
fn wrapped_page(
    files: &resonance_content::prepared::Files,
    image: &mut EffectImage,
    sampler: &Sampler,
) -> Result<Option<Image>> {
    if sampler.wrap == [resonance_content::TextureWrap::Clamp; 2] {
        return Ok(None);
    }
    let Some(region) = image.region.take() else {
        return Ok(None);
    };
    let sheet = files.read(&image.path)?;
    let page = resonance_asset_writer::texture::extract_page(&sheet, region)?;
    crate::texture::decode(
        &image.path,
        &ImageLoaderSettings::default(),
        bevy::image::CompressedImageFormats::NONE,
        page,
    )
    .map(Some)
}

struct Ribbon {
    bones: Vec<u16>,
    material: TrailMaterial,
    textures: Vec<Option<(Handle<Image>, EffectImage, Sampler)>>,
    draws: Vec<Draw>,
}
struct Draw {
    entity: Entity,
    geometry: crate::materials::GeometryData,
}
pub(super) struct Trails {
    diagnostics: Diagnostics,
    ribbons: BTreeMap<ResourceId, Ribbon>,
    history: BTreeMap<(ActorId, WeaponSlot), Trail>,
    ropes: Vec<Draw>,
    ready: bool,
}
impl Trails {
    pub fn load(
        assets: Vec<RenderTrail>,
        files: &resonance_content::prepared::Files,
        server: &AssetServer,
        common: Option<&resonance_game::battle::encounter::Common>,
        diagnostics: Diagnostics,
    ) -> Result<Self> {
        let mut ribbons = BTreeMap::new();
        for asset in assets {
            let resource = asset.resource;
            let result = (|| -> Result<()> {
                ensure!(
                    (2..=3).contains(&asset.bones.len()),
                    "invalid weapon trail endpoints"
                );
                ensure!(
                    !asset.textures.is_empty()
                        && asset
                            .textures
                            .iter()
                            .all(|texture| asset.material.texture.is_some() == texture.is_some()),
                    "battle ribbon texture is missing"
                );
                let textures = asset
                    .textures
                    .into_iter()
                    .map(|texture| {
                        texture
                            .map(|(mut image, sampler)| -> Result<_> {
                                image.validate()?;
                                sampler.validate()?;
                                let handle = match wrapped_page(files, &mut image, &sampler)? {
                                    Some(page) => server.add(page),
                                    None => effects::load_sprite(server, common, &image, None),
                                };
                                Ok((handle, image, sampler))
                            })
                            .transpose()
                    })
                    .collect::<Result<Vec<_>>>()?;
                ensure!(
                    ribbons
                        .insert(
                            asset.resource,
                            Ribbon {
                                bones: asset.bones,
                                material: asset.material,
                                textures,
                                draws: Vec::new(),
                            }
                        )
                        .is_none(),
                    "duplicate battle ribbon resource"
                );
                Ok(())
            })();
            if let Err(error) = result {
                diagnostics.report(&format!("battle ribbon {resource}"), error)?;
            }
        }
        Ok(Self {
            diagnostics,
            ribbons,
            history: BTreeMap::new(),
            ropes: Vec::new(),
            ready: false,
        })
    }
    pub fn images(&self) -> impl Iterator<Item = &Handle<Image>> {
        self.ribbons
            .values()
            .flat_map(|r| &r.textures)
            .filter_map(|texture| texture.as_ref().map(|(h, _, _)| h))
    }
    pub fn images_mut(&mut self) -> impl Iterator<Item = &mut Handle<Image>> {
        self.ribbons
            .values_mut()
            .flat_map(|r| &mut r.textures)
            .filter_map(|texture| texture.as_mut().map(|(h, _, _)| h))
    }
    pub fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.ribbons
            .values()
            .flat_map(|r| &r.draws)
            .chain(&self.ropes)
            .map(|d| d.entity)
    }
    pub fn prepare(
        &mut self,
        commands: &mut Commands,
        assets: &mut AssetsForView,
        sampled: &mut crate::scene::SampledImages,
        report: &mut gpu::Report,
    ) -> Result<()> {
        if self.ready {
            return Ok(());
        }
        for ribbon in self.ribbons.values_mut() {
            for texture in &ribbon.textures {
                let color = texture.as_ref().map(|(image, _, sampler)| {
                    let binding = resonance_content::TextureBinding {
                        texture: 0,
                        wrap_u: sampler.wrap[0],
                        wrap_v: sampler.wrap[1],
                        nearest_min: matches!(
                            sampler.min_filter,
                            Filter::Nearest
                                | Filter::NearestMipmapNearest
                                | Filter::NearestMipmapLinear
                        ),
                        nearest_mag: matches!(sampler.mag_filter, Filter::Nearest),
                        mipmapped: false,
                        scale: resonance_content::TextureBinding::unscaled(),
                    };
                    crate::scene::sampled_image(
                        Some((image.clone(), binding)),
                        &mut assets.images,
                        sampled,
                    )
                    .unwrap()
                });
                let surface = assets.surfaces.add(TitleSurface {
                    uv_regions: [texture.as_ref().and_then(|(_, page, _)| page.region), None],
                    blend: Some(if ribbon.material.additive {
                        Blend::Additive
                    } else {
                        Blend::Alpha
                    }),
                    depth_write: false,
                    depth_equal: true,
                    cull: resonance_content::CullFace::None,
                    ..TitleSurface::textured(color)
                });
                ribbon.draws.push(Draw::prepare(
                    commands,
                    &assets.geometry_mesh.0,
                    surface,
                    &assets.surfaces,
                    report,
                ));
            }
        }
        let surface = assets.surfaces.add(TitleSurface {
            blend: Some(Blend::Alpha),
            // Enable ordinary weapon depth writes before drawing the ribbon.
            depth_write: true,
            depth_equal: true,
            cull: resonance_content::CullFace::None,
            ..default()
        });
        // Eight native actors, each with at most two ordinary weapon slots.
        for _ in 0..16 {
            self.ropes.push(Draw::prepare(
                commands,
                &assets.geometry_mesh.0,
                surface.clone(),
                &assets.surfaces,
                report,
            ));
        }
        self.ready = true;
        Ok(())
    }

    pub fn apply(
        &self,
        frame: &BattleFrame,
        sample: &super::interpolation::Input,
        commands: &mut Commands,
        order: &ActorOrder,
        models: &BTreeMap<ResourceId, super::Model>,
    ) -> Result<()> {
        for entity in self.entities() {
            commands.entity(entity).insert(Visibility::Hidden);
        }
        for (&(actor, slot), trail) in &self.history {
            if trail.samples.is_empty() || !super::actor_visible(frame, actor) {
                continue;
            }
            let result = (|| -> Result<()> {
                let ribbon = &self.ribbons[&trail.resource];
                let variant = if ribbon.material.texture.is_some() {
                    trail.variant
                } else {
                    0
                };
                let size = ribbon
                    .textures
                    .get(variant)
                    .context("weapon trail material was not prepared")?
                    .as_ref()
                    .map_or([1, 1], |(_, image, _)| image.size);
                let style = models
                    .get(&trail.resource)
                    .context("missing trail weapon model")?
                    .weapon_style;
                let weapon = frame
                    .weapons
                    .iter()
                    .find(|weapon| weapon.owner == actor && weapon.slot == Some(slot));
                let step = weapon.and_then(|w| trail.predicted_step(ribbon, sample, w));
                let vertices = trail.vertices(ribbon, size, step.as_ref(), sample.alpha, weapon)?;
                if vertices.is_empty() {
                    return Ok(());
                }
                ribbon
                    .draws
                    .get(variant)
                    .context("weapon trail was not prepared")?
                    .apply(
                        vertices,
                        DrawOrder(
                            weapon_layer(order.get(actor)?, Some(slot), style, true),
                            0,
                            0,
                        ),
                        commands,
                    );
                Ok(())
            })();
            if let Err(error) = result {
                self.diagnostics
                    .report("battle weapon trail drawing", error)?;
            }
        }
        let camera = frame.camera.context("battle rope has no camera")?;
        let fov = frame
            .camera_fov_degrees
            .unwrap_or(resonance_battle::VERTICAL_FOV_DEGREES)
            .to_radians();
        let eye = Vec3::from_array(camera.eye);
        let rotation = Transform::from_translation(eye)
            .looking_at(Vec3::from_array(camera.focus), Vec3::Y)
            .rotation;
        let mut rope_slot = 0;
        for weapon in &frame.weapons {
            if !weapon.visible
                || !super::actor_visible(frame, weapon.owner)
                || weapon.links.is_empty()
            {
                continue;
            }
            let result = (|| -> Result<()> {
                let draw = self
                    .ropes
                    .get(rope_slot)
                    .context("battle rope exceeds prepared weapon slots")?;
                rope_slot += 1;
                let actor = frame
                    .actors
                    .get(weapon.owner.index())
                    .context("invalid battle rope owner")?;
                let distance = eye.distance(Vec3::from_array(actor.position));
                let width = crate::weapon_geometry::string_width(distance);
                let world = Mat4::from_cols_array_2d(&weapon.world);
                let mut data = Vertices::default();
                for &[a, b] in &weapon.links {
                    let endpoint = |bone| -> Result<Vec3> {
                        let bone = weapon
                            .bones
                            .get(usize::from(bone))
                            .context("invalid battle rope bone")?;
                        Ok((world * Mat4::from_cols_array_2d(bone)).transform_point3(Vec3::ZERO))
                    };
                    data.line(endpoint(a)?, endpoint(b)?, eye, rotation, width, fov);
                }
                if data.is_empty() {
                    return Ok(());
                }
                draw.apply(
                    data,
                    DrawOrder(
                        weapon_layer(
                            order.get(weapon.owner)?,
                            weapon.slot,
                            models
                                .get(&weapon.resource)
                                .context("missing battle rope model")?
                                .weapon_style,
                            true,
                        ),
                        0,
                        0,
                    ),
                    commands,
                );
                Ok(())
            })();
            if let Err(error) = result {
                self.diagnostics
                    .report(&format!("battle rope draw {}", weapon.resource), error)?;
            }
        }
        Ok(())
    }
    pub fn despawn(self, commands: &mut Commands) {
        for entity in self.entities() {
            commands.entity(entity).despawn();
        }
    }
}
impl Draw {
    fn prepare(
        commands: &mut Commands,
        mesh: &Handle<Mesh>,
        material: Handle<TitleSurface>,
        surfaces: &Assets<TitleSurface>,
        report: &mut gpu::Report,
    ) -> Self {
        let geometry = crate::materials::GeometryData::default();
        report.prepare(
            gpu::View::Battle,
            mesh.id(),
            surfaces.get(&material).expect("prepared trail material"),
            true,
            None,
        );
        let entity = commands
            .spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material),
                geometry.clone(),
                Transform::default(),
                Visibility::Hidden,
                NoFrustumCulling,
                RenderLayers::layer(LAYER),
                DrawOrder(Layer::Effects, 0, 0),
            ))
            .id();
        Self { entity, geometry }
    }
    fn apply(&self, vertices: Vertices, order: DrawOrder, commands: &mut Commands) {
        self.geometry.replace(vertices.packed());
        commands
            .entity(self.entity)
            .insert((Visibility::Inherited, order));
    }
}
const HISTORY_SAMPLES: usize = 8;
// Sub-tenth-unit endpoint drift is a held pose, not a new motion sample.
const STILL_DISTANCE: f32 = 0.1;
// Vertex opacity uses byte units, including the brightest point on the moving blade.
const HEAD_ALPHA: f32 = 240.;
const FADE_PER_UPDATE: f32 = 16.;

#[derive(Default)]
struct Trail {
    resource: ResourceId,
    remaining: u16,
    variant: usize,
    fade: u8,
    // Keep the last pose for movement detection when no visible history remains.
    drained_head: Option<Vec<Vec3>>,
    samples: VecDeque<Vec<Vec3>>,
}

struct RibbonStep {
    head: Option<Vec<Vec3>>,
    count: usize,
    fade: u8,
}

// Hourglass holds the action timer, while weapon poses still shed stationary samples.
// A local hit stop holds the sampled path as well.
fn samples_weapon(frame: &BattleFrame, actor: ActorId) -> bool {
    !frame.paused_actors.contains(&actor)
        || frame.hourglass_actors.contains(actor) && frame.actors[actor.index()].hit_stop == 0
}

fn apply_duration(
    duration: resonance_battle::WeaponTrailDuration,
    remaining: u16,
    counts_down: bool,
) -> u16 {
    if counts_down {
        duration.after_countdown().apply(remaining)
    } else {
        duration.apply(remaining)
    }
}

impl Trail {
    fn step(&self, ribbon: &Ribbon, weapon: &WeaponFrame, active: bool) -> Result<RibbonStep> {
        let points = ribbon.sample(weapon)?;
        let held = self
            .samples
            .front()
            .or(self.drained_head.as_ref())
            .is_some_and(|head| {
                head.iter()
                    .zip(&points)
                    .all(|(a, b)| (*a - *b).abs().max_element() < STILL_DISTANCE)
            });
        let count = self.samples.len();
        let count = if held {
            count.saturating_sub(1)
        } else if active {
            (count + 1).min(HISTORY_SAMPLES)
        } else {
            count
        };
        Ok(RibbonStep {
            head: (!held).then_some(points),
            count: count.saturating_sub(usize::from(!active)),
            fade: if active {
                0
            } else {
                self.fade.saturating_add(1)
            },
        })
    }

    fn predicted_step(
        &self,
        ribbon: &Ribbon,
        sample: &super::interpolation::Input,
        current: &WeaponFrame,
    ) -> Option<RibbonStep> {
        let next = sample.next?;
        let actor = current.owner;
        let slot = current.slot?;
        if !current.visible
            || next.clock.feedback_paused()
            || !samples_weapon(next, actor)
            || next.recognized_result.is_some()
            || next.outcome.is_some()
            || next.cues.iter().any(|cue| match cue {
                Cue::ClearEffects => true,
                Cue::ClearWeaponTrails { actor: owner } => *owner == actor,
                _ => false,
            })
        {
            return None;
        }
        let owner_continues = || {
            let from = sample.source.models.iter().find(|m| m.actor == actor);
            from.is_some_and(|a| {
                next.models
                    .iter()
                    .any(|b| super::interpolation::continuous_model(a, b))
            })
        };
        let weapon = next.weapons.iter().find(|w| {
            w.visible
                && w.resource == self.resource
                && super::interpolation::continuous_weapon(current, w, owner_continues)
        })?;
        let counts_down = !next.paused_actors.contains(&actor);
        let mut remaining = self.remaining.saturating_sub(u16::from(counts_down));
        for cue in &next.cues {
            if let Cue::WeaponTrail {
                actor: owner,
                slot: hand,
                duration,
                ..
            } = *cue
                && owner == actor
                && hand == slot
            {
                remaining = apply_duration(duration, remaining, counts_down);
            }
        }
        self.step(ribbon, weapon, remaining > 0).ok()
    }

    fn vertices(
        &self,
        ribbon: &Ribbon,
        size: [u32; 2],
        step: Option<&RibbonStep>,
        alpha: f32,
        weapon: Option<&WeaponFrame>,
    ) -> Result<Vertices> {
        let from = RibbonPath {
            history: &self.samples,
            head: None,
            count: self.samples.len(),
            fade: self.fade,
        };
        let to = step.map_or(from, |s| RibbonPath {
            head: s.head.as_deref(),
            count: s.count,
            fade: s.fade,
            ..from
        });
        let head = if to.head.is_some() {
            weapon.map(|w| ribbon.sample(w)).transpose()?
        } else {
            None
        };
        let build = if ribbon.material.smooth {
            ribbon_vertices::<64>
        } else {
            ribbon_vertices::<EDGE_SAMPLES>
        };
        Ok(build(
            from,
            to,
            head.as_deref(),
            &ribbon.material,
            size,
            self.variant,
            alpha,
        ))
    }
}

impl Ribbon {
    fn variant(&self, frame: &BattleFrame, actor: ActorId) -> usize {
        let owner = &frame.actors[actor.index()];
        if self.material.fixed_variant || owner.side != resonance_battle::Side::Party {
            return 0;
        }
        // A live element overrides an arte highlight. Solid ribbons use the
        // same tint with their one untextured draw. Custom two-page textures
        // only supply base and highlight.
        if let Some(element) = owner.inherited_element()
            && (self.material.texture.is_none() || self.textures.len() > 2)
        {
            return 2 + element as usize;
        }
        usize::from(frame.highlighted_weapon_trails.contains(actor))
    }

    fn sample(&self, weapon: &WeaponFrame) -> Result<Vec<Vec3>> {
        let world = Mat4::from_cols_array_2d(&weapon.world);
        self.bones
            .iter()
            .map(|&bone| {
                let pose = weapon
                    .bones
                    .get(usize::from(bone))
                    .context("invalid weapon trail bone")?;
                let point = (world * Mat4::from_cols_array_2d(pose)).transform_point3(Vec3::ZERO);
                ensure!(point.is_finite(), "invalid weapon trail pose");
                Ok(point)
            })
            .collect()
    }
}

impl Trails {
    /// Consume a completed frame once. Commands and gameplay pauses hold all trail feedback.
    pub fn advance(&mut self, frame: &BattleFrame, paused: bool) -> Result<()> {
        if frame
            .cues
            .iter()
            .any(|cue| matches!(cue, Cue::ClearEffects))
        {
            self.history.clear();
        }
        if frame.recognized_result.is_some() || frame.outcome.is_some() {
            self.history.clear();
            return Ok(());
        }
        let weapon = |actor, slot| {
            frame.weapons.iter().find(|weapon| {
                weapon.owner == actor
                    && weapon.slot == Some(slot)
                    && self.ribbons.contains_key(&weapon.resource)
            })
        };
        let in_flight = |owner, slot| {
            frame
                .weapon_flights
                .iter()
                .any(|flight| flight.owner == owner && flight.slot == slot)
        };
        let counts_down = |actor| !paused && !frame.paused_actors.contains(&actor);
        for (&(actor, _), trail) in &mut self.history {
            if counts_down(actor) {
                trail.remaining = trail.remaining.saturating_sub(1);
            }
        }
        for cue in &frame.cues {
            if let Cue::ClearWeaponTrails { actor } = *cue {
                self.history.retain(|(owner, _), _| *owner != actor);
            } else if let Cue::WeaponTrail {
                actor,
                slot,
                duration,
            } = *cue
                && let Some(weapon) = weapon(actor, slot)
            {
                let trail = self.history.entry((actor, slot)).or_insert_with(|| Trail {
                    resource: weapon.resource,
                    ..Default::default()
                });
                trail.remaining = apply_duration(duration, trail.remaining, counts_down(actor));
            }
        }
        // A visible flight can outlive a hit that cleared its ribbon, including on launch.
        // Its displayed pose is the baseline when the timer next restarts.
        for flight in &frame.weapon_flights {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                self.history.entry((flight.owner, flight.slot))
                && let Some(weapon) =
                    weapon(flight.owner, flight.slot).filter(|weapon| weapon.visible)
            {
                match self.ribbons[&weapon.resource].sample(weapon) {
                    Ok(head) => {
                        entry.insert(Trail {
                            resource: weapon.resource,
                            drained_head: Some(head),
                            ..Default::default()
                        });
                    }
                    Err(error) => self.diagnostics.report("battle weapon trail pose", error)?,
                }
            }
        }
        for (&(actor, slot), trail) in &mut self.history {
            let Some(weapon) = weapon(actor, slot).filter(|weapon| weapon.visible) else {
                trail.remaining = 0;
                trail.drained_head = None;
                trail.samples.clear();
                continue;
            };
            if trail.resource != weapon.resource {
                trail.resource = weapon.resource;
                trail.drained_head = None;
                trail.samples.clear();
                trail.fade = 0;
            }
            trail.variant = self.ribbons[&trail.resource].variant(frame, actor);
            if paused || !samples_weapon(frame, actor) {
                continue;
            }
            let step = trail.step(&self.ribbons[&trail.resource], weapon, trail.remaining > 0);
            match step {
                Ok(step) => {
                    trail.fade = step.fade;
                    if let Some(head) = step.head {
                        trail.drained_head = None;
                        trail.samples.push_front(head);
                    }
                    if step.count == 0
                        && let Some(head) = trail.samples.pop_front()
                    {
                        trail.drained_head = Some(head);
                    }
                    trail.samples.truncate(step.count);
                }
                Err(error) => {
                    trail.remaining = 0;
                    trail.drained_head = None;
                    trail.samples.clear();
                    self.diagnostics.report("battle weapon trail pose", error)?;
                }
            }
        }
        self.history.retain(|&(owner, slot), trail| {
            trail.remaining > 0
                || !trail.samples.is_empty()
                || trail.drained_head.is_some() && in_flight(owner, slot)
        });
        Ok(())
    }
}

/// The predicted path borrows the retained poses and optionally adds the next weapon pose.
#[derive(Clone, Copy)]
struct RibbonPath<'a> {
    history: &'a VecDeque<Vec<Vec3>>,
    head: Option<&'a [Vec3]>,
    count: usize,
    fade: u8,
}

impl RibbonPath<'_> {
    fn sample(self, index: usize, row: usize) -> Vec3 {
        match self.head {
            Some(head) if index == 0 => head[row],
            _ => self.history[index - usize::from(self.head.is_some())][row],
        }
    }

    fn opacity(self, slice: f32) -> f32 {
        if self.count < 3 {
            0.
        } else {
            // Steam halves the even alpha samples before normalizing by 128.
            (HEAD_ALPHA - 16. * slice - FADE_PER_UPDATE * f32::from(self.fade)).max(0.) / 256.
        }
    }

    fn edge(self, row: usize) -> Edge {
        Edge::fit((0..self.count.max(1)).map(|i| self.sample(i, row)))
    }
}

const EDGE_SAMPLES: usize = 16;

/// A natural cubic through one blade endpoint's history, parameterized by chord length.
struct Edge {
    points: [Vec3; HISTORY_SAMPLES],
    knots: [f32; HISTORY_SAMPLES],
    curvature: [Vec3; HISTORY_SAMPLES],
    last: usize,
}

impl Edge {
    fn fit(mut samples: impl Iterator<Item = Vec3>) -> Self {
        let mut edge = Self {
            points: [samples.next().unwrap(); HISTORY_SAMPLES],
            knots: [0.; HISTORY_SAMPLES],
            curvature: [Vec3::ZERO; HISTORY_SAMPLES],
            last: 0,
        };
        // One endpoint can stand still while the others move.
        for point in samples {
            let knot = edge.length() + point.distance(edge.points[edge.last]);
            if knot > edge.length() {
                edge.last += 1;
                edge.knots[edge.last] = knot;
                edge.points[edge.last] = point;
            }
        }

        // Solve the tridiagonal system for one sixth of the second derivatives.
        // The two outer knots have zero curvature.
        let mut upper = [0.; HISTORY_SAMPLES];
        for i in 1..edge.last {
            let left = edge.knots[i] - edge.knots[i - 1];
            let right = edge.knots[i + 1] - edge.knots[i];
            let before = (edge.points[i] - edge.points[i - 1]) / left;
            let after = (edge.points[i + 1] - edge.points[i]) / right;
            let diagonal = 2. * (left + right) - left * upper[i - 1];
            upper[i] = right / diagonal;
            edge.curvature[i] = (after - before - left * edge.curvature[i - 1]) / diagonal;
        }
        for i in (1..edge.last).rev() {
            edge.curvature[i] -= upper[i] * edge.curvature[i + 1];
        }
        edge
    }

    fn length(&self) -> f32 {
        self.knots[self.last]
    }

    fn point(&self, distance: f32) -> Vec3 {
        if distance >= self.length() {
            return self.points[self.last];
        }
        let i = self.knots[1..=self.last].partition_point(|&k| k < distance);
        let width = self.knots[i + 1] - self.knots[i];
        let b = (distance - self.knots[i]) / width;
        let a = 1. - b;
        self.points[i].lerp(self.points[i + 1], b)
            + width
                * width
                * ((a * a * a - a) * self.curvature[i] + (b * b * b - b) * self.curvature[i + 1])
    }
}

/// Keep shared poses aligned while the leading interval grows and discarded tail intervals shrink.
fn sampled_edge<const N: usize>(
    from: RibbonPath,
    to: RibbonPath,
    row: usize,
    visual_head: Option<&[Vec3]>,
    alpha: f32,
) -> [Vec3; N] {
    let old = from.edge(row);
    if alpha == 0. || to.head.is_none() && from.count == to.count {
        return std::array::from_fn(|i| old.point(old.length() * (i as f32 / N as f32)));
    }
    let next = to.edge(row);
    let added = if to.head.is_some() && to.count >= 2 {
        next.points[0].distance(old.points[0])
    } else {
        0.
    };
    let shared = (next.length() - added).clamp(0., old.length());
    let front = alpha * added;
    let length = old.length().lerp(next.length(), alpha);
    let linear_head = old.points[0].lerp(next.points[0], alpha);
    let head = visual_head.map_or(linear_head, |pose| pose[row]);
    std::array::from_fn(|i| {
        if i == 0 {
            return head;
        }
        let distance = length * (i as f32 / N as f32);
        if distance < front {
            let t = distance / front;
            return old.points[0].lerp(next.point(added * t), alpha)
                + (head - linear_head) * (1. - t);
        }
        let retained = distance - front;
        let old_distance = if retained > shared && alpha < 1. {
            shared + (retained - shared) / (1. - alpha)
        } else {
            retained
        };
        old.point(old_distance)
            .lerp(next.point(added + retained), alpha)
    })
}

/// A soft cross-section from grip to tip, with a narrow white glint at
/// blade length and a feathered outside edge. Each band follows the same
/// spline samples, so its boundary is shared even in a tight turn.
fn blade_glow<const N: usize>(
    inner: &[Vec3; N],
    outer: &[Vec3; N],
    colors: &[[f32; 4]; N],
) -> Vertices {
    // (fraction of blade length, white mix, opacity)
    const PROFILE: [(f32, f32, f32); 9] = [
        (0., 0., 0.),
        (0.17, 0., 0.045),
        (0.48, 0., 0.22),
        (0.75, 0.12, 0.36),
        (0.92, 0.30, 0.62),
        (0.987, 0.95, 1.),
        (1., 0.65, 0.88),
        (1.025, 0.18, 0.32),
        (1.10, 0., 0.),
    ];
    let mut data = Vertices::default();
    let sample = |i: usize, (along, white, opacity): (f32, f32, f32)| {
        let [r, g, b, a] = colors[i];
        let tint = Vec3::new(r, g, b).lerp(Vec3::ONE, white);
        (
            inner[i].lerp(outer[i], along),
            tint.extend(a * opacity).to_array(),
        )
    };
    for i in 0..N - 1 {
        let mut a = sample(i, PROFILE[0]);
        let mut b = sample(i + 1, PROFILE[0]);
        for &stop in &PROFILE[1..] {
            let c = sample(i, stop);
            let d = sample(i + 1, stop);
            data.quad([a.0, b.0, c.0, d.0], [[0.; 2]; 4], [a.1, b.1, c.1, d.1]);
            (a, b) = (c, d);
        }
    }
    data
}

fn ribbon_vertices<const N: usize>(
    from: RibbonPath,
    to: RibbonPath,
    visual_head: Option<&[Vec3]>,
    material: &TrailMaterial,
    size: [u32; 2],
    variant: usize,
    alpha: f32,
) -> Vertices {
    let mut data = Vertices::default();
    let Some(first) = from.history.front() else {
        return data;
    };
    if from.count.max(to.count) < 2 {
        return data;
    }
    let rows = first.len();
    let [u, v, width, height] = material.uv.map(f32::from);
    // Sample smooth ribbons between texel centers so linear filtering
    // never picks up the adjacent artwork in the atlas.
    let inset = if material.smooth { 0.5 } else { 0. };
    let u_step = (width - 2. * inset) / N as f32;
    let v_step = -(height - 2. * inset) / (rows - 1) as f32;
    let rgb = match variant {
        0 => material.color,
        1 => [1.; 3],
        _ => [0.75; 3],
    };
    let colors: [_; N] = std::array::from_fn(|i| {
        let slice = i as f32 * (EDGE_SAMPLES - 1) as f32 / (N - 1) as f32;
        let opacity = from.opacity(slice).lerp(to.opacity(slice), alpha);
        [rgb[0], rgb[1], rgb[2], opacity]
    });
    let edge = |row| sampled_edge::<N>(from, to, row, visual_head, alpha);
    let mut top = edge(0);
    if material.smooth && material.texture.is_none() && rows == 2 {
        return blade_glow(&top, &edge(1), &colors);
    }
    for row in 0..rows - 1 {
        let bottom = edge(row + 1);
        let (v0, v1) = if material.smooth {
            let at = |i: usize| v + height - inset + i as f32 * v_step;
            (at(row), at(row + 1))
        } else {
            let v0 = v + height + row as f32 * v_step.trunc();
            (v0, v0 + v_step.floor())
        };
        let v1 = v1 / size[1] as f32;
        for i in 0..N - 1 {
            // Original ribbons snap each panel to whole texels. Smooth ribbons
            // share the boundary even when a panel is narrower than one texel.
            let (u0, u1) = if material.smooth {
                let at = |i: usize| u + inset + i as f32 * u_step;
                (at(i), at(i + 1))
            } else {
                let u0 = (u + i as f32 * u_step).trunc();
                (u0, u0 + u_step.trunc())
            };
            let u1 = u1 / size[0] as f32;
            let (u0, v0) = (u0 / size[0] as f32, v0 / size[1] as f32);
            data.quad(
                [top[i], top[i + 1], bottom[i], bottom[i + 1]],
                [[u0, v0], [u1, v0], [u0, v1], [u1, v1]],
                [colors[i], colors[i + 1], colors[i], colors[i + 1]],
            );
        }
        top = bottom;
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_battle::{BattleResult, ModelMaterial, Side};
    use std::sync::Arc;

    #[test]
    fn only_wrapping_trails_need_a_standalone_page() -> Result<()> {
        use resonance_content::{TextureWrap, prepared::Files};
        let pixels: Vec<_> = (0..24).collect();
        let sheet = resonance_asset_writer::ktx2::encode_rgba8(3, 2, &pixels)?;
        let mut files = Files::new(Diagnostics::default());
        let mut image = EffectImage {
            path: "sheet.ktx2".into(),
            size: [1, 2],
            source: None,
            region: Some([1, 0, 1, 2]),
        };
        files.insert(image.path.clone(), sheet.into());
        let mut sampler = Sampler {
            wrap: [TextureWrap::Clamp; 2],
            ..default()
        };
        assert!(wrapped_page(&files, &mut image, &sampler)?.is_none());
        sampler.wrap[1] = TextureWrap::Mirror;
        let page = wrapped_page(&files, &mut image, &sampler)?.unwrap();
        assert_eq!(
            page.data.unwrap(),
            [&pixels[4..8], &pixels[16..20]].concat()
        );
        assert_eq!(image.region, None);
        assert!(wrapped_page(&files, &mut image, &sampler)?.is_none());
        Ok(())
    }

    #[test]
    fn smooth_blade_glow_uses_live_variants_unless_fixed() -> Result<()> {
        let mut frame = crate::test_support::prepare_battle([crate::test_support::actor(
            Side::Party,
            100,
            20,
        )])?
        .finish()?
        .snapshot();
        let actor = ActorId::from_index(0)?;
        let blue: [f32; 3] = [0.10, 0.42, 1.0];
        for fixed in [false, true] {
            let mut material = serde_json::json!({"smooth": true, "color": blue});
            if fixed {
                material["fixed_variant"] = true.into();
            }
            let ribbon = Ribbon {
                bones: vec![0, 1],
                material: serde_json::from_value(material)?,
                textures: vec![None],
                draws: vec![],
            };
            let mut trail = Trail {
                samples: [Vec3::ZERO, Vec3::X, 2. * Vec3::X]
                    .map(|p| vec![p, p + Vec3::Y])
                    .into(),
                ..Default::default()
            };
            for (highlight, enchantment, tint) in [
                (false, None, blue),
                (true, None, [1.; 3]),
                (false, Some(resonance_battle::Element::Fire), [0.75; 3]),
            ] {
                if highlight {
                    frame.highlighted_weapon_trails.insert(actor);
                } else {
                    frame.highlighted_weapon_trails.remove(actor);
                }
                frame.actors[actor.index()].elements.enchantment = enchantment;
                trail.variant = ribbon.variant(&frame, actor);
                let mesh = trail.vertices(&ribbon, [1; 2], None, 0., None)?;
                // The first visible band carries the tint before the white glint.
                let band = mesh.packed().find(|v| v.color[3] > 0.).unwrap();
                assert_eq!(band.color[..3], if fixed { blue } else { tint });
            }
        }
        Ok(())
    }

    #[test]
    fn weapon_ribbons_follow_equipment_hold_fade_and_omit_bad_art() -> Result<()> {
        let mut frame = crate::test_support::prepare_battle([crate::test_support::actor(
            Side::Party,
            100,
            20,
        )])?
        .finish()?
        .snapshot();
        let actor = ActorId::from_index(0)?;
        let material = TrailMaterial {
            smooth: false,
            fixed_variant: false,
            texture: None,
            palette: 0,
            additive: false,
            color: [0.5, 0.25, 0.25],
            uv: [3, 5, 63, 64],
        };
        let mut trails = Trails {
            diagnostics: Diagnostics::new(true),
            ribbons: [(7, vec![1, 0]), (8, vec![2, 0, 1])]
                .into_iter()
                .map(|(id, bones)| {
                    (
                        ResourceId(id),
                        Ribbon {
                            bones,
                            material,
                            textures: vec![None],
                            draws: Vec::new(),
                        },
                    )
                })
                .collect(),
            history: BTreeMap::new(),
            ropes: Vec::new(),
            ready: false,
        };
        frame.weapons.push(WeaponFrame {
            normal_draw_override: None,
            attachment: None,
            texture: None,
            owner: actor,
            slot: Some(WeaponSlot(0)),
            visible: true,
            tint: [255; 4],
            material: ModelMaterial::Normal,
            resource: ResourceId(7),
            clip: None,
            frame: 0.,
            world: Mat4::from_translation(Vec3::new(10., 20., 30.)).to_cols_array_2d(),
            bones: Arc::new(resonance_content::animation::pose::Palette::independent(
                vec![
                    Mat4::IDENTITY.to_cols_array_2d(),
                    Mat4::from_translation(Vec3::new(2., 0., 0.)).to_cols_array_2d(),
                    Mat4::from_translation(Vec3::new(0., 2., 0.)).to_cols_array_2d(),
                ],
            )),
            links: vec![],
        });
        use resonance_battle::WeaponTrailDuration::{AtLeast, RefreshAfterCountdown, Set};
        let cue = |duration| Cue::WeaponTrail {
            actor,
            slot: WeaponSlot(0),
            duration,
        };
        let key = (actor, WeaponSlot(0));
        let request = cue(AtLeast(20));
        frame.cues = vec![request.clone()];
        trails.advance(&frame, false)?;
        assert_eq!(trails.history[&key].remaining, 19);
        frame.cues.clear();
        frame.weapons[0].world[3][0] += 2.;
        trails.advance(&frame, false)?;
        let vertices = |trails: &Trails| -> Result<Vec<_>> {
            let trail = &trails.history[&key];
            let ribbon = &trails.ribbons[&trail.resource];
            Ok(trail
                .vertices(ribbon, [256; 2], None, 0., None)?
                .packed()
                .collect())
        };
        assert!(vertices(&trails)?.iter().all(|v| v.color[3] == 0.));
        // A normal can hide its effects one update before the mesh disappears.
        let trail = &trails.history[&key];
        let ribbon = &trails.ribbons[&trail.resource];
        let mut next = frame.clone();
        next.weapons[0].world[3][2] += 4.;
        next.weapons[0].normal_draw_override = Some(true);
        for (visible, expected_opacity) in [(true, 120. / 256.), (false, 0.)] {
            next.weapons[0].visible = visible;
            let sample = super::super::interpolation::Input {
                source: &frame,
                next: Some(&next),
                revision: (0, 0),
                alpha: 0.5,
            };
            let step = trail.predicted_step(ribbon, &sample, &frame.weapons[0]);
            let mesh = trail.vertices(ribbon, [256; 2], step.as_ref(), sample.alpha, None)?;
            assert_eq!(mesh.packed().next().unwrap().color[3], expected_opacity);
        }
        frame.weapons[0].world[3][0] += 2.;
        trails.advance(&frame, false)?;
        let before = vertices(&trails)?;
        assert_eq!(before.len(), 15 * 6);
        for (i, quad) in before.as_chunks::<6>().0.iter().enumerate() {
            let start = i as f32;
            assert_eq!(quad[0].position, [16. - start / 4., 20., 30., 1.]);
            assert_eq!(quad[1].position, [16. - (start + 1.) / 4., 20., 30., 1.]);
            assert_eq!(quad[0].color[3], (240. - 16. * start) / 256.);
            assert_eq!(quad[1].color[3], (224. - 16. * start) / 256.);
            // Each width is truncated separately from the next segment's atlas origin.
            let u = (3. + 63. * start / 16.).trunc();
            assert_eq!(quad[0].uv[..2], [u / 256., 69. / 256.]);
            assert_eq!(quad[5].uv[..2], [(u + 3.) / 256., 5. / 256.]);
        }
        // Render-only sword movement must move the ribbon's leading edge without
        // adding history samples, consuming duration, or advancing its fade.
        let trail = &trails.history[&key];
        let ribbon = &trails.ribbons[&trail.resource];
        let mut next = frame.weapons[0].clone();
        next.world[3][2] += 4.;
        let step = trail.step(ribbon, &next, true)?;
        for (alpha, bend) in [(1. / 3., 4), (0.6, 6), (1., 8)] {
            let mut visual = frame.weapons[0].clone();
            visual.world[3][2] += 4. * alpha;
            visual.world[3][1] += alpha * (1. - alpha);
            let sampled = trail.vertices(ribbon, [256; 2], Some(&step), alpha, Some(&visual))?;
            let mesh: Vec<_> = sampled.packed().collect();
            let point = |slice: usize| Vec3::from_slice(&mesh[6 * slice].position);
            assert_eq!(point(0), ribbon.sample(&visual)?[0]);
            // The new four-unit interval grows ahead of the four-unit retained path.
            assert!(point(bend).abs_diff_eq(trail.samples[0][0], 1e-5));
            if alpha == 1. {
                // Halfway through the turn from +Z to -X, the natural spline bows outside the corner.
                assert!(point(4).abs_diff_eq(Vec3::new(380. / 23., 20., 724. / 23.), 1e-5));
            }
        }
        trails.advance(&frame, true)?;
        assert_eq!(before, vertices(&trails)?);
        // Selecting an arte recolors an existing swing before another ribbon request.
        frame.highlighted_weapon_trails.insert(actor);
        trails.advance(&frame, true)?;
        assert_eq!(trails.history[&key].variant, 1);
        assert_eq!(vertices(&trails)?[0].color[..3], [1.; 3]);
        assert_eq!(before[0].color[..3], [0.5, 0.25, 0.25]);
        assert_eq!(trails.history[&key].samples.len(), 3);
        frame.actors[actor.index()].elements.enchantment = Some(resonance_battle::Element::Fire);
        trails.advance(&frame, true)?;
        assert_eq!(trails.history[&key].variant, 4);
        assert_eq!(vertices(&trails)?[0].color[..3], [0.75; 3]);
        frame.actors[actor.index()].elements.enchantment = None;
        frame.highlighted_weapon_trails.remove(actor);
        trails.advance(&frame, true)?;
        assert_eq!(vertices(&trails)?, before);
        frame.cues.clear();
        // Finishing the swing must retain a visible arc across a held pose.
        for _ in 0..6 {
            frame.weapons[0].world[3][2] += 2.;
            let trail = &trails.history[&key];
            let ribbon = &trails.ribbons[&trail.resource];
            let sword = &frame.weapons[0];
            let step = trail.step(ribbon, sword, true)?;
            let end = trail.vertices(ribbon, [256; 2], Some(&step), 1., Some(sword))?;
            trails.advance(&frame, false)?;
            for (a, b) in end.packed().zip(vertices(&trails)?) {
                assert!(
                    Vec3::from_slice(&a.position).abs_diff_eq(Vec3::from_slice(&b.position), 1e-5)
                );
                assert!(Vec4::from_array(a.uv).abs_diff_eq(Vec4::from_array(b.uv), 1e-5));
            }
        }
        for _ in 0..4 {
            trails.advance(&frame, false)?;
        }
        let held_swing = vertices(&trails)?;
        assert!(held_swing.as_chunks::<3>().0.iter().any(|triangle| {
            let [a, b, c] = triangle.map(|v| Vec3::from_slice(&v.position));
            (b - a).cross(c - a).length_squared() > 0.01
        }));
        let remaining = trails.history[&key].remaining;
        frame.paused_actors.push(actor);
        trails.advance(&frame, false)?;
        assert_eq!(trails.history[&key].remaining, remaining);
        assert_eq!(vertices(&trails)?, held_swing);
        frame.hourglass_actors.insert(actor);
        frame.actors[actor.index()].hit_stop = 1;
        trails.advance(&frame, false)?;
        assert_eq!(vertices(&trails)?, held_swing);
        frame.actors[actor.index()].hit_stop = 0;
        trails.advance(&frame, true)?;
        assert_eq!(vertices(&trails)?, held_swing);
        // The timer holds while stationary samples drain. An empty path stays empty.
        let sample = super::super::interpolation::Input {
            source: &frame,
            next: Some(&frame),
            revision: (0, 0),
            alpha: 1.,
        };
        for count in [3, 2, 1, 0, 0, 0] {
            let trail = &trails.history[&key];
            let ribbon = &trails.ribbons[&trail.resource];
            let predicted = trail
                .predicted_step(ribbon, &sample, &frame.weapons[0])
                .unwrap();
            assert_eq!(predicted.count, count);
            trails.advance(&frame, false)?;
            let trail = &trails.history[&key];
            assert_eq!((trail.samples.len(), trail.remaining), (count, remaining));
        }
        // Damage can cancel a launch before the first detached pose has been displayed.
        frame.hourglass_actors = Default::default();
        frame.paused_actors.clear();
        frame.cues = vec![
            cue(RefreshAfterCountdown(30)),
            Cue::ClearWeaponTrails { actor },
        ];
        trails.advance(&frame, false)?;
        assert!(!trails.history.contains_key(&key));
        frame.cues.clear();
        frame.hourglass_actors.insert(actor);
        frame.paused_actors.push(actor);
        frame.weapons[0].world[3][0] += 2.;
        frame
            .weapon_flights
            .push(resonance_battle::WeaponFlightFrame {
                owner: actor,
                slot: WeaponSlot(0),
                position: frame.weapons[0].world[3][..3].try_into()?,
                direction: [0., 0., 1.],
            });
        trails.advance(&frame, false)?;
        let weapon = &frame.weapons[0];
        let displayed = trails.ribbons[&weapon.resource].sample(weapon)?;
        let check_baseline = |trails: &Trails| {
            let held = &trails.history[&key];
            assert_eq!(held.remaining, 0);
            assert!(held.samples.is_empty());
            assert_eq!(held.drained_head.as_ref(), Some(&displayed));
        };
        check_baseline(&trails);
        // Opening the command menu holds feedback without visiting the frozen actor.
        frame.hourglass_actors = Default::default();
        frame.paused_actors.clear();
        for clock in [
            resonance_battle::BattleClock::Held,
            resonance_battle::BattleClock::SpellTransition,
        ] {
            frame.clock = clock;
            trails.advance(&frame, clock.feedback_paused())?;
            check_baseline(&trails);
        }
        frame.clock = resonance_battle::BattleClock::Running;
        // A hit on the last frozen visit must leave the same baseline for the next refresh.
        frame.hourglass_actors.insert(actor);
        frame.paused_actors.push(actor);
        frame.cues = vec![Cue::ClearWeaponTrails { actor }];
        trails.advance(&frame, false)?;
        frame.hourglass_actors = Default::default();
        frame.paused_actors.clear();
        frame.cues = vec![cue(RefreshAfterCountdown(30))];
        trails.advance(&frame, false)?;
        assert!(trails.history[&key].samples.is_empty());
        frame.cues.clear();
        for count in 1..=3 {
            frame.weapons[0].world[3][2] += 2.;
            trails.advance(&frame, false)?;
            assert_eq!(trails.history[&key].samples.len(), count);
        }
        frame.weapon_flights.clear();
        // Switching a held weapon must never connect its new pose to the old blade.
        frame.weapons[0].resource = ResourceId(8);
        frame.weapons[0].world[3][0] = 300.;
        trails.advance(&frame, true)?;
        trails.advance(&frame, false)?;
        frame.weapons[0].world[3][0] += 2.;
        trails.advance(&frame, false)?;
        assert!(vertices(&trails)?.iter().all(|v| v.position[0] >= 300.));
        // A rising swing overlaps the catch. The flight sets the hand's remaining time.
        frame.weapons[0].world[3][0] += 2.;
        frame.cues = vec![
            cue(AtLeast(64)),
            cue(RefreshAfterCountdown(30)),
            cue(AtLeast(20)),
        ];
        trails.advance(&frame, false)?;
        assert_eq!(trails.history[&key].remaining, 30);

        // A stopped ribbon follows a moving blade as its tail shortens.
        frame.cues.clear();
        for _ in 0..4 {
            frame.weapons[0].world[3][0] += 2.;
            frame.weapons[0].world[3][2] += 1.;
            trails.advance(&frame, false)?;
        }
        let samples = trails.history[&key].samples.len();
        // Prepending the moving blade while shortening the path discards both oldest poses.
        let tail = trails.history[&key].samples[samples - 3].clone();
        frame.cues = vec![cue(Set(0))];
        frame.weapons[0].world[3][2] += 4.;
        let ribbon = &trails.ribbons[&frame.weapons[0].resource];
        let head = ribbon.sample(&frame.weapons[0])?;
        let trail = &trails.history[&key];
        let step = trail.step(ribbon, &frame.weapons[0], false)?;
        let end = trail.vertices(ribbon, [256; 2], Some(&step), 1., None)?;
        trails.advance(&frame, false)?;
        let trail = &trails.history[&key];
        assert_eq!(
            (trail.remaining, trail.fade, trail.samples.len()),
            (0, 1, samples - 1)
        );
        assert_eq!(trail.samples[0], head);
        let predicted: Vec<_> = end.packed().collect();
        let committed = vertices(&trails)?;
        assert_eq!(trail.samples.back(), Some(&tail));
        assert_eq!(committed.len(), (head.len() - 1) * 15 * 6);
        assert_eq!(predicted.len(), committed.len());
        for (a, b) in predicted.iter().zip(&committed) {
            assert!(Vec3::from_slice(&a.position).abs_diff_eq(Vec3::from_slice(&b.position), 1e-5));
            assert_eq!(a.uv, b.uv);
            assert_eq!(a.color, b.color);
        }
        for (row, band) in committed.as_chunks::<{ 15 * 6 }>().0.iter().enumerate() {
            assert_eq!(Vec3::from_slice(&band[0].position), head[row]);
            assert_eq!(Vec3::from_slice(&band[2].position), head[row + 1]);
            assert_eq!(band[0].color[3], 224. / 256.);
            assert_eq!(band[6].color[3], 208. / 256.);
        }

        // A nearly still blade sheds a held pose as well as a fading one.
        frame.cues.clear();
        frame.weapons[0].world[3][2] += 0.01;
        trails.advance(&frame, false)?;
        let trail = &trails.history[&key];
        assert_eq!((trail.fade, trail.samples.len()), (2, samples - 3));
        assert_eq!(trail.samples[0], head);

        // An ordinary action draws on its last positive count and fades on zero.
        frame.cues = vec![cue(Set(2))];
        frame.weapons[0].world[3][0] += 2.;
        trails.advance(&frame, false)?;
        assert_eq!(trails.history[&key].remaining, 1);
        assert_eq!(vertices(&trails)?[0].color[3], 240. / 256.);
        frame.cues.clear();
        frame.weapons[0].world[3][0] += 2.;
        trails.advance(&frame, false)?;
        assert_eq!(trails.history[&key].remaining, 0);
        assert_eq!(vertices(&trails)?[0].color[3], 224. / 256.);

        // With no displayed flight, a hit drops the slot and the next request starts a new path.
        frame.cues = vec![
            cue(RefreshAfterCountdown(30)),
            Cue::ClearWeaponTrails { actor },
        ];
        trails.advance(&frame, false)?;
        assert!(!trails.history.contains_key(&key));
        frame.cues = vec![cue(RefreshAfterCountdown(30))];
        trails.advance(&frame, false)?;
        assert_eq!(trails.history[&key].samples.len(), 1);
        frame.cues.clear();
        frame.weapons[0].world[3][0] += 2.;
        trails.advance(&frame, false)?;
        assert_eq!(trails.history[&key].samples.len(), 2);

        // A third ribbon endpoint can move while its first two remain fixed.
        Arc::make_mut(&mut frame.weapons[0].bones).global[1][3][2] += 2.;
        trails.advance(&frame, false)?;
        let trail = &trails.history[&key];
        assert_eq!(trail.samples.len(), 3);
        assert!(vertices(&trails)?.iter().any(|v| v.color[3] > 0.));
        let ribbon = &trails.ribbons[&trail.resource];
        // The atlas stays on the same sixteen slices while the held path shortens.
        for active in [true, false] {
            let step = trail.step(ribbon, &frame.weapons[0], active)?;
            for t in [0., 0.5, 1.] {
                let mesh = trail.vertices(ribbon, [256; 2], Some(&step), t, None)?;
                let mut vertices = mesh.packed();
                let head = vertices.next().unwrap();
                // Dropping from three poses to two fades the last visible strip.
                assert_eq!(head.color[3], (240. / 256.) * (1. - t));
                assert_eq!(vertices.nth(47).unwrap().uv[0], 34. / 256.);
                assert!(
                    mesh.packed()
                        .all(|v| Vec3::from_slice(&v.position).is_finite())
                );
            }
        }
        for _ in 0..30 {
            trails.advance(&frame, false)?;
        }
        assert!(trails.history.is_empty());
        // Malformed optional artwork is isolated from simulation in tolerant mode.
        trails.ribbons.get_mut(&ResourceId(8)).unwrap().bones[0] = u16::MAX;
        frame.cues = vec![request.clone()];
        for paranoid in [false, true] {
            trails.diagnostics = Diagnostics::new(paranoid);
            assert_eq!(trails.advance(&frame, false).is_err(), paranoid);
            assert!(trails.diagnostics.has_errors());
            assert!(
                trails
                    .history
                    .values()
                    .all(|trail| trail.samples.is_empty())
            );
        }
        trails.ribbons.get_mut(&ResourceId(8)).unwrap().bones[0] = 2;
        trails.advance(&frame, false)?;
        frame.weapons[0].visible = false;
        trails.advance(&frame, true)?;
        assert!(trails.history.is_empty());
        frame.weapons[0].visible = true;
        trails.advance(&frame, false)?;
        frame.recognized_result = Some(BattleResult::Victory);
        trails.advance(&frame, true)?;
        assert!(trails.history.is_empty());
        Ok(())
    }
}
