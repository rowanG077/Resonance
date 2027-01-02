//! Shared model recipes and reusable render objects for live particles.
use super::*;
use resonance_battle::ParticleFrame;
use resonance_battle::ResourceId;
use resonance_content::Required;

#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub(crate) struct Stats {
    pub templates: usize,
    pub active_particles: usize,
    pub active_draws: usize,
    pub active_joints: usize,
    pub retained_draws: usize,
    pub retained_joints: usize,
}

struct LayerRecipe {
    data: Arc<Data>,
    offset: usize,
    materials: Vec<TitleSurface>,
    order: Vec<u32>,
    visible: Vec<bool>,
    joints: usize,
}

impl LayerRecipe {
    fn draws(&self) -> impl Iterator<Item = &crate::model_asset::Draw> {
        self.data
            .draws
            .iter()
            .zip(&self.visible)
            .filter_map(|(draw, &visible)| visible.then_some(draw))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TemplateState {
    Pending,
    Ready,
    Disabled,
}

struct Template {
    sources: Vec<(PartSource, usize)>,
    required_bones: usize,
    suppressed: BTreeSet<usize>,
    layers: Vec<LayerRecipe>,
    state: TemplateState,
}

#[derive(Default)]
struct Instance {
    roots: Vec<Entity>,
    style: Option<ModelStyle>,
}

impl Instance {
    fn hide(&self, commands: &mut Commands) {
        for &root in &self.roots {
            commands.entity(root).insert(Visibility::Hidden);
        }
    }
}

/// Batches and animated materials are leased independently. A rigid particle
/// can reuse a skinned particle's root and slots on the same simulation tick.
#[derive(Default)]
pub(super) struct Pool {
    pub(super) placement: Option<effects::Placement>,
    templates: BTreeMap<ResourceId, Template>,
    // All templates use the same style vocabulary. Store each base surface
    // once and apply the style only when a draw changes assignment.
    styles: BTreeSet<ModelStyle>,
    toon: Handle<Image>,
    active: BTreeMap<(ParticleId, ResourceId), Instance>,
    idle_roots: Vec<Entity>,
    idle_materials: Vec<Handle<TitleSurface>>,
    retired: Vec<Instance>,
    peak: Stats,
}

impl Pool {
    pub fn contains(&self, resource: ResourceId) -> bool {
        self.templates.contains_key(&resource)
    }

    pub fn load(
        &mut self,
        model: RenderModel,
        mut load: impl FnMut(PreviewPart) -> Result<Option<PartSource>>,
    ) -> Result<()> {
        let RenderInstances::Particles(offsets) = model.instances else {
            anyhow::bail!("effect preview requires particle models");
        };
        let resource = model.resource;
        (!self.contains(resource)).require("duplicate model particle template")?;
        let mut required_bones = 0;
        let mut sources = Vec::new();
        for (index, part) in model.parts.into_iter().enumerate() {
            if let Some(source) = load(part)? {
                let offset = *offsets
                    .get(index)
                    .context("missing particle layer bone offset")?;
                required_bones = required_bones.max(offset + source.spec.scene.bone_names.len());
                sources.push((source, offset));
            }
        }
        self.templates.insert(
            resource,
            Template {
                sources,
                required_bones,
                suppressed: model.suppressed_nodes,
                layers: Vec::new(),
                state: TemplateState::Pending,
            },
        );
        Ok(())
    }

    pub fn images(&self) -> impl Iterator<Item = &Handle<Image>> {
        self.templates
            .values()
            .flat_map(|t| &t.sources)
            .flat_map(|(source, _)| source.images())
    }

    pub fn images_mut(&mut self) -> impl Iterator<Item = &mut Handle<Image>> {
        self.templates
            .values_mut()
            .flat_map(|t| &mut t.sources)
            .flat_map(|(source, _)| source.textures.iter_mut().flatten())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        mut report: Option<&mut gpu::Report>,
        server: &AssetServer,
        assets: &mut AssetsForView,
        sampled: &mut crate::scene::SampledImages,
        toon: &Handle<Image>,
        styles: BTreeSet<ModelStyle>,
        diagnostics: &Diagnostics,
    ) -> Result<bool> {
        let mut ready = true;
        for (&resource, template) in &mut self.templates {
            if template.state != TemplateState::Pending {
                continue;
            }
            let result = template.compile(server, assets, sampled, toon);
            template.state = match diagnostics.attempt(
                &format!("battle model particle template {resource}"),
                result,
            )? {
                None => TemplateState::Disabled,
                Some(false) => {
                    ready = false;
                    continue;
                }
                Some(true) => {
                    if let Some(report) = report.as_deref_mut() {
                        for recipe in &template.layers {
                            for draw in recipe.draws() {
                                let base = &recipe.materials[draw.slot.0];
                                report.battle_model(draw, base);
                                for style in &styles {
                                    let material = style.surface(base, toon);
                                    report.battle_model(draw, &material);
                                }
                            }
                        }
                    }
                    TemplateState::Ready
                }
            };
        }
        if ready {
            self.styles = styles;
            self.toon.clone_from(toon);
        }
        Ok(ready)
    }

    pub fn retain(
        &mut self,
        particles: &[ParticleFrame],
        commands: &mut Commands,
        batches: &mut Query<&mut Batch>,
        surfaces: &mut Assets<TitleSurface>,
    ) {
        self.peak = self.stats();
        self.active.retain(|&(id, resource), instance| {
            // Simulation and interpolation both publish in particle ID order.
            if let Ok(index) = particles.binary_search_by_key(&id, |p| p.id)
                && particles[index]
                    .model
                    .as_ref()
                    .is_some_and(|m| m.resource == resource)
            {
                return true;
            }
            for root in instance.roots.drain(..) {
                // Drain the active slots before deferred removal. Another particle
                // can reuse this entity or any of its materials in the same frame.
                if let Ok(mut batch) = batches.get_mut(root) {
                    for slot in batch.slots.drain(..) {
                        if let Some(mut surface) = surfaces.get_mut(&slot.material) {
                            *surface = TitleSurface::default();
                        }
                        self.idle_materials.push(slot.material);
                    }
                }
                self.idle_roots.push(root);
                commands
                    .entity(root)
                    .insert(Visibility::Hidden)
                    .remove::<Batch>();
            }
            self.retired.push(std::mem::take(instance));
            false
        });
    }

    pub fn hide(&self, key: (ParticleId, ResourceId), commands: &mut Commands) {
        if let Some(instance) = self.active.get(&key) {
            instance.hide(commands);
        }
    }

    pub(super) fn hide_all(&self, commands: &mut Commands) {
        for instance in self.active.values() {
            instance.hide(commands);
        }
    }

    /// Disabled templates and attachment-only models submit no visible layers.
    #[allow(clippy::too_many_arguments)]
    pub fn apply(
        &mut self,
        particle: &ParticleFrame,
        style: ModelStyle,
        layer: Layer,
        order: usize,
        light: [f32; 3],
        commands: &mut Commands,
        batches: &mut Query<&mut Batch>,
        surfaces: &mut Assets<TitleSurface>,
    ) -> Result<bool> {
        let model = particle
            .model
            .as_ref()
            .context("particle has no model pose")?;
        let template = self
            .templates
            .get(&model.resource)
            .context("unprepared model particle template")?;
        match template.state {
            TemplateState::Pending => anyhow::bail!("model particle template is not ready"),
            TemplateState::Disabled => return Ok(false),
            TemplateState::Ready => {}
        }
        (model.bones.len() >= template.required_bones)
            .require("model particle pose differs from template skeleton")?;
        (template.layers.is_empty() || self.styles.contains(&style))
            .require("unprepared model particle style")?;
        let key = (particle.id, model.resource);
        let render_layer = self.placement.map_or(LAYER, |p| p.layer);
        let instance = self.active.entry(key).or_insert_with(|| {
            let mut instance = self.retired.pop().unwrap_or_default();
            instance.style = None;
            instance.roots.extend(template.layers.iter().map(|_| {
                self.idle_roots.pop().unwrap_or_else(|| {
                    commands
                        .spawn((Transform::default(), Visibility::Hidden, NoFrustumCulling))
                        .id()
                })
            }));
            instance
        });
        let world = Mat4::from_cols_array_2d(&model.world);
        let world = self.placement.map_or(world, |p| p.transform * world);
        let color = particle.state.colors[0].map(|value| value as u8);
        let [u, v] = model_uv(particle.state.uv, particle.uv_offset);
        for (recipe, &root) in template.layers.iter().zip(&instance.roots) {
            // A new batch must publish the birth pose before the first extraction.
            let mut birth = instance.style.is_none().then(|| {
                let slots = recipe
                    .materials
                    .iter()
                    .map(|_| {
                        Slot::new(
                            self.idle_materials
                                .pop()
                                .unwrap_or_else(|| surfaces.add(TitleSurface::default())),
                        )
                    })
                    .collect();
                let mut batch = Batch::sampled(recipe.data.clone(), slots);
                batch.visible.clone_from(&recipe.visible);
                batch
            });
            let mut live;
            let batch = match &mut birth {
                Some(batch) => batch,
                None => {
                    live = batches.get_mut(root)?;
                    &mut *live
                }
            };
            for ((base, &position), slot) in recipe
                .materials
                .iter()
                .zip(&recipe.order)
                .zip(&mut batch.slots)
            {
                slot.order = DrawOrder(layer, order, position);
                let mut surface = surfaces
                    .get_mut(&slot.material)
                    .context("missing particle material slot")?;
                if instance.style != Some(style) {
                    *surface = style.surface(base, &self.toon);
                }
                let lit = surface.toon_ramp.is_some().then_some(light);
                let (ambient, tint, field_light) = model_colors(base.tint, color, lit);
                let uv_offsets = base.uv_offsets + Vec4::new(u, v, u, v);
                crate::materials::update_surface!(
                    surface, ambient_scale:ambient, tint:tint, field_light:field_light, uv_offsets:uv_offsets,
                );
            }
            batch.sample_battle(world, &model.bones, Some(recipe.offset))?;
            if let Some(batch) = birth {
                commands
                    .entity(root)
                    .insert((batch, RenderLayers::layer(render_layer)));
            }
            commands.entity(root).insert_if_neq(Visibility::Inherited);
        }
        instance.style = Some(style);
        Ok(!template.layers.is_empty())
    }

    pub fn stats(&self) -> Stats {
        let mut stats = Stats {
            templates: self.templates.len(),
            active_particles: self.active.len(),
            ..default()
        };
        for &(_, resource) in self.active.keys() {
            for layer in &self.templates[&resource].layers {
                stats.active_draws += layer.draws().count();
                stats.active_joints += layer.joints;
            }
        }
        stats.retained_draws = self.peak.retained_draws.max(stats.active_draws);
        stats.retained_joints = self.peak.retained_joints.max(stats.active_joints);
        stats
    }

    fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.active
            .values()
            .flat_map(|i| &i.roots)
            .chain(&self.idle_roots)
            .copied()
    }

    pub fn despawn(self, commands: &mut Commands) {
        for root in self.entities() {
            commands.entity(root).despawn();
        }
    }
}

impl Template {
    fn compile(
        &mut self,
        server: &AssetServer,
        assets: &mut AssetsForView,
        sampled: &mut crate::scene::SampledImages,
        toon: &Handle<Image>,
    ) -> Result<bool> {
        for (source, _) in &self.sources {
            if !source.loaded(server)? {
                return Ok(false);
            }
        }
        let mut layers = Vec::new();
        for (source, offset) in &self.sources {
            let offset = *offset;
            let (data, materials) = source
                .compile(assets, sampled, Some(toon), None, None)?
                .context("missing loaded particle model")?;
            let visible = data
                .draws
                .iter()
                .map(|draw| {
                    !data.nodes[draw.node]
                        .bone
                        .is_some_and(|bone| self.suppressed.contains(&(bone + offset)))
                })
                .collect::<Vec<_>>();
            // An attachment-only model may still animate its children.
            if !visible.contains(&true) {
                continue;
            }
            let mut joints = BTreeSet::<usize>::new();
            for (draw, &shown) in data.draws.iter().zip(&visible) {
                if shown && let Some(skin) = &draw.skin {
                    (skin.inverse_bindposes.len() == skin.joints.len())
                        .require("particle skin binding count differs")?;
                    joints.extend(&skin.joints);
                }
            }
            layers.push(LayerRecipe {
                data,
                offset,
                materials,
                visible,
                order: source
                    .spec
                    .scene
                    .materials
                    .iter()
                    .map(|m| m.draw_order)
                    .collect(),
                joints: joints.len(),
            });
        }
        self.layers = layers;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::prelude::*;

    use super::super::fixtures::{particle_model, particles};
    fn template(style: ModelStyle, skinned: bool) -> Template {
        let mut data = Data::fixture([0]);
        if skinned {
            data.nodes[0].bone = Some(0);
            data.draws[0].skin = Some(crate::model_asset::identity_skin());
        }
        let surface = TitleSurface {
            color: skinned.then(Handle::default),
            blend: Some(style.blend),
            cull: resonance_content::CullFace::None,
            ..default()
        };
        Template {
            sources: vec![],
            required_bones: usize::from(skinned),
            suppressed: BTreeSet::new(),
            layers: vec![LayerRecipe {
                data: Arc::new(data),
                offset: 0,
                materials: vec![surface],
                order: vec![7],
                visible: vec![true],
                joints: usize::from(skinned),
            }],
            state: TemplateState::Ready,
        }
    }

    #[test]
    fn overlapping_models_reuse_global_slots_and_publish_the_birth_pose() -> Result<()> {
        let style = ModelStyle {
            lit: false,
            blend: Blend::Additive,
            depth_test: true,
            depth_write: false,
            cull_back: false,
        };
        let mut pool = Pool::default();
        pool.styles.insert(style);
        pool.templates.insert(ResourceId(10), template(style, true));
        pool.templates
            .insert(ResourceId(11), template(style, false));
        let mut particles = particles(2)?;
        for (index, particle) in particles.iter_mut().enumerate() {
            particle.model = Some(particle_model(10, Vec3::X * (index as f32 * 20.)));
            particle.state.colors[0] = [64, 64, 64, 100 + index as i16];
            particle.state.uv = [index as i16, 0, 2, 2];
        }
        let mut world = World::new();
        let initial_entities: BTreeSet<_> = world.query::<Entity>().iter(&world).collect();
        let mut surfaces = Assets::<TitleSurface>::default();
        let draw_particles = |pool: &mut Pool,
                              world: &mut World,
                              surfaces: &mut Assets<TitleSurface>,
                              retain: &[ParticleFrame],
                              particles: &[ParticleFrame],
                              first: usize|
         -> Result<()> {
            let mut state =
                bevy::ecs::system::SystemState::<(Commands, Query<&mut Batch>)>::new(world);
            let (mut commands, mut batches) = state.get_mut(world).unwrap();
            pool.retain(retain, &mut commands, &mut batches, surfaces);
            for (order, particle) in particles.iter().enumerate() {
                pool.apply(
                    particle,
                    style,
                    Layer::Effects,
                    first + order,
                    [0.; 3],
                    &mut commands,
                    &mut batches,
                    surfaces,
                )?;
            }
            state.apply(world);
            Ok(())
        };
        draw_particles(&mut pool, &mut world, &mut surfaces, &[], &particles, 0)?;
        let stats = pool.stats();
        let draws: Vec<_> = pool.active.values().map(|i| i.roots[0]).collect();
        let [a, b] = [0, 1].map(|i| world.component::<Batch>(draws[i]));
        let first = surfaces.get(&a.slots[0].material).unwrap();
        let second = surfaces.get(&b.slots[0].material).unwrap();
        observe!("overlapping skinned particles";
            stats.active_particles => 2;
            stats.retained_draws => 2;
            stats.retained_joints => 2;
            a.transforms[0].translation().x => 0.;
            b.transforms[0].translation().x => 20.;
            first.tint != second.tint;
            first.uv_offsets != second.uv_offsets;
            pool.templates[&ResourceId(10)].layers[0].materials[0].tint => Vec4::ONE;
            a.data.draws[0].skin.is_some() && b.data.draws[0].skin.is_some();
            a.transforms.as_ptr() != b.transforms.as_ptr();
            b.slots[0].order.1 => 1;
        );
        let placement = effects::Placement {
            layer: LAYER + 1,
            transform: Mat4::from_translation(Vec3::Y * 7.) * Mat4::from_scale(Vec3::splat(2.)),
        };
        let mut menu = Pool {
            placement: Some(placement),
            styles: [style].into(),
            ..default()
        };
        menu.templates.insert(ResourceId(10), template(style, true));
        draw_particles(
            &mut menu,
            &mut world,
            &mut default(),
            &[],
            &particles[1..],
            0,
        )?;
        world.flush();
        let preview = &menu.active[&(particles[1].id, ResourceId(10))];
        let sprite = preview.roots[0];
        assert_eq!(
            world.get::<RenderLayers>(sprite),
            Some(&RenderLayers::layer(placement.layer))
        );
        let batch = world.component::<Batch>(sprite);
        let joint = batch.data.draws[0].skin.as_ref().unwrap().joints[0];
        for index in [batch.data.draws[0].node, joint] {
            assert_eq!(
                batch.transforms[index].translation(),
                Vec3::new(40., 7., 0.)
            );
        }
        menu.hide_all(&mut world.commands());
        world.flush();
        observe!("hide preview only";
            world.component::<Visibility>(sprite) => &Visibility::Hidden;
            world.component::<Visibility>(draws[1]) => &Visibility::Inherited;
        );
        menu.despawn(&mut world.commands());

        draw_particles(&mut pool, &mut world, &mut surfaces, &[], &[], 0)?;
        let mut detached = pool.idle_materials.iter().map(|d| surfaces.get(d).unwrap());
        observe!("retired particles";
            pool.stats().active_draws => 0;
            detached.all(|s| s.color.is_none());
        );
        // Rebind a previous skin draw to an unrelated rigid model in the same
        // update as retirement. Neither the draw pool nor materials grow.
        particles[0].model.as_mut().unwrap().resource = ResourceId(11);
        particles[0].model.as_mut().unwrap().bones = super::super::fixtures::bones([]);
        particles[0].state.uv = [0; 4];
        draw_particles(
            &mut pool,
            &mut world,
            &mut surfaces,
            &[],
            &particles[..1],
            4,
        )?;
        world.flush();
        let key = (particles[0].id, ResourceId(11));
        let draw = pool.active[&key].roots[0];
        let batch = world.component::<Batch>(draw);
        let surface = surfaces.get(&batch.slots[0].material).unwrap();
        observe!("rigid model reuses a skin draw";
            batch.data.draws[0].skin.is_none();
            draws.contains(&draw);
            world.component::<Visibility>(draw) => &Visibility::Inherited;
            surface.uv_offsets => Vec4::ZERO;
            surface.color.is_none();
            pool.stats().retained_draws => 2;
            surfaces.len() => 2;
        );
        pool.hide(key, &mut world.commands());
        world.flush();
        assert_eq!(world.component::<Visibility>(draw), &Visibility::Hidden);
        let mut hidden = template(style, false);
        hidden.layers.clear();
        pool.templates.insert(ResourceId(12), hidden);
        particles[0].model.as_mut().unwrap().resource = ResourceId(12);
        draw_particles(
            &mut pool,
            &mut world,
            &mut surfaces,
            &particles[..1],
            &particles[..1],
            0,
        )?;
        assert_eq!(pool.stats().active_particles, 1);
        assert_eq!(pool.stats().active_draws, 0);
        assert_eq!(pool.stats().active_joints, 0);

        // Dense overlaps grow the reusable pool instead of dropping model draws.
        particles[0].model.as_mut().unwrap().resource = ResourceId(11);
        let overlapping: Vec<_> = self::particles(300)?
            .into_iter()
            .map(|particle| ParticleFrame {
                id: particle.id,
                ..particles[0].clone()
            })
            .collect();
        for pass in 0..2 {
            draw_particles(&mut pool, &mut world, &mut surfaces, &[], &overlapping, 0)?;
            world.flush();
            let stats = pool.stats();
            observe!(format_args!("dense particle pass {pass}");
                stats.active_particles => overlapping.len();
                stats.active_draws => overlapping.len();
                stats.retained_draws => overlapping.len();
                surfaces.len() => overlapping.len();
            );
        }
        let owned: Vec<_> = pool.entities().collect();
        pool.despawn(&mut world.commands());
        world.flush();
        let remaining: BTreeSet<_> = world.query::<Entity>().iter(&world).collect();
        observe!(
            remaining => initial_entities,
            owned.iter().all(|&entity| !world.entities().contains_spawned(entity)),
        );
        Ok(())
    }
}
